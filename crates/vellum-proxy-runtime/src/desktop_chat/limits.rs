//! Tells when the signed-in account is out of quota, and takes the resulting
//! chat blocks out of what Desktop reads.

use std::collections::HashMap;

use chrono::DateTime;
use serde_json::{json, Map, Value};

use super::send::ChatKind;

/// How much of an answer may be held back while it is still unclear whether it
/// is a refusal.
const HOLD_LIMIT: usize = 256 * 1024;

const TOO_MANY_AT_ONCE: &str = "too many concurrent requests";

/// Refusals about how messages are sent, whatever quota is left.
const NO_QUOTA_MATTERS: [&str; 2] = [TOO_MANY_AT_ONCE, "unusual activity"];

/// The model ChatGPT puts in place of the chosen one once the better models
/// are used up. Desktop then lets nobody choose another.
pub const USED_UP_MODEL: &str = "gpt-instant-fallback";

const DETAIL_EVENT: &str = "conversation_detail_metadata";

/// One model is used up. The others may still answer.
const MODEL_CAP: &str = "model_cap_exceeded";

/// Why messages are blocked, when the reason is quota.
const SEND_REASONS: [&str; 4] = [
    "message_limit",
    "device_rate_limit",
    "mini_model_dependency",
    "premium_exhaustion",
];
const WORK_REASONS: [&str; 2] = ["codex_rate_limit", "usage_limit"];

/// The codes on which Desktop itself ends a turn as "quota rejected".
const QUOTA_CODES: [&str; 4] = [
    "usage_limit",
    MODEL_CAP,
    "chat_workspace_spend_limit_reached",
    "work_usage_limit_exceeded",
];

/// Where an error answer can keep its code, in the order Desktop looks.
const ERROR_PLACES: [&str; 6] = [
    "/extra",
    "",
    "/error",
    "/detail",
    "/detail/error",
    "/error/error",
];
const CODE_KEYS: [&str; 3] = ["error_code", "file_parse_error_code", "code"];

/// What one server answer said about the signed-in account's quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaReading {
    Available,
    Exhausted { resets_at_ms: Option<i64> },
}

/// A send that ChatGPT did not answer for lack of quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Refusal {
    pub resets_at_ms: Option<i64>,
    /// Only the model that was asked for is used up.
    pub is_for_one_model: bool,
}

/// Reads an unmodified `/wham/usage` body. `None` when it does not say.
pub fn read_usage(usage: &Value, now_ms: i64) -> Option<QuotaReading> {
    let limits = &usage["rate_limit"];
    let allowed = limits["allowed"].as_bool();
    let reached = limits["limit_reached"].as_bool();
    let credits = &usage["credits"];
    let on_credits = credits["has_credits"] == true || credits["unlimited"] == true;

    let limited = allowed == Some(false) || reached == Some(true);
    if limited && !on_credits || usage["spend_control"]["reached"] == true {
        let resets_at_ms = ["primary_window", "secondary_window"]
            .iter()
            .filter_map(|window| used_up_until(&limits[window], now_ms))
            .max();
        return Some(QuotaReading::Exhausted { resets_at_ms });
    }
    (allowed.is_some() || reached.is_some()).then_some(QuotaReading::Available)
}

/// When a window that is used up starts again.
fn used_up_until(window: &Value, now_ms: i64) -> Option<i64> {
    window["used_percent"]
        .as_f64()
        .filter(|used| *used >= 100.0)?;
    point_in_time(&window["reset_at"])
        .filter(|time| *time > now_ms)
        .or_else(|| seconds_from(now_ms, &window["reset_after_seconds"]))
}

/// A server time: RFC 3339 text or Unix seconds.
fn point_in_time(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => Some(DateTime::parse_from_rfc3339(text).ok()?.timestamp_millis()),
        _ => Some((value.as_f64()? * 1000.0).round() as i64),
    }
}

fn seconds_from(now_ms: i64, seconds: &Value) -> Option<i64> {
    let seconds = seconds.as_f64().filter(|seconds| *seconds > 0.0)?;
    Some(now_ms.saturating_add((seconds * 1000.0).round() as i64))
}

/// Reads the message block of a `/conversation/init` answer or a
/// `conversation_detail_metadata` event, before [`clear_quota_blocks`].
pub fn read_quota_block(detail: &Value, kind: ChatKind, now_ms: i64) -> Option<QuotaReading> {
    let ends = detail["blocked_features"]
        .as_array()?
        .iter()
        .filter(|block| is_quota_block(block, kind))
        .map(|block| point_in_time(&block["resets_after"]))
        // Like Desktop, a block without a time is taken as still standing.
        .filter(|end| end.is_none_or(|end| end > now_ms))
        .collect::<Vec<_>>();
    if ends.is_empty() {
        return Some(QuotaReading::Available);
    }
    let resets_at_ms = ends.into_iter().flatten().max();
    Some(QuotaReading::Exhausted { resets_at_ms })
}

/// The names and reasons of all blocks, for the log.
pub fn describe_blocks(detail: &Value) -> String {
    let blocks = detail["blocked_features"].as_array();
    blocks
        .into_iter()
        .flatten()
        .map(|block| {
            let word = |key: &str| block[key].as_str().unwrap_or("-").to_string();
            format!("{}/{}", word("name"), word("block_reason"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether an entry of `blocked_features` stops messages for lack of quota.
/// `send` can also stand for a policy or context-length block, and `tpp_send`,
/// which only counts in Work chats, for a plan without Work.
fn is_quota_block(block: &Value, kind: ChatKind) -> bool {
    let reason = &block["block_reason"];
    let is_known = |reasons: &[&str]| {
        reason.is_null() || reason.as_str().is_some_and(|it| reasons.contains(&it))
    };
    match block["name"].as_str() {
        Some("premium") => true,
        Some("send") => is_known(&SEND_REASONS),
        Some("tpp_send") => {
            kind == ChatKind::Work && (is_known(&SEND_REASONS) || is_known(&WORK_REASONS))
        }
        _ => false,
    }
}

/// Whether an entry named `name` stops the messages of this kind of chat.
fn is_about_sending(name: &Value, kind: ChatKind) -> bool {
    name == "send" || name == "tpp_send" && kind == ChatKind::Work
}

/// Removes the blocks that only mean "this account is out of messages".
/// Returns whether anything changed.
///
/// Attachment limits go too, so a question can still carry an image. So do
/// `model_limits`, with which Desktop would quietly swap the chosen model for
/// a smaller one in every chat.
pub fn clear_quota_blocks(detail: &mut Value, kind: ChatKind) -> bool {
    let Some(detail) = detail.as_object_mut() else {
        return false;
    };
    let mut changed = drop_items(detail, "blocked_features", |block| {
        is_quota_block(block, kind) || block["name"] == "file_upload"
    });
    changed |= drop_items(detail, "limits_progress", |limit| {
        limit["feature_name"] == "file_upload"
            && limit["remaining"].as_f64().is_some_and(|left| left <= 0.0)
    });
    changed |= drop_items(detail, "model_limits", |_| true);

    // A block that stays keeps the banner that explains it.
    let still_blocked = detail
        .get("blocked_features")
        .and_then(Value::as_array)
        .is_some_and(|blocks| {
            blocks
                .iter()
                .any(|block| is_about_sending(&block["name"], kind))
        });
    if let Some(banner) = detail.get_mut("banner_info") {
        let name = &banner["name"];
        if name == "premium" || is_about_sending(name, kind) && !still_blocked {
            *banner = Value::Null;
            changed = true;
        }
    }
    changed | restore_model(detail)
}

/// Puts the model back that the chat would use with quota left.
fn restore_model(detail: &mut Map<String, Value>) -> bool {
    let is_used_up = |model: Option<&Value>| model.is_some_and(|slug| slug == USED_UP_MODEL);
    let mut changed = false;
    if is_used_up(detail.get("default_model_slug")) {
        let intended = detail
            .get("intended_default_model_slug")
            .filter(|slug| slug.is_string() && !is_used_up(Some(slug)))
            .cloned();
        match intended {
            Some(slug) => detail.insert("default_model_slug".into(), slug),
            None => detail.remove("default_model_slug"),
        };
        changed = true;
    }
    if is_used_up(detail.get("model_selection").map(|chosen| &chosen["model"])) {
        detail.remove("model_selection");
        changed = true;
    }
    changed
}

fn drop_items(detail: &mut Map<String, Value>, key: &str, drop: impl Fn(&Value) -> bool) -> bool {
    let Some(Value::Array(items)) = detail.get_mut(key) else {
        return false;
    };
    let before = items.len();
    items.retain(|item| !drop(item));
    items.len() != before
}

/// Whether a non-2xx answer to a send is a quota refusal.
///
/// Only a known code counts. A 429 alone can also mean requests that came too
/// fast, which is no reason to change the account.
pub fn read_refusal_body(status: u16, body: &[u8], now_ms: i64) -> Option<Refusal> {
    if !(400..500).contains(&status) {
        return None;
    }
    read_refusal(&serde_json::from_slice(body).ok()?, now_ms)
}

/// Whether a refusal says that it has nothing to do with quota.
pub fn is_no_quota_matter(body: &[u8]) -> bool {
    let body = String::from_utf8_lossy(body).to_ascii_lowercase();
    NO_QUOTA_MATTERS.iter().any(|matter| body.contains(matter))
}

fn read_refusal(error: &Value, now_ms: i64) -> Option<Refusal> {
    let code = error_code(error)?;
    if !QUOTA_CODES.contains(&code) || is_concurrency_limit(error) {
        return None;
    }
    let resets_at_ms = error_places(error).find_map(|place| {
        [
            seconds_from(now_ms, &place["clears_in"]),
            point_in_time(&place["resets_at"]),
            point_in_time(&place["resets_after"]),
        ]
        .into_iter()
        .flatten()
        .find(|time| *time > now_ms)
    });
    Some(Refusal {
        resets_at_ms,
        is_for_one_model: code == MODEL_CAP,
    })
}

fn error_places(error: &Value) -> impl Iterator<Item = &Value> {
    ERROR_PLACES.iter().filter_map(|place| error.pointer(place))
}

fn error_code(error: &Value) -> Option<&str> {
    error_places(error)
        .flat_map(|place| CODE_KEYS.iter().filter_map(|key| place[key].as_str()))
        .find(|code| !code.is_empty())
}

fn is_concurrency_limit(error: &Value) -> bool {
    error
        .to_string()
        .to_ascii_lowercase()
        .contains(TOO_MANY_AT_ONCE)
}

/// What the start of a 200 send stream turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamStart {
    /// Not enough events yet.
    Undecided,
    /// A real answer has begun, or the refusal is not about quota.
    Answering,
    QuotaRefusal(Refusal),
}

/// Judges the events received so far, all of them from the first byte on.
pub fn read_stream_start(received: &[u8], now_ms: i64) -> StreamStart {
    let mut deltas = DeltaReader::default();
    let mut rest = received;
    while !rest.is_empty() {
        // The last event is judged even before its closing blank line, which a
        // stream that breaks off never sends. Cut inside its JSON it does not
        // parse and says nothing yet.
        let end = end_of_event(rest).unwrap_or(rest.len());
        let (event, later) = rest.split_at(end);
        if let Some(start) = judge_event(event, &mut deltas, now_ms) {
            return start;
        }
        rest = later;
    }
    if received.len() >= HOLD_LIMIT {
        StreamStart::Answering
    } else {
        StreamStart::Undecided
    }
}

fn judge_event(event: &[u8], deltas: &mut DeltaReader, now_ms: i64) -> Option<StreamStart> {
    let data = event_data(event);
    if data.trim_ascii() == b"[DONE]" {
        return Some(StreamStart::Answering);
    }
    let payload = serde_json::from_slice(&data).ok()?;
    if !is_delta(event) {
        return judge_payload(&payload, now_ms);
    }
    match deltas.apply(payload) {
        Some(payload) => judge_payload(payload, now_ms),
        // Nothing can be told about a stream that cannot be followed.
        None => Some(StreamStart::Answering),
    }
}

fn judge_payload(payload: &Value, now_ms: i64) -> Option<StreamStart> {
    if is_error(payload) {
        return Some(judge_error(payload, now_ms));
    }
    let message = &payload["message"];
    if message.is_object() {
        return judge_message(message, now_ms);
    }
    match payload["type"].as_str()? {
        // Nothing more follows here: the turn is over, or goes on over
        // Desktop's WebSocket.
        "message_stream_complete" | "stream_handoff" => Some(StreamStart::Answering),
        _ => None,
    }
}

/// Every message payload has an `error`, normally null.
fn is_error(payload: &Value) -> bool {
    let failed = match &payload["error"] {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        _ => true,
    };
    failed
        || payload["error_code"]
            .as_str()
            .is_some_and(|code| !code.is_empty())
}

fn judge_error(error: &Value, now_ms: i64) -> StreamStart {
    read_refusal(error, now_ms).map_or(StreamStart::Answering, StreamStart::QuotaRefusal)
}

fn judge_message(message: &Value, now_ms: i64) -> Option<StreamStart> {
    match message["author"]["role"].as_str()? {
        "tool" => Some(StreamStart::Answering),
        "assistant" => {
            let error = &message["metadata"]["error_metadata"];
            if error_code(error).is_some() {
                return Some(judge_error(error, now_ms));
            }
            has_begun(message).then_some(StreamStart::Answering)
        }
        // The question and the context around it, sent back.
        _ => None,
    }
}

/// Whether an assistant message holds something the model has just written.
fn has_begun(message: &Value) -> bool {
    let content = &message["content"];
    match content["content_type"].as_str() {
        Some("text" | "multimodal_text") | None => {
            let written = content["parts"]
                .as_array()
                .is_some_and(|parts| parts.iter().any(|part| !part.is_null() && part != ""));
            written && !is_echo(message)
        }
        // Memories the server puts in front of the question.
        Some("model_editable_context") => false,
        // Reasoning, or a call to a tool.
        Some(_) => true,
    }
}

/// An earlier answer that was written back with this send and comes back
/// before the new one: already finished, and without the `end_turn` that a
/// finished new answer has.
fn is_echo(message: &Value) -> bool {
    message["end_turn"] != true
        && message["status"]
            .as_str()
            .is_some_and(|status| status.starts_with("finished"))
}

/// Follows delta encoding v1, so that an answer sent in pieces can be judged
/// like a whole message.
#[derive(Default)]
struct DeltaReader {
    payloads: HashMap<u64, Value>,
    // A delta leaves out what it has in common with the one before it.
    channel: u64,
    path: String,
    operation: Option<String>,
}

impl DeltaReader {
    /// The payload as it stands after `delta`; `None` when it does not fit.
    fn apply(&mut self, mut delta: Value) -> Option<&Value> {
        if let Some(channel) = delta["c"].as_u64() {
            self.channel = channel;
        }
        if let Some(path) = delta["p"].as_str() {
            self.path = path.into();
        }
        if let Some(operation) = delta["o"].as_str() {
            self.operation = Some(operation.into());
        }
        let value = take(&mut delta, "v");
        let operation = self.operation.as_deref().unwrap_or("add");
        let payload = self.payloads.entry(self.channel).or_default();
        apply_operation(payload, &self.path, operation, value)?;
        Some(payload)
    }
}

fn apply_operation(payload: &mut Value, path: &str, operation: &str, value: Value) -> Option<()> {
    match (operation, value) {
        // Whether `add` shifts later items makes no difference to the judgement.
        ("add" | "replace", value) => *value_at(payload, path)? = value,
        ("append", value) => append(value_at(payload, path)?, value),
        ("patch", Value::Array(steps)) => {
            for mut step in steps {
                let value = take(&mut step, "v");
                let path = format!("{path}{}", step["p"].as_str().unwrap_or_default());
                let operation = step["o"].as_str().unwrap_or("add");
                apply_operation(payload, &path, operation, value)?;
            }
        }
        // Taking something away cannot begin an answer.
        ("remove" | "truncate", _) => {}
        _ => return None,
    }
    Some(())
}

fn take(object: &mut Value, key: &str) -> Value {
    object.get_mut(key).map(Value::take).unwrap_or_default()
}

/// The value at a JSON pointer, with missing parents created.
fn value_at<'a>(payload: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    path.split('/')
        .skip(1)
        .try_fold(payload, |parent, segment| {
            let key = segment.replace("~1", "/").replace("~0", "~");
            let index = key.parse::<usize>().ok();
            if parent.is_null() {
                *parent = if index.is_some() {
                    json!([])
                } else {
                    json!({})
                };
            }
            match parent {
                Value::Object(fields) => Some(fields.entry(key).or_insert(Value::Null)),
                Value::Array(items) => {
                    let index = index?;
                    if index == items.len() {
                        items.push(Value::Null);
                    }
                    items.get_mut(index)
                }
                _ => None,
            }
        })
}

fn append(target: &mut Value, value: Value) {
    match (target, value) {
        (Value::String(text), Value::String(more)) => text.push_str(&more),
        (Value::Array(items), Value::Array(more)) => items.extend(more),
        (Value::Array(items), item) => items.push(item),
        (Value::Object(fields), Value::Object(more)) => fields.extend(more),
        (target, value) => *target = value,
    }
}

/// The length of the first event in `bytes` with the blank line that ends it.
fn end_of_event(bytes: &[u8]) -> Option<usize> {
    let mut line_start = 0;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            if matches!(&bytes[line_start..index], b"" | b"\r") {
                return Some(index + 1);
            }
            line_start = index + 1;
        }
    }
    None
}

/// The value of an event-stream line, when it is the field `name` (`data:`).
fn field<'a>(line: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let value = line.strip_prefix(name.as_bytes())?;
    let value = value.strip_suffix(b"\n").unwrap_or(value);
    let value = value.strip_suffix(b"\r").unwrap_or(value);
    Some(value.strip_prefix(b" ").unwrap_or(value))
}

fn lines(event: &[u8]) -> impl Iterator<Item = &[u8]> {
    event.split_inclusive(|byte| *byte == b'\n')
}

fn event_data(event: &[u8]) -> Vec<u8> {
    lines(event)
        .filter_map(|line| field(line, "data:"))
        .collect::<Vec<_>>()
        .join(&b'\n')
}

fn is_delta(event: &[u8]) -> bool {
    lines(event).any(|line| field(line, "event:") == Some(b"delta"))
}

/// Clears quota blocks in the `conversation_detail_metadata` events of a
/// stream that is otherwise passed on byte for byte.
pub struct StreamBlockFilter {
    kind: ChatKind,
    /// The start of an event whose end has not arrived.
    pending: Vec<u8>,
}

impl StreamBlockFilter {
    pub fn new(kind: ChatKind) -> Self {
        Self {
            kind,
            pending: Vec::new(),
        }
    }

    /// Returns what can be passed on now, and what the last of those events
    /// said about the account's quota before it was cleared.
    pub fn push(&mut self, chunk: &[u8], now_ms: i64) -> (Vec<u8>, Option<QuotaReading>) {
        self.pending.extend_from_slice(chunk);
        let mut ready = Vec::with_capacity(self.pending.len());
        let mut reading = None;
        let mut done = 0;
        while let Some(length) = end_of_event(&self.pending[done..]) {
            let event = &self.pending[done..done + length];
            match read_detail_event(event) {
                Some(detail) => {
                    reading = read_quota_block(&detail, self.kind, now_ms).or(reading);
                    ready.extend(clear_event(event, detail, self.kind));
                }
                None => ready.extend_from_slice(event),
            }
            done += length;
        }
        self.pending.drain(..done);
        (ready, reading)
    }

    /// Returns bytes still held back when the stream ends.
    pub fn finish(&mut self) -> Vec<u8> {
        let rest = std::mem::take(&mut self.pending);
        match read_detail_event(&rest) {
            Some(detail) => clear_event(&rest, detail, self.kind),
            None => rest,
        }
    }
}

fn read_detail_event(event: &[u8]) -> Option<Value> {
    // Spares every piece of an answer the JSON reading.
    let named = event
        .windows(DETAIL_EVENT.len())
        .any(|bytes| bytes == DETAIL_EVENT.as_bytes());
    if !named {
        return None;
    }
    let payload = serde_json::from_slice::<Value>(&event_data(event)).ok()?;
    (payload["type"] == DETAIL_EVENT).then_some(payload)
}

/// The event with its quota blocks cleared; the same bytes if it has none.
fn clear_event(event: &[u8], mut detail: Value, kind: ChatKind) -> Vec<u8> {
    if !clear_quota_blocks(&mut detail, kind) {
        return event.to_vec();
    }
    let mut data = Some(detail.to_string());
    let mut cleared = Vec::with_capacity(event.len());
    for line in lines(event) {
        if field(line, "data:").is_none() {
            cleared.extend_from_slice(line);
        } else if let Some(data) = data.take() {
            cleared.extend_from_slice(b"data: ");
            cleared.extend_from_slice(data.as_bytes());
            let content = line.trim_ascii_end().len();
            cleared.extend_from_slice(&line[content..]);
        }
    }
    cleared
}

#[cfg(test)]
mod tests {
    use super::ChatKind::{Plain, Work};
    use super::*;

    /// 2027-01-15T08:00:00Z.
    const NOW: i64 = 1_800_000_000_000;
    const IN_AN_HOUR: &str = "2027-01-15T09:00:00.500000+00:00";
    const IN_TWO_HOURS: &str = "2027-01-15T10:00:00Z";
    const AN_HOUR_AGO: &str = "2027-01-15T07:00:00Z";
    const HOUR_MS: i64 = 3_600_000;

    fn exhausted(resets_at_ms: impl Into<Option<i64>>) -> QuotaReading {
        QuotaReading::Exhausted {
            resets_at_ms: resets_at_ms.into(),
        }
    }

    fn refused(resets_at_ms: impl Into<Option<i64>>) -> Refusal {
        Refusal {
            resets_at_ms: resets_at_ms.into(),
            is_for_one_model: false,
        }
    }

    fn capped(resets_at_ms: impl Into<Option<i64>>) -> Refusal {
        Refusal {
            is_for_one_model: true,
            ..refused(resets_at_ms)
        }
    }

    fn usage(allowed: bool, reached: bool) -> Value {
        json!({
            "plan_type": "plus",
            "rate_limit": {
                "allowed": allowed,
                "limit_reached": reached,
                "primary_window": {"used_percent": 40, "reset_after_seconds": 60},
                "secondary_window": {"used_percent": 20, "reset_after_seconds": 90}
            },
            "credits": {"has_credits": false, "unlimited": false, "balance": "0"},
            "spend_control": {"reached": false}
        })
    }

    #[test]
    fn usage_with_quota_left_is_available() {
        assert_eq!(
            read_usage(&usage(true, false), NOW),
            Some(QuotaReading::Available)
        );
        let bare = json!({"rate_limit": {"allowed": true}});
        assert_eq!(read_usage(&bare, NOW), Some(QuotaReading::Available));
    }

    #[test]
    fn either_flag_of_the_limit_means_exhausted() {
        for (allowed, reached) in [(false, true), (false, false), (true, true)] {
            assert_eq!(
                read_usage(&usage(allowed, reached), NOW),
                Some(exhausted(None)),
                "allowed {allowed}, reached {reached}"
            );
        }
    }

    #[test]
    fn the_used_up_window_says_when_quota_returns() {
        let mut limited = usage(false, true);
        limited["rate_limit"]["primary_window"] =
            json!({"used_percent": 100, "reset_after_seconds": 2548});
        assert_eq!(
            read_usage(&limited, NOW),
            Some(exhausted(NOW + 2_548_000)),
            "the weekly window still has room and does not count"
        );

        limited["rate_limit"]["secondary_window"] =
            json!({"used_percent": 100.0, "reset_at": NOW / 1000 + 9000});
        assert_eq!(read_usage(&limited, NOW), Some(exhausted(NOW + 9_000_000)));

        limited["rate_limit"]["primary_window"]["reset_after_seconds"] = json!(9001);
        assert_eq!(read_usage(&limited, NOW), Some(exhausted(NOW + 9_001_000)));
    }

    #[test]
    fn a_reset_time_already_past_is_not_reported() {
        let mut limited = usage(false, true);
        limited["rate_limit"]["primary_window"] =
            json!({"used_percent": 100, "reset_at": NOW / 1000 - 5});
        assert_eq!(read_usage(&limited, NOW), Some(exhausted(None)));

        limited["rate_limit"]["primary_window"]["reset_after_seconds"] = json!(30);
        assert_eq!(read_usage(&limited, NOW), Some(exhausted(NOW + 30_000)));
    }

    #[test]
    fn credits_keep_a_limited_account_going_until_spending_is_capped() {
        for credit in ["has_credits", "unlimited"] {
            let mut limited = usage(false, true);
            limited["credits"][credit] = json!(true);
            assert_eq!(
                read_usage(&limited, NOW),
                Some(QuotaReading::Available),
                "{credit}"
            );
            limited["spend_control"]["reached"] = json!(true);
            assert_eq!(read_usage(&limited, NOW), Some(exhausted(None)), "{credit}");
        }
        let mut capped = usage(true, false);
        capped["spend_control"]["reached"] = json!(true);
        assert_eq!(read_usage(&capped, NOW), Some(exhausted(None)));
    }

    #[test]
    fn limits_of_single_models_do_not_count() {
        let mut open = usage(true, false);
        open["additional_rate_limits"] = json!([
            {"limit_name": "one-model", "rate_limit": {"allowed": false, "limit_reached": true}}
        ]);
        assert_eq!(read_usage(&open, NOW), Some(QuotaReading::Available));
        let only_additional = json!({"additional_rate_limits": open["additional_rate_limits"]});
        assert_eq!(read_usage(&only_additional, NOW), None);
    }

    #[test]
    fn usage_without_a_limit_says_nothing() {
        for body in [
            json!({"plan_type": "plus", "rate_limit": null, "credits": {"has_credits": true}}),
            json!({"rate_limit": {"primary_window": {"used_percent": 100}}}),
            json!({"rate_limit": {"allowed": "yes"}}),
            json!({"detail": "Unauthorized"}),
            json!([]),
            Value::Null,
        ] {
            assert_eq!(read_usage(&body, NOW), None, "{body}");
        }
    }

    fn blocked(name: &str, reason: Value, resets_after: Value) -> Value {
        json!({"blocked_features": [{
            "name": name, "block_reason": reason, "resets_after": resets_after
        }]})
    }

    #[test]
    fn a_standing_message_block_means_exhausted_until_it_ends() {
        for reason in [
            Value::Null,
            json!("message_limit"),
            json!("device_rate_limit"),
            json!("mini_model_dependency"),
            json!("premium_exhaustion"),
        ] {
            let detail = blocked("send", reason, json!(IN_AN_HOUR));
            assert_eq!(
                read_quota_block(&detail, Plain, NOW),
                Some(exhausted(NOW + HOUR_MS + 500)),
                "{detail}"
            );
        }
        let no_reason = json!({"blocked_features": [{"name": "send"}]});
        assert_eq!(
            read_quota_block(&no_reason, Plain, NOW),
            Some(exhausted(None))
        );
        let premium = blocked("premium", json!("usage_limit"), json!(IN_TWO_HOURS));
        assert_eq!(
            read_quota_block(&premium, Plain, NOW),
            Some(exhausted(NOW + 2 * HOUR_MS))
        );
    }

    #[test]
    fn the_last_of_several_blocks_counts() {
        let detail = json!({"blocked_features": [
            {"name": "send", "resets_after": IN_AN_HOUR},
            {"name": "premium", "resets_after": IN_TWO_HOURS},
            {"name": "send", "resets_after": AN_HOUR_AGO}
        ]});
        assert_eq!(
            read_quota_block(&detail, Plain, NOW),
            Some(exhausted(NOW + 2 * HOUR_MS))
        );
    }

    #[test]
    fn a_block_with_an_unreadable_time_still_stands() {
        let detail = blocked("send", Value::Null, json!("soon"));
        assert_eq!(read_quota_block(&detail, Plain, NOW), Some(exhausted(None)));
    }

    #[test]
    fn blocks_that_are_over_or_about_something_else_leave_the_account_available() {
        for detail in [
            json!({"blocked_features": []}),
            blocked("send", Value::Null, json!(AN_HOUR_AGO)),
            blocked("send", json!("context_truncation"), json!(IN_AN_HOUR)),
            blocked(
                "send",
                json!("misalignment_policy_violation"),
                json!(IN_AN_HOUR),
            ),
            blocked("tpp_send", Value::Null, json!(IN_AN_HOUR)),
            blocked("file_upload", Value::Null, json!(IN_AN_HOUR)),
            blocked("image_gen", Value::Null, json!(IN_AN_HOUR)),
        ] {
            assert_eq!(
                read_quota_block(&detail, Plain, NOW),
                Some(QuotaReading::Available),
                "{detail}"
            );
        }
    }

    #[test]
    fn a_used_up_work_quota_only_stops_work_chats() {
        for reason in [
            Value::Null,
            json!("message_limit"),
            json!("premium_exhaustion"),
            json!("codex_rate_limit"),
            json!("usage_limit"),
        ] {
            let detail = blocked("tpp_send", reason, json!(IN_AN_HOUR));
            assert_eq!(
                read_quota_block(&detail, Work, NOW),
                Some(exhausted(NOW + HOUR_MS + 500)),
                "{detail}"
            );
            assert_eq!(
                read_quota_block(&detail, Plain, NOW),
                Some(QuotaReading::Available),
                "{detail}"
            );
        }
        for name in ["send", "premium"] {
            let detail = blocked(name, Value::Null, json!(IN_AN_HOUR));
            assert_eq!(
                read_quota_block(&detail, Work, NOW),
                Some(exhausted(NOW + HOUR_MS + 500)),
                "{detail}"
            );
        }
        for detail in [
            blocked(
                "tpp_send",
                json!("work_subscription_required"),
                json!(IN_AN_HOUR),
            ),
            blocked(
                "tpp_send",
                json!("misalignment_policy_violation"),
                json!(IN_AN_HOUR),
            ),
            blocked("tpp_send", json!("codex_rate_limit"), json!(AN_HOUR_AGO)),
            blocked("send", json!("context_truncation"), json!(IN_AN_HOUR)),
        ] {
            assert_eq!(
                read_quota_block(&detail, Work, NOW),
                Some(QuotaReading::Available),
                "{detail}"
            );
        }
    }

    #[test]
    fn a_detail_without_a_block_list_says_nothing() {
        for detail in [
            json!({"type": DETAIL_EVENT, "conversation_id": "conversation-1"}),
            json!({"blocked_features": null}),
            json!({"detail": "not found"}),
            json!([]),
        ] {
            assert_eq!(read_quota_block(&detail, Plain, NOW), None, "{detail}");
        }
    }

    #[test]
    fn quota_blocks_are_cleared_and_everything_else_stays() {
        let policy = json!({
            "name": "send", "block_reason": "misalignment_policy_violation",
            "resets_after": IN_AN_HOUR
        });
        let work = json!({"name": "tpp_send", "resets_after": IN_AN_HOUR});
        let pictures = json!({"name": "image_gen", "resets_after": IN_AN_HOUR});
        let mut detail = json!({
            "conversation_id": "conversation-1",
            "banner_info": {"name": "premium", "description": "Out of messages"},
            "blocked_features": [
                {"name": "send", "resets_after": IN_AN_HOUR, "block_reason": "message_limit"},
                policy,
                {"name": "premium", "resets_after": IN_AN_HOUR, "block_reason": "codex_rate_limit"},
                work,
                {"name": "file_upload", "resets_after": IN_AN_HOUR},
                pictures
            ],
            "limits_progress": [
                {"feature_name": "file_upload", "remaining": 0, "reset_after": IN_AN_HOUR},
                {"feature_name": "file_upload", "remaining": 3, "reset_after": IN_AN_HOUR},
                {"feature_name": "image_gen", "remaining": 0, "reset_after": IN_AN_HOUR}
            ],
            "model_limits": [{"model_slug": "gpt-6-2", "using_default_model_slug": "gpt-6-mini"}],
            "default_model_slug": "gpt-instant-fallback",
            "intended_default_model_slug": "auto",
            "tpp_send": {"left": 1}
        });
        assert!(clear_quota_blocks(&mut detail, Plain));
        assert_eq!(
            detail,
            json!({
                "conversation_id": "conversation-1",
                "banner_info": null,
                "blocked_features": [policy, work, pictures],
                "limits_progress": [
                    {"feature_name": "file_upload", "remaining": 3, "reset_after": IN_AN_HOUR},
                    {"feature_name": "image_gen", "remaining": 0, "reset_after": IN_AN_HOUR}
                ],
                "model_limits": [],
                "default_model_slug": "auto",
                "intended_default_model_slug": "auto",
                "tpp_send": {"left": 1}
            })
        );
        assert!(
            !clear_quota_blocks(&mut detail, Plain),
            "nothing is left to clear"
        );
    }

    /// As in the screenshot of 2026-12-31: a Work chat whose model picker is
    /// stuck on the fallback.
    #[test]
    fn a_work_chat_gets_its_own_model_back() {
        let mut detail = json!({
            "banner_info": {"name": "tpp_send", "call_to_action": ["add_credits"]},
            "blocked_features": [
                {"name": "premium", "resets_after": IN_AN_HOUR, "block_reason": "codex_rate_limit"},
                {"name": "tpp_send", "resets_after": IN_AN_HOUR, "block_reason": "codex_rate_limit"}
            ],
            "default_model_slug": USED_UP_MODEL,
            "intended_default_model_slug": "gpt-6.2-sol-wm",
            "model_selection": {"picker": "merged", "group_id": "instant", "model": USED_UP_MODEL}
        });
        assert_eq!(
            describe_blocks(&detail),
            "premium/codex_rate_limit, tpp_send/codex_rate_limit"
        );
        assert!(clear_quota_blocks(&mut detail, Work));
        assert_eq!(
            detail,
            json!({
                "banner_info": null,
                "blocked_features": [],
                "default_model_slug": "gpt-6.2-sol-wm",
                "intended_default_model_slug": "gpt-6.2-sol-wm"
            })
        );
    }

    #[test]
    fn a_plan_without_work_stays_blocked_in_a_work_chat() {
        let mut detail = json!({
            "banner_info": {"name": "tpp_send", "description": "Upgrade"},
            "blocked_features": [
                {"name": "tpp_send", "block_reason": "work_subscription_required"}
            ],
            "model_selection": {"picker": "merged", "model": "gpt-6.2-sol-wm"}
        });
        let before = detail.clone();
        assert!(!clear_quota_blocks(&mut detail, Work));
        assert_eq!(detail, before);
    }

    #[test]
    fn a_model_is_only_put_back_if_there_is_one() {
        for intended in [Value::Null, json!(USED_UP_MODEL)] {
            let mut detail = json!({
                "default_model_slug": USED_UP_MODEL, "intended_default_model_slug": intended
            });
            assert!(clear_quota_blocks(&mut detail, Work));
            assert_eq!(detail, json!({"intended_default_model_slug": intended}));
        }
    }

    #[test]
    fn each_quota_field_alone_counts_as_a_change() {
        for mut detail in [
            blocked("send", Value::Null, json!(IN_AN_HOUR)),
            blocked("send", json!("message_limit"), json!(AN_HOUR_AGO)),
            blocked("premium", Value::Null, json!(IN_AN_HOUR)),
            blocked("file_upload", Value::Null, json!(IN_AN_HOUR)),
            json!({"limits_progress": [{"feature_name": "file_upload", "remaining": 0}]}),
            json!({"model_limits": [{"model_slug": "gpt-6-2"}]}),
            json!({"banner_info": {"name": "send"}}),
            json!({"default_model_slug": "gpt-instant-fallback"}),
            json!({"model_selection": {"model": "gpt-instant-fallback"}}),
        ] {
            let before = detail.clone();
            assert!(clear_quota_blocks(&mut detail, Plain), "{before}");
            assert_ne!(detail, before);
        }
    }

    #[test]
    fn details_without_quota_blocks_are_not_touched() {
        for mut detail in [
            json!({
                "banner_info": null, "blocked_features": [], "model_limits": [],
                "limits_progress": null, "default_model_slug": "auto"
            }),
            json!({"banner_info": {"name": "new_feature"}}),
            json!({
                "banner_info": {"name": "send", "description": "Chat too long"},
                "blocked_features": [{"name": "send", "block_reason": "context_truncation"}]
            }),
            json!({
                "banner_info": {"name": "tpp_send"},
                "blocked_features": [{"name": "tpp_send", "block_reason": "codex_rate_limit"}]
            }),
            json!({"model_selection": {"model": "gpt-6-2-thinking"}}),
            json!({}),
            json!([{"name": "send"}]),
            Value::Null,
        ] {
            let before = detail.clone();
            assert!(!clear_quota_blocks(&mut detail, Plain), "{before}");
            assert_eq!(detail, before);
        }
    }

    fn refusal(status: u16, body: Value) -> Option<Refusal> {
        read_refusal_body(status, body.to_string().as_bytes(), NOW)
    }

    #[test]
    fn every_quota_code_is_a_refusal_in_every_place_desktop_looks() {
        for code in [
            "usage_limit",
            "model_cap_exceeded",
            "chat_workspace_spend_limit_reached",
            "work_usage_limit_exceeded",
        ] {
            let expected = Refusal {
                resets_at_ms: None,
                is_for_one_model: code == "model_cap_exceeded",
            };
            for key in ["error_code", "file_parse_error_code", "code"] {
                let error = json!({key: code});
                for body in [
                    error.clone(),
                    json!({"extra": error}),
                    json!({"error": error}),
                    json!({"detail": error}),
                    json!({"detail": {"error": error}}),
                    json!({"error": {"error": error}}),
                ] {
                    for status in [403, 429] {
                        assert_eq!(refusal(status, body.clone()), Some(expected), "{body}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_refusal_says_when_messages_return() {
        for (field, expected) in [
            (json!({"clears_in": 90}), Some(NOW + 90_000)),
            (json!({"clears_in": 0.5}), Some(NOW + 500)),
            (json!({"resets_at": NOW / 1000 + 60}), Some(NOW + 60_000)),
            (json!({"resets_at": IN_TWO_HOURS}), Some(NOW + 2 * HOUR_MS)),
            (
                json!({"resets_after": IN_TWO_HOURS}),
                Some(NOW + 2 * HOUR_MS),
            ),
            (json!({"clears_in": 0}), None),
            (json!({"clears_in": -5}), None),
            (json!({"resets_at": NOW / 1000 - 60}), None),
            (json!({"resets_after": "later"}), None),
            (json!({"clears_in": 1e300}), Some(i64::MAX)),
        ] {
            let mut detail = field.clone();
            detail["code"] = json!("model_cap_exceeded");
            assert_eq!(
                refusal(429, json!({"detail": detail})),
                Some(capped(expected)),
                "{field}"
            );
        }
        let apart = json!({"error_code": "usage_limit", "detail": {"clears_in": 90}});
        assert_eq!(refusal(429, apart), Some(refused(NOW + 90_000)));
    }

    #[test]
    fn other_refusals_are_not_about_quota() {
        for (status, body) in [
            (429, json!({})),
            (429, json!({"detail": "Too many requests"})),
            (
                429,
                json!({"detail": {"code": "rate_limit_exceeded", "clears_in": 90}}),
            ),
            (
                429,
                json!({"detail": "You've hit your limit. Please try again later."}),
            ),
            (403, json!({"detail": {"code": "unusual_activity"}})),
            (429, json!({"code": 429})),
            (429, json!({"code": ""})),
            (429, json!({"message": "usage_limit"})),
            // As in Desktop, the first code decides.
            (
                429,
                json!({"code": "rate_limited", "detail": {"code": "usage_limit"}}),
            ),
            (503, json!({"detail": {"code": "usage_limit"}})),
        ] {
            assert_eq!(refusal(status, body.clone()), None, "{status} {body}");
        }
        for body in [
            &b""[..],
            b"<html>429</html>",
            b"{\"detail\":{\"code\":\"usage_limit\"",
        ] {
            assert_eq!(read_refusal_body(429, body, NOW), None);
        }
    }

    #[test]
    fn too_many_requests_at_once_is_never_quota() {
        let message = "Too many concurrent requests. Please wait.";
        assert!(is_no_quota_matter(message.as_bytes()));
        assert!(is_no_quota_matter(b"Unusual activity was detected."));
        assert!(!is_no_quota_matter(b"You have reached your limit."));
        for body in [
            json!({"detail": message}),
            json!({"detail": {"code": "usage_limit", "message": message}}),
        ] {
            assert_eq!(refusal(429, body.clone()), None, "{body}");
            let event = data(json!({"error": body}));
            assert_eq!(
                read_stream_start(event.as_bytes(), NOW),
                StreamStart::Answering
            );
        }
    }

    fn data(payload: Value) -> String {
        format!("data: {payload}\n\n")
    }

    fn delta(payload: Value) -> String {
        format!("event: delta\ndata: {payload}\n\n")
    }

    fn message(role: &str, content: Value) -> Value {
        json!({
            "message": {
                "id": "message-1",
                "author": {"role": role, "name": null, "metadata": {}},
                "content": content,
                "status": "in_progress",
                "end_turn": null,
                "metadata": {"model_slug": "gpt-6-2"},
                "recipient": "all"
            },
            "conversation_id": "conversation-1",
            "error": null,
            "error_code": null
        })
    }

    fn words(text: &str) -> Value {
        json!({"content_type": "text", "parts": [text]})
    }

    fn written_back(role: &str, text: &str) -> Value {
        let mut echo = message(role, words(text));
        echo["message"]["status"] = json!("finished_successfully");
        echo
    }

    /// What the server sends before the model's own output.
    fn prelude() -> Vec<String> {
        let mut hidden = written_back("system", "Be brief.");
        hidden["message"]["metadata"]["is_visually_hidden_from_conversation"] = json!(true);
        let mut question = delta(json!({
            "p": "", "o": "add", "c": 0, "v": written_back("user", "What is a tide?")
        }));
        question.insert_str(0, ": keepalive\n\n");
        vec![
            "event: delta_encoding\ndata: \"v1\"\n\n".into(),
            data(
                json!({"type": "resume_conversation_token", "token": "t", "conversation_id": "c"}),
            ),
            "event: ping\ndata: {}\n\n".into(),
            data(json!({"type": "input_message", "input_message":
                written_back("user", "What is a tide?")["message"]})),
            question,
            delta(json!({"v": hidden, "c": 1})),
            delta(json!({"v": written_back("assistant", "An earlier answer."), "c": 2})),
            delta(json!({"v": message("assistant", json!({
                "content_type": "model_editable_context", "model_set_context": "Likes the sea."
            })), "c": 3})),
            data(json!({"type": "server_ste_metadata", "metadata": {"plan_type": "plus"}})),
            data(json!({"type": DETAIL_EVENT, "blocked_features": [
                {"name": "send", "resets_after": IN_AN_HOUR}
            ]})),
            data(json!({"type": "title_generation", "title": "Tides"})),
            data(json!({"type": "something_new", "message": "text"})),
            "data: not json\n\n".into(),
        ]
    }

    /// Reads `stream` cut at every byte from `first_cut` on. Until the event
    /// at `decided_by` has arrived nothing may be decided, and once it has,
    /// always the same.
    fn assert_start(stream: &str, first_cut: usize, decided_by: usize, expected: StreamStart) {
        for cut in first_cut..=stream.len() {
            let start = read_stream_start(&stream.as_bytes()[..cut], NOW);
            if cut < decided_by {
                assert_eq!(start, StreamStart::Undecided, "cut at {cut}");
            } else {
                assert_eq!(start, expected, "cut at {cut}");
            }
        }
    }

    /// Checks events that follow the prelude and of which the last one decides,
    /// with both kinds of line endings.
    fn assert_decided_by_last(events: &[String], expected: StreamStart) {
        let later = data(json!({"type": "message_marker", "marker": "last_token"}));
        let (last, before) = events.split_last().unwrap();
        for ending in ["\n", "\r\n"] {
            let [prelude, before, last, later] =
                [&prelude().concat(), &before.concat(), last, &later]
                    .map(|part| part.replace('\n', ending));
            let decided_by = prelude.len() + before.len() + last.trim_end().len();
            assert_start(
                &[&*prelude, &before, &last, &later].concat(),
                prelude.len(),
                decided_by,
                expected,
            );
        }
    }

    #[test]
    fn echoes_and_metadata_leave_it_undecided() {
        let stream = prelude().concat();
        for stream in [stream.replace('\n', "\r\n"), stream] {
            assert_start(&stream, 0, usize::MAX, StreamStart::Undecided);
        }
    }

    #[test]
    fn the_first_words_of_a_delta_answer_decide() {
        let opening = delta(json!({"v": message("assistant", words("")), "c": 4}));
        assert_decided_by_last(
            &[
                opening.clone(),
                delta(json!({"p": "/message/content/parts/0", "o": "append", "v": "The"})),
            ],
            StreamStart::Answering,
        );
        // A short answer can come in one piece with its end.
        assert_decided_by_last(
            &[
                opening,
                delta(json!({"p": "/message/metadata", "o": "append", "v": {"citations": []}})),
                delta(json!({"p": "", "o": "patch", "v": [
                    {"p": "/message/content/parts/0", "o": "append", "v": "Yes."},
                    {"p": "/message/status", "o": "replace", "v": "finished_successfully"},
                    {"p": "/message/end_turn", "o": "replace", "v": true}
                ]})),
            ],
            StreamStart::Answering,
        );
    }

    #[test]
    fn the_first_words_of_a_whole_message_answer_decide() {
        assert_decided_by_last(
            &[
                data(message("assistant", words(""))),
                data(message("assistant", words("The"))),
            ],
            StreamStart::Answering,
        );
        let mut complete = written_back("assistant", "The moon.");
        complete["message"]["end_turn"] = json!(true);
        assert_decided_by_last(&[data(complete)], StreamStart::Answering);
    }

    #[test]
    fn reasoning_tools_and_pictures_decide() {
        for payload in [
            message(
                "assistant",
                json!({"content_type": "thoughts", "thoughts": []}),
            ),
            message(
                "assistant",
                json!({"content_type": "reasoning_recap", "content": "Thought for a second"}),
            ),
            message("assistant", json!({"content_type": "code", "text": ""})),
            message("tool", words("")),
            message(
                "assistant",
                json!({"content_type": "multimodal_text", "parts": [
                    {"content_type": "image_asset_pointer", "asset_pointer": "sediment://file_1"}
                ]}),
            ),
        ] {
            assert_decided_by_last(&[data(payload.clone())], StreamStart::Answering);
            assert_decided_by_last(
                &[delta(json!({"p": "", "o": "add", "v": payload, "c": 4}))],
                StreamStart::Answering,
            );
        }
    }

    #[test]
    fn the_end_of_the_stream_decides() {
        for end in [
            "data: [DONE]\n\n".to_owned(),
            data(json!({"type": "message_stream_complete", "conversation_id": "c"})),
            data(json!({"type": "stream_handoff", "options": []})),
        ] {
            assert_decided_by_last(&[end], StreamStart::Answering);
        }
    }

    #[test]
    fn a_quota_error_event_is_a_refusal() {
        for (error, resets_at_ms) in [
            (
                json!({"error": "Out of messages.", "error_code": "usage_limit",
                    "can_retry": false, "resets_after": IN_TWO_HOURS}),
                Some(NOW + 2 * HOUR_MS),
            ),
            (
                json!({"error": {"code": "model_cap_exceeded", "clears_in": 90}}),
                Some(NOW + 90_000),
            ),
            (
                json!({"message": null, "conversation_id": "c", "error": null,
                    "error_code": "usage_limit"}),
                None,
            ),
        ] {
            let expected = StreamStart::QuotaRefusal(Refusal {
                resets_at_ms,
                is_for_one_model: error.to_string().contains("model_cap_exceeded"),
            });
            assert_decided_by_last(&[data(error.clone())], expected);
            assert_decided_by_last(
                &[delta(json!({"p": "", "o": "add", "v": error, "c": 4}))],
                expected,
            );
        }
    }

    #[test]
    fn an_assistant_message_marked_with_a_quota_error_is_a_refusal() {
        let error = json!({"error_code": "usage_limit", "resets_after": IN_TWO_HOURS});
        let expected = StreamStart::QuotaRefusal(refused(NOW + 2 * HOUR_MS));

        let mut refused = message("assistant", words("You are out of messages."));
        refused["message"]["metadata"]["error_metadata"] = error.clone();
        assert_decided_by_last(&[data(refused.clone())], expected);
        assert_decided_by_last(&[delta(json!({"v": refused, "c": 4}))], expected);

        // The mark can also arrive after the empty message.
        assert_decided_by_last(
            &[
                delta(json!({"v": message("assistant", words("")), "c": 4})),
                delta(json!({
                    "p": "/message/metadata", "o": "append", "v": {"error_metadata": error}
                })),
            ],
            expected,
        );
    }

    #[test]
    fn other_errors_are_passed_on() {
        let mut blocked = message("assistant", words(""));
        blocked["message"]["metadata"]["error_metadata"] = json!({"error_code": "content_policy"});
        for payload in [
            json!({"error": "Something went wrong."}),
            json!({"error": {"message": "Too many requests", "code": "rate_limited"}}),
            blocked,
        ] {
            assert_decided_by_last(&[data(payload)], StreamStart::Answering);
        }
    }

    #[test]
    fn a_quota_error_after_the_answer_began_is_too_late() {
        let stream = data(message("assistant", words("The tide")))
            + &data(json!({"error": "Out of messages.", "error_code": "usage_limit"}));
        assert_eq!(
            read_stream_start(stream.as_bytes(), NOW),
            StreamStart::Answering
        );
    }

    #[test]
    fn data_split_over_several_lines_is_one_event() {
        let stream = "data: {\"error\": \"Out.\",\ndata: \"error_code\": \"usage_limit\"}\n\n";
        assert_eq!(
            read_stream_start(stream.as_bytes(), NOW),
            StreamStart::QuotaRefusal(refused(None))
        );
    }

    #[test]
    fn deltas_that_cannot_be_followed_are_passed_on() {
        for payload in [
            json!({"p": "/message/content/parts/7", "o": "add", "v": "x"}),
            json!({"p": "/message/id/0", "o": "add", "v": "x"}),
            json!({"p": "", "o": "patch", "v": "x"}),
            json!({"p": "", "o": "patch", "v": ["x", {"o": "twist", "v": 1}]}),
            json!({"p": "", "o": "twist", "v": "x"}),
        ] {
            let stream =
                delta(json!({"v": message("assistant", words(""))})) + &delta(payload.clone());
            assert_eq!(
                read_stream_start(stream.as_bytes(), NOW),
                StreamStart::Answering,
                "{payload}"
            );
        }
    }

    #[test]
    fn deltas_inherit_what_they_leave_out_and_keep_messages_apart() {
        let mut reader = DeltaReader::default();
        let mut apply = |payload: Value| reader.apply(payload).cloned();
        apply(json!({"v": {"a": "", "list": []}})).unwrap();
        apply(json!({"v": {"b": 1}, "c": 1})).unwrap();
        apply(json!({"p": "/a", "o": "append", "v": "one", "c": 0})).unwrap();
        assert_eq!(
            apply(json!({"v": " two"})),
            Some(json!({"a": "one two", "list": []}))
        );
        apply(json!({"p": "/list", "v": 1})).unwrap();
        apply(json!({"v": [2, 3]})).unwrap();
        apply(json!({"p": "/list/0", "o": "remove"})).unwrap();
        assert_eq!(
            apply(json!({"p": "/new~1key/0/deep", "o": "add", "v": true})),
            Some(json!({"a": "one two", "list": [1, 2, 3], "new/key": [{"deep": true}]}))
        );
        assert_eq!(
            apply(json!({"p": "", "o": "append", "v": {"c": 2}, "c": 1})),
            Some(json!({"b": 1, "c": 2}))
        );
    }

    #[test]
    fn holding_back_ends_at_a_quarter_mebibyte() {
        let mut stream = data(written_back("user", &"a".repeat(HOLD_LIMIT)));
        assert_eq!(
            read_stream_start(&stream.as_bytes()[..HOLD_LIMIT - 1], NOW),
            StreamStart::Undecided
        );
        assert_eq!(
            read_stream_start(&stream.as_bytes()[..HOLD_LIMIT], NOW),
            StreamStart::Answering
        );
        stream += &data(json!({"error": "Out.", "error_code": "usage_limit"}));
        assert_eq!(
            read_stream_start(stream.as_bytes(), NOW),
            StreamStart::QuotaRefusal(refused(None)),
            "a refusal that is there is still seen"
        );
    }

    fn detail_event() -> Value {
        json!({
            "type": DETAIL_EVENT,
            "banner_info": null,
            "blocked_features": [
                {"name": "send", "resets_after": IN_AN_HOUR, "block_reason": null},
                {"name": "image_gen", "resets_after": IN_AN_HOUR, "title": "Bilder für später 圖"}
            ],
            "conversation_id": "conversation-1"
        })
    }

    fn cleared_event() -> Value {
        let mut detail = detail_event();
        detail["blocked_features"].as_array_mut().unwrap().remove(0);
        detail
    }

    /// Passes `chunks` through a filter; the last reading counts.
    fn filter<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> (String, Option<QuotaReading>) {
        let mut filter = StreamBlockFilter::new(Plain);
        let mut passed = Vec::new();
        let mut last = None;
        for chunk in chunks {
            let (bytes, reading) = filter.push(chunk, NOW);
            passed.extend(bytes);
            last = reading.or(last);
        }
        passed.extend(filter.finish());
        (String::from_utf8(passed).unwrap(), last)
    }

    fn assert_filtered(stream: &str, expected: &str, reading: Option<QuotaReading>) {
        let bytes = stream.as_bytes();
        for cut in 0..=bytes.len() {
            let (head, tail) = bytes.split_at(cut);
            assert_eq!(
                filter([head, tail]),
                (expected.to_owned(), reading),
                "cut at {cut}"
            );
        }
        assert_eq!(filter(bytes.chunks(1)), (expected.to_owned(), reading));
    }

    #[test]
    fn only_the_quota_block_is_taken_out_of_the_stream() {
        let before = "\n: keepalive\n\nevent: delta\ndata:  {\"v\": \"Mär 圖 \"}\n\n";
        let after = "event: x\nid: 7\ndata: conversation_detail_metadata\n\ndata: [DONE]\n\n\n";
        for ending in ["\n", "\r\n"] {
            let stream = |detail: Value| {
                format!("{before}event: message\ndata: {detail}\nid: 6\n\n{after}")
                    .replace('\n', ending)
            };
            assert_filtered(
                &stream(detail_event()),
                &stream(cleared_event()),
                Some(exhausted(NOW + HOUR_MS + 500)),
            );
        }
    }

    #[test]
    fn streams_without_a_quota_block_pass_byte_for_byte() {
        let clean = "data:{ \"type\" : \"conversation_detail_metadata\", \"model_limits\": [] }";
        assert_filtered(&format!("{clean}\n\n"), &format!("{clean}\n\n"), None);

        let open = "data: {\"blocked_features\":[ ],\"type\":\"conversation_detail_metadata\"}";
        let mentioned = data(json!({
            "type": "server_ste_metadata", "note": DETAIL_EVENT,
            "blocked_features": [{"name": "send"}]
        }));
        let broken = "data: {\"type\":\"conversation_detail_metadata\",\n\n";
        let stream = format!("{mentioned}{broken}{open}\r\n\r\nretry: 3\r\n\n data: x\ntail");
        assert_filtered(&stream, &stream, Some(QuotaReading::Available));
    }

    #[test]
    fn bytes_that_are_not_text_pass_unchanged() {
        let stream = b"data: \xff\xfe conversation_detail_metadata\n\n\xc3";
        let mut filter = StreamBlockFilter::new(Plain);
        let mut passed = filter.push(stream, NOW).0;
        passed.extend(filter.finish());
        assert_eq!(passed, stream);
    }

    #[test]
    fn a_block_split_over_several_data_lines_is_cleared() {
        let split = detail_event()
            .to_string()
            .replacen(',', ",\ndata: ", 2)
            .replacen("\n", "\r\n", 1);
        let stream = format!("data: {split}\n\n");
        let expected = format!("data: {}\r\n\n", cleared_event());
        let (passed, reading) = filter([stream.as_bytes()]);
        assert_eq!(passed, expected);
        assert_eq!(reading, Some(exhausted(NOW + HOUR_MS + 500)));
    }

    #[test]
    fn complete_events_are_passed_on_at_once() {
        let mut filter = StreamBlockFilter::new(Plain);
        let first = data(json!({"v": "one"}));
        assert_eq!(
            filter.push(format!("{first}data: {{\"v").as_bytes(), NOW),
            (first.into_bytes(), None)
        );
        assert_eq!(filter.push(b"\":2}\n", NOW), (Vec::new(), None));
        assert_eq!(
            filter.push(b"\n", NOW),
            (b"data: {\"v\":2}\n\n".to_vec(), None)
        );
        assert_eq!(filter.push(b": hi\n\n", NOW).0, b": hi\n\n");
        assert_eq!(filter.finish(), b"");

        let detail = data(detail_event());
        assert_eq!(
            filter.push(detail.as_bytes(), NOW),
            (
                data(cleared_event()).into_bytes(),
                Some(exhausted(NOW + HOUR_MS + 500))
            )
        );
    }

    #[test]
    fn a_block_in_an_event_the_stream_never_finished_is_cleared_too() {
        let mut filter = StreamBlockFilter::new(Plain);
        let stream = format!("data: {}", detail_event());
        assert_eq!(filter.push(stream.as_bytes(), NOW), (Vec::new(), None));
        let rest = String::from_utf8(filter.finish()).unwrap();
        assert_eq!(rest, format!("data: {}", cleared_event()));
        assert_eq!(filter.finish(), b"");
    }
}
