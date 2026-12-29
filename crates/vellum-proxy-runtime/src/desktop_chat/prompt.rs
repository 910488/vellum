//! Turns a chat's messages into Responses input for another account.

use serde_json::Value;

use super::files::FileSource;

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
    /// The new question carries a file this path cannot read (PDF, Office).
    UnsupportedFile { name: String },
    /// Nothing to answer.
    Empty,
}

/// `path` is the chat from its first message to the new question.
/// `max_tokens` bounds the result; the oldest messages go first.
pub async fn build_prompt(
    _path: &[Value],
    _files: &dyn FileSource,
    _max_tokens: u64,
) -> Result<Prompt, PromptError> {
    Err(PromptError::Empty)
}
