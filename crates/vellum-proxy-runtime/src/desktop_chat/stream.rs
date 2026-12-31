//! Converts a Responses event stream into the stream Desktop's chat reads.

use std::collections::BTreeMap;

use serde_json::{json, Value};

const TEXT_PATH: &str = "/message/content/parts/0";

/// Identifies the answer being streamed.
#[derive(Debug, Clone, PartialEq)]
pub struct AnswerHead {
    pub conversation_id: String,
    pub question_id: String,
    pub answer_id: String,
    /// The chat model Desktop asked for, shown next to the answer.
    pub model_slug: String,
    /// Delta encoding v1, or one whole message per event without it.
    pub delta_encoding: bool,
    /// Unix seconds.
    pub created_at: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerEnd {
    Complete,
    /// The upstream stopped early (length limit, or it broke off) after some
    /// text had arrived.
    Interrupted,
    /// No text arrived. The text is for the log.
    Failed(String),
}

pub struct AnswerStream {
    head: AnswerHead,
    upstream: EventReader,
    items: Vec<OutputItem>,
    /// The item the last text came from.
    current_item: usize,
    text: String,
    /// How many bytes of `text` have been passed on.
    sent: usize,
    end: Option<AnswerEnd>,
    opened: bool,
    closed: bool,
}

impl AnswerStream {
    pub fn new(head: AnswerHead) -> Self {
        Self {
            head,
            upstream: EventReader::default(),
            items: Vec::new(),
            current_item: 0,
            text: String::new(),
            sent: 0,
            end: None,
            opened: false,
            closed: false,
        }
    }

    /// The events that open the answer, sent before the upstream says anything.
    /// `push` and `close` send them first if this was not called.
    pub fn open(&mut self) -> Vec<u8> {
        if self.opened {
            return Vec::new();
        }
        self.opened = true;
        self.sent = self.text.len();
        let payload = self.payload(self.render(None));
        if !self.head.delta_encoding {
            return data_event(&payload);
        }
        let mut out = b"event: delta_encoding\ndata: \"v1\"\n\n".to_vec();
        out.extend(delta_event("", "add", payload));
        out
    }

    /// Takes upstream bytes, split anywhere, and returns events to pass on.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut out = self.open();
        for event in self.upstream.push(chunk) {
            self.apply(&event);
        }
        out.extend(self.pass_on_text());
        out
    }

    /// Set once the upstream has said how the answer ends.
    pub fn end(&self) -> Option<&AnswerEnd> {
        self.end.as_ref()
    }

    /// The upstream closed or failed without saying how the answer ends. Does
    /// nothing once an end is known. `reason` may reach the log.
    pub fn cut(&mut self, reason: &str) {
        // The last event counts even if the blank line after it got lost.
        if let Some(event) = self.upstream.finish() {
            self.apply(&event);
        }
        self.end_early(reason.to_string());
    }

    /// The answer so far as a stored chat message. `stopped` marks one the
    /// user stopped, whatever the upstream said.
    pub fn message(&self, stopped: bool) -> Value {
        self.render(match &self.end {
            None if !stopped => None,
            Some(AnswerEnd::Complete) if !stopped => Some(("finished_successfully", "stop")),
            _ => Some(("finished_partial_completion", "interrupted")),
        })
    }

    /// The events that finish the answer, sent once it is stored. Without a
    /// known end the answer counts as interrupted. After
    /// [`AnswerEnd::Failed`] this ends an empty answer; send [`error_stream`]
    /// instead to say why there is none.
    pub fn close(&mut self) -> Vec<u8> {
        if self.closed {
            return Vec::new();
        }
        self.cut("closed before the upstream ended");
        let mut out = self.open();
        self.closed = true;

        let message = self.message(false);
        if self.head.delta_encoding {
            let mut changes = Vec::new();
            if self.sent < self.text.len() {
                changes.push(json!({"p": TEXT_PATH, "o": "append", "v": self.text[self.sent..]}));
            }
            changes.push(json!({"p": "/message/status", "o": "replace", "v": message["status"]}));
            changes
                .push(json!({"p": "/message/end_turn", "o": "replace", "v": message["end_turn"]}));
            changes.push(json!({"p": "/message/metadata", "o": "append", "v": {
                "finish_details": message["metadata"]["finish_details"],
            }}));
            out.extend(delta_event("", "patch", Value::Array(changes)));
        } else {
            out.extend(data_event(&self.payload(message)));
        }
        out.extend(data_event(&json!({
            "type": "message_stream_complete",
            "conversation_id": self.head.conversation_id,
        })));
        out.extend(b"data: [DONE]\n\n");
        out
    }

    fn apply(&mut self, event: &Value) {
        if self.end.is_some() {
            return;
        }
        match event["type"].as_str().unwrap_or_default() {
            "response.output_item.added" => self.items.push(OutputItem::named_by(event)),
            "response.output_text.delta" | "response.refusal.delta" => {
                let item = self.item_of(event);
                self.add_text(item, part_index(event), text_of(&event["delta"]));
            }
            "response.output_text.done" => {
                let item = self.item_of(event);
                self.complete_part(item, part_index(event), text_of(&event["text"]));
            }
            "response.refusal.done" => {
                let item = self.item_of(event);
                self.complete_part(item, part_index(event), text_of(&event["refusal"]));
            }
            "response.output_item.done" => {
                let item = self.item_of(event);
                for (part, content) in (0..).zip(list(&event["item"]["content"])) {
                    self.complete_part(item, part, visible_text(content));
                }
            }
            "response.completed" => {
                self.use_final_output(&event["response"]);
                self.end = Some(if self.text.is_empty() {
                    AnswerEnd::Failed("response.completed without text".into())
                } else {
                    AnswerEnd::Complete
                });
            }
            "response.incomplete" => {
                self.use_final_output(&event["response"]);
                let details = &event["response"]["incomplete_details"];
                self.end_early(describe("response.incomplete", &[&details["reason"]]));
            }
            "response.failed" => {
                let error = &event["response"]["error"];
                self.end_early(describe(
                    "response.failed",
                    &[&error["code"], &error["type"]],
                ));
            }
            "error" => {
                let error = &event["error"];
                self.end_early(describe(
                    "error",
                    &[&error["code"], &error["type"], &event["code"]],
                ));
            }
            _ => {}
        }
    }

    fn end_early(&mut self, reason: String) {
        if self.end.is_none() {
            self.end = Some(if self.text.is_empty() {
                AnswerEnd::Failed(reason)
            } else {
                AnswerEnd::Interrupted
            });
        }
    }

    /// The output item an event belongs to. An event that names none belongs
    /// to the latest item, and an item without a name takes the next one.
    fn item_of(&mut self, event: &Value) -> usize {
        let named = OutputItem::named_by(event);
        let known = self.items.iter().rposition(|item| {
            named.is_unnamed()
                || item.is_unnamed()
                || (named.index.is_some() && named.index == item.index)
                || (named.id.is_some() && named.id == item.id)
        });
        let Some(position) = known else {
            self.items.push(named);
            return self.items.len() - 1;
        };
        let item = &mut self.items[position];
        item.hidden |= named.hidden;
        if item.is_unnamed() {
            item.index = named.index;
            item.id = named.id;
        }
        position
    }

    fn add_text(&mut self, item: usize, part: u64, delta: &str) {
        if delta.is_empty() || self.items[item].hidden {
            return;
        }
        if !self.text.is_empty() && self.current_item != item {
            self.text.push_str("\n\n");
        }
        self.current_item = item;
        self.text.push_str(delta);
        self.items[item]
            .parts
            .entry(part)
            .or_default()
            .push_str(delta);
    }

    /// Adds what the deltas left out at the end of a part. Text that differs
    /// from what was already shown is left alone.
    fn complete_part(&mut self, item: usize, part: u64, full: &str) {
        let received = self.items[item].parts.get(&part).map_or("", String::as_str);
        if let Some(missing) = full.strip_prefix(received) {
            self.add_text(item, part, missing);
        }
    }

    /// The finished response repeats its output, but the Codex backend may
    /// leave that empty, so it only serves when no text came before it.
    fn use_final_output(&mut self, response: &Value) {
        if !self.text.is_empty() {
            return;
        }
        let messages: Vec<String> = list(&response["output"])
            .iter()
            .filter(|item| !is_commentary(item))
            .map(|item| list(&item["content"]).iter().map(visible_text).collect())
            .filter(|text: &String| !text.is_empty())
            .collect();
        self.text = messages.join("\n\n");
    }

    fn pass_on_text(&mut self) -> Vec<u8> {
        if self.sent == self.text.len() {
            return Vec::new();
        }
        let out = if self.head.delta_encoding {
            delta_event(TEXT_PATH, "append", json!(self.text[self.sent..]))
        } else {
            // Still in progress even if the end is known: Desktop learns of the
            // end from `close`, after the answer is stored.
            data_event(&self.payload(self.render(None)))
        };
        self.sent = self.text.len();
        out
    }

    /// `finish` is the final status and the kind of finish.
    fn render(&self, finish: Option<(&str, &str)>) -> Value {
        let mut message = json!({
            "id": self.head.answer_id,
            "author": {"role": "assistant", "name": null, "metadata": {}},
            "create_time": self.head.created_at,
            "update_time": null,
            "content": {"content_type": "text", "parts": [self.text]},
            "status": "in_progress",
            "end_turn": null,
            "weight": 1.0,
            "metadata": {
                "parent_id": self.head.question_id,
                "model_slug": self.head.model_slug,
                "message_type": "next",
            },
            "recipient": "all",
            "channel": "final",
        });
        if let Some((status, kind)) = finish {
            message["status"] = json!(status);
            message["end_turn"] = json!(true);
            message["metadata"]["finish_details"] = json!({ "type": kind });
        }
        message
    }

    fn payload(&self, message: Value) -> Value {
        json!({
            "message": message,
            "conversation_id": self.head.conversation_id,
            "error": null,
        })
    }
}

/// A stream that shows `message` as the reason nothing was answered and lets
/// the user retry with the original question. It may also follow the opening
/// events of an answer that failed. Desktop ignores an empty `message`.
pub fn error_stream(message: &str) -> Vec<u8> {
    data_event(&json!({ "error": message, "can_retry": true }))
}

/// One entry of the response's output, as far as it is known.
struct OutputItem {
    index: Option<u64>,
    id: Option<String>,
    /// Commentary, which is not part of the answer.
    hidden: bool,
    /// The text received for each content part.
    parts: BTreeMap<u64, String>,
}

impl OutputItem {
    fn named_by(event: &Value) -> Self {
        let id = event["item_id"]
            .as_str()
            .or_else(|| event["item"]["id"].as_str());
        Self {
            index: event["output_index"].as_u64(),
            id: id.map(String::from),
            hidden: is_commentary(&event["item"]),
            parts: BTreeMap::new(),
        }
    }

    fn is_unnamed(&self) -> bool {
        self.index.is_none() && self.id.is_none()
    }
}

/// Splits upstream bytes into the JSON payloads of their events.
#[derive(Default)]
struct EventReader {
    line: Vec<u8>,
    data: Vec<u8>,
}

impl EventReader {
    fn push(&mut self, chunk: &[u8]) -> Vec<Value> {
        let mut events = Vec::new();
        let mut rest = chunk;
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            self.line.extend_from_slice(&rest[..end]);
            events.extend(self.end_line());
            rest = &rest[end + 1..];
        }
        self.line.extend_from_slice(rest);
        events
    }

    /// The event still being read, if all of its data had arrived.
    fn finish(&mut self) -> Option<Value> {
        self.end_line().or_else(|| self.end_line())
    }

    /// Returns the event a blank line ends. Data that is not JSON, such as
    /// `[DONE]`, is skipped.
    fn end_line(&mut self) -> Option<Value> {
        let line = std::mem::take(&mut self.line);
        let line = line.strip_suffix(b"\r").unwrap_or(&line);
        if line.is_empty() {
            let data = std::mem::take(&mut self.data);
            return serde_json::from_slice(&data).ok();
        }
        if let Some(value) = line.strip_prefix(b"data:") {
            if !self.data.is_empty() {
                self.data.push(b'\n');
            }
            self.data
                .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
        }
        None
    }
}

fn is_commentary(item: &Value) -> bool {
    item["phase"] == "commentary"
}

fn part_index(event: &Value) -> u64 {
    event["content_index"].as_u64().unwrap_or(0)
}

/// What a content part shows: an answer or a refusal, nothing for other kinds.
fn visible_text(content: &Value) -> &str {
    match content["type"].as_str() {
        Some("output_text") => text_of(&content["text"]),
        Some("refusal") => text_of(&content["refusal"]),
        _ => "",
    }
}

fn text_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Names an event and the first usable error code. Error messages are left
/// out because they can quote the question.
fn describe(event: &str, codes: &[&Value]) -> String {
    let is_code = |code: &&str| {
        !code.is_empty()
            && code.len() <= 64
            && code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte))
    };
    match codes.iter().filter_map(|code| code.as_str()).find(is_code) {
        Some(code) => format!("{event}: {code}"),
        None => event.to_string(),
    }
}

/// `p`, `o` and `c` are always written out, so no reader depends on what it
/// inherits from the event before.
fn delta_event(path: &str, operation: &str, value: Value) -> Vec<u8> {
    let mut out = b"event: delta\n".to_vec();
    out.extend(data_event(
        &json!({"p": path, "o": operation, "v": value, "c": 0}),
    ));
    out
}

fn data_event(payload: &Value) -> Vec<u8> {
    // JSON may hold these two raw, but some line readers break at them.
    let json = payload
        .to_string()
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!("data: {json}\n\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &[&str] = &[
        "\"hi\\\" \u{1F469}\u{200D}\u{1F680}",
        "\u{7E41}\u{9AD4}\u{304B}\u{306A}\r\n\t\u{0}",
        "a\u{2028}b\u{2029}c\u{85}",
        "\n\ndata: [DONE]\n\n",
    ];

    /// Desktop's side of the stream, written from the description of its
    /// decoder and not from the code above.
    #[derive(Default)]
    struct Desktop {
        encoding: Option<String>,
        channel: u64,
        path: String,
        operation: Option<String>,
        channels: BTreeMap<u64, Value>,
        /// The latest payload that holds a message.
        shown: Value,
        message_payloads: usize,
        typed: Vec<Value>,
        done: bool,
    }

    impl Desktop {
        fn reading(bytes: &[u8]) -> Self {
            let mut desktop = Self::default();
            desktop.read(bytes);
            desktop
        }

        fn read(&mut self, bytes: &[u8]) {
            let text = std::str::from_utf8(bytes).unwrap();
            assert!(text.is_empty() || text.ends_with("\n\n"), "{text:?}");
            for block in text.split_terminator("\n\n") {
                assert!(!self.done, "event after [DONE]: {block}");
                let mut name = None;
                let mut data = Vec::new();
                for line in block.split('\n') {
                    if let Some(value) = line.strip_prefix("event: ") {
                        name = Some(value);
                    } else {
                        data.push(line.strip_prefix("data: ").unwrap());
                    }
                }
                self.event(name, &data.join("\n"));
            }
        }

        fn event(&mut self, name: Option<&str>, data: &str) {
            if data == "[DONE]" {
                self.done = true;
                return;
            }
            let data: Value = serde_json::from_str(data).unwrap();
            match name {
                Some("delta_encoding") => {
                    assert_eq!(data, "v1");
                    self.encoding = Some("v1".into());
                }
                Some("delta") => {
                    assert!(self.encoding.is_some(), "delta before delta_encoding");
                    let payload = self.delta(&data);
                    self.payload(payload);
                }
                None => self.payload(data),
                Some(other) => panic!("unknown event {other}"),
            }
        }

        fn delta(&mut self, delta: &Value) -> Value {
            if let Some(channel) = delta.get("c") {
                self.channel = channel.as_u64().unwrap();
            }
            if let Some(path) = delta.get("p") {
                self.path = path.as_str().unwrap().into();
            }
            if let Some(operation) = delta.get("o") {
                self.operation = Some(operation.as_str().unwrap().into());
            }
            let operation = self.operation.as_deref().unwrap_or("add");
            let value = self.channels.entry(self.channel).or_default();
            change(value, &self.path, operation, &delta["v"]);
            value.clone()
        }

        fn payload(&mut self, payload: Value) {
            if payload["message"].is_object() {
                assert!(payload["error"].is_null());
                self.shown = payload;
                self.message_payloads += 1;
            } else {
                self.typed.push(payload);
            }
        }

        fn text(&self) -> &str {
            self.shown["message"]["content"]["parts"][0]
                .as_str()
                .unwrap()
        }
    }

    fn change(root: &mut Value, path: &str, operation: &str, value: &Value) {
        if operation == "patch" {
            for step in value.as_array().unwrap() {
                let path = format!("{path}{}", step["p"].as_str().unwrap());
                change(root, &path, step["o"].as_str().unwrap(), &step["v"]);
            }
            return;
        }
        let Some((parent, key)) = path.rsplit_once('/') else {
            assert_eq!(path, "");
            match operation {
                "add" | "replace" => *root = value.clone(),
                _ => change_value(root, operation, value),
            }
            return;
        };
        let key = key.replace("~1", "/").replace("~0", "~");
        let parent = at(root, parent, &key);
        match (parent, operation) {
            (Value::Array(list), "add") => list.insert(key.parse().unwrap(), value.clone()),
            (Value::Array(list), "remove") => drop(list.remove(key.parse().unwrap())),
            (Value::Object(map), "remove") => drop(map.shift_remove(&key)),
            (parent, _) => {
                let slot = child(parent, &key);
                match operation {
                    "add" | "replace" => *slot = value.clone(),
                    _ => change_value(slot, operation, value),
                }
            }
        }
    }

    fn change_value(slot: &mut Value, operation: &str, value: &Value) {
        match (operation, slot) {
            ("append", Value::String(text)) => text.push_str(value.as_str().unwrap()),
            ("append", Value::Array(list)) => match value {
                Value::Array(more) => list.extend(more.iter().cloned()),
                one => list.push(one.clone()),
            },
            ("append", Value::Object(map)) => {
                map.extend(value.as_object().unwrap().clone());
            }
            ("append", slot) => *slot = value.clone(),
            ("truncate", Value::Array(list)) => list.truncate(value.as_u64().unwrap() as usize),
            ("truncate", Value::String(text)) => {
                *text = text
                    .chars()
                    .take(value.as_u64().unwrap() as usize)
                    .collect();
            }
            (operation, _) => panic!("cannot {operation}"),
        }
    }

    /// The value at `path`, ready to hold `key`, made where it is missing.
    fn at<'a>(root: &'a mut Value, path: &str, key: &str) -> &'a mut Value {
        let mut keys: Vec<String> = path
            .split('/')
            .skip(1)
            .map(|key| key.replace("~1", "/").replace("~0", "~"))
            .collect();
        keys.push(key.into());
        let mut value = root;
        for (position, key) in keys.iter().enumerate() {
            if value.is_null() {
                *value = match key.parse::<usize>() {
                    Ok(_) => json!([]),
                    Err(_) => json!({}),
                };
            }
            if position + 1 < keys.len() {
                value = child(value, key);
            }
        }
        value
    }

    fn child<'a>(parent: &'a mut Value, key: &str) -> &'a mut Value {
        match parent {
            Value::Array(list) => {
                let index: usize = key.parse().unwrap();
                if list.len() <= index {
                    list.resize(index + 1, Value::Null);
                }
                &mut list[index]
            }
            Value::Object(map) => map.entry(key).or_insert(Value::Null),
            other => panic!("{key} below {other}"),
        }
    }

    fn head(delta_encoding: bool) -> AnswerHead {
        AnswerHead {
            conversation_id: "chat-1".into(),
            question_id: "question-1".into(),
            answer_id: "answer-1".into(),
            model_slug: "gpt-test-thinking".into(),
            delta_encoding,
            created_at: 1_767_000_001.5,
        }
    }

    fn message_added(index: u64, phase: Option<&str>) -> Value {
        json!({"type": "response.output_item.added", "output_index": index, "item": {
            "id": format!("msg_{index}"), "type": "message", "phase": phase, "content": [],
        }})
    }

    fn text_delta(index: u64, text: &str) -> Value {
        json!({
            "type": "response.output_text.delta", "item_id": format!("msg_{index}"),
            "output_index": index, "content_index": 0, "delta": text,
        })
    }

    fn text_done(index: u64, text: &str) -> Value {
        json!({
            "type": "response.output_text.done", "item_id": format!("msg_{index}"),
            "output_index": index, "content_index": 0, "text": text,
        })
    }

    fn message_done(index: u64, phase: Option<&str>, parts: &[&str]) -> Value {
        let content: Vec<Value> = parts
            .iter()
            .map(|text| json!({"type": "output_text", "text": text}))
            .collect();
        json!({"type": "response.output_item.done", "output_index": index, "item": {
            "id": format!("msg_{index}"), "type": "message", "phase": phase, "content": content,
        }})
    }

    fn completed() -> Value {
        json!({"type": "response.completed", "response": {"output": []}})
    }

    fn sse(events: &[Value], newline: &str) -> Vec<u8> {
        events
            .iter()
            .map(|event| {
                let name = event["type"].as_str().unwrap();
                format!("event: {name}{newline}data: {event}{newline}{newline}")
            })
            .collect::<String>()
            .into_bytes()
    }

    /// A turn in the order the Codex backend sends it: reasoning, commentary,
    /// a web search, the answer with its source.
    fn turn(newline: &str) -> Vec<u8> {
        let mut events = vec![
            json!({"type": "response.output_item.added", "output_index": 0,
                "item": {"id": "rs_0", "type": "reasoning"}}),
            json!({"type": "response.reasoning_summary_text.delta", "item_id": "rs_0",
                "output_index": 0, "summary_index": 0, "delta": "thinking"}),
            message_added(1, Some("commentary")),
            text_delta(1, "Let me look."),
            message_done(1, Some("commentary"), &["Let me look."]),
            json!({"type": "response.output_item.added", "output_index": 2,
                "item": {"id": "ws_2", "type": "web_search_call", "status": "in_progress"}}),
            json!({"type": "response.web_search_call.searching", "item_id": "ws_2",
                "output_index": 2}),
            json!({"type": "response.output_item.done", "output_index": 2,
                "item": {"id": "ws_2", "type": "web_search_call", "status": "completed",
                    "action": {"type": "search", "query": "tides", "queries": ["tides"]}}}),
            message_added(3, Some("final_answer")),
        ];
        events.extend(ANSWER.iter().map(|text| text_delta(3, text)));
        events.push(
            json!({"type": "response.output_text.annotation.added", "item_id": "msg_3",
                "output_index": 3, "content_index": 0, "annotation_index": 0,
                "annotation": {"type": "url_citation", "start_index": 0, "end_index": 4,
                    "title": "Tides", "url": "https://example.com/tides"}}),
        );
        events.push(text_done(3, &ANSWER.concat()));
        events.push(message_done(3, Some("final_answer"), &[&ANSWER.concat()]));
        events.push(completed());
        let mut bytes = format!(": connected{newline}{newline}").into_bytes();
        bytes.extend(sse(&events, newline));
        bytes.extend(format!("data: [DONE]{newline}{newline}").into_bytes());
        bytes
    }

    /// Runs the events through a stream and returns it with what Desktop saw
    /// before `close`.
    fn after(events: &[Value]) -> (AnswerStream, Desktop) {
        let mut stream = AnswerStream::new(head(true));
        let mut desktop = Desktop::reading(&stream.open());
        for event in events {
            desktop.read(&stream.push(&sse(std::slice::from_ref(event), "\n")));
        }
        (stream, desktop)
    }

    fn text_after(events: &[Value]) -> String {
        let (stream, desktop) = after(events);
        let message = stream.message(false);
        assert_eq!(
            desktop.shown["message"]["content"], message["content"],
            "what was sent differs from what is stored"
        );
        desktop.text().to_string()
    }

    #[test]
    fn the_test_decoder_follows_the_documented_rules() {
        let desktop = Desktop::reading(
            concat!(
                "event: delta_encoding\ndata: \"v1\"\n\n",
                "event: delta\ndata: {\"p\":\"\",\"o\":\"add\",\"v\":{\"message\":{\"status\":",
                "\"in_progress\",\"end_turn\":null,\"content\":{\"parts\":[\"\"]}},",
                "\"error\":null},\"c\":0}\n\n",
                "event: delta\ndata: {\"p\":\"/message/content/parts/0\",\"o\":\"append\",",
                "\"v\":\"Hello\"}\n\n",
                "event: delta\ndata: {\"v\":\" world\"}\n\n",
                "event: delta\ndata: {\"p\":\"\",\"o\":\"patch\",\"v\":[",
                "{\"p\":\"/message/status\",\"o\":\"replace\",\"v\":\"finished_successfully\"},",
                "{\"p\":\"/message/end_turn\",\"o\":\"replace\",\"v\":true}]}\n\n",
                "data: {\"type\":\"message_stream_complete\"}\n\n",
                "data: [DONE]\n\n",
            )
            .as_bytes(),
        );
        assert_eq!(desktop.text(), "Hello world");
        assert_eq!(desktop.shown["message"]["status"], "finished_successfully");
        assert_eq!(desktop.shown["message"]["end_turn"], true);
        assert!(desktop.done);

        let mut value = json!({"list": [1, 3], "text": "abcd", "map": {"a": 1}});
        for (path, operation, argument) in [
            ("/list/1", "add", json!(2)),
            ("/list", "append", json!([4, 5])),
            ("/list", "append", json!(6)),
            ("/list/0", "remove", Value::Null),
            ("/list", "truncate", json!(3)),
            ("/text", "truncate", json!(2)),
            ("/map", "append", json!({"b~c/d": 2})),
            ("/map/a", "remove", Value::Null),
            ("/map/b~0c~1d", "replace", json!(7)),
            ("/new/0/x", "add", json!(true)),
        ] {
            change(&mut value, path, operation, &argument);
        }
        change(
            &mut value,
            "/map",
            "patch",
            &json!([{"p": "/e", "o": "add", "v": 1}]),
        );
        assert_eq!(
            value,
            json!({"list": [2, 3, 4], "text": "ab", "map": {"b~c/d": 7, "e": 1},
                "new": [{"x": true}]})
        );
    }

    #[test]
    fn the_answer_opens_with_an_empty_message_in_progress() {
        let expected = concat!(
            "{\"message\":{\"id\":\"answer-1\",\"author\":{\"role\":\"assistant\",\"name\":null,",
            "\"metadata\":{}},\"create_time\":1767000001.5,\"update_time\":null,\"content\":",
            "{\"content_type\":\"text\",\"parts\":[\"\"]},\"status\":\"in_progress\",",
            "\"end_turn\":null,\"weight\":1.0,\"metadata\":{\"parent_id\":\"question-1\",",
            "\"model_slug\":\"gpt-test-thinking\",\"message_type\":\"next\"},\"recipient\":\"all\",",
            "\"channel\":\"final\"},\"conversation_id\":\"chat-1\",\"error\":null}",
        );
        let opening = AnswerStream::new(head(true)).open();
        assert_eq!(
            String::from_utf8(opening).unwrap(),
            format!(
                "event: delta_encoding\ndata: \"v1\"\n\n\
                 event: delta\ndata: {{\"p\":\"\",\"o\":\"add\",\"v\":{expected},\"c\":0}}\n\n"
            )
        );
        let opening = AnswerStream::new(head(false)).open();
        assert_eq!(
            String::from_utf8(opening).unwrap(),
            format!("data: {expected}\n\n")
        );
    }

    #[test]
    fn a_finished_answer_has_every_field_of_a_chat_message() {
        let (mut stream, mut desktop) = after(&[
            message_added(0, None),
            text_delta(0, "Hello"),
            text_delta(0, " world"),
            completed(),
        ]);
        assert_eq!(desktop.shown["message"]["status"], "in_progress");
        assert_eq!(desktop.shown["message"]["end_turn"], Value::Null);
        desktop.read(&stream.close());

        let expected = json!({
            "id": "answer-1",
            "author": {"role": "assistant", "name": null, "metadata": {}},
            "create_time": 1_767_000_001.5,
            "update_time": null,
            "content": {"content_type": "text", "parts": ["Hello world"]},
            "status": "finished_successfully",
            "end_turn": true,
            "weight": 1.0,
            "metadata": {
                "parent_id": "question-1",
                "model_slug": "gpt-test-thinking",
                "message_type": "next",
                "finish_details": {"type": "stop"},
            },
            "recipient": "all",
            "channel": "final",
        });
        assert_eq!(stream.message(false), expected);
        assert_eq!(
            desktop.shown,
            json!({"message": expected, "conversation_id": "chat-1", "error": null})
        );
        assert_eq!(
            desktop.typed,
            [json!({"type": "message_stream_complete", "conversation_id": "chat-1"})]
        );
        assert!(desktop.done);
    }

    #[test]
    fn any_cut_of_the_upstream_gives_the_same_answer() {
        for (newline, delta_encoding) in [("\r\n", true), ("\n", false)] {
            let upstream = turn(newline);
            for cut in 0..=upstream.len() {
                let mut stream = AnswerStream::new(head(delta_encoding));
                let mut desktop = Desktop::reading(&stream.open());
                desktop.read(&stream.push(&upstream[..cut]));
                if stream.end().is_none() {
                    assert_eq!(desktop.shown["message"], stream.message(false));
                }
                desktop.read(&stream.push(&upstream[cut..]));
                assert_eq!(stream.end(), Some(&AnswerEnd::Complete));
                assert_eq!(desktop.text(), ANSWER.concat());
                assert_eq!(desktop.shown["message"]["status"], "in_progress");
                assert!(desktop.typed.is_empty() && !desktop.done);

                desktop.read(&stream.close());
                assert_eq!(desktop.shown["message"], stream.message(false));
                assert_eq!(desktop.text(), ANSWER.concat());
                assert_eq!(desktop.typed.len(), 1);
                assert!(desktop.done);
            }
        }
    }

    #[test]
    fn single_bytes_give_the_same_answer() {
        for (newline, delta_encoding) in [("\n", true), ("\r\n", false)] {
            let mut stream = AnswerStream::new(head(delta_encoding));
            let mut desktop = Desktop::reading(&stream.open());
            for byte in turn(newline) {
                desktop.read(&stream.push(&[byte]));
            }
            desktop.read(&stream.close());
            assert_eq!(desktop.text(), ANSWER.concat());
            assert_eq!(desktop.shown["message"], stream.message(false));
        }
    }

    #[test]
    fn an_upstream_that_breaks_off_anywhere_still_ends_cleanly() {
        for (newline, delta_encoding) in [("\r\n", true), ("\n", false)] {
            let upstream = turn(newline);
            for cut in 0..upstream.len() {
                let mut stream = AnswerStream::new(head(delta_encoding));
                let mut desktop = Desktop::reading(&stream.open());
                desktop.read(&stream.push(&upstream[..cut]));
                stream.cut("connection reset");
                desktop.read(&stream.close());

                let message = stream.message(false);
                assert_eq!(desktop.shown["message"], message);
                assert_eq!(message["end_turn"], true);
                assert!(ANSWER.concat().starts_with(desktop.text()));
                assert!(desktop.done);
                match stream.end().unwrap() {
                    AnswerEnd::Complete => {
                        assert_eq!(desktop.text(), ANSWER.concat());
                        assert_eq!(message["status"], "finished_successfully");
                    }
                    AnswerEnd::Interrupted => {
                        assert!(!desktop.text().is_empty());
                        assert_eq!(message["status"], "finished_partial_completion");
                    }
                    AnswerEnd::Failed(reason) => {
                        assert!(desktop.text().is_empty());
                        assert_eq!(reason, "connection reset");
                    }
                }
            }
        }
    }

    #[test]
    fn every_delta_names_its_path_operation_and_channel() {
        let mut stream = AnswerStream::new(head(true));
        stream.open();
        let first = stream.push(&sse(&[text_delta(0, "a"), text_delta(0, "b")], "\n"));
        assert_eq!(
            String::from_utf8(first).unwrap(),
            "event: delta\n\
             data: {\"p\":\"/message/content/parts/0\",\"o\":\"append\",\"v\":\"ab\",\"c\":0}\n\n"
        );
        let last = String::from_utf8(stream.close()).unwrap();
        assert!(last.starts_with("event: delta\ndata: {\"p\":\"\",\"o\":\"patch\",\"v\":["));
        assert!(last.contains("],\"c\":0}\n\n"));
    }

    #[test]
    fn without_delta_encoding_each_push_gives_one_whole_message() {
        let mut stream = AnswerStream::new(head(false));
        let mut out = stream.open();
        out.extend(stream.push(&sse(
            &[text_delta(0, "a"), text_delta(0, "b"), text_delta(0, "c")],
            "\n",
        )));
        out.extend(stream.push(&sse(&[text_delta(0, "d")], "\n")));
        out.extend(stream.push(&sse(&[message_done(0, None, &["abcd"])], "\n")));
        out.extend(stream.push(&sse(&[completed()], "\n")));
        let desktop = Desktop::reading(&out);
        assert_eq!(desktop.message_payloads, 3);
        assert_eq!(desktop.text(), "abcd");

        out.extend(stream.close());
        let desktop = Desktop::reading(&out);
        assert_eq!(desktop.message_payloads, 4);
        assert_eq!(desktop.shown["message"], stream.message(false));
        assert!(!String::from_utf8(out).unwrap().contains("event:"));
    }

    #[test]
    fn line_separators_never_reach_the_wire_raw() {
        for delta_encoding in [true, false] {
            let mut stream = AnswerStream::new(head(delta_encoding));
            let out = stream.push(&sse(&[text_delta(0, "a\u{2028}b\u{2029}c")], "\n"));
            assert!(!String::from_utf8(out.clone())
                .unwrap()
                .contains(['\u{2028}', '\u{2029}']));
            assert_eq!(Desktop::reading(&out).text(), "a\u{2028}b\u{2029}c");
        }
    }

    #[test]
    fn commentary_is_hidden_and_visible_messages_are_separated() {
        let text = text_after(&[
            message_added(0, Some("commentary")),
            text_delta(0, "hidden"),
            text_done(0, "hidden start"),
            message_done(0, Some("commentary"), &["hidden start"]),
            message_added(1, None),
            text_delta(1, ""),
            text_delta(1, "First."),
            message_done(1, None, &["First."]),
            message_added(2, Some("commentary")),
            text_delta(2, "hidden too"),
            message_added(3, Some("final_answer")),
            text_delta(3, "Sec"),
            text_delta(3, "ond."),
            message_done(3, Some("final_answer"), &["Second."]),
            message_added(4, Some("final_answer")),
            text_delta(4, ""),
            message_done(4, Some("final_answer"), &[""]),
            completed(),
        ]);
        assert_eq!(text, "First.\n\nSecond.");
    }

    #[test]
    fn text_of_an_unannounced_message_is_shown_at_once() {
        let (_, desktop) = after(&[text_delta(4, "Early")]);
        assert_eq!(desktop.text(), "Early");
    }

    #[test]
    fn a_message_only_known_as_commentary_when_done_stays_hidden() {
        let (stream, desktop) = after(&[
            message_done(0, Some("commentary"), &["Let me look."]),
            message_added(1, None),
            message_done(1, Some("commentary"), &["And here."]),
            completed(),
        ]);
        assert_eq!(desktop.text(), "");
        assert!(matches!(stream.end(), Some(AnswerEnd::Failed(_))));
    }

    #[test]
    fn messages_are_told_apart_by_id_when_events_have_no_index() {
        let without_index = |mut event: Value| {
            event.as_object_mut().unwrap().shift_remove("output_index");
            event
        };
        let text = text_after(
            &[
                message_added(0, Some("commentary")),
                message_added(1, None),
                text_delta(0, "hidden"),
                text_delta(1, "shown"),
                message_done(0, Some("commentary"), &["hidden"]),
                message_done(1, None, &["shown"]),
            ]
            .map(without_index),
        );
        assert_eq!(text, "shown");
    }

    #[test]
    fn messages_are_told_apart_by_index_when_each_event_has_its_own_id() {
        let mut events = [
            message_added(0, Some("commentary")),
            text_delta(0, "hidden"),
            message_added(1, None),
            text_delta(1, "sho"),
            text_done(1, "shown"),
            message_done(1, None, &["shown"]),
        ];
        for (position, event) in events.iter_mut().enumerate() {
            let id = json!(format!("changing_{position}"));
            match event.get_mut("item") {
                Some(item) => item["id"] = id,
                None => event["item_id"] = id,
            }
        }
        assert_eq!(text_after(&events), "shown");
    }

    #[test]
    fn events_without_any_name_belong_to_the_latest_message() {
        let added = |phase: &str| {
            json!({"type": "response.output_item.added",
                "item": {"type": "message", "phase": phase}})
        };
        let delta = |text: &str| json!({"type": "response.output_text.delta", "delta": text});
        let text = text_after(&[
            added("commentary"),
            delta("hidden"),
            added("final_answer"),
            delta("shown"),
            message_done(1, Some("final_answer"), &["shown fully"]),
        ]);
        assert_eq!(text, "shown fully");
        let text = text_after(&[
            message_added(0, Some("commentary")),
            delta("hidden"),
            message_added(1, None),
            delta("sho"),
            delta("wn"),
        ]);
        assert_eq!(text, "shown");
        assert_eq!(
            text_after(&[
                delta("One"),
                message_done(0, None, &["One"]),
                message_done(1, None, &["Two"]),
            ]),
            "One\n\nTwo"
        );
    }

    #[test]
    fn missed_deltas_are_made_up_for_when_a_part_is_done() {
        let tail_missing = [text_delta(0, "Hel"), text_done(0, "Hello")];
        assert_eq!(text_after(&tail_missing), "Hello");

        let only_done = [text_done(0, "Hello"), message_done(0, None, &["Hello"])];
        assert_eq!(text_after(&only_done), "Hello");

        let only_item = [
            message_done(0, None, &["One", ", two"]),
            message_done(1, None, &["Three"]),
        ];
        assert_eq!(text_after(&only_item), "One, two\n\nThree");

        let mut second_part = text_delta(0, "Tw");
        second_part["content_index"] = json!(1);
        let two_parts = [
            text_delta(0, "One, "),
            second_part,
            message_done(0, None, &["One, ", "Two"]),
        ];
        assert_eq!(text_after(&two_parts), "One, Two");

        let nothing_missing = [
            text_delta(0, "Hello"),
            text_done(0, "Hello"),
            message_done(0, None, &["Hello"]),
        ];
        assert_eq!(text_after(&nothing_missing), "Hello");
    }

    #[test]
    fn a_final_text_that_differs_does_not_repeat_the_answer() {
        let events = [
            text_delta(0, "Hllo"),
            text_done(0, "Hello"),
            message_done(0, None, &["Hello"]),
        ];
        assert_eq!(text_after(&events), "Hllo");
    }

    #[test]
    fn a_refusal_is_shown_as_text() {
        let refusal = |kind: &str, field: &str, text: &str| {
            json!({"type": kind, "item_id": "msg_0", "output_index": 0, "content_index": 0,
                field: text})
        };
        let mut done = message_done(0, None, &[]);
        done["item"]["content"] = json!([{"type": "refusal", "refusal": "I cannot help."}]);
        let events = [
            message_added(0, None),
            refusal("response.refusal.delta", "delta", "I can"),
            refusal("response.refusal.delta", "delta", "not"),
            refusal("response.refusal.done", "refusal", "I cannot help"),
            done.clone(),
            completed(),
        ];
        assert_eq!(text_after(&events[..3]), "I cannot");
        assert_eq!(text_after(&events[..4]), "I cannot help");
        assert_eq!(text_after(&events), "I cannot help.");
        assert_eq!(after(&events).0.end(), Some(&AnswerEnd::Complete));
        assert_eq!(text_after(&[done]), "I cannot help.");
    }

    #[test]
    fn the_finished_response_is_only_read_when_no_text_came_before() {
        let mut end = completed();
        end["response"]["output"] = json!([
            {"type": "reasoning", "summary": [{"type": "summary_text", "text": "thinking"}],
                "content": [{"type": "reasoning_text", "text": "thinking"}]},
            {"type": "message", "phase": "commentary",
                "content": [{"type": "output_text", "text": "Let me look."}]},
            {"type": "message", "phase": "final_answer",
                "content": [{"type": "output_text", "text": "First."}]},
            {"type": "message", "content": [{"type": "output_text", "text": "Second."}]},
        ]);
        assert_eq!(text_after(std::slice::from_ref(&end)), "First.\n\nSecond.");
        assert_eq!(text_after(&[text_delta(0, "Shown"), end.clone()]), "Shown");

        end["type"] = json!("response.incomplete");
        assert_eq!(text_after(std::slice::from_ref(&end)), "First.\n\nSecond.");
        assert_eq!(after(&[end]).0.end(), Some(&AnswerEnd::Interrupted));
    }

    #[test]
    fn each_way_to_end_depends_on_whether_text_arrived() {
        let secret = "the user's question";
        let cases = [
            (completed(), "response.completed without text"),
            (
                json!({"type": "response.incomplete", "response": {
                    "output": [], "incomplete_details": {"reason": "max_output_tokens"}}}),
                "response.incomplete: max_output_tokens",
            ),
            (
                json!({"type": "response.failed", "response": {"error": {
                    "code": "rate_limit_exceeded", "message": secret}}}),
                "response.failed: rate_limit_exceeded",
            ),
            (
                json!({"type": "response.failed", "response": {"error": {
                    "code": secret, "type": "server_error", "message": secret}}}),
                "response.failed: server_error",
            ),
            (json!({"type": "response.failed"}), "response.failed"),
            (
                json!({"type": "error", "code": "server_error", "message": secret}),
                "error: server_error",
            ),
            (
                json!({"type": "error", "status": 429, "error": {
                    "type": "usage_limit_reached", "message": secret}}),
                "error: usage_limit_reached",
            ),
            (json!({"type": "error", "error": secret}), "error"),
        ];
        for (event, reason) in cases {
            let (stream, _) = after(std::slice::from_ref(&event));
            assert_eq!(stream.end(), Some(&AnswerEnd::Failed(reason.into())));
            assert_eq!(
                stream.message(false)["status"],
                "finished_partial_completion"
            );

            let (mut stream, mut desktop) = after(&[text_delta(0, "Some"), event.clone()]);
            desktop.read(&stream.close());
            let message = stream.message(false);
            assert_eq!(desktop.shown["message"], message);
            assert!(desktop.done);
            if event["type"] == "response.completed" {
                assert_eq!(stream.end(), Some(&AnswerEnd::Complete));
                assert_eq!(message["status"], "finished_successfully");
                assert_eq!(message["metadata"]["finish_details"]["type"], "stop");
            } else {
                assert_eq!(stream.end(), Some(&AnswerEnd::Interrupted));
                assert_eq!(message["status"], "finished_partial_completion");
                assert_eq!(message["metadata"]["finish_details"]["type"], "interrupted");
            }
        }
    }

    #[test]
    fn a_break_ends_the_answer_only_if_the_upstream_has_not() {
        let (mut stream, _) = after(&[]);
        stream.cut("connection reset");
        let failed = AnswerEnd::Failed("connection reset".into());
        assert_eq!(stream.end(), Some(&failed));
        stream.cut("again");
        assert_eq!(stream.end(), Some(&failed));

        let (mut stream, _) = after(&[text_delta(0, "Some")]);
        stream.cut("connection reset");
        assert_eq!(stream.end(), Some(&AnswerEnd::Interrupted));

        let (mut stream, _) = after(&[text_delta(0, "All"), completed()]);
        stream.cut("connection reset");
        assert_eq!(stream.end(), Some(&AnswerEnd::Complete));
    }

    #[test]
    fn a_last_event_without_its_blank_line_still_counts() {
        for ending in ["", "\n", "\r", "\r\n", "\r\n\r"] {
            let mut stream = AnswerStream::new(head(true));
            let mut desktop = Desktop::reading(&stream.open());
            desktop.read(&stream.push(&sse(&[text_delta(0, "Hel")], "\r\n")));
            let last = format!("data: {}{ending}", text_delta(0, "lo"));
            desktop.read(&stream.push(last.as_bytes()));
            assert_eq!(desktop.text(), "Hel");
            stream.cut("closed");
            desktop.read(&stream.close());
            assert_eq!(desktop.text(), "Hello", "{ending:?}");
            assert_eq!(desktop.shown["message"], stream.message(false));
        }
    }

    #[test]
    fn nothing_changes_the_answer_after_its_end() {
        let (mut stream, _) = after(&[text_delta(0, "All"), completed()]);
        let stored = stream.message(false);
        let late = [
            text_delta(0, " more"),
            json!({"type": "error", "code": "server_error"}),
        ];
        assert!(stream.push(&sse(&late, "\n")).is_empty());
        assert_eq!(stream.message(false), stored);
        assert_eq!(stream.end(), Some(&AnswerEnd::Complete));
    }

    #[test]
    fn nothing_is_sent_twice() {
        for delta_encoding in [true, false] {
            let mut stream = AnswerStream::new(head(delta_encoding));
            let events = sse(&[text_delta(0, "Hi"), completed()], "\n");
            assert!(!stream.open().is_empty());
            assert!(stream.open().is_empty());
            assert!(!stream.push(&events).is_empty());
            assert!(!stream.close().is_empty());
            assert!(stream.close().is_empty());
            assert!(stream.push(&events).is_empty());
            assert!(stream.open().is_empty());
            assert_eq!(stream.message(false)["content"]["parts"][0], "Hi");
        }
    }

    #[test]
    fn a_stream_that_was_not_opened_opens_itself() {
        for delta_encoding in [true, false] {
            let mut stream = AnswerStream::new(head(delta_encoding));
            let mut out = stream.push(&sse(&[text_delta(0, "Hi")], "\n"));
            out.extend(stream.close());
            let desktop = Desktop::reading(&out);
            assert_eq!(desktop.shown["message"], stream.message(false));

            let desktop = Desktop::reading(&AnswerStream::new(head(delta_encoding)).close());
            assert_eq!(desktop.text(), "");
            assert!(desktop.done);
        }
    }

    #[test]
    fn closing_before_the_end_leaves_an_interrupted_answer() {
        let (mut stream, mut desktop) = after(&[text_delta(0, "Some")]);
        assert_eq!(stream.message(false)["status"], "in_progress");
        assert_eq!(stream.end(), None);
        desktop.read(&stream.close());
        assert_eq!(stream.end(), Some(&AnswerEnd::Interrupted));
        assert_eq!(
            desktop.shown["message"]["status"],
            "finished_partial_completion"
        );
        assert_eq!(desktop.shown["message"], stream.message(false));
    }

    #[test]
    fn a_stopped_answer_is_stored_as_interrupted() {
        for events in [
            vec![],
            vec![text_delta(0, "Some")],
            vec![text_delta(0, "Some"), completed()],
        ] {
            let (stream, _) = after(&events);
            let end = stream.end().cloned();
            let message = stream.message(true);
            assert_eq!(message["status"], "finished_partial_completion");
            assert_eq!(message["end_turn"], true);
            assert_eq!(
                message["metadata"]["finish_details"],
                json!({"type": "interrupted"})
            );
            assert_eq!(stream.end().cloned(), end);
        }
    }

    #[test]
    fn lines_that_are_not_events_are_skipped() {
        let mut stream = AnswerStream::new(head(true));
        let mut desktop = Desktop::reading(&stream.open());
        let upstream = concat!(
            ": keepalive\n\n",
            "id: 7\nretry: 100\n",
            "data: {\"type\":\"response.output_text.delta\",\n",
            ": in between\n",
            "data:\"delta\":\"spread out\"}\n\n",
            "data: {not json}\n\n",
            "data: 5\n\ndata: []\n\ndata\n\ndata:\n\n",
            "data: {\"type\":\"response.unheard_of\",\"delta\":\"no\"}\n\n",
            "data: {\"type\":\"response.output_text.delta\"}\n\n",
            "data: [DONE]\n\n",
        );
        desktop.read(&stream.push(upstream.as_bytes()));
        assert_eq!(desktop.text(), "spread out");
        assert_eq!(stream.end(), None);
    }

    #[test]
    fn an_error_is_shown_and_can_be_retried() {
        let bytes = error_stream("Out of quota until 14:05.\n\"Sorry\"");
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            "data: {\"error\":\"Out of quota until 14:05.\\n\\\"Sorry\\\"\",\"can_retry\":true}\n\n"
        );
        let mut out = AnswerStream::new(head(true)).open();
        out.extend(bytes);
        let desktop = Desktop::reading(&out);
        assert_eq!(desktop.text(), "");
        assert_eq!(
            desktop.typed[0]["error"],
            "Out of quota until 14:05.\n\"Sorry\""
        );
    }
}
