//! Reads Desktop's `POST /backend-api/f/conversation` body.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendAction {
    /// A new question (also an edited one).
    Next,
    /// Another answer to an existing question.
    Variant,
}

/// A send the fallback can answer. Anything else (Work chats, projects, custom
/// GPTs, temporary chats, new chats, steering) does not parse into one.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatSend {
    pub action: SendAction,
    pub conversation_id: String,
    /// For [`SendAction::Variant`], the question to answer again.
    pub parent_message_id: String,
    /// The request's messages as sent, hidden system ones included. Empty for
    /// a plain variant.
    pub messages: Vec<Value>,
    pub model: String,
    pub thinking_effort: Option<String>,
    /// The client reads delta encoding v1 (`supported_encodings`).
    pub delta_encoding: bool,
}

impl ChatSend {
    pub fn parse(_body: &Value) -> Option<Self> {
        None
    }

    /// The question: the last message a user wrote. `None` for a variant.
    pub fn question(&self) -> Option<&Value> {
        None
    }
}
