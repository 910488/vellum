//! Turns a chat's messages into Responses input for another account.

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use futures_util::{stream, StreamExt};
use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use serde_json::{json, Value};

use super::files::FileSource;

const CHAT_INSTRUCTIONS: &str = "\
You are ChatGPT, talking with a user in an ordinary chat. Answer the way you would there: \
natural, helpful and as long as the question calls for, in the language the user writes in. \
You may use Markdown, including tables, code blocks and math. \
Search the web with the web_search tool for anything recent, anything that may have changed and \
anything you are not sure of. You cannot run code, use the user's connected apps or create images \
or files here. If a good answer needs one of these, or a search and you do not have that tool, say \
so and tell the user what you know without it. \
A line in square brackets that names a picture or file marks one you were not given; do not \
guess what it contained.";

/// Kept a little below 12 MiB for the fields around the input. Requests with
/// far more inline image data have been seen to stall or be refused.
const MAX_INPUT_JSON: usize = 12 * 1024 * 1024 - 64 * 1024;
const TOKENS_PER_PICTURE: u64 = 1_500;
const MAX_FILE_CHARS: usize = 200_000;
const MAX_NAME_CHARS: usize = 200;
const PARALLEL_FILES: usize = 4;
/// Older files that take longer are left out. Desktop gives up on an answer
/// that shows no sign of life for a minute.
const HISTORY_FILES_WAIT: Duration = Duration::from_secs(20);

const MAX_LONG_EDGE: u32 = 2048;
const MAX_UNTOUCHED_BYTES: usize = 1024 * 1024;
const JPEG_QUALITY: u8 = 85;
/// Long edge and JPEG quality, tried in turn on a request that is too large.
const SHRINK_STEPS: [(u32, u8); 3] = [(1536, 78), (1024, 72), (768, 65)];
const MAX_DECODED_EDGE: u32 = 32_768;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub input: Vec<Value>,
    pub estimated_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptError {
    /// The new question carries a picture that could not be read. Answering
    /// without it would invent what it shows.
    ImageUnavailable,
    /// The new question carries a file this path cannot read: PDF, Office, or
    /// a text file that could not be loaded or is not text after all.
    UnsupportedFile { name: String },
    /// Nothing to answer.
    Empty,
}

/// `path` is the chat from its first message to the new question, and
/// `time_zone` the user's, such as `Asia/Taipei`. `max_tokens` bounds the
/// result; the oldest messages go first.
pub async fn build_prompt(
    path: &[Value],
    files: &dyn FileSource,
    time_zone: Option<&str>,
    max_tokens: u64,
) -> Result<Prompt, PromptError> {
    let question = path
        .iter()
        .rposition(|message| visible_role(message) == Some(Role::User))
        .ok_or(PromptError::Empty)?;
    let mut chat: Vec<Message> = path[..question].iter().filter_map(read_message).collect();
    chat.push(read_message(&path[question]).ok_or(PromptError::Empty)?);

    settle_unsupported_files(&mut chat)?;
    // Once before loading anything, so that pictures which cannot fit are not
    // fetched, and once with the text files' real length.
    drop_oldest(&mut chat, max_tokens);
    load_attachments(&mut chat, files).await?;
    drop_oldest(&mut chat, max_tokens);
    fit_size(&mut chat, MAX_INPUT_JSON).await;

    Ok(Prompt {
        estimated_tokens: estimated_tokens(&chat),
        input: std::iter::once(developer_message(time_zone))
            .chain(chat.iter().map(Message::to_input))
            .collect(),
    })
}

fn developer_message(time_zone: Option<&str>) -> Value {
    // Without the date a search for something recent looks in the wrong year.
    // Desktop runs on this computer, so the local date is the user's.
    let mut today = chrono::Local::now()
        .format("Today is %A, %Y-%m-%d.")
        .to_string();
    if let Some(time_zone) = time_zone {
        today.push_str(&format!(" The user's time zone is {time_zone}."));
    }
    json!({
        "type": "message",
        "role": "developer",
        "content": [
            {"type": "input_text", "text": CHAT_INSTRUCTIONS},
            {"type": "input_text", "text": today},
        ],
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    User,
    Assistant,
}

struct Message {
    role: Role,
    parts: Vec<Part>,
}

enum Part {
    Text(String),
    /// Not loaded yet.
    Attached(Attachment),
    Picture(Picture),
}

#[derive(Clone)]
struct Attachment {
    id: String,
    name: String,
    kind: AttachmentKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AttachmentKind {
    Picture,
    TextFile,
    Other,
}

#[derive(Clone)]
struct Picture {
    media_type: &'static str,
    bytes: Arc<[u8]>,
}

impl Message {
    fn to_input(&self) -> Value {
        let (role, text_type) = match self.role {
            Role::User => ("user", "input_text"),
            Role::Assistant => ("assistant", "output_text"),
        };
        let content: Vec<Value> = self
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Text(text) => Some(json!({"type": text_type, "text": text})),
                Part::Picture(picture) => Some(json!({
                    "type": "input_image",
                    "image_url": picture.data_url(),
                    "detail": "high",
                })),
                Part::Attached(_) => None,
            })
            .collect();
        json!({"type": "message", "role": role, "content": content})
    }

    fn tokens(&self) -> u64 {
        self.parts.iter().map(Part::tokens).sum()
    }

    fn json_size(&self) -> usize {
        self.parts.iter().map(Part::json_size).sum()
    }
}

impl Part {
    fn tokens(&self) -> u64 {
        match self {
            Self::Text(text) => text_tokens(text),
            Self::Attached(attachment) if attachment.kind != AttachmentKind::Picture => 0,
            Self::Attached(_) | Self::Picture(_) => TOKENS_PER_PICTURE,
        }
    }

    /// Never less than the part takes in the request, its share of the
    /// message around it included.
    fn json_size(&self) -> usize {
        const AROUND: usize = 128;
        AROUND
            + match self {
                Self::Text(text) => json!(text).to_string().len(),
                Self::Picture(picture) => picture.bytes.len().div_ceil(3) * 4,
                Self::Attached(_) => 0,
            }
    }
}

impl Picture {
    fn data_url(&self) -> String {
        let encoded = base64::engine::general_purpose::STANDARD.encode(&self.bytes);
        format!("data:{};base64,{encoded}", self.media_type)
    }
}

impl Attachment {
    /// Takes the attachment's place where it cannot be shown.
    fn note(&self) -> Part {
        let what = match self.kind {
            AttachmentKind::Picture => "Picture",
            AttachmentKind::TextFile | AttachmentKind::Other => "Attached file",
        };
        Part::Text(format!("[{what} \"{}\" is not included here.]", self.name))
    }

    fn error(&self) -> PromptError {
        match self.kind {
            AttachmentKind::Picture => PromptError::ImageUnavailable,
            AttachmentKind::TextFile | AttachmentKind::Other => PromptError::UnsupportedFile {
                name: self.name.clone(),
            },
        }
    }
}

/// The role of a message the user can see; `None` for everything else, such
/// as tool traffic, reasoning, and context ChatGPT adds.
fn visible_role(message: &Value) -> Option<Role> {
    let role = match message["author"]["role"].as_str() {
        Some("user") => Role::User,
        Some("assistant") => Role::Assistant,
        _ => return None,
    };
    let is_or_absent = |field: &Value, expected: &str| field.is_null() || field == expected;
    let metadata = &message["metadata"];
    let visible = is_or_absent(&message["recipient"], "all")
        && is_or_absent(&message["channel"], "final")
        && metadata["is_visually_hidden_from_conversation"] != true
        && metadata["is_thinking_preamble_message"] != true
        && matches!(
            message["content"]["content_type"].as_str(),
            Some("text" | "multimodal_text")
        );
    visible.then_some(role)
}

/// `None` for a message with nothing to show.
fn read_message(message: &Value) -> Option<Message> {
    let role = visible_role(message)?;
    let metadata = message["metadata"]["attachments"].as_array();
    let mut attachments: Vec<Attachment> = metadata
        .into_iter()
        .flatten()
        .filter_map(read_attachment)
        .collect();
    let mut parts = Vec::new();
    for part in message["content"]["parts"].as_array()? {
        if let Some(id) = pointer_id(part) {
            let known = attachments.iter().find(|attached| attached.id == id);
            parts.push(Part::Attached(Attachment {
                id: id.to_string(),
                name: known.map_or_else(|| "image".into(), |attached| attached.name.clone()),
                kind: AttachmentKind::Picture,
            }));
            attachments.retain(|attached| attached.id != id);
        } else if let Some(text) = part_text(part) {
            let text = without_citation_marks(text);
            if !text.trim().is_empty() {
                parts.push(Part::Text(text));
            }
        }
    }
    // Files, and pictures whose size Desktop could not tell, have no part of
    // their own. They go where Desktop puts pictures: ahead of the text.
    let first_text = parts
        .iter()
        .position(|part| matches!(part, Part::Text(_)))
        .unwrap_or(parts.len());
    parts.splice(
        first_text..first_text,
        attachments.into_iter().map(Part::Attached),
    );
    if role == Role::Assistant {
        for part in &mut parts {
            if let Part::Attached(attachment) = part {
                *part = attachment.note();
            }
        }
    }
    (!parts.is_empty()).then_some(Message { role, parts })
}

fn part_text(part: &Value) -> Option<&str> {
    match part["content_type"].as_str() {
        // What was said in a voice chat.
        Some("audio_transcription") => part["text"].as_str(),
        _ => part.as_str(),
    }
}

/// The file id behind an `image_asset_pointer`. One in an unknown form is
/// returned as it is, and then fails to load like any other missing picture.
fn pointer_id(part: &Value) -> Option<&str> {
    if part["content_type"] != "image_asset_pointer" {
        return None;
    }
    let pointer = part["asset_pointer"].as_str().unwrap_or_default();
    Some(
        pointer
            .strip_prefix("sediment://")
            .or_else(|| pointer.strip_prefix("file-service://"))
            .unwrap_or(pointer),
    )
}

fn read_attachment(attachment: &Value) -> Option<Attachment> {
    let text = |key: &str| attachment[key].as_str().unwrap_or_default();
    let id = match text("id") {
        "" => text("file_id"),
        id => id,
    };
    let name = one_line(text("name"));
    if id.is_empty() && name.is_empty() {
        return None;
    }
    let kind = if attachment["is_big_paste"] == true {
        AttachmentKind::TextFile
    } else {
        attachment_kind(&name, text("mime_type"))
    };
    Some(Attachment {
        id: id.to_string(),
        name: if name.is_empty() { "file".into() } else { name },
        kind,
    })
}

/// A name goes into a line of its own in quotes, and must not break out.
fn one_line(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .map(|c| if c == '"' { '\'' } else { c })
        .take(MAX_NAME_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

fn attachment_kind(name: &str, media_type: &str) -> AttachmentKind {
    let media_type = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    // A name without a dot counts as its own extension: `Makefile`.
    let extension = name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let unnamed_type = matches!(media_type.as_str(), "" | "application/octet-stream");
    let is_picture = matches!(
        media_type.as_str(),
        "image/png" | "image/x-png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp"
    ) || (unnamed_type
        && matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"));
    if is_picture {
        AttachmentKind::Picture
    } else if is_text_type(&media_type)
        || TEXT_EXTENSIONS.split(' ').any(|known| known == extension)
    {
        AttachmentKind::TextFile
    } else {
        AttachmentKind::Other
    }
}

fn is_text_type(media_type: &str) -> bool {
    media_type.starts_with("text/")
        || media_type.ends_with("+json")
        || media_type.ends_with("+xml")
        || media_type.ends_with("+yaml")
        || matches!(
            media_type,
            "application/json"
                | "application/jsonl"
                | "application/x-ndjson"
                | "application/csv"
                | "application/xml"
                | "application/yaml"
                | "application/x-yaml"
                | "application/toml"
                | "application/sql"
                | "application/graphql"
                | "application/javascript"
                | "application/x-javascript"
                | "application/typescript"
                | "application/x-typescript"
                | "application/x-python"
                | "application/x-httpd-php"
                | "application/x-sh"
                | "application/x-powershell"
        )
}

/// Asked as well as the type, because systems name odd types for source code
/// (`.ts` is often a video) and for `.csv` (often Excel).
const TEXT_EXTENSIONS: &str = "\
    txt text md markdown rst adoc tex bib log srt vtt csv tsv json jsonl ndjson json5 \
    geojson ipynb xml xsd xsl svg yaml yml toml ini cfg conf properties env lock diff patch \
    html htm css scss sass less js mjs cjs jsx ts mts cts tsx vue svelte py pyi rb php pl pm \
    lua r jl m mm c h cc cpp cxx hh hpp hxx ino cs fs vb java kt kts scala groovy gradle \
    swift dart go rs zig hs ml ex exs erl clj lisp el asm s sh bash zsh fish ps1 psm1 bat \
    cmd vbs awk sql graphql gql proto tf cmake makefile dockerfile";

/// ChatGPT writes citations and other inline objects as a span from U+E200 to
/// U+E201 with U+E202 between its fields. Outside its own page they are noise.
fn without_citation_marks(text: &str) -> String {
    const OPEN: char = '\u{e200}';
    const CLOSE: char = '\u{e201}';
    let is_mark = |c: char| ('\u{e200}'..='\u{e206}').contains(&c);
    if !text.contains(is_mark) {
        return text.to_string();
    }
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(is_mark) {
        kept.push_str(&rest[..at]);
        let is_open = rest[at..].starts_with(OPEN);
        rest = &rest[at + OPEN.len_utf8()..];
        if !is_open {
            continue;
        }
        match rest.find([OPEN, CLOSE]) {
            Some(end) if rest[end..].starts_with(CLOSE) => {
                rest = &rest[end + CLOSE.len_utf8()..];
            }
            _ => rest = after_cut_off_span(rest),
        }
    }
    kept.push_str(rest);
    kept
}

/// An answer that was stopped can end inside a span: `cite`, a separator, and
/// part of a reference. Anything else after a lone opening mark is text.
fn after_cut_off_span(rest: &str) -> &str {
    let word = rest
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    if word > 0 && rest[word..].starts_with('\u{e202}') {
        &rest[rest.find(char::is_whitespace).unwrap_or(rest.len())..]
    } else {
        rest
    }
}

/// ASCII runs to about three characters a token; other scripts to about one.
fn text_tokens(text: &str) -> u64 {
    let (ascii, other) = text.chars().fold((0_u64, 0_u64), |(ascii, other), c| {
        if c.is_ascii() {
            (ascii + 1, other)
        } else {
            (ascii, other + 1)
        }
    });
    ascii.div_ceil(3) + other
}

fn estimated_tokens(chat: &[Message]) -> u64 {
    text_tokens(CHAT_INSTRUCTIONS) + chat.iter().map(Message::tokens).sum::<u64>()
}

/// Drops messages from the front until the estimate fits. What is left starts
/// with a user message, and always has the question, the last one.
fn drop_oldest(chat: &mut Vec<Message>, max_tokens: u64) {
    let mut total = estimated_tokens(chat);
    let mut dropped = 0;
    while dropped + 1 < chat.len() && (total > max_tokens || chat[dropped].role == Role::Assistant)
    {
        total -= chat[dropped].tokens();
        dropped += 1;
    }
    chat.drain(..dropped);
}

/// Refuses the question's files that can never be read, before anything is
/// loaded, and puts notes in place of older ones.
fn settle_unsupported_files(chat: &mut [Message]) -> Result<(), PromptError> {
    let question = chat.len() - 1;
    for (index, message) in chat.iter_mut().enumerate() {
        for part in &mut message.parts {
            match part {
                Part::Attached(attached) if attached.kind == AttachmentKind::Other => {
                    if index == question {
                        return Err(attached.error());
                    }
                    *part = attached.note();
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Loads what the messages carry, the question's files first and then from
/// the newest message to the oldest.
async fn load_attachments(chat: &mut [Message], files: &dyn FileSource) -> Result<(), PromptError> {
    let question = chat.len() - 1;
    let mut wanted = Vec::new();
    for (index, message) in chat.iter().enumerate().rev() {
        for (at, part) in message.parts.iter().enumerate() {
            if let Part::Attached(attached) = part {
                wanted.push((index, at, attached.clone()));
            }
        }
    }
    let deadline = tokio::time::Instant::now() + HISTORY_FILES_WAIT;
    let mut loading = stream::iter(wanted)
        .map(|(index, at, attached)| async move {
            let loaded = if index == question {
                load(files, &attached).await
            } else {
                tokio::time::timeout_at(deadline, load(files, &attached))
                    .await
                    .unwrap_or_default()
            };
            (index, at, attached, loaded)
        })
        .buffer_unordered(PARALLEL_FILES);
    while let Some((index, at, attached, loaded)) = loading.next().await {
        chat[index].parts[at] = match loaded {
            Some(part) => part,
            None if index == question => return Err(attached.error()),
            None => attached.note(),
        };
    }
    Ok(())
}

async fn load(files: &dyn FileSource, attached: &Attachment) -> Option<Part> {
    let content = files.fetch(&attached.id).await.ok()?;
    if attached.kind == AttachmentKind::Picture {
        // Decoding can take a while, too long for the threads that serve
        // everything else.
        let picture = tokio::task::spawn_blocking(move || read_picture(content.bytes));
        return picture.await.ok()?.map(Part::Picture);
    }
    let (text, cut) = file_text(&content.bytes)?;
    let mut shown = format!("Attached file \"{}\":\n{text}", attached.name);
    if cut {
        shown.push_str(&format!(
            "\n[Only the first {MAX_FILE_CHARS} characters of this file are included.]"
        ));
    }
    Some(Part::Text(shown))
}

/// A file's text and whether it was cut; `None` when it is not text.
fn file_text(bytes: &[u8]) -> Option<(String, bool)> {
    // More than the characters that are kept can take, so a character this
    // cut splits is never one of them.
    let head = &bytes[..bytes.len().min(MAX_FILE_CHARS * 4 + 8)];
    let text = match head {
        [0xff, 0xfe, rest @ ..] => utf16_text(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16_text(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] | rest => String::from_utf8_lossy(rest).into_owned(),
    };
    let mut chars = text.chars();
    let kept: String = chars.by_ref().take(MAX_FILE_CHARS).collect();
    let cut = chars.next().is_some();
    // A stray bad byte is fine. Many mean another encoding, such as Big5,
    // which would reach the model as gibberish.
    let broken = kept.matches(char::REPLACEMENT_CHARACTER).count();
    let readable = !kept.contains('\0') && broken * 20 <= kept.chars().count();
    readable.then_some((kept, cut))
}

fn utf16_text(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.chunks_exact(2).map(|pair| unit([pair[0], pair[1]]));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Checks a picture, and re-encodes it where the upstream would refuse or
/// choke on it as it is. The format comes from the bytes: Desktop can label
/// PNG bytes as GIF.
fn read_picture(bytes: Vec<u8>) -> Option<Picture> {
    let format = image::guess_format(&bytes).ok()?;
    let media_type = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Gif => "image/gif",
        ImageFormat::WebP => "image/webp",
        _ => return None,
    };
    let picture = decode(&bytes, format)?;
    // Of GIFs the API takes only still ones.
    let must_change = picture.width().max(picture.height()) > MAX_LONG_EDGE
        || (format == ImageFormat::Gif && is_animated(&bytes));
    if must_change || bytes.len() > MAX_UNTOUCHED_BYTES {
        let jpeg = to_jpeg(picture, MAX_LONG_EDGE, JPEG_QUALITY)?;
        if must_change || jpeg.len() < bytes.len() {
            return Some(Picture::jpeg(jpeg));
        }
    }
    Some(Picture {
        media_type,
        bytes: bytes.into(),
    })
}

impl Picture {
    fn jpeg(bytes: Vec<u8>) -> Self {
        Self {
            media_type: "image/jpeg",
            bytes: bytes.into(),
        }
    }

    /// The picture at a smaller size, or `None` if that saves nothing.
    fn shrunk(&self, long_edge: u32, quality: u8) -> Option<Self> {
        let format = image::guess_format(&self.bytes).ok()?;
        let jpeg = to_jpeg(decode(&self.bytes, format)?, long_edge, quality)?;
        (jpeg.len() < self.bytes.len()).then(|| Self::jpeg(jpeg))
    }
}

fn decode(bytes: &[u8], format: ImageFormat) -> Option<DynamicImage> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODED_EDGE);
    limits.max_image_height = Some(MAX_DECODED_EDGE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    limits.reserve(decoder.total_bytes()).ok()?;
    // Phone photos lie on their side and say so in a tag JPEG encoding drops.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    Some(picture)
}

fn is_animated(gif: &[u8]) -> bool {
    GifDecoder::new(Cursor::new(gif)).is_ok_and(|decoder| decoder.into_frames().take(2).count() > 1)
}

/// JPEG has no transparency, so the picture is laid on white.
fn to_jpeg(picture: DynamicImage, max_long_edge: u32, quality: u8) -> Option<Vec<u8>> {
    let picture = if picture.width().max(picture.height()) > max_long_edge {
        picture.resize(max_long_edge, max_long_edge, FilterType::Lanczos3)
    } else {
        picture
    };
    let rgb = if picture.color().has_alpha() {
        let rgba = picture.to_rgba8();
        RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let [red, green, blue, alpha] = rgba.get_pixel(x, y).0;
            let alpha = u16::from(alpha);
            let on_white = |channel: u8| {
                ((u16::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
            };
            image::Rgb([on_white(red), on_white(green), on_white(blue)])
        })
    } else {
        picture.to_rgb8()
    };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, quality)
        .encode_image(&rgb)
        .ok()?;
    Some(jpeg)
}

fn input_size(chat: &[Message]) -> usize {
    developer_message(None).to_string().len() + chat.iter().map(Message::json_size).sum::<usize>()
}

/// Brings the request under `limit`: smaller pictures, the question's last;
/// then notes in place of the oldest ones; then fewer old messages. The
/// question itself always stays whole.
async fn fit_size(chat: &mut Vec<Message>, limit: usize) {
    let question = chat.len() - 1;
    for messages in [0..question, question..question + 1] {
        for (long_edge, quality) in SHRINK_STEPS {
            if input_size(chat) <= limit {
                return;
            }
            shrink_pictures(&mut chat[messages.clone()], long_edge, quality).await;
        }
    }
    let mut size = input_size(chat);
    let old_pictures = chat[..question]
        .iter_mut()
        .flat_map(|message| &mut message.parts)
        .filter(|part| matches!(part, Part::Picture(_)));
    for part in old_pictures {
        if size <= limit {
            return;
        }
        size -= part.json_size();
        *part = Part::Text("[An earlier picture is not included here.]".into());
        size += part.json_size();
    }
    while chat.len() > 1 && (size > limit || chat[0].role == Role::Assistant) {
        size -= chat.remove(0).json_size();
    }
}

async fn shrink_pictures(messages: &mut [Message], long_edge: u32, quality: u8) {
    let pictures: Vec<&mut Picture> = messages
        .iter_mut()
        .flat_map(|message| &mut message.parts)
        .filter_map(|part| match part {
            Part::Picture(picture) => Some(picture),
            _ => None,
        })
        .collect();
    stream::iter(pictures)
        .for_each_concurrent(PARALLEL_FILES, |picture| async move {
            let current = picture.clone();
            let shrunk = tokio::task::spawn_blocking(move || current.shrunk(long_edge, quality));
            if let Ok(Some(smaller)) = shrunk.await {
                *picture = smaller;
            }
        })
        .await;
}

#[cfg(test)]
mod tests {
    use super::super::files::{CachedFiles, ChatGptFiles, FileContent, FileError};
    use super::*;
    use async_trait::async_trait;
    use image::codecs::gif::GifEncoder;
    use image::{Frame, Rgba, RgbaImage};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    const PLENTY: u64 = 1_000_000;

    #[derive(Default)]
    struct Files {
        known: HashMap<String, Vec<u8>>,
        /// Asked for, in order.
        asked: Mutex<Vec<String>>,
        /// These never answer.
        stuck: Vec<String>,
        takes: Duration,
        open: AtomicUsize,
        most_open: AtomicUsize,
    }

    impl Files {
        fn with<const N: usize>(known: [(&str, Vec<u8>); N]) -> Self {
            Self {
                known: known.map(|(id, bytes)| (id.to_string(), bytes)).into(),
                ..Self::default()
            }
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl FileSource for Files {
        async fn fetch(&self, file_id: &str) -> Result<FileContent, FileError> {
            self.asked.lock().unwrap().push(file_id.to_string());
            if self.stuck.iter().any(|stuck| stuck == file_id) {
                std::future::pending::<()>().await;
            }
            let open = self.open.fetch_add(1, Ordering::SeqCst) + 1;
            self.most_open.fetch_max(open, Ordering::SeqCst);
            tokio::time::sleep(self.takes).await;
            self.open.fetch_sub(1, Ordering::SeqCst);
            match self.known.get(file_id) {
                Some(bytes) => Ok(FileContent {
                    bytes: bytes.clone(),
                    media_type: Some("application/octet-stream".into()),
                }),
                None => Err(FileError::Unavailable("gone".into())),
            }
        }
    }

    fn said(role: &str, text: &str) -> Value {
        json!({
            "id": "m",
            "author": {"role": role, "name": null, "metadata": {}},
            "recipient": "all",
            "channel": null,
            "content": {"content_type": "text", "parts": [text]},
            "metadata": {},
        })
    }

    fn pointer(id: &str) -> Value {
        json!({
            "content_type": "image_asset_pointer",
            "asset_pointer": format!("sediment://{id}"),
            "width": 10, "height": 10, "size_bytes": 10,
        })
    }

    fn attached(id: &str, name: &str, media_type: &str) -> Value {
        json!({"id": id, "name": name, "mime_type": media_type, "size": 10, "source": "local"})
    }

    /// A user message with `parts`, and `attachments` beside them.
    fn asked(parts: Vec<Value>, attachments: Vec<Value>) -> Value {
        let mut message = said("user", "");
        message["content"] = json!({"content_type": "multimodal_text", "parts": parts});
        message["metadata"]["attachments"] = attachments.into();
        message
    }

    fn with_pictures(ids: &[&str], text: &str) -> Value {
        let mut parts: Vec<Value> = ids.iter().map(|id| pointer(id)).collect();
        parts.push(text.into());
        asked(parts, vec![])
    }

    fn with_file(attachment: Value, text: &str) -> Value {
        asked(vec![text.into()], vec![attachment])
    }

    async fn build(path: &[Value], files: &Files) -> Result<Prompt, PromptError> {
        build_prompt(path, files, None, PLENTY).await
    }

    /// Role and contents of each message after the developer's, pictures as
    /// their media type.
    fn shown(prompt: &Prompt) -> Vec<(String, Vec<String>)> {
        prompt.input[1..]
            .iter()
            .map(|message| {
                let content = message["content"].as_array().unwrap().iter();
                let content = content.map(|item| match item["type"].as_str().unwrap() {
                    "input_image" => {
                        let url = item["image_url"].as_str().unwrap();
                        format!("<{}>", url.split(';').next().unwrap())
                    }
                    _ => item["text"].as_str().unwrap().to_string(),
                });
                (message["role"].as_str().unwrap().into(), content.collect())
            })
            .collect()
    }

    fn turn(role: &str, content: &[&str]) -> (String, Vec<String>) {
        (
            role.into(),
            content.iter().map(|text| text.to_string()).collect(),
        )
    }

    fn picture_bytes(prompt: &Prompt) -> Vec<Vec<u8>> {
        let messages = prompt.input.iter();
        messages
            .flat_map(|message| message["content"].as_array().unwrap())
            .filter_map(|item| item["image_url"].as_str())
            .map(|url| {
                let (_, encoded) = url.split_once(";base64,").unwrap();
                base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .unwrap()
            })
            .collect()
    }

    fn plain(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([200, 30, 30, 255]))
    }

    /// Does not compress, like a very detailed photo.
    fn noise(width: u32, height: u32) -> RgbaImage {
        let mut state = 0x2545_f491_u32;
        RgbaImage::from_fn(width, height, |_, _| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [red, green, blue, _] = state.to_le_bytes();
            Rgba([red, green, blue, 255])
        })
    }

    fn encoded(picture: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let picture = DynamicImage::from(picture.clone());
        let picture = match format {
            ImageFormat::Jpeg => picture.to_rgb8().into(),
            _ => picture,
        };
        picture.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    fn small_png() -> Vec<u8> {
        encoded(&plain(4, 4), ImageFormat::Png)
    }

    fn size_of(bytes: &[u8]) -> (u32, u32) {
        let picture = image::load_from_memory(bytes).unwrap();
        (picture.width(), picture.height())
    }

    #[test]
    fn the_result_can_be_awaited_on_any_thread() {
        fn is_send<T: Send>(_: &T) {}
        let files = Files::default();
        is_send(&build_prompt(&[], &files, None, PLENTY));
    }

    #[tokio::test]
    async fn a_chat_becomes_alternating_messages_behind_one_instruction() {
        let path = [
            said("user", "first question"),
            said("assistant", "first answer"),
            said("user", "second question"),
        ];
        let prompt = build(&path, &Files::default()).await.unwrap();

        let developer = &prompt.input[0];
        assert_eq!(developer["role"], "developer");
        assert_eq!(developer["content"][0]["type"], "input_text");
        assert_eq!(
            prompt.input[1..],
            [
                json!({"type": "message", "role": "user",
                       "content": [{"type": "input_text", "text": "first question"}]}),
                json!({"type": "message", "role": "assistant",
                       "content": [{"type": "output_text", "text": "first answer"}]}),
                json!({"type": "message", "role": "user",
                       "content": [{"type": "input_text", "text": "second question"}]}),
            ]
        );
    }

    #[tokio::test]
    async fn the_model_is_told_the_date_and_the_time_zone() {
        let told = |prompt: Prompt| {
            let text = &prompt.input[0]["content"][1]["text"];
            text.as_str().unwrap().to_string()
        };
        let path = [said("user", "what is on tonight?")];
        let files = Files::default();
        let zone = Some("Asia/Taipei");
        let before = chrono::Local::now().date_naive();
        let text = told(build_prompt(&path, &files, zone, PLENTY).await.unwrap());
        let after = chrono::Local::now().date_naive();
        assert!(
            [before, after]
                .iter()
                .any(|day| text.contains(&day.to_string())),
            "{text}"
        );
        assert!(text.ends_with(". The user's time zone is Asia/Taipei."));

        let text = told(build_prompt(&path, &files, None, PLENTY).await.unwrap());
        assert!(!text.contains("time zone"), "{text}");
    }

    #[tokio::test]
    async fn only_what_the_user_can_see_is_passed_on() {
        let set = |mut message: Value, field: &str, value: Value| {
            *message.pointer_mut(field).unwrap() = value;
            message
        };
        let hidden = |message| {
            let hidden = json!({"is_visually_hidden_from_conversation": true});
            set(message, "/metadata", hidden)
        };
        let mut without_optional_fields = said("assistant", "kept");
        let fields = without_optional_fields.as_object_mut().unwrap();
        fields.remove("recipient");
        fields.remove("channel");
        let path = [
            said("system", "x"),
            said("user", "question"),
            hidden(said("user", "x")),
            said("tool", "x"),
            set(said("assistant", "x"), "/recipient", "python".into()),
            set(said("assistant", "x"), "/channel", "commentary".into()),
            set(
                said("assistant", "x"),
                "/metadata",
                json!({"is_thinking_preamble_message": true}),
            ),
            set(
                said("assistant", "x"),
                "/content",
                json!({"content_type": "thoughts", "thoughts": [{"content": "x"}]}),
            ),
            set(
                said("assistant", "x"),
                "/content",
                json!({"content_type": "code", "text": "x"}),
            ),
            said("assistant", "  \n"),
            said("assistant", ""),
            set(said("assistant", "answer"), "/channel", "final".into()),
            without_optional_fields,
            json!({"author": null}),
            Value::Null,
            said("user", "new question"),
            hidden(said("system", "x")),
        ];
        let prompt = build(&path, &Files::default()).await.unwrap();
        assert_eq!(
            shown(&prompt),
            [
                turn("user", &["question"]),
                turn("assistant", &["answer"]),
                turn("assistant", &["kept"]),
                turn("user", &["new question"]),
            ]
        );
    }

    #[tokio::test]
    async fn a_chat_without_a_question_has_nothing_to_answer() {
        for path in [
            vec![],
            vec![said("assistant", "hello")],
            vec![
                said("user", "earlier"),
                said("assistant", "hello"),
                said("user", " \n"),
            ],
            vec![asked(vec![], vec![])],
        ] {
            let result = build(&path, &Files::default()).await;
            assert_eq!(result, Err(PromptError::Empty));
        }
    }

    #[tokio::test]
    async fn what_was_said_in_a_voice_chat_counts_as_text() {
        let spoken = json!({"content_type": "audio_transcription", "text": "spoken question"});
        let sound = json!({"content_type": "audio_asset_pointer", "asset_pointer": "sediment://a"});
        let prompt = build(&[asked(vec![spoken, sound], vec![])], &Files::default())
            .await
            .unwrap();
        assert_eq!(shown(&prompt), [turn("user", &["spoken question"])]);
    }

    #[test]
    fn citation_marks_are_removed() {
        for (text, expected) in [
            ("plain", "plain"),
            ("a\u{e200}cite\u{e202}turn0search1\u{e201}.", "a."),
            (
                "a\u{e200}cite\u{e202}turn0search1\u{e202}turn0news2\u{e201} b\u{e200}x\u{e201}",
                "a b",
            ),
            (
                "a\u{e200}entity\u{e202}[\"city\",\"New York\"]\u{e201} b",
                "a b",
            ),
            // Lone marks go, the text around them stays.
            ("a\u{e200}b c", "ab c"),
            (
                "a\u{e201}b\u{e202}c\u{e203}d\u{e204}e\u{e205}f\u{e206}g",
                "abcdefg",
            ),
            ("a\u{e200}b\u{e200}cite\u{e202}t\u{e201}c", "abc"),
            // The answer was stopped inside a citation.
            ("a \u{e200}cite\u{e202}turn0sea", "a "),
            // Other private-use characters are the user's own.
            ("\u{e1ff}\u{e207}", "\u{e1ff}\u{e207}"),
        ] {
            assert_eq!(without_citation_marks(text), expected, "{text:?}");
        }
    }

    #[tokio::test]
    async fn citations_do_not_reach_the_other_account() {
        let path = [
            said("user", "question"),
            said(
                "assistant",
                "It is.\u{e200}cite\u{e202}turn0search1\u{e201}",
            ),
            // Nothing is left of this one.
            said("assistant", "\u{e200}cite\u{e202}turn0search1\u{e201}"),
            said("user", "why?"),
        ];
        let prompt = build(&path, &Files::default()).await.unwrap();
        assert_eq!(
            shown(&prompt),
            [
                turn("user", &["question"]),
                turn("assistant", &["It is."]),
                turn("user", &["why?"]),
            ]
        );
    }

    #[tokio::test]
    async fn pictures_and_text_keep_their_order() {
        let jpeg = encoded(&plain(5, 4), ImageFormat::Jpeg);
        let files = Files::with([("file_a", small_png()), ("file-b", jpeg.clone())]);
        let old_form = json!({
            "content_type": "image_asset_pointer", "asset_pointer": "file-service://file-b",
        });
        let question = asked(
            vec![
                "before".into(),
                pointer("file_a"),
                "between".into(),
                old_form,
                "after".into(),
            ],
            vec![attached("file_a", "a.png", "image/png")],
        );
        let prompt = build(&[question], &files).await.unwrap();

        assert_eq!(
            shown(&prompt),
            [turn(
                "user",
                &[
                    "before",
                    "<data:image/png>",
                    "between",
                    "<data:image/jpeg>",
                    "after"
                ]
            )]
        );
        assert_eq!(picture_bytes(&prompt), [small_png(), jpeg]);
        let picture = &prompt.input[1]["content"][1];
        assert_eq!(picture["detail"], "high");
        assert!(picture["image_url"].is_string());
    }

    #[tokio::test]
    async fn attachments_without_a_part_go_ahead_of_the_text() {
        let files = Files::with([
            ("file_a", small_png()),
            ("file_b", encoded(&plain(4, 4), ImageFormat::WebP)),
            ("file_c", encoded(&plain(4, 4), ImageFormat::Jpeg)),
            ("file_t", b"some notes".to_vec()),
        ]);
        let mut by_other_key = attached("", "c.JPG", "application/octet-stream");
        by_other_key["file_id"] = "file_c".into();
        let question = asked(
            vec![pointer("file_a"), "question".into()],
            vec![
                attached("file_b", "b.webp", "image/webp"),
                attached("file_a", "a.png", "image/png"),
                by_other_key,
                attached("file_t", "notes.txt", "text/plain"),
            ],
        );
        let prompt = build(&[question], &files).await.unwrap();
        assert_eq!(
            shown(&prompt),
            [turn(
                "user",
                &[
                    "<data:image/png>",
                    "<data:image/webp>",
                    "<data:image/jpeg>",
                    "Attached file \"notes.txt\":\nsome notes",
                    "question"
                ]
            )]
        );
        assert_eq!(files.asked().len(), 4);
    }

    #[tokio::test]
    async fn a_picture_alone_is_a_question() {
        let files = Files::with([("file_a", small_png())]);
        let question = asked(vec![pointer("file_a")], vec![]);
        let prompt = build(&[question], &files).await.unwrap();
        assert_eq!(shown(&prompt), [turn("user", &["<data:image/png>"])]);
    }

    #[tokio::test]
    async fn small_pictures_pass_untouched_under_their_real_type() {
        for (format, media_type) in [
            (ImageFormat::Png, "image/png"),
            (ImageFormat::Jpeg, "image/jpeg"),
            (ImageFormat::Gif, "image/gif"),
            (ImageFormat::WebP, "image/webp"),
        ] {
            let bytes = encoded(&plain(40, 20), format);
            let files = Files::with([("file_a", bytes.clone())]);
            // Only the bytes count, whatever the label says.
            let label = attached("file_a", "a.gif", "image/gif");
            let question = asked(vec![pointer("file_a")], vec![label]);
            let prompt = build(&[question], &files).await.unwrap();
            let expected = format!("<data:{media_type}>");
            assert_eq!(shown(&prompt), [turn("user", &[&expected])]);
            assert_eq!(picture_bytes(&prompt), [bytes]);
        }
    }

    #[test]
    fn a_picture_that_is_too_long_is_scaled_down() {
        for format in [ImageFormat::Png, ImageFormat::Gif, ImageFormat::WebP] {
            let wide = read_picture(encoded(&plain(3000, 30), format)).unwrap();
            assert_eq!(wide.media_type, "image/jpeg");
            assert_eq!(size_of(&wide.bytes), (2048, 20));
        }
        let tall = read_picture(encoded(&plain(30, 3000), ImageFormat::Jpeg)).unwrap();
        assert_eq!(size_of(&tall.bytes), (20, 2048));

        let just_right = encoded(&plain(2048, 3), ImageFormat::Png);
        let untouched = read_picture(just_right.clone()).unwrap();
        assert_eq!(untouched.bytes.as_ref(), just_right);
    }

    #[test]
    fn a_heavy_picture_is_encoded_again_at_its_own_size() {
        let heavy = encoded(&noise(700, 600), ImageFormat::Png);
        assert!(heavy.len() > MAX_UNTOUCHED_BYTES);
        let picture = read_picture(heavy.clone()).unwrap();
        assert_eq!(picture.media_type, "image/jpeg");
        assert!(picture.bytes.len() < heavy.len());
        assert_eq!(size_of(&picture.bytes), (700, 600));
    }

    #[test]
    fn transparency_becomes_white() {
        let mut picture = RgbaImage::from_pixel(3000, 40, Rgba([0, 0, 0, 0]));
        for x in 0..1500 {
            for y in 0..40 {
                picture.put_pixel(x, y, Rgba([0, 0, 200, 255]));
            }
        }
        let picture = read_picture(encoded(&picture, ImageFormat::Png)).unwrap();
        let picture = image::load_from_memory(&picture.bytes).unwrap().to_rgb8();
        let near = |x: u32, expected: [u8; 3]| {
            let found = picture.get_pixel(x, 13).0;
            assert!(
                found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 12),
                "{found:?}"
            );
        };
        near(100, [0, 0, 200]);
        near(1900, [255, 255, 255]);
    }

    #[test]
    fn of_an_animation_the_first_frame_is_sent() {
        let mut gif = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut gif);
            encoder.encode_frame(Frame::new(plain(30, 20))).unwrap();
            let second = RgbaImage::from_pixel(30, 20, Rgba([0, 0, 255, 255]));
            encoder.encode_frame(Frame::new(second)).unwrap();
        }
        let picture = read_picture(gif).unwrap();
        assert_eq!(picture.media_type, "image/jpeg");
        let picture = image::load_from_memory(&picture.bytes).unwrap().to_rgb8();
        let [red, _, blue] = picture.get_pixel(10, 10).0;
        assert!(red > 150 && blue < 90);
    }

    #[test]
    fn a_photo_taken_sideways_stays_upright() {
        // Orientation 6, "turn right to view", in a minimal Exif segment.
        let mut exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
        exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
        let mut photo = encoded(&plain(3000, 30), ImageFormat::Jpeg);
        photo.splice(2..2, exif);
        let picture = read_picture(photo).unwrap();
        assert_eq!(size_of(&picture.bytes), (20, 2048));
    }

    #[test]
    fn a_picture_that_cannot_be_decoded_is_not_a_picture() {
        let png = encoded(&noise(60, 60), ImageFormat::Png);
        assert!(read_picture(png[..png.len() / 2].to_vec()).is_none());
        assert!(read_picture(b"<html></html>".to_vec()).is_none());
        assert!(read_picture(Vec::new()).is_none());
        assert!(read_picture(b"BM not one of the four formats".to_vec()).is_none());
        let too_wide = encoded(&plain(MAX_DECODED_EDGE + 1, 1), ImageFormat::Png);
        assert!(read_picture(too_wide).is_none());
    }

    #[tokio::test]
    async fn a_question_about_a_missing_picture_is_not_answered() {
        let files = Files::with([
            ("file_a", small_png()),
            ("file_bad", b"not a picture".to_vec()),
        ]);
        for missing in ["file_gone", "file_bad"] {
            let question = with_pictures(&["file_a", missing], "what is this?");
            let result = build(&[question], &files).await;
            assert_eq!(result, Err(PromptError::ImageUnavailable));
        }
        let without_id = asked(
            vec![
                json!({"content_type": "image_asset_pointer"}),
                "what is this?".into(),
            ],
            vec![],
        );
        let result = build(&[without_id], &files).await;
        assert_eq!(result, Err(PromptError::ImageUnavailable));
    }

    #[tokio::test]
    async fn a_note_stands_in_for_a_picture_missing_from_the_history() {
        let named = asked(
            vec![pointer("file_gone"), "what is this?".into()],
            vec![attached("file_gone", "cat\n\"1\".png", "image/png")],
        );
        let path = [
            named,
            said("assistant", "a cat"),
            with_pictures(&["file_bad", "file_a"], "and this?"),
            said("assistant", "a dog"),
            said("user", "are you sure?"),
        ];
        let files = Files::with([
            ("file_a", small_png()),
            ("file_bad", b"not a picture".to_vec()),
        ]);
        let prompt = build(&path, &files).await.unwrap();
        assert_eq!(
            shown(&prompt),
            [
                turn(
                    "user",
                    &[
                        "[Picture \"cat '1'.png\" is not included here.]",
                        "what is this?"
                    ]
                ),
                turn("assistant", &["a cat"]),
                turn(
                    "user",
                    &[
                        "[Picture \"image\" is not included here.]",
                        "<data:image/png>",
                        "and this?"
                    ]
                ),
                turn("assistant", &["a dog"]),
                turn("user", &["are you sure?"]),
            ]
        );
    }

    #[tokio::test]
    async fn a_picture_the_assistant_showed_is_named_and_not_fetched() {
        let mut drawn = asked(vec![pointer("file_a"), "Here it is.".into()], vec![]);
        drawn["author"]["role"] = "assistant".into();
        let files = Files::default();
        let path = [said("user", "draw a cat"), drawn, said("user", "bigger")];
        let prompt = build(&path, &files).await.unwrap();
        assert_eq!(
            shown(&prompt)[1],
            turn(
                "assistant",
                &["[Picture \"image\" is not included here.]", "Here it is."]
            )
        );
        assert_eq!(prompt.input[2]["content"][0]["type"], "output_text");
        assert!(files.asked().is_empty());
    }

    #[test]
    fn text_files_are_told_by_type_or_name() {
        for (name, media_type) in [
            ("notes.txt", "text/plain"),
            ("notes", "text/x-unknown; charset=utf-8"),
            ("data.json", "application/json"),
            ("feed", "application/atom+xml"),
            ("drawing.svg", "image/svg+xml"),
            ("table.csv", "application/vnd.ms-excel"),
            ("main.ts", "video/mp2t"),
            ("main.rs", ""),
            ("CONFIG.YAML", "application/octet-stream"),
            ("Makefile", ""),
        ] {
            let kind = attachment_kind(name, media_type);
            assert!(kind == AttachmentKind::TextFile, "{name} {media_type}");
        }
        for (name, media_type) in [
            ("report.pdf", "application/pdf"),
            (
                "report.docx",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ),
            ("table.xlsx", "application/vnd.ms-excel"),
            ("photo.heic", "image/heic"),
            ("photo.bmp", "image/bmp"),
            ("archive.zip", "application/octet-stream"),
            ("unnamed", ""),
        ] {
            let kind = attachment_kind(name, media_type);
            assert!(kind == AttachmentKind::Other, "{name} {media_type}");
        }
        for (name, media_type) in [
            ("a.png", ""),
            ("a", "image/x-png"),
            ("a.webp", "IMAGE/WEBP"),
        ] {
            let kind = attachment_kind(name, media_type);
            assert!(kind == AttachmentKind::Picture, "{name} {media_type}");
        }
    }

    #[tokio::test]
    async fn a_long_paste_is_read_as_text() {
        let mut paste = attached("file_p", "Pasted text", "");
        paste["is_big_paste"] = true.into();
        let files = Files::with([("file_p", "a \u{e200} long paste".into())]);
        let prompt = build(&[with_file(paste, "sum it up")], &files)
            .await
            .unwrap();
        assert_eq!(
            shown(&prompt),
            [turn(
                "user",
                &[
                    "Attached file \"Pasted text\":\na \u{e200} long paste",
                    "sum it up"
                ]
            )]
        );
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_as_text_is_refused_by_name() {
        let big5 = b"\xa4\xa4\xa4\xe5\xa4\xe5\xa6r\r\n".repeat(20);
        let files = Files::with([
            ("file_big5", big5),
            ("file_binary", b"MZ\0\0\x01\x02".to_vec()),
        ]);
        for (id, name, media_type) in [
            ("file_pdf", "report.pdf", "application/pdf"),
            ("file_gone", "gone.txt", "text/plain"),
            ("file_big5", "old.txt", "text/plain"),
            ("file_binary", "video.ts", "video/mp2t"),
        ] {
            let attachment = attached(id, name, media_type);
            let path = [with_file(attachment.clone(), "sum it up")];
            let expected = PromptError::UnsupportedFile { name: name.into() };
            assert_eq!(build(&path, &files).await, Err(expected));

            let path = [
                with_file(attachment, "sum it up"),
                said("assistant", "It says so."),
                said("user", "really?"),
            ];
            let note = format!("[Attached file \"{name}\" is not included here.]");
            let prompt = build(&path, &files).await.unwrap();
            assert_eq!(shown(&prompt)[0], turn("user", &[&note, "sum it up"]));
        }
        assert!(!files.asked().contains(&"file_pdf".to_string()));
    }

    #[tokio::test]
    async fn an_unsupported_file_is_refused_before_anything_is_loaded() {
        let files = Files::with([("file_a", small_png())]);
        let question = asked(
            vec![pointer("file_a"), "compare".into()],
            vec![attached("file_pdf", "report.pdf", "application/pdf")],
        );
        let result = build(&[with_pictures(&["file_a"], "x"), question], &files).await;
        let name = "report.pdf".to_string();
        assert_eq!(result, Err(PromptError::UnsupportedFile { name }));
        assert!(files.asked().is_empty());
    }

    #[test]
    fn text_is_read_in_the_usual_encodings() {
        let utf16 = |unit: fn(u16) -> [u8; 2], mark: [u8; 2]| -> Vec<u8> {
            let units = "h\u{e9} \u{4e2d}\u{1f600}".encode_utf16();
            mark.into_iter().chain(units.flat_map(unit)).collect()
        };
        let expected = Some(("h\u{e9} \u{4e2d}\u{1f600}".to_string(), false));
        let with_mark: Vec<u8> = "\u{feff}h\u{e9} \u{4e2d}\u{1f600}".into();
        assert_eq!(file_text(&with_mark), expected);
        assert_eq!(file_text(&with_mark[3..]), expected);
        assert_eq!(file_text(&utf16(u16::to_le_bytes, [0xff, 0xfe])), expected);
        assert_eq!(file_text(&utf16(u16::to_be_bytes, [0xfe, 0xff])), expected);

        assert_eq!(file_text(b""), Some((String::new(), false)));
        let one_bad_byte = b"a caf\xe9 with many other words around it".to_vec();
        assert!(file_text(&one_bad_byte).is_some());
    }

    #[test]
    fn a_long_text_file_is_cut_between_characters() {
        for c in ['a', '\u{e9}', '\u{4e2d}', '\u{1f600}'] {
            let fits = c.to_string().repeat(MAX_FILE_CHARS);
            assert_eq!(file_text(fits.as_bytes()), Some((fits.clone(), false)));
            for more in ["b", "\u{1f600}\u{1f600}\u{1f600}\u{1f600}"] {
                let longer = format!("{fits}{more}");
                assert_eq!(file_text(longer.as_bytes()), Some((fits.clone(), true)));
            }
        }
    }

    #[tokio::test]
    async fn a_cut_file_says_so() {
        let files = Files::with([("file_t", vec![b'a'; MAX_FILE_CHARS + 1])]);
        let question = with_file(attached("file_t", "long.log", "text/plain"), "sum it up");
        let prompt = build(&[question], &files).await.unwrap();
        let kept = "a".repeat(MAX_FILE_CHARS);
        let expected = format!(
            "Attached file \"long.log\":\n{kept}\n\
             [Only the first 200000 characters of this file are included.]"
        );
        assert!(shown(&prompt)[0].1[0] == expected);
    }

    #[test]
    fn tokens_are_counted_by_script() {
        assert_eq!(text_tokens(""), 0);
        assert_eq!(text_tokens("abc"), 1);
        assert_eq!(text_tokens("abcd"), 2);
        assert_eq!(text_tokens("\u{4e2d}\u{6587}"), 2);
        assert_eq!(text_tokens("\u{4e2d}abc"), 2);
    }

    #[tokio::test]
    async fn the_estimate_covers_the_instruction_the_text_and_the_pictures() {
        let files = Files::with([("file_a", small_png()), ("file_b", small_png())]);
        let path = [
            with_pictures(&["file_a", "file_b"], &"a".repeat(300)),
            said("assistant", "\u{4e2d}\u{6587}"),
            said("user", "abc"),
        ];
        let prompt = build(&path, &files).await.unwrap();
        let expected = text_tokens(CHAT_INSTRUCTIONS) + 2 * 1_500 + 100 + 2 + 1;
        assert_eq!(prompt.estimated_tokens, expected);
    }

    /// What `messages` cost on top of the instruction.
    fn room_for(tokens: u64) -> u64 {
        text_tokens(CHAT_INSTRUCTIONS) + tokens
    }

    #[tokio::test]
    async fn the_oldest_messages_go_first_and_a_user_message_leads() {
        let long = "a".repeat(300);
        let path = [
            said("user", &format!("1{long}")),
            said("assistant", &format!("2{long}")),
            said("user", &format!("3{long}")),
            said("assistant", &format!("4{long}")),
            said("user", &format!("5{long}")),
        ];
        let first_letters = |prompt: Prompt| -> String {
            let messages = shown(&prompt).into_iter();
            messages.map(|(_, mut text)| text[0].remove(0)).collect()
        };
        for (tokens, expected) in [
            (505, "12345"),
            // Without the first question its answer may not lead either.
            (504, "345"),
            (303, "345"),
            (302, "5"),
            (0, "5"),
        ] {
            let prompt = build_prompt(&path, &Files::default(), None, room_for(tokens))
                .await
                .unwrap();
            assert!(tokens < 101 || prompt.estimated_tokens <= room_for(tokens));
            assert_eq!(first_letters(prompt), expected, "{tokens}");
        }
    }

    #[tokio::test]
    async fn an_answer_whose_question_is_gone_does_not_lead() {
        let path = [
            said("user", ""),
            said("assistant", "answer"),
            said("user", "question"),
        ];
        let prompt = build(&path, &Files::default()).await.unwrap();
        assert_eq!(shown(&prompt), [turn("user", &["question"])]);
    }

    #[tokio::test]
    async fn pictures_that_cannot_fit_are_not_fetched() {
        let files = Files::with([("file_a", small_png()), ("file_b", small_png())]);
        let path = [
            with_pictures(&["file_a"], "one"),
            said("assistant", "answer"),
            with_pictures(&["file_b"], "two"),
        ];
        let prompt = build_prompt(&path, &files, None, room_for(2_000))
            .await
            .unwrap();
        assert_eq!(prompt.input.len(), 2);
        assert_eq!(files.asked(), ["file_b"]);
    }

    #[tokio::test]
    async fn a_text_files_length_counts_once_it_is_known() {
        let files = Files::with([("file_t", vec![b'a'; 30_000])]);
        let path = [
            said("user", "one"),
            said("assistant", "answer"),
            with_file(attached("file_t", "long.log", "text/plain"), "two"),
        ];
        let prompt = build_prompt(&path, &files, None, room_for(5_000))
            .await
            .unwrap();
        assert_eq!(prompt.input.len(), 2);
        assert!(prompt.estimated_tokens > 10_000);
    }

    #[tokio::test]
    async fn files_load_four_at_a_time_the_newest_first() {
        let ids: Vec<String> = (0..12).map(|n| format!("file_{n}")).collect();
        let files = Files {
            known: ids.iter().map(|id| (id.clone(), small_png())).collect(),
            takes: Duration::from_millis(20),
            ..Files::default()
        };
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let path = [
            with_pictures(&ids[..5], "old"),
            with_pictures(&ids[5..10], "newer"),
            with_pictures(&ids[10..], "question"),
        ];
        let prompt = build(&path, &files).await.unwrap();
        assert_eq!(files.most_open.load(Ordering::SeqCst), 4);
        assert_eq!(files.asked()[..2], ["file_10", "file_11"]);
        assert_eq!(files.asked()[2..7], ids[5..10]);
        assert_eq!(picture_bytes(&prompt).len(), 12);
    }

    #[tokio::test(start_paused = true)]
    async fn old_files_that_hang_do_not_hold_up_the_answer() {
        let files = Files {
            stuck: (0..20).map(|n| format!("file_{n}")).collect(),
            ..Files::default()
        };
        let stuck: Vec<&str> = files.stuck.iter().map(String::as_str).collect();
        let path = [with_pictures(&stuck, "old"), said("user", "question")];
        let started = tokio::time::Instant::now();
        let prompt = build(&path, &files).await.unwrap();
        assert!(started.elapsed() <= HISTORY_FILES_WAIT + Duration::from_secs(1));
        let note = "[Picture \"image\" is not included here.]";
        assert_eq!(shown(&prompt)[0].1[..20], vec![note; 20]);
    }

    fn json_len(prompt: &Prompt) -> usize {
        serde_json::to_vec(&prompt.input).unwrap().len()
    }

    #[tokio::test]
    async fn ten_large_pictures_fit_and_all_stay() {
        // Each small enough to pass on its own, together too much.
        let large = encoded(&noise(520, 480), ImageFormat::Png);
        assert!(large.len() <= MAX_UNTOUCHED_BYTES);
        assert!(10 * large.len() * 4 / 3 > MAX_INPUT_JSON);
        let ids: Vec<String> = (0..10).map(|n| format!("file_{n}")).collect();
        let files = Files {
            known: ids.iter().map(|id| (id.clone(), large.clone())).collect(),
            ..Files::default()
        };
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let prompt = build(&[with_pictures(&ids, "compare")], &files)
            .await
            .unwrap();
        assert!(json_len(&prompt) <= 12 * 1024 * 1024);
        assert_eq!(picture_bytes(&prompt).len(), 10);
        assert_eq!(shown(&prompt)[0].1[10], "compare");
    }

    fn picture(seed: u32) -> Part {
        Part::Picture(Picture {
            media_type: "image/png",
            bytes: encoded(&noise(100 + seed, 100), ImageFormat::Png).into(),
        })
    }

    fn message(role: Role, parts: Vec<Part>) -> Message {
        Message { role, parts }
    }

    fn text(text: &str) -> Part {
        Part::Text(text.into())
    }

    fn pictures_in(message: &Message) -> usize {
        let pictures = message.parts.iter();
        pictures
            .filter(|part| matches!(part, Part::Picture(_)))
            .count()
    }

    /// Three turns, each question with two pictures.
    fn illustrated_chat() -> Vec<Message> {
        vec![
            message(Role::User, vec![picture(0), picture(1), text("one")]),
            message(Role::Assistant, vec![text("answer one")]),
            message(Role::User, vec![picture(2), picture(3), text("two")]),
            message(Role::Assistant, vec![text("answer two")]),
            message(Role::User, vec![picture(4), picture(5), text("three")]),
        ]
    }

    /// The pictures' bytes once nothing more can be saved by shrinking.
    async fn smallest(mut chat: Vec<Message>) -> usize {
        for (long_edge, quality) in SHRINK_STEPS {
            shrink_pictures(&mut chat, long_edge, quality).await;
        }
        input_size(&chat)
    }

    #[tokio::test]
    async fn old_pictures_shrink_before_the_questions() {
        let mut chat = illustrated_chat();
        let untouched = chat[4].json_size();
        let limit = input_size(&chat) - 10;
        fit_size(&mut chat, limit).await;
        assert!(input_size(&chat) <= limit);
        assert_eq!(chat[4].json_size(), untouched);
        assert_eq!(pictures_in(&chat[0]), 2);

        let limit = input_size(&illustrated_chat()) + 1;
        let mut roomy = illustrated_chat();
        let before = input_size(&roomy);
        fit_size(&mut roomy, limit).await;
        assert_eq!(input_size(&roomy), before);
    }

    #[tokio::test]
    async fn the_oldest_pictures_give_way_when_shrinking_is_not_enough() {
        let limit = smallest(illustrated_chat()).await - 1;
        let mut chat = illustrated_chat();
        fit_size(&mut chat, limit).await;
        assert!(input_size(&chat) <= limit);
        assert_eq!(
            chat.iter().map(pictures_in).collect::<Vec<_>>(),
            [1, 0, 2, 0, 2]
        );
        assert!(matches!(&chat[0].parts[0], Part::Text(note) if note.starts_with('[')));
        assert!(matches!(&chat[0].parts[1], Part::Picture(_)));
    }

    #[tokio::test]
    async fn the_question_keeps_its_pictures_whatever_the_size() {
        let mut chat = illustrated_chat();
        fit_size(&mut chat, 1).await;
        assert_eq!(chat.len(), 1);
        assert_eq!(pictures_in(&chat[0]), 2);
        assert!(matches!(&chat[0].parts[2], Part::Text(text) if text == "three"));
    }

    #[tokio::test]
    async fn old_text_goes_last_and_never_leaves_an_answer_in_front() {
        let long = "a".repeat(10_000);
        let mut chat = vec![
            message(Role::User, vec![text(&long)]),
            message(Role::Assistant, vec![text(&long)]),
            message(Role::User, vec![text("two")]),
            message(Role::Assistant, vec![text("answer two")]),
            message(Role::User, vec![text("three")]),
        ];
        fit_size(&mut chat, 15_000).await;
        assert_eq!(chat.len(), 3);
        assert!(chat[0].role == Role::User);
    }

    #[tokio::test]
    async fn the_computed_size_is_never_below_the_real_one() {
        let chat = vec![
            message(Role::User, vec![picture(0), text("\u{1}\"\\\n\u{4e2d}")]),
            message(Role::Assistant, vec![text("a")]),
            message(Role::User, vec![text("b")]),
        ];
        let input: Vec<Value> = std::iter::once(developer_message(None))
            .chain(chat.iter().map(Message::to_input))
            .collect();
        let real = serde_json::to_vec(&input).unwrap().len();
        assert!(input_size(&chat) >= real);
        assert!(input_size(&chat) < real + 1024);
    }

    #[tokio::test]
    async fn a_picture_travels_from_the_backend_into_the_prompt_once() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let backend = format!("http://{}", listener.local_addr().unwrap());
        let downloads = Arc::new(AtomicUsize::new(0));
        let counted = downloads.clone();
        let address = json!({"status": "success", "download_url": "/backend-api/content"});
        let router = axum::Router::new()
            .route(
                "/backend-api/files/download/file_a",
                axum::routing::get(|| async { axum::Json(address) }),
            )
            .route(
                "/backend-api/content",
                axum::routing::get(move || async move {
                    counted.fetch_add(1, Ordering::SeqCst);
                    small_png()
                }),
            );
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let source = ChatGptFiles::new(client, backend, reqwest::header::HeaderMap::new());
        let files = CachedFiles::new(source, Arc::default(), "owner".into());
        let mut path = vec![with_pictures(&["file_a"], "what is this?")];
        for _ in 0..2 {
            let prompt = build_prompt(&path, &files, None, PLENTY).await.unwrap();
            assert_eq!(picture_bytes(&prompt), [small_png()]);
            path.extend([said("assistant", "a square"), said("user", "which colour?")]);
        }
        assert_eq!(downloads.load(Ordering::SeqCst), 1);
    }
}
