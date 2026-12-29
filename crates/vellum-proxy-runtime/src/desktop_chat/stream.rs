//! Converts a Responses event stream into the stream Desktop's chat reads.

use serde_json::Value;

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
}

impl AnswerStream {
    pub fn new(head: AnswerHead) -> Self {
        Self { head }
    }

    /// The events that open the answer, sent before the upstream says anything.
    pub fn open(&mut self) -> Vec<u8> {
        Vec::new()
    }

    /// Takes upstream bytes, split anywhere, and returns events to pass on.
    pub fn push(&mut self, _chunk: &[u8]) -> Vec<u8> {
        Vec::new()
    }

    /// Set once the upstream has said how the answer ends.
    pub fn end(&self) -> Option<&AnswerEnd> {
        None
    }

    /// The upstream closed or failed without saying how the answer ends.
    pub fn cut(&mut self, _reason: &str) {}

    /// The answer so far as a stored chat message. `stopped` marks one the
    /// user stopped, whatever the upstream said.
    pub fn message(&self, _stopped: bool) -> Value {
        serde_json::json!({ "id": self.head.answer_id })
    }

    /// The events that finish the answer, sent once it is stored.
    pub fn close(&mut self) -> Vec<u8> {
        Vec::new()
    }
}

/// A stream that shows `message` as the reason nothing was answered and lets
/// the user retry with the original question.
pub fn error_stream(_message: &str) -> Vec<u8> {
    Vec::new()
}
