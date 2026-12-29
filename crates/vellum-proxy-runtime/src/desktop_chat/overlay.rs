//! Lays local messages over the history the server returns, and works out
//! which of them the next send has to write back.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use super::types::{LocalMessage, LocalMessageState, Standing};

/// After this many tries the server evidently does not want the message.
const MAX_WRITE_ATTEMPTS: u32 = 3;

/// What a send only carries when it asks for another answer.
const VARIANT_FIELDS: [&str; 5] = [
    "regeneration_source",
    "variant_purpose",
    "rewrite_source_message_id",
    "is_reasoning_skipped",
    "force_use_search",
];

/// What laying the local messages over one history answer did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlaid {
    /// Whether the history now differs from what the server sent.
    pub changed: bool,
    /// Local ids the server returned itself, so they need no overlay any more.
    pub confirmed: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayError {
    /// The message the local ones follow is not in this history. Desktop falls
    /// back to the full history when the page request fails.
    AnchorNotOnPage,
    /// Not a history shape this module knows.
    UnknownShape,
}

/// `GET /conversations/{id}?num_turns=N`: a flat `messages` list, newest last.
/// On an error the history is as it was.
pub fn overlay_page(history: &mut Value, local: &[LocalMessage]) -> Result<Overlaid, OverlayError> {
    let messages = history
        .get("messages")
        .and_then(Value::as_array)
        .ok_or(OverlayError::UnknownShape)?;
    let ids = messages.iter().filter_map(|message| message["id"].as_str());
    let pending = Pending::new(local, &ids.collect());
    let mut shown = messages.clone();
    let mut leaf = None;
    let mut changed = false;
    for chain in &pending.chains {
        let after = 1 + shown
            .iter()
            .position(|message| message["id"] == chain[0].parent_id.as_str())
            .ok_or(OverlayError::AnchorNotOnPage)?;
        let (before, below) = shown.split_at(after);
        let end = match place(&all(before), &all(below), chain) {
            Placement::Last => {
                leaf = chain.last();
                shown.len()
            }
            Placement::Before(newer) => after + newer,
            Placement::Aside => continue,
        };
        shown.splice(after..end, chain.iter().map(|m| emitted(m)));
        changed = true;
    }
    if changed {
        history["messages"] = Value::Array(shown);
    }
    if let Some(leaf) = leaf {
        make_current(history, &leaf.id);
    }
    Ok(Overlaid {
        changed,
        confirmed: pending.confirmed,
    })
}

/// `GET /conversation/{id}`: the whole tree in `mapping`. Messages that hang
/// from nothing in the tree are left out.
pub fn overlay_mapping(
    history: &mut Value,
    local: &[LocalMessage],
) -> Result<Overlaid, OverlayError> {
    let mapping = history
        .get_mut("mapping")
        .and_then(Value::as_object_mut)
        .ok_or(OverlayError::UnknownShape)?;
    let ids = mapping.keys().map(String::as_str);
    let pending = Pending::new(local, &ids.collect());
    let changed = attach(mapping, &pending.open);
    for chain in &pending.chains {
        let (Some(leaf), Some(mapping)) = (chain.last(), history["mapping"].as_object()) else {
            continue;
        };
        if !mapping.contains_key(&leaf.id) {
            continue;
        }
        match place_in_tree(mapping, &history["current_node"], chain) {
            Placement::Last => make_current(history, &leaf.id),
            Placement::Before(newer) => {
                if let Some(mapping) = history["mapping"].as_object_mut() {
                    move_below(mapping, &newer, &leaf.id);
                }
            }
            Placement::Aside => {}
        }
    }
    Ok(Overlaid {
        changed,
        confirmed: pending.confirmed,
    })
}

/// The messages from the first one down to `leaf_id`, oldest first, from a
/// `mapping` history that has already been overlaid.
pub fn path_to(history: &Value, leaf_id: &str) -> Option<Vec<Value>> {
    let mapping = history.get("mapping")?.as_object()?;
    let messages = path_ids(mapping, leaf_id)?
        .into_iter()
        .map(|id| &mapping[id]["message"])
        .filter(|message| !message.is_null())
        .cloned()
        .collect();
    Some(messages)
}

/// What the chat shows as the answer to `question`, in an overlaid `mapping`
/// history.
pub fn answer_to(history: &Value, question: &str) -> Vec<Value> {
    let path = history["current_node"]
        .as_str()
        .and_then(|current| path_to(history, current))
        .unwrap_or_default();
    path.into_iter()
        .skip_while(|message| message["id"] != question)
        .skip(1)
        .take_while(|message| speaker(message) != Some("user"))
        .collect()
}

/// The time of the newest message in a `mapping` history.
pub fn newest_time(history: &Value) -> Option<f64> {
    let nodes = history.get("mapping")?.as_object()?.values();
    nodes
        .filter_map(|node| node["message"]["create_time"].as_f64())
        .reduce(f64::max)
}

/// What [`LocalMessage::beside`] is for a message that follows `parent`, from
/// an overlaid `mapping` history.
pub fn beside(history: &Value, parent: &str) -> Vec<String> {
    let Some(mapping) = history.get("mapping").and_then(Value::as_object) else {
        return Vec::new();
    };
    let path: HashSet<_> = path_ids(mapping, parent)
        .unwrap_or_default()
        .into_iter()
        .collect();
    mapping
        .keys()
        .filter(|id| !path.contains(id.as_str()))
        .cloned()
        .collect()
}

/// Ids of the local messages a send makes a decision about.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Branches {
    /// The chat goes on from them.
    pub kept: Vec<String>,
    /// They are not part of the chat any more.
    pub left: Vec<String>,
}

/// What becomes of the local messages once `question` is asked, or asked
/// again, below `parent`. The chat keeps those on the way there and leaves the
/// others. Other answers to a question asked again are in neither list: the
/// one used last is the current one anyway. `history` is the overlaid `mapping`
/// history. Without it, only branches that start at `parent` are known to be
/// left.
pub fn branches_at(
    local: &[LocalMessage],
    history: Option<&Value>,
    parent: &str,
    question: &str,
) -> Branches {
    let index = by_id(local);
    let shown = history
        .and_then(|history| history.get("mapping")?.as_object())
        .and_then(|mapping| path_ids(mapping, parent));
    let path = shown.clone().unwrap_or_else(|| {
        let chain = chain_to(&index, parent).into_iter();
        chain.map(|message| message.id.as_str()).collect()
    });
    let mut branches = Branches::default();
    for message in local {
        if path.contains(&message.id.as_str()) {
            branches.kept.push(message.id.clone());
            continue;
        }
        let chain = chain_to(&index, &message.id);
        // What followed an unanswered question directly is no answer to it.
        let first_below = chain.iter().find(|above| above.parent_id == question);
        let is_answer = first_below.is_some_and(|first| speaker(&first.message) != Some("user"));
        let is_known = shown.is_some() || chain.iter().any(|above| above.parent_id == parent);
        if message.id != question && !is_answer && is_known {
            branches.left.push(message.id.clone());
        }
    }
    branches
}

/// A send that carries the missing turns along.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteBack {
    /// The rewritten request body.
    pub body: Value,
    /// Local ids it carries.
    pub carried: Vec<String>,
}

/// Rewrites a send so the server also receives the local messages it lacks.
///
/// `local` must no longer hold messages an overlay reported as confirmed;
/// they would be sent a second time. `history` is the overlaid `mapping`
/// history. Without it only a send that follows a local message brings
/// anything along, and what was sent before counts as arrived.
/// With `alone` the earlier messages stay behind, for a server that does not
/// take them.
/// Returns `None` when the send can go out as it is.
pub fn write_back(
    body: &Value,
    local: &[LocalMessage],
    history: Option<&Value>,
    alone: bool,
) -> Option<WriteBack> {
    let parent = body.get("parent_message_id")?.as_str()?;
    let index = by_id(local);
    let mut chain = chain_to(&index, parent);
    let first = chain.first();
    if first.is_some_and(|first| index.contains_key(first.parent_id.as_str())) {
        // Stored data that runs in a circle leads nowhere.
        return None;
    }
    if history.is_none() && !alone {
        let arrived = chain.iter().rposition(|message| message.sent);
        chain.drain(..arrived.map_or(0, |last| last + 1));
    }
    let anchor = chain.first().map(|first| first.parent_id.as_str());
    if anchor.is_none() && body["action"] == "variant" {
        // Another answer to a question the server has. What is missing above
        // it can only come along with a new question.
        return None;
    }
    let shown = history
        .and_then(|history| history.get("mapping")?.as_object())
        .and_then(|mapping| path_ids(mapping, parent));
    let path = match &shown {
        Some(ids) => ids.iter().filter_map(|id| index.get(id).copied()).collect(),
        None => chain,
    };
    // The server cannot answer a question again that it never got, so the
    // question becomes the send itself, however often it was tried before.
    let asked_again = (body["action"] == "variant").then_some(parent);

    let mut carried = Vec::new();
    let mut messages = Vec::new();
    for message in path {
        if !alone && may_carry(message) || asked_again == Some(message.id.as_str()) {
            if let Some(form) = carried_form(message) {
                carried.push(message.id.clone());
                messages.push(form);
            }
        }
    }
    if anchor.is_none() && messages.is_empty() {
        return None;
    }

    let mut body = body.clone();
    let fields = body.as_object_mut()?;
    match fields.entry("messages").or_insert(Value::Null) {
        Value::Array(own) => {
            own.splice(0..0, messages);
        }
        none => *none = Value::Array(messages),
    }
    if let Some(anchor) = anchor {
        fields.insert("parent_message_id".into(), json!(anchor));
    }
    if asked_again.is_some() {
        fields.insert("action".into(), json!("next"));
        fields.retain(|name, _| !VARIANT_FIELDS.contains(&name.as_str()));
    }
    Some(WriteBack { body, carried })
}

/// The local messages that still need an overlay, once it is known which ones
/// the server has.
struct Pending<'a> {
    /// All of them, in `sequence` order.
    open: Vec<&'a LocalMessage>,
    /// Those that belong to the chat, oldest first, by the server message they
    /// follow. The one used last comes last.
    chains: Vec<Vec<&'a LocalMessage>>,
    confirmed: Vec<String>,
}

impl<'a> Pending<'a> {
    fn new(local: &'a [LocalMessage], on_server: &HashSet<&str>) -> Self {
        let (confirmed, mut open): (Vec<_>, Vec<_>) = local
            .iter()
            .partition(|message| on_server.contains(message.id.as_str()));
        open.sort_by_key(|message| message.sequence);
        let index = by_id(open.iter().copied());
        let has_left = |message: &LocalMessage| match &message.standing {
            Standing::Current => false,
            Standing::ReplacedBy(question) => {
                on_server.contains(question.as_str()) || index.contains_key(question.as_str())
            }
            Standing::Replaced => true,
        };
        let mut chains: Vec<Vec<&LocalMessage>> = Vec::new();
        for leaf in open.iter().filter(|message| !has_left(message)) {
            let chain = chain_to(&index, &leaf.id);
            chains.retain(|other| other[0].parent_id != chain[0].parent_id);
            chains.push(chain);
        }
        Self {
            confirmed: confirmed.iter().map(|m| m.id.clone()).collect(),
            chains,
            open,
        }
    }
}

/// Where the local chain goes among the server messages below its anchor.
enum Placement<T> {
    /// Behind the anchor, in place of whatever the server has there.
    Last,
    /// In front of this server message.
    Before(T),
    /// Out of the chat; the server's branch is the current one.
    Aside,
}

/// `before` ends with the message the chain follows, `after` is what the
/// server has below it.
fn place(before: &[&Value], after: &[&Value], chain: &[&LocalMessage]) -> Placement<usize> {
    let last = chain[chain.len() - 1];
    let Some(newer) = after.iter().position(|message| is_newer(message, chain[0])) else {
        return Placement::Last;
    };
    // Nothing goes between a question and its answer. And a chain that went on
    // after the newer message was there does not lead to it. Of two such
    // branches the one that was used last is the one the user is on.
    let is_answer = before.iter().rev().find_map(|message| speaker(message)) == Some("user")
        && after[newer..].iter().find_map(|message| speaker(message)) == Some("assistant");
    if !is_answer && is_newer(after[newer], last) {
        Placement::Before(newer)
    } else if after.iter().any(|message| is_newer(message, last)) {
        Placement::Aside
    } else {
        Placement::Last
    }
}

fn place_in_tree(
    mapping: &Map<String, Value>,
    current: &Value,
    chain: &[&LocalMessage],
) -> Placement<String> {
    let active = current
        .as_str()
        .and_then(|current| path_ids(mapping, current))
        .unwrap_or_default();
    let message = |id: &&str| &mapping[*id]["message"];
    let anchor = chain[0].parent_id.as_str();
    let Some(position) = active.iter().position(|id| *id == anchor) else {
        // The chain hangs from a branch that is not the current one. The one
        // that was used last is the one to show.
        let shared = path_ids(mapping, anchor).unwrap_or_default();
        let mut others = active.iter().filter(|id| !shared.contains(id));
        let last = chain[chain.len() - 1];
        return if others.any(|id| is_newer(message(id), last)) {
            Placement::Aside
        } else {
            Placement::Last
        };
    };
    let (before, after) = active.split_at(position + 1);
    let messages = |ids: &[&str]| ids.iter().map(message).collect::<Vec<_>>();
    match place(&messages(before), &messages(after), chain) {
        Placement::Last => Placement::Last,
        Placement::Before(newer) => Placement::Before(after[newer].to_string()),
        Placement::Aside => Placement::Aside,
    }
}

/// Whether a message came into the chat after the local one was made. A refusal
/// the server stored in place of an answer never counts: the local answer
/// replaces it.
fn is_newer(message: &Value, local: &LocalMessage) -> bool {
    message["metadata"]["error_metadata"].is_null()
        && message["id"]
            .as_str()
            .is_some_and(|id| local.beside.iter().all(|known| known != id))
}

fn all(messages: &[Value]) -> Vec<&Value> {
    messages.iter().collect()
}

/// `user` or `assistant` for a message the chat shows, `None` for the ones
/// that stay behind the scenes.
fn speaker(message: &Value) -> Option<&str> {
    if message["metadata"]["is_visually_hidden_from_conversation"] == true {
        return None;
    }
    message["author"]["role"]
        .as_str()
        .filter(|role| matches!(*role, "user" | "assistant"))
}

fn by_id<'a>(
    messages: impl IntoIterator<Item = &'a LocalMessage>,
) -> HashMap<&'a str, &'a LocalMessage> {
    messages
        .into_iter()
        .map(|message| (message.id.as_str(), message))
        .collect()
}

/// The local messages down to `leaf`, oldest first. The first one's parent is
/// not in `index`, unless stored data runs in a circle.
fn chain_to<'a>(index: &HashMap<&str, &'a LocalMessage>, leaf: &str) -> Vec<&'a LocalMessage> {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut next = index.get(leaf).copied();
    while let Some(message) = next.filter(|message| seen.insert(message.id.as_str())) {
        chain.push(message);
        next = index.get(message.parent_id.as_str()).copied();
    }
    chain.reverse();
    chain
}

/// The nodes from the first one down to `leaf`. Ends early where a parent is
/// missing or the tree runs in a circle.
fn path_ids<'a>(mapping: &'a Map<String, Value>, leaf: &str) -> Option<Vec<&'a str>> {
    let mut path = Vec::new();
    let mut seen = HashSet::new();
    let mut next = mapping.get_key_value(leaf);
    while let Some((id, node)) = next.filter(|(id, _)| seen.insert(id.as_str())) {
        path.push(id.as_str());
        next = node["parent"]
            .as_str()
            .and_then(|parent| mapping.get_key_value(parent));
    }
    path.reverse();
    (!path.is_empty()).then_some(path)
}

fn emitted(local: &LocalMessage) -> Value {
    let mut message = local.message.clone();
    if let Some(fields) = message.as_object_mut() {
        let metadata = fields.entry("metadata").or_insert(Value::Null);
        if !metadata.is_object() {
            *metadata = json!({});
        }
        metadata["parent_id"] = json!(local.parent_id);
        if local.state == LocalMessageState::Streaming {
            fields.insert("status".into(), json!("in_progress"));
        }
    }
    message
}

fn make_current(history: &mut Value, leaf: &str) {
    history["current_node"] = json!(leaf);
    if let Some(status) = history.get_mut("async_status") {
        *status = Value::Null;
    }
}

/// Adds the local messages as nodes, except those that hang from nothing in
/// the tree. Returns whether it added any.
fn attach(mapping: &mut Map<String, Value>, open: &[&LocalMessage]) -> bool {
    let index = by_id(open.iter().copied());
    let rooted: Vec<&LocalMessage> = open
        .iter()
        .copied()
        .filter(|message| {
            chain_to(&index, &message.id)
                .first()
                .and_then(|first| mapping.get(&first.parent_id))
                .is_some_and(Value::is_object)
        })
        .collect();
    for message in &rooted {
        let node = json!({
            "id": message.id,
            "parent": message.parent_id,
            "children": [],
            "message": emitted(message),
        });
        mapping.insert(message.id.clone(), node);
    }
    for message in &rooted {
        add_child(mapping, &message.parent_id, &message.id);
    }
    !rooted.is_empty()
}

fn add_child(mapping: &mut Map<String, Value>, parent: &str, child: &str) {
    let Some(node) = mapping.get_mut(parent).and_then(Value::as_object_mut) else {
        return;
    };
    let children = node.entry("children").or_insert(Value::Null);
    match children.as_array_mut() {
        Some(children) => children.push(json!(child)),
        None => *children = json!([child]),
    }
}

fn move_below(mapping: &mut Map<String, Value>, id: &str, parent: &str) {
    let Some(node) = mapping.get_mut(id) else {
        return;
    };
    let old_parent = node["parent"].as_str().map(str::to_string);
    node["parent"] = json!(parent);
    let siblings = old_parent
        .and_then(|old_parent| mapping.get_mut(&old_parent))
        .and_then(|node| node.get_mut("children"))
        .and_then(Value::as_array_mut);
    if let Some(siblings) = siblings {
        siblings.retain(|child| child != id);
    }
    add_child(mapping, parent, id);
}

fn may_carry(message: &LocalMessage) -> bool {
    message.state != LocalMessageState::Streaming && message.write_attempts < MAX_WRITE_ATTEMPTS
}

/// The shape Desktop itself sends messages in, with the parts that belong to
/// the user's chat. `None` for messages the chat does not show, and for an
/// answer without a word.
fn carried_form(local: &LocalMessage) -> Option<Value> {
    let message = &local.message;
    let role = speaker(message)?;
    let mut metadata = json!({});
    let content = if role == "user" {
        if let Some(attachments) = message["metadata"].get("attachments") {
            metadata["attachments"] = attachments.clone();
        }
        message.get("content")?.clone()
    } else {
        let parts = message["content"]["parts"].as_array()?;
        let text: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
        if text.iter().all(|part| part.trim().is_empty()) {
            return None;
        }
        json!({ "content_type": "text", "parts": text })
    };
    Some(json!({
        "id": local.id,
        "author": { "role": role },
        "create_time": message["create_time"],
        "content": content,
        "metadata": metadata,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, role: &str, time: f64) -> Value {
        json!({
            "id": id,
            "author": {"role": role, "name": null, "metadata": {}},
            "create_time": time,
            "content": {"content_type": "text", "parts": [format!("text of {id}")]},
            "status": "finished_successfully",
            "metadata": {},
        })
    }

    fn local(sequence: u64, id: &str, parent: &str, role: &str, time: f64) -> LocalMessage {
        LocalMessage {
            id: id.into(),
            parent_id: parent.into(),
            conversation_id: "chat".into(),
            sequence,
            message: message(id, role, time),
            state: LocalMessageState::Complete,
            write_attempts: 0,
            sent: false,
            standing: Standing::Current,
            beside: Vec::new(),
        }
    }

    /// Fills in what was there when each local message was made, going by the
    /// times: whatever is older or has none, and is not on the way to it.
    fn knowing<'a>(
        server: impl Iterator<Item = &'a Value>,
        local: &'a [LocalMessage],
    ) -> Vec<LocalMessage> {
        let index = by_id(local);
        let all = server
            .chain(local.iter().map(|message| &message.message))
            .collect::<Vec<_>>();
        let mut known = local.to_vec();
        for message in &mut known {
            let made = message.message["create_time"].as_f64();
            let chain = chain_to(&index, &message.id);
            message.beside = all
                .iter()
                .filter(|other| other["create_time"].as_f64() < made)
                .filter_map(|other| other["id"].as_str())
                .filter(|id| {
                    chain
                        .iter()
                        .all(|above| above.id != *id && above.parent_id != *id)
                })
                .map(str::to_string)
                .collect();
        }
        known
    }

    fn overlay_page(history: &mut Value, local: &[LocalMessage]) -> Result<Overlaid, OverlayError> {
        let server = history["messages"].as_array().cloned().unwrap_or_default();
        super::overlay_page(history, &knowing(server.iter(), local))
    }

    fn overlay_mapping(
        history: &mut Value,
        local: &[LocalMessage],
    ) -> Result<Overlaid, OverlayError> {
        let server = history["mapping"].as_object().cloned().unwrap_or_default();
        let messages = server.values().map(|node| &node["message"]);
        super::overlay_mapping(history, &knowing(messages, local))
    }

    fn page(messages: Vec<Value>) -> Value {
        let current = messages.last().map(|message| message["id"].clone());
        json!({
            "conversation_id": "chat",
            "messages": messages,
            "page_info": {"has_previous_page": true, "start_cursor": "cursor"},
            "current_node": current,
            "title": "A chat",
            "create_time": 1.0,
            "moderation_results": [],
            "async_status": 3,
        })
    }

    /// `nodes` are (parent, message) pairs below an empty root.
    fn tree(nodes: Vec<(&str, Value)>, current: &str) -> Value {
        let mut mapping = Map::new();
        mapping.insert(
            "root".into(),
            json!({"id": "root", "parent": null, "children": [], "message": null}),
        );
        for (parent, message) in nodes {
            let id = message["id"].as_str().unwrap().to_string();
            mapping.insert(
                id.clone(),
                json!({"id": id, "parent": parent, "children": [], "message": message}),
            );
            add_child(&mut mapping, parent, &id);
        }
        json!({
            "conversation_id": "chat",
            "title": "A chat",
            "create_time": 1.0,
            "mapping": mapping,
            "current_node": current,
            "async_status": 3,
        })
    }

    /// A question and its answer, both on the server.
    fn short_page() -> Value {
        page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
        ])
    }

    fn short_tree() -> Value {
        tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
            ],
            "s2",
        )
    }

    fn ids(messages: &[Value]) -> Vec<&str> {
        messages
            .iter()
            .map(|message| message["id"].as_str().unwrap())
            .collect()
    }

    fn page_ids(history: &Value) -> Vec<&str> {
        ids(history["messages"].as_array().unwrap())
    }

    fn tree_ids(history: &Value) -> Vec<String> {
        let current = history["current_node"].as_str().unwrap();
        let path = path_to(history, current).unwrap();
        ids(&path).into_iter().map(str::to_string).collect()
    }

    fn children<'a>(history: &'a Value, id: &str) -> Vec<&'a str> {
        history["mapping"][id]["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|child| child.as_str().unwrap())
            .collect()
    }

    fn send(action: &str, parent: &str, messages: Vec<Value>) -> Value {
        json!({
            "action": action,
            "conversation_id": "chat",
            "messages": messages,
            "parent_message_id": parent,
            "model": "auto",
            "supported_encodings": ["v1"],
        })
    }

    fn carried_ids(sent: &WriteBack) -> Vec<&str> {
        ids(sent.body["messages"].as_array().unwrap())
    }

    #[test]
    fn a_local_turn_follows_the_newest_server_message_on_the_page() {
        let mut history = short_page();
        let server = history.clone();
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let done = overlay_page(&mut history, &turn).unwrap();
        assert_eq!(
            done,
            Overlaid {
                changed: true,
                confirmed: vec![]
            }
        );
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1"]);
        assert_eq!(history["current_node"], "a1");
        assert_eq!(history["async_status"], Value::Null);
        for untouched in ["page_info", "title", "create_time", "moderation_results"] {
            assert_eq!(history[untouched], server[untouched]);
        }
        assert_eq!(history["messages"][0], server["messages"][0]);
        assert_eq!(history["messages"][1], server["messages"][1]);
    }

    #[test]
    fn a_message_is_shown_as_stored_with_its_parent_named() {
        let mut turn = [local(1, "a1", "s1", "assistant", 4.0)];
        turn[0].message["metadata"] = json!({"model_slug": "auto"});
        let mut history = short_page();
        overlay_page(&mut history, &turn).unwrap();
        let mut expected = turn[0].message.clone();
        expected["metadata"]["parent_id"] = json!("s1");
        assert_eq!(history["messages"][1], expected);

        turn[0].message.as_object_mut().unwrap().remove("metadata");
        let mut history = short_tree();
        overlay_mapping(&mut history, &turn).unwrap();
        let shown = &history["mapping"]["a1"]["message"];
        assert_eq!(shown["metadata"], json!({"parent_id": "s1"}));
    }

    #[test]
    fn several_local_turns_keep_their_order_whatever_order_they_are_given_in() {
        let mut turns = vec![
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "q2", "a1", "user", 5.0),
            local(4, "a2", "q2", "assistant", 6.0),
        ];
        turns.reverse();
        let mut history = short_page();
        overlay_page(&mut history, &turns).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1", "q2", "a2"]);
        let mut history = short_tree();
        overlay_mapping(&mut history, &turns).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "s2", "q1", "a1", "q2", "a2"]);
    }

    #[test]
    fn a_new_answer_to_a_server_question_takes_the_old_ones_place() {
        let again = [local(1, "a1", "s1", "assistant", 5.0)];
        let mut history = short_page();
        overlay_page(&mut history, &again).unwrap();
        assert_eq!(page_ids(&history), ["s1", "a1"]);
        assert_eq!(history["current_node"], "a1");

        let mut history = short_tree();
        overlay_mapping(&mut history, &again).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "a1"]);
        assert_eq!(children(&history, "s1"), ["s2", "a1"]);
        assert_eq!(history["mapping"]["s2"]["parent"], "s1");
    }

    #[test]
    fn of_two_local_answers_only_the_latest_is_in_the_chat() {
        let turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "a2", "q1", "assistant", 5.0),
        ];
        let mut history = short_page();
        overlay_page(&mut history, &turns).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a2"]);

        let mut history = short_tree();
        overlay_mapping(&mut history, &turns).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "s2", "q1", "a2"]);
        assert_eq!(children(&history, "q1"), ["a1", "a2"]);
        assert_eq!(history["mapping"]["a1"]["parent"], "q1");
    }

    #[test]
    fn an_edited_older_question_hides_everything_that_followed_the_original() {
        let edit = [
            local(1, "q1", "s2", "user", 9.0),
            local(2, "a1", "q1", "assistant", 10.0),
        ];
        let mut history = page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
            message("s3", "user", 3.0),
            message("s4", "assistant", 4.0),
        ]);
        overlay_page(&mut history, &edit).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1"]);

        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("s3", "user", 3.0)),
                ("s3", message("s4", "assistant", 4.0)),
            ],
            "s4",
        );
        overlay_mapping(&mut history, &edit).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "s2", "q1", "a1"]);
        assert_eq!(children(&history, "s2"), ["s3", "q1"]);
        assert_eq!(children(&history, "s3"), ["s4"]);
    }

    #[test]
    fn newer_messages_from_another_device_stay_after_the_local_ones() {
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let mut history = page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
            message("s3", "user", 8.0),
            message("s4", "assistant", 9.0),
        ]);
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1", "s3", "s4"]);
        assert_eq!(history["current_node"], "s4");
        assert_eq!(history["async_status"], 3);

        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("s3", "user", 8.0)),
                ("s3", message("s4", "assistant", 9.0)),
            ],
            "s4",
        );
        overlay_mapping(&mut history, &turn).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "s2", "q1", "a1", "s3", "s4"]);
        assert_eq!(history["current_node"], "s4");
        assert_eq!(history["async_status"], 3);
        assert_eq!(children(&history, "s2"), ["q1"]);
        assert_eq!(children(&history, "a1"), ["s3"]);
    }

    #[test]
    fn a_left_branch_goes_while_newer_messages_below_it_stay() {
        // The other device went on from the answer that was regenerated here.
        let again = [local(1, "a1", "s1", "assistant", 5.0)];
        let mut history = page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
            message("s3", "user", 8.0),
            message("s4", "assistant", 9.0),
        ]);
        overlay_page(&mut history, &again).unwrap();
        assert_eq!(page_ids(&history), ["s1", "a1", "s3", "s4"]);

        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("s3", "user", 8.0)),
                ("s3", message("s4", "assistant", 9.0)),
            ],
            "s4",
        );
        overlay_mapping(&mut history, &again).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "a1", "s3", "s4"]);
        assert_eq!(children(&history, "s2"), Vec::<&str>::new());
    }

    #[test]
    fn a_server_message_without_a_time_belongs_to_the_left_branch() {
        let turn = [local(1, "q1", "s1", "user", 3.0)];
        for time in [Value::Null, json!("yesterday")] {
            let mut old = message("s2", "assistant", 0.0);
            old["create_time"] = time;
            let mut history = page(vec![message("s1", "user", 1.0), old]);
            overlay_page(&mut history, &turn).unwrap();
            assert_eq!(page_ids(&history), ["s1", "q1"]);
        }
    }

    #[test]
    fn a_message_without_a_time_stays_with_the_newer_one_it_follows() {
        let turn = [local(1, "q1", "s2", "user", 3.0)];
        let mut hidden = message("s4", "system", 0.0);
        hidden["create_time"] = Value::Null;
        let mut history = page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
            message("s3", "user", 8.0),
            hidden,
            message("s5", "assistant", 9.0),
        ]);
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "s3", "s4", "s5"]);
    }

    #[test]
    fn a_stored_refusal_gives_way_to_the_answer() {
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let mut refusal = message("s4", "assistant", 60.0);
        refusal["metadata"]["error_metadata"] = json!({"error_code": "usage_limit"});
        let mut history = page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
            message("q1", "user", 3.0),
            refusal,
        ]);
        let done = overlay_page(&mut history, &turn).unwrap();
        assert_eq!(done.confirmed, ["q1"]);
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1"]);
        assert_eq!(history["current_node"], "a1");
    }

    #[test]
    fn a_question_the_server_has_takes_its_local_answer() {
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let mut history = page(vec![
            message("s1", "user", 1.0),
            message("s2", "assistant", 2.0),
            message("q1", "user", 3.0),
            message("s3", "user", 8.0),
            message("s4", "assistant", 9.0),
        ]);
        let done = overlay_page(&mut history, &turn).unwrap();
        assert_eq!(done.confirmed, ["q1"]);
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1", "s3", "s4"]);
        assert_eq!(history["messages"][3]["metadata"]["parent_id"], "q1");

        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("q1", "user", 3.0)),
            ],
            "q1",
        );
        let done = overlay_mapping(&mut history, &turn).unwrap();
        assert_eq!(done.confirmed, ["q1"]);
        assert_eq!(tree_ids(&history), ["s1", "s2", "q1", "a1"]);
        assert_eq!(children(&history, "s2"), ["q1"]);
    }

    #[test]
    fn a_history_with_every_local_message_is_left_as_it_came() {
        let turn = [
            local(1, "s1", "root", "user", 1.0),
            local(2, "s2", "s1", "assistant", 2.0),
        ];
        let expected = Overlaid {
            changed: false,
            confirmed: vec!["s1".into(), "s2".into()],
        };
        let mut history = short_page();
        assert_eq!(overlay_page(&mut history, &turn).unwrap(), expected);
        assert_eq!(history, short_page());
        let mut history = short_tree();
        assert_eq!(overlay_mapping(&mut history, &turn).unwrap(), expected);
        assert_eq!(history, short_tree());
    }

    #[test]
    fn nothing_happens_without_local_messages() {
        let mut history = short_page();
        let done = overlay_page(&mut history, &[]).unwrap();
        assert_eq!(done, Overlaid::default());
        assert_eq!(history, short_page());
        let mut history = short_tree();
        let done = overlay_mapping(&mut history, &[]).unwrap();
        assert_eq!(done, Overlaid::default());
        assert_eq!(history, short_tree());
    }

    #[test]
    fn an_anchor_older_than_the_page_is_found_in_the_whole_tree() {
        let turn = [local(1, "a9", "s1", "assistant", 9.0)];
        let newest_turn = page(vec![
            message("s3", "user", 3.0),
            message("s4", "assistant", 4.0),
        ]);
        let mut history = newest_turn.clone();
        assert_eq!(
            overlay_page(&mut history, &turn),
            Err(OverlayError::AnchorNotOnPage)
        );
        assert_eq!(history, newest_turn);

        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("s3", "user", 3.0)),
                ("s3", message("s4", "assistant", 4.0)),
            ],
            "s4",
        );
        overlay_mapping(&mut history, &turn).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "a9"]);
    }

    #[test]
    fn an_anchor_the_server_does_not_have_leaves_the_tree_alone() {
        let turn = [local(1, "q1", "gone", "user", 3.0)];
        let mut history = short_tree();
        assert_eq!(
            overlay_mapping(&mut history, &turn),
            Ok(Overlaid::default())
        );
        assert_eq!(history, short_tree());
    }

    #[test]
    fn a_running_answer_is_in_progress_and_a_stopped_one_keeps_its_end() {
        let mut turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        turn[1].state = LocalMessageState::Streaming;
        let mut history = short_page();
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(history["messages"][3]["status"], "in_progress");
        assert_eq!(history["messages"][2]["status"], "finished_successfully");

        turn[1].state = LocalMessageState::Interrupted;
        turn[1].message["status"] = json!("finished_partial_completion");
        let mut history = short_page();
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(
            history["messages"][3]["status"],
            "finished_partial_completion"
        );
    }

    #[test]
    fn a_question_with_a_picture_keeps_every_byte() {
        let content = r#"{"content_type":"multimodal_text","parts":[{"content_type":"image_asset_pointer","asset_pointer":"sediment://file_a1","width":1024,"height":768,"size_bytes":12345},"What is this?"]}"#;
        let attachments = r#"[{"id":"file_a1","name":"one.png","mime_type":"image/png","size":12345,"width":1024,"height":768,"source":"local"},{"id":"file_b2","name":"two.txt","size":7,"mime_type":"text/plain"}]"#;
        let mut question = local(1, "q1", "s2", "user", 3.0);
        question.message["content"] = serde_json::from_str(content).unwrap();
        question.message["metadata"] = json!({
            "serialization_metadata": {"custom_symbol_offsets": []},
            "attachments": serde_json::from_str::<Value>(attachments).unwrap(),
        });
        let turn = [question, local(2, "a1", "q1", "assistant", 4.0)];

        let mut on_page = short_page();
        overlay_page(&mut on_page, &turn).unwrap();
        let mut in_tree = short_tree();
        overlay_mapping(&mut in_tree, &turn).unwrap();
        let sent = write_back(&send("next", "a1", vec![]), &turn, None, false).unwrap();
        for shown in [
            &on_page["messages"][2],
            &in_tree["mapping"]["q1"]["message"],
            &sent.body["messages"][0],
        ] {
            assert_eq!(shown["content"].to_string(), content);
            assert_eq!(shown["metadata"]["attachments"].to_string(), attachments);
        }
    }

    #[test]
    fn a_chat_that_moved_on_elsewhere_keeps_its_current_branch() {
        // The local answer hangs from a question the server's branch no longer
        // runs through.
        let turn = [local(1, "a1", "s1", "assistant", 5.0)];
        let branches = |time| {
            tree(
                vec![
                    ("root", message("s1", "user", 1.0)),
                    ("s1", message("s2", "assistant", 2.0)),
                    ("root", message("s3", "user", time)),
                    ("s3", message("s4", "assistant", time)),
                ],
                "s4",
            )
        };
        let mut history = branches(8.0);
        assert!(overlay_mapping(&mut history, &turn).unwrap().changed);
        assert_eq!(tree_ids(&history), ["s3", "s4"]);
        assert_eq!(history["async_status"], 3);
        assert_eq!(children(&history, "s1"), ["s2", "a1"]);

        let mut history = branches(3.0);
        overlay_mapping(&mut history, &turn).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "a1"]);
    }

    #[test]
    fn the_answer_used_last_wins_over_another_answer_to_the_question() {
        let answered = || {
            page(vec![
                message("s1", "user", 1.0),
                message("s2", "assistant", 8.0),
            ])
        };
        // ChatGPT answered again after the local answer.
        let mut history = answered();
        let turn = [local(1, "a1", "s1", "assistant", 5.0)];
        assert_eq!(
            overlay_page(&mut history, &turn).unwrap(),
            Overlaid::default()
        );
        assert_eq!(history, answered());

        // The user went on from the local answer after that.
        let turns = [
            local(1, "a1", "s1", "assistant", 5.0),
            local(2, "q2", "a1", "user", 9.0),
        ];
        let mut history = answered();
        overlay_page(&mut history, &turns).unwrap();
        assert_eq!(page_ids(&history), ["s1", "a1", "q2"]);
        assert_eq!(history["current_node"], "q2");
    }

    #[test]
    fn an_unknown_shape_is_reported_and_left_alone() {
        let turn = [local(1, "q1", "s2", "user", 3.0)];
        for shape in [
            json!(null),
            json!("text"),
            json!([]),
            json!({}),
            json!({"messages": {}, "mapping": []}),
            json!({"messages": null, "mapping": null}),
        ] {
            let mut history = shape.clone();
            let unknown = Err(OverlayError::UnknownShape);
            assert_eq!(overlay_page(&mut history, &turn), unknown);
            assert_eq!(overlay_mapping(&mut history, &turn), unknown);
            assert_eq!(history, shape);
            assert_eq!(path_to(&history, "s2"), None);
        }
        let shape = json!({"mapping": {"s2": "not a node"}, "current_node": "s2"});
        let mut history = shape.clone();
        assert_eq!(
            overlay_mapping(&mut history, &turn),
            Ok(Overlaid::default())
        );
        assert_eq!(history, shape);
    }

    #[test]
    fn odd_entries_in_a_history_do_not_get_in_the_way() {
        let turn = [local(1, "q1", "s2", "user", 3.0)];
        let mut history = json!({"messages": [
            null, 7, {"id": 5}, message("s2", "assistant", 2.0), "text",
        ]});
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(history["messages"][4]["id"], "q1");
        assert_eq!(history["messages"].as_array().unwrap().len(), 5);
        assert_eq!(history["current_node"], "q1");

        // No parent, no children, no current node.
        let mut history = json!({"mapping": {
            "s2": {"message": message("s2", "assistant", 2.0)}, "s3": 4,
        }});
        overlay_mapping(&mut history, &turn).unwrap();
        assert_eq!(tree_ids(&history), ["s2", "q1"]);
        assert_eq!(children(&history, "s2"), ["q1"]);
    }

    #[test]
    fn a_stored_circle_is_not_followed_forever() {
        for turns in [
            vec![local(1, "q1", "q1", "user", 3.0)],
            vec![
                local(1, "q1", "a1", "user", 3.0),
                local(2, "a1", "q1", "assistant", 4.0),
            ],
        ] {
            let leaf = turns.last().unwrap().id.clone();
            let mut history = short_page();
            assert_eq!(
                overlay_page(&mut history, &turns),
                Err(OverlayError::AnchorNotOnPage)
            );
            assert_eq!(history, short_page());
            let mut history = short_tree();
            assert_eq!(
                overlay_mapping(&mut history, &turns),
                Ok(Overlaid::default())
            );
            assert_eq!(history, short_tree());
            let next = send("next", &leaf, vec![message("q9", "user", 9.0)]);
            assert_eq!(write_back(&next, &turns, None, false), None);
        }
    }

    #[test]
    fn a_left_branch_that_hangs_from_nothing_stays_out_of_the_tree() {
        let turns = [
            local(1, "lost", "gone", "user", 3.0),
            local(2, "lost too", "lost", "assistant", 4.0),
            local(3, "ring", "ring", "user", 4.0),
            local(4, "q1", "s2", "user", 5.0),
        ];
        let mut history = short_tree();
        overlay_mapping(&mut history, &turns).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "s2", "q1"]);
        assert_eq!(history["mapping"].as_object().unwrap().len(), 4);
    }

    #[test]
    fn a_path_ends_at_a_circle_or_a_missing_parent() {
        let mut history = short_tree();
        history["mapping"]["s1"]["parent"] = json!("s2");
        assert_eq!(ids(&path_to(&history, "s2").unwrap()), ["s1", "s2"]);
        history["mapping"]["s1"]["parent"] = json!("gone");
        assert_eq!(ids(&path_to(&history, "s2").unwrap()), ["s1", "s2"]);
        assert_eq!(path_to(&history, "gone"), None);
    }

    #[test]
    fn a_path_has_the_messages_without_the_empty_root() {
        let history = short_tree();
        let path = path_to(&history, "s1").unwrap();
        assert_eq!(path, [message("s1", "user", 1.0)]);
        assert_eq!(path_to(&history, "root").unwrap(), Vec::<Value>::new());
    }

    #[test]
    fn a_send_after_a_local_turn_brings_that_turn_along() {
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let question = message("q2", "user", 9.0);
        let body = send("next", "a1", vec![question.clone()]);
        let sent = write_back(&body, &turn, None, false).unwrap();
        assert_eq!(sent.carried, ["q1", "a1"]);
        let mut expected = body.clone();
        expected["parent_message_id"] = json!("s2");
        expected["messages"] = json!([
            {
                "id": "q1",
                "author": {"role": "user"},
                "create_time": 3.0,
                "content": {"content_type": "text", "parts": ["text of q1"]},
                "metadata": {},
            },
            {
                "id": "a1",
                "author": {"role": "assistant"},
                "create_time": 4.0,
                "content": {"content_type": "text", "parts": ["text of a1"]},
                "metadata": {},
            },
            question,
        ]);
        assert_eq!(sent.body.to_string(), expected.to_string());
    }

    #[test]
    fn only_the_branch_the_send_continues_is_carried() {
        let turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "a2", "q1", "assistant", 5.0),
            local(4, "q3", "a2", "user", 6.0),
        ];
        let body = send("next", "a1", vec![message("q2", "user", 9.0)]);
        let sent = write_back(&body, &turns, None, false).unwrap();
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2"]);
    }

    #[test]
    fn a_send_after_server_messages_brings_the_local_ones_between_them() {
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("s3", "user", 8.0)),
                ("s3", message("s4", "assistant", 9.0)),
            ],
            "s4",
        );
        overlay_mapping(&mut history, &turn).unwrap();
        let body = send("next", "s4", vec![message("q2", "user", 10.0)]);
        let sent = write_back(&body, &turn, Some(&history), false).unwrap();
        assert_eq!(sent.carried, ["q1", "a1"]);
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2"]);
        assert_eq!(sent.body["parent_message_id"], "s4");

        // Not known without the history, and not on the way to s2.
        assert_eq!(write_back(&body, &turn, None, false), None);
        let earlier = send("next", "s2", vec![message("q2", "user", 10.0)]);
        assert_eq!(write_back(&earlier, &turn, Some(&history), false), None);
        let unknown = send("next", "gone", vec![message("q2", "user", 10.0)]);
        assert_eq!(write_back(&unknown, &turn, Some(&history), false), None);
        assert_eq!(write_back(&json!({}), &turn, Some(&history), false), None);
    }

    #[test]
    fn a_running_answer_stays_behind_and_a_stopped_one_comes_along() {
        let mut turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let body = send("next", "a1", vec![message("q2", "user", 9.0)]);
        turn[1].state = LocalMessageState::Streaming;
        let sent = write_back(&body, &turn, None, false).unwrap();
        assert_eq!(carried_ids(&sent), ["q1", "q2"]);
        assert_eq!(sent.carried, ["q1"]);
        assert_eq!(sent.body["parent_message_id"], "s2");

        turn[1].state = LocalMessageState::Interrupted;
        let sent = write_back(&body, &turn, None, false).unwrap();
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2"]);
    }

    #[test]
    fn a_message_is_tried_three_times() {
        let mut turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let body = send("next", "a1", vec![message("q2", "user", 9.0)]);
        turn[1].write_attempts = 2;
        let sent = write_back(&body, &turn, None, false).unwrap();
        assert_eq!(sent.carried, ["q1", "a1"]);
        turn[1].write_attempts = 3;
        let sent = write_back(&body, &turn, None, false).unwrap();
        assert_eq!(sent.carried, ["q1"]);

        // The server still has to be given a parent it knows.
        turn[0].write_attempts = 3;
        let sent = write_back(&body, &turn, None, false).unwrap();
        assert_eq!(sent.carried, Vec::<String>::new());
        assert_eq!(carried_ids(&sent), ["q2"]);
        assert_eq!(sent.body["parent_message_id"], "s2");

        let mut history = short_tree();
        overlay_mapping(&mut history, &turn).unwrap();
        let body = send("next", "s2", vec![message("q2", "user", 9.0)]);
        assert_eq!(write_back(&body, &turn, Some(&history), false), None);
    }

    #[test]
    fn only_words_of_an_answer_are_carried() {
        let mut turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        turn[1].message["content"] =
            json!({"content_type": "multimodal_text", "parts": ["one", {"a": 1}, "two"]});
        turn[1].message["metadata"] = json!({"attachments": [{"id": "x"}], "model_slug": "auto"});
        let body = send("next", "a1", vec![]);
        let sent = write_back(&body, &turn, None, false).unwrap();
        let answer = &sent.body["messages"][1];
        assert_eq!(
            answer["content"],
            json!({"content_type": "text", "parts": ["one", "two"]})
        );
        assert_eq!(answer["metadata"], json!({}));

        for nothing in [json!([]), json!([""]), json!([{"a": 1}]), json!(null)] {
            turn[1].message["content"]["parts"] = nothing;
            let sent = write_back(&body, &turn, None, false).unwrap();
            assert_eq!(sent.carried, ["q1"]);
        }
    }

    #[test]
    fn hidden_messages_are_not_carried() {
        let mut turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "h1", "q1", "system", 3.0),
            local(3, "h2", "h1", "user", 3.0),
            local(4, "a1", "h2", "assistant", 4.0),
        ];
        turns[2].message["metadata"]["is_visually_hidden_from_conversation"] = json!(true);
        let sent = write_back(&send("next", "a1", vec![]), &turns, None, false).unwrap();
        assert_eq!(sent.carried, ["q1", "a1"]);
    }

    #[test]
    fn regenerating_a_local_answer_asks_its_question_as_a_new_one() {
        let turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "q2", "a1", "user", 5.0),
            local(4, "a2", "q2", "assistant", 6.0),
        ];
        let mut body = send("variant", "q2", vec![]);
        for field in VARIANT_FIELDS {
            body[field] = json!("something");
        }
        body["enable_message_followups"] = json!(true);
        let sent = write_back(&body, &turns, None, false).unwrap();
        let mut expected = send("next", "s2", vec![]);
        expected["messages"] = sent.body["messages"].clone();
        expected["enable_message_followups"] = json!(true);
        assert_eq!(sent.body.to_string(), expected.to_string());
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2"]);
        assert_eq!(sent.carried, ["q1", "a1", "q2"]);

        // Desktop may leave the empty list out.
        body.as_object_mut().unwrap().remove("messages");
        let sent = write_back(&body, &turns, None, false).unwrap();
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2"]);

        // The hint of a "try again with feedback" still follows its question.
        let hint = message("h1", "user", 9.0);
        body["messages"] = json!([hint]);
        let sent = write_back(&body, &turns, None, false).unwrap();
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2", "h1"]);
    }

    #[test]
    fn a_send_alone_brings_only_what_it_asks() {
        let turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "q2", "a1", "user", 5.0),
        ];
        let next = send("next", "a1", vec![message("q3", "user", 9.0)]);
        for (body, expected) in [(next, "q3"), (send("variant", "q2", vec![]), "q2")] {
            let sent = write_back(&body, &turns, None, true).unwrap();
            assert_eq!(carried_ids(&sent), [expected]);
            assert_eq!(sent.body["parent_message_id"], "s2");
            assert_eq!(sent.body["action"], "next");
        }
    }

    #[test]
    fn without_a_history_what_was_sent_before_counts_as_arrived() {
        let mut turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "q2", "a1", "user", 5.0),
        ];
        turns[1].sent = true;
        let body = send("next", "q2", vec![message("q3", "user", 9.0)]);
        let sent = write_back(&body, &turns, None, false).unwrap();
        assert_eq!(carried_ids(&sent), ["q2", "q3"]);
        assert_eq!(sent.body["parent_message_id"], "a1");
        turns[2].sent = true;
        assert_eq!(write_back(&body, &turns, None, false), None);

        // The history knows better.
        let mut history = short_tree();
        overlay_mapping(&mut history, &turns).unwrap();
        let sent = write_back(&body, &turns, Some(&history), false).unwrap();
        assert_eq!(carried_ids(&sent), ["q1", "a1", "q2", "q3"]);
    }

    #[test]
    fn a_question_that_is_asked_again_is_sent_however_often_it_was_tried() {
        let mut turn = [local(1, "q1", "s2", "user", 3.0)];
        turn[0].write_attempts = 3;
        let sent = write_back(&send("variant", "q1", vec![]), &turn, None, false).unwrap();
        assert_eq!(sent.carried, ["q1"]);
        assert_eq!(sent.body["action"], "next");
    }

    #[test]
    fn regenerating_a_server_answer_is_sent_as_it_is() {
        let turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        let mut history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s2", message("s3", "user", 8.0)),
                ("s3", message("s4", "assistant", 9.0)),
            ],
            "s4",
        );
        overlay_mapping(&mut history, &turn).unwrap();
        for question in ["s1", "s3"] {
            let body = send("variant", question, vec![]);
            assert_eq!(write_back(&body, &turn, Some(&history), false), None);
        }
    }

    #[test]
    fn a_question_replaces_every_branch_it_does_not_follow() {
        let turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "q2", "a1", "user", 5.0),
            local(4, "a2", "q2", "assistant", 6.0),
            local(5, "e1", "s2", "user", 7.0),
            local(6, "b1", "s1", "assistant", 8.0),
        ];
        let mut history = short_tree();
        overlay_mapping(&mut history, &turns).unwrap();
        let at = |parent, question| {
            let branches = branches_at(&turns, Some(&history), parent, question);
            (branches.kept.join(" "), branches.left.join(" "))
        };
        let expect = |kept: &str, left: &str| (kept.to_string(), left.to_string());
        assert_eq!(at("a1", "new"), expect("q1 a1", "q2 a2 e1 b1"));
        assert_eq!(at("s2", "e1"), expect("", "q1 a1 q2 a2 b1"));
        // Asked again: its other answers stay, whatever followed them too.
        assert_eq!(at("q1", "q1"), expect("q1", "e1 b1"));
        assert_eq!(at("q2", "q2"), expect("q1 a1 q2", "e1 b1"));
        assert_eq!(at("gone", "new"), expect("", ""));

        // Without the history a branch further up may be the way here.
        let branches = branches_at(&turns, None, "a1", "new");
        assert_eq!(branches.kept, ["q1", "a1"]);
        assert_eq!(branches.left, ["q2", "a2"]);
        let branches = branches_at(&turns, None, "s2", "new");
        assert_eq!(branches.kept, Vec::<String>::new());
        assert_eq!(branches.left, ["q1", "a1", "q2", "a2", "e1"]);
    }

    #[test]
    fn what_followed_an_unanswered_question_is_left_when_it_is_asked_again() {
        let turns = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "q2", "q1", "user", 5.0),
            local(3, "a2", "q2", "assistant", 6.0),
        ];
        let branches = branches_at(&turns, None, "q1", "q1");
        assert_eq!(branches.kept, ["q1"]);
        assert_eq!(branches.left, ["q2", "a2"]);
    }

    #[test]
    fn nothing_goes_between_a_question_and_its_answer() {
        // ChatGPT answers the question after all, and the follow-up was kept
        // here.
        let turn = [
            local(1, "q2", "s3", "user", 5.0),
            local(2, "a2", "q2", "assistant", 6.0),
        ];
        let mut history = page(vec![
            message("s2", "assistant", 2.0),
            message("s3", "user", 3.0),
            message("s4", "assistant", 8.0),
        ]);
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(page_ids(&history), ["s2", "s3", "s4"]);
    }

    #[test]
    fn a_message_knows_what_else_the_chat_had() {
        let history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s1", message("s3", "assistant", 3.0)),
                ("s3", message("s4", "user", 4.0)),
            ],
            "s4",
        );
        let sorted = |parent| {
            let mut ids = beside(&history, parent);
            ids.sort();
            ids
        };
        assert_eq!(sorted("s2"), ["s3", "s4"]);
        assert_eq!(sorted("s1"), ["s2", "s3", "s4"]);
        assert_eq!(sorted("s4"), ["s2"]);
        assert_eq!(beside(&json!({}), "s1"), Vec::<String>::new());
    }

    #[test]
    fn the_answer_to_a_question_is_the_one_shown() {
        let history = tree(
            vec![
                ("root", message("s1", "user", 1.0)),
                ("s1", message("s2", "assistant", 2.0)),
                ("s1", message("s3", "assistant", 3.0)),
                ("s3", message("s4", "user", 4.0)),
            ],
            "s4",
        );
        assert_eq!(ids(&answer_to(&history, "s1")), ["s3"]);
        assert_eq!(ids(&answer_to(&history, "s4")), Vec::<&str>::new());
        assert_eq!(ids(&answer_to(&history, "gone")), Vec::<&str>::new());
    }

    #[test]
    fn a_branch_gives_way_once_the_question_in_its_place_is_there() {
        let mut turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        for message in &mut turn {
            message.standing = Standing::ReplacedBy("e1".into());
        }
        // Asking it failed.
        let mut history = short_page();
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "q1", "a1"]);

        let mut with_edit = turn.to_vec();
        with_edit.push(local(3, "e1", "s2", "user", 5.0));
        let mut history = short_page();
        overlay_page(&mut history, &with_edit).unwrap();
        assert_eq!(page_ids(&history), ["s1", "s2", "e1"]);

        let on_server = page(vec![
            message("s2", "assistant", 2.0),
            message("e1", "user", 5.0),
        ]);
        let mut history = on_server.clone();
        overlay_page(&mut history, &turn).unwrap();
        assert_eq!(history, on_server);
    }

    #[test]
    fn a_replaced_branch_is_only_there_to_go_back_to() {
        let mut turn = [
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ];
        for message in &mut turn {
            message.standing = Standing::Replaced;
        }
        let mut history = short_page();
        let done = overlay_page(&mut history, &turn).unwrap();
        assert_eq!(done, Overlaid::default());
        assert_eq!(history, short_page());
        let mut history = short_tree();
        overlay_mapping(&mut history, &turn).unwrap();
        assert_eq!(tree_ids(&history), ["s1", "s2"]);
        assert_eq!(children(&history, "s2"), ["q1"]);
        assert_eq!(children(&history, "q1"), ["a1"]);
    }

    /// A chat on a server that stores what it is sent.
    struct Chat {
        server: Value,
        local: Vec<LocalMessage>,
    }

    impl Chat {
        fn new(local: Vec<LocalMessage>) -> Self {
            Self {
                server: short_tree(),
                local: knowing(std::iter::empty(), &local),
            }
        }

        fn keep(&mut self, id: &str, parent: &str, role: &str, time: f64) {
            let mut history = self.server.clone();
            super::overlay_mapping(&mut history, &self.local).unwrap();
            let sequence = self.local.iter().map(|m| m.sequence).max().unwrap_or(0) + 1;
            let mut message = local(sequence, id, parent, role, time);
            message.beside = beside(&history, parent);
            self.local.push(message);
        }

        fn drop_confirmed(&mut self, confirmed: &[String]) {
            self.local.retain(|m| !confirmed.contains(&m.id));
        }

        /// What Desktop shows after reading the history. Both forms must agree.
        fn shown(&mut self) -> Vec<String> {
            let server_path = path_to(&self.server, self.server["current_node"].as_str().unwrap());
            let mut as_page = page(server_path.unwrap());
            let mut as_tree = self.server.clone();
            let tree_done = super::overlay_mapping(&mut as_tree, &self.local).unwrap();
            let shown = tree_ids(&as_tree);
            match super::overlay_page(&mut as_page, &self.local) {
                Ok(page_done) => {
                    assert_eq!(page_ids(&as_page), shown);
                    assert_eq!(as_page["current_node"], as_tree["current_node"]);
                    assert_eq!(page_done.confirmed, tree_done.confirmed);
                }
                Err(error) => assert_eq!(error, OverlayError::AnchorNotOnPage),
            }
            self.drop_confirmed(&tree_done.confirmed);
            shown
        }

        fn note_branches(&mut self, body: &Value, history: &Value) {
            let parent = body["parent_message_id"].as_str().unwrap();
            let question = body["messages"][0]["id"].as_str().unwrap_or(parent);
            let branches = branches_at(&self.local, Some(history), parent, question);
            for message in &mut self.local {
                if branches.left.contains(&message.id) {
                    message.standing = Standing::Replaced;
                } else if branches.kept.contains(&message.id) {
                    message.standing = Standing::Current;
                }
            }
        }

        /// The pool answers a send.
        fn pool(&mut self, body: &Value, answer: &str, time: f64) {
            let mut history = self.server.clone();
            let done = super::overlay_mapping(&mut history, &self.local).unwrap();
            self.drop_confirmed(&done.confirmed);
            self.note_branches(body, &history);
            let parent = body["parent_message_id"].as_str().unwrap();
            let question = body["messages"][0]["id"].as_str().unwrap_or(parent);
            if question != parent {
                self.keep(question, parent, "user", time);
            }
            self.keep(answer, question, "assistant", time + 0.5);
        }

        /// ChatGPT takes a send, as the relay passes it on. It keeps the
        /// messages it is sent in order, except those in `losing`.
        fn official(&mut self, body: &Value, answer: &str, time: f64, losing: &[&str]) {
            let mut history = self.server.clone();
            let done = super::overlay_mapping(&mut history, &self.local).unwrap();
            self.drop_confirmed(&done.confirmed);
            let sent = write_back(body, &self.local, Some(&history), false);
            self.note_branches(body, &history);
            let body = sent.as_ref().map_or(body, |sent| &sent.body);
            if let Some(sent) = &sent {
                for message in &mut self.local {
                    message.write_attempts += u32::from(sent.carried.contains(&message.id));
                }
            }
            let mut parent = body["parent_message_id"].as_str().unwrap().to_string();
            for message in body["messages"].as_array().unwrap() {
                if !losing.contains(&message["id"].as_str().unwrap()) {
                    parent = self.store(&parent, message.clone());
                }
            }
            let answer = message(answer, "assistant", time);
            self.server["current_node"] = json!(self.store(&parent, answer));
        }

        fn store(&mut self, parent: &str, message: Value) -> String {
            let id = message["id"].as_str().unwrap().to_string();
            let mapping = self.server["mapping"].as_object_mut().unwrap();
            assert!(mapping.contains_key(parent), "unknown parent");
            let node = json!({"id": id, "parent": parent, "children": [], "message": message});
            assert!(mapping.insert(id.clone(), node).is_none(), "sent twice");
            add_child(mapping, parent, &id);
            id
        }
    }

    #[test]
    fn written_back_turns_arrive_in_order_and_need_no_overlay_after() {
        let mut chat = Chat::new(vec![
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "q2", "a1", "user", 5.0),
            local(4, "a2", "q2", "assistant", 6.0),
        ]);
        let before = ["s1", "s2", "q1", "a1", "q2", "a2"];
        assert_eq!(chat.shown(), before);
        let next = send("next", "a2", vec![message("q3", "user", 7.0)]);
        chat.official(&next, "a3", 8.0, &[]);

        let mut history = chat.server.clone();
        let done = overlay_mapping(&mut history, &chat.local).unwrap();
        assert!(!done.changed);
        assert_eq!(done.confirmed, ["q1", "a1", "q2", "a2"]);
        let after = ["s1", "s2", "q1", "a1", "q2", "a2", "q3", "a3"];
        assert_eq!(chat.shown(), after);
        assert!(chat.local.is_empty());
        assert_eq!(chat.shown(), after);
    }

    #[test]
    fn an_answer_the_server_did_not_keep_stays_in_its_place() {
        let mut chat = Chat::new(vec![
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ]);
        let next = send("next", "a1", vec![message("q2", "user", 7.0)]);
        chat.official(&next, "a2", 8.0, &["a1"]);
        let shown = ["s1", "s2", "q1", "a1", "q2", "a2"];
        assert_eq!(chat.shown(), shown);
        assert_eq!(chat.shown(), shown);
        assert_eq!(chat.local.len(), 1);
        assert_eq!(chat.local[0].write_attempts, 1);

        // The next send brings it once more.
        let next = send("next", "a2", vec![message("q3", "user", 9.0)]);
        chat.official(&next, "a3", 10.0, &[]);
        let shown = ["s1", "s2", "q1", "q2", "a2", "a1", "q3", "a3"];
        assert_eq!(chat.shown(), shown);
        assert!(chat.local.is_empty());
    }

    #[test]
    fn an_edited_local_question_does_not_come_back_once_the_edit_is_on_the_server() {
        let mut chat = Chat::new(vec![]);
        let ask = |parent, id, time| send("next", parent, vec![message(id, "user", time)]);
        chat.pool(&ask("s2", "q1", 3.0), "a1", 3.0);
        chat.pool(&ask("s2", "e1", 5.0), "a2", 5.0);
        assert_eq!(chat.shown(), ["s1", "s2", "e1", "a2"]);
        chat.official(&ask("a2", "q3", 7.0), "a3", 8.0, &[]);
        for _ in 0..2 {
            assert_eq!(chat.shown(), ["s1", "s2", "e1", "a2", "q3", "a3"]);
        }
        // The first question is still a branch to go back to.
        let mut history = chat.server.clone();
        overlay_mapping(&mut history, &chat.local).unwrap();
        assert_eq!(children(&history, "s2"), ["e1", "q1"]);
        assert_eq!(children(&history, "q1"), ["a1"]);

        // Going on from there makes it the current one, here and on the server.
        chat.pool(&ask("a1", "q4", 9.0), "a4", 9.0);
        assert_eq!(chat.shown(), ["s1", "s2", "q1", "a1", "q4", "a4"]);
        chat.official(&ask("a4", "q5", 11.0), "a5", 12.0, &[]);
        let shown = ["s1", "s2", "q1", "a1", "q4", "a4", "q5", "a5"];
        assert_eq!(chat.shown(), shown);
        assert!(chat.local.is_empty());
    }

    #[test]
    fn a_local_question_edited_on_chatgpt_does_not_come_back() {
        let mut chat = Chat::new(vec![]);
        let ask = |parent, id, time| send("next", parent, vec![message(id, "user", time)]);
        chat.pool(&ask("s2", "q1", 3.0), "a1", 3.0);
        chat.pool(&ask("a1", "q2", 5.0), "a2", 5.0);
        chat.official(&ask("s2", "e1", 7.0), "a3", 8.0, &[]);
        for _ in 0..2 {
            assert_eq!(chat.shown(), ["s1", "s2", "e1", "a3"]);
        }
        assert_eq!(chat.local.len(), 4);
    }

    #[test]
    fn going_back_to_an_earlier_local_branch_leaves_the_later_one_behind() {
        let mut chat = Chat::new(vec![]);
        let ask = |parent, id, time| send("next", parent, vec![message(id, "user", time)]);
        chat.pool(&ask("s2", "q1", 3.0), "a1", 3.0);
        chat.pool(&ask("s2", "e1", 5.0), "a2", 5.0);
        chat.official(&ask("a1", "q3", 7.0), "a3", 8.0, &[]);
        for _ in 0..2 {
            assert_eq!(chat.shown(), ["s1", "s2", "q1", "a1", "q3", "a3"]);
        }
        assert_eq!(chat.local.len(), 2);
    }

    #[test]
    fn turns_chatgpt_never_kept_stay_in_their_places() {
        // Some models are said to ignore the turns that are sent along.
        let mut chat = Chat::new(vec![]);
        let ask = |parent, id, time| send("next", parent, vec![message(id, "user", time)]);
        chat.pool(&ask("s2", "q1", 3.0), "a1", 3.0);
        chat.official(&ask("a1", "q2", 5.0), "a2", 6.0, &["q1", "a1"]);
        chat.pool(&ask("a2", "q3", 7.0), "a3", 7.0);
        chat.official(&ask("a3", "q4", 9.0), "a4", 10.0, &["q1", "a1", "q3", "a3"]);
        chat.pool(&ask("a4", "q5", 11.0), "a5", 11.0);
        let all = [
            "s1", "s2", "q1", "a1", "q2", "a2", "q3", "a3", "q4", "a4", "q5", "a5",
        ];
        assert_eq!(chat.shown(), all);
        assert_eq!(chat.local.len(), 6);
        assert!(chat.local.iter().all(|m| m.standing == Standing::Current));

        // An edit further up ends the chat there. Nothing is lost.
        chat.pool(&ask("a2", "e3", 13.0), "b3", 13.0);
        let edited = ["s1", "s2", "q1", "a1", "q2", "a2", "e3", "b3"];
        assert_eq!(chat.shown(), edited);
        assert_eq!(chat.local.len(), 8);

        // So does another answer to a question further up.
        chat.pool(&send("variant", "q1", vec![]), "b1", 15.0);
        assert_eq!(chat.shown(), ["s1", "s2", "q1", "b1"]);
        chat.pool(&ask("b1", "q6", 17.0), "a6", 17.0);
        assert_eq!(chat.shown(), ["s1", "s2", "q1", "b1", "q6", "a6"]);
        chat.official(&ask("a6", "q7", 19.0), "a7", 20.0, &[]);
        let shown = ["s1", "s2", "q1", "b1", "q6", "a6", "q7", "a7"];
        assert_eq!(chat.shown(), shown);
    }

    #[test]
    fn a_branch_newer_than_all_the_server_has_is_kept() {
        // The server kept the first question when it refused it.
        let mut chat = Chat::new(vec![
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
            local(3, "e1", "s2", "user", 5.0),
            local(4, "a2", "e1", "assistant", 6.0),
        ]);
        let question = message("q1", "user", 3.0);
        chat.server["current_node"] = json!(chat.store("s2", question));
        for _ in 0..2 {
            assert_eq!(chat.shown(), ["s1", "s2", "e1", "a2"]);
        }
        assert_eq!(chat.local.len(), 3);
    }

    #[test]
    fn chatgpts_new_answer_replaces_the_local_one_it_was_asked_instead_of() {
        let mut chat = Chat::new(vec![
            local(1, "q1", "s2", "user", 3.0),
            local(2, "a1", "q1", "assistant", 4.0),
        ]);
        chat.official(&send("variant", "q1", vec![]), "a2", 8.0, &[]);
        for _ in 0..2 {
            assert_eq!(chat.shown(), ["s1", "s2", "q1", "a2"]);
        }
        // It is still there to go back to, and to go on from.
        assert_eq!(chat.local.len(), 1);
        chat.keep("q3", "a1", "user", 9.0);
        chat.keep("a3", "q3", "assistant", 10.0);
        assert_eq!(chat.shown(), ["s1", "s2", "q1", "a1", "q3", "a3"]);
        let next = send("next", "a3", vec![message("q4", "user", 11.0)]);
        chat.official(&next, "a4", 12.0, &[]);
        let shown = ["s1", "s2", "q1", "a1", "q3", "a3", "q4", "a4"];
        assert_eq!(chat.shown(), shown);
        assert!(chat.local.is_empty());
    }

    #[test]
    fn quota_that_comes_and_goes_keeps_one_straight_chat() {
        let mut chat = Chat::new(vec![]);
        let mut expected = vec!["s1".to_string(), "s2".to_string()];
        for round in 0..4 {
            let time = 10.0 * f64::from(round + 1);
            let name = |kind: &str| format!("{kind}{round}");
            let last = expected.last().unwrap().clone();
            chat.keep(&name("lq"), &last, "user", time);
            chat.keep(&name("la"), &name("lq"), "assistant", time + 1.0);
            expected.extend([name("lq"), name("la")]);
            assert_eq!(chat.shown(), expected);
            let question = message(&name("oq"), "user", time + 2.0);
            let next = send("next", &name("la"), vec![question]);
            chat.official(&next, &name("oa"), time + 3.0, &[]);
            expected.extend([name("oq"), name("oa")]);
            assert_eq!(chat.shown(), expected);
            assert!(chat.local.is_empty());
        }
    }

    #[test]
    fn no_mix_of_broken_data_breaks_a_history() {
        // A fixed sequence, so a failure can be repeated.
        let mut state = 1u64;
        let mut pick = |from: usize| {
            state = state.wrapping_mul(6_364_136_223_846_793_005) + 1;
            (state >> 33) as usize % from
        };
        let names = ["s1", "s2", "s3", "l1", "l2", "l3", "l4", "root", "gone"];
        let roles = ["user", "assistant", "system"];
        for _ in 0..2_000 {
            let mut server = json!({"mapping": {}, "current_node": names[pick(9)]});
            for id in &names[..4 + pick(2)] {
                let mut text = message(id, roles[pick(3)], pick(9) as f64);
                if pick(4) == 0 {
                    text["create_time"] = Value::Null;
                }
                let parent = names[pick(9)];
                server["mapping"][*id] = json!({"id": id, "parent": parent, "message": text});
            }
            let mut turns = Vec::new();
            for id in &names[3..3 + pick(5)] {
                let (parent, role) = (names[pick(9)], roles[pick(3)]);
                let mut turn = local(pick(5) as u64, id, parent, role, pick(9) as f64);
                if pick(4) == 0 {
                    turn.state = LocalMessageState::Streaming;
                }
                turns.push(turn);
            }
            let messages = server["mapping"].as_object().unwrap().values();
            let list = page(messages.map(|node| node["message"].clone()).collect());
            let mut shown = list.clone();
            match overlay_page(&mut shown, &turns) {
                Ok(done) => {
                    assert_eq!(done.changed, shown != list);
                    let shown = page_ids(&shown);
                    let distinct: HashSet<_> = shown.iter().collect();
                    assert_eq!(distinct.len(), shown.len());
                }
                Err(_) => assert_eq!(shown, list),
            }

            let mut shown = server.clone();
            match overlay_mapping(&mut shown, &turns) {
                Ok(done) => {
                    assert_eq!(done.changed, shown != server);
                    for (id, node) in server["mapping"].as_object().unwrap() {
                        assert_eq!(shown["mapping"][id]["message"], node["message"]);
                    }
                    turns.retain(|turn| !done.confirmed.contains(&turn.id));
                }
                Err(_) => assert_eq!(shown, server),
            }

            let parent = names[pick(9)];
            let body = send(["next", "variant"][pick(2)], parent, vec![]);
            if let Some(sent) = write_back(&body, &turns, Some(&shown), false) {
                assert_eq!(carried_ids(&sent), sent.carried);
                let distinct: HashSet<_> = sent.carried.iter().collect();
                assert_eq!(distinct.len(), sent.carried.len());
                let anchor = sent.body["parent_message_id"].as_str().unwrap();
                assert!(!turns.iter().any(|turn| turn.id == anchor));
            }
        }
    }
}
