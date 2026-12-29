//! What the chat fallback's modules share.

use async_trait::async_trait;
use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One message that exists only in Vellum until the server has it.
///
/// Messages rather than turns, because a chat is a tree: regenerating adds a
/// second answer under the same question, and an edit adds a second question
/// under the same parent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalMessage {
    pub id: String,
    /// The message this one follows: a server message or another local one.
    pub parent_id: String,
    pub conversation_id: String,
    /// Orders a conversation's messages; assigned by the store on first save.
    pub sequence: u64,
    /// The message in ChatGPT's own shape. A question is kept exactly as
    /// Desktop sent it, attachments included, so it can be written back.
    pub message: Value,
    pub state: LocalMessageState,
    /// How often the server took a send with this message in it without a
    /// later read showing it there.
    #[serde(default)]
    pub write_attempts: u32,
    /// It went out to the server at least once, so the server may have it even
    /// if it refused that send.
    #[serde(default)]
    pub sent: bool,
    #[serde(default)]
    pub standing: Standing,
    /// The messages the chat had beside the way to this one when it was made.
    /// They tell what came later. The times in the messages do not: they are
    /// from two clocks, the server's and this computer's.
    #[serde(default)]
    pub beside: Vec<String>,
}

/// Whether a message still belongs to the chat. If not, it stays a branch to
/// go back to.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    #[default]
    Current,
    /// The user asked this question in its place, as an edit does. It gives
    /// way once that question is in the chat, which a failed send may prevent.
    ReplacedBy(String),
    Replaced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalMessageState {
    /// A question, or an answer that ended normally.
    Complete,
    /// An answer still arriving.
    Streaming,
    /// An answer that was stopped or cut off; its text so far is kept.
    Interrupted,
}

/// Where local messages are kept. `owner` is the signed-in account, already
/// hashed; nothing is ever read across owners.
pub trait ChatTurnStore: Send + Sync {
    /// A conversation's messages in `sequence` order; empty when it has none.
    fn load(&self, owner: &str, conversation_id: &str) -> Result<Vec<LocalMessage>, String>;

    /// Adds the message, or replaces the one with the same id and keeps that
    /// one's `sequence`.
    fn save(&self, owner: &str, message: &LocalMessage) -> Result<(), String>;

    /// Removes messages the server now has.
    fn remove(&self, owner: &str, conversation_id: &str, ids: &[String]) -> Result<(), String>;

    /// Drops everything kept for a conversation the user deleted.
    fn forget_conversation(&self, owner: &str, conversation_id: &str) -> Result<(), String>;
}

/// The account Desktop is signed in to. Never logged.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SignedInAccount {
    /// The pool's key for this login (`chatgpt-<sha256>`).
    pub credential_id: String,
    pub workspace_id: String,
}

/// A question for another account of the pool.
pub struct PoolRequest {
    pub request_id: String,
    pub conversation_id: String,
    /// Never answered by this account.
    pub signed_in: SignedInAccount,
    /// The chat model Desktop named, such as `gpt-6-2-thinking` or `auto`.
    pub chat_model: String,
    pub thinking_effort: Option<String>,
    /// Responses input items, images inlined.
    pub input: Vec<Value>,
    /// Counts each image at a fixed cost instead of by its bytes.
    pub estimated_input_tokens: u64,
}

pub struct PoolAnswer {
    /// The Codex model that answers.
    pub model: String,
    /// The upstream's Responses event stream, byte for byte. Dropping it
    /// cancels the request.
    pub events: BoxStream<'static, Result<Vec<u8>, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolError {
    /// The feature cannot run: no pool, or no account besides the signed-in one.
    NoOtherAccount,
    /// Every other account is out of quota too, until this time if known.
    AllExhausted { resets_at_ms: Option<i64> },
    /// The request failed for another reason. The text is for the log.
    Failed(String),
}

/// What the relay needs from the application around it.
#[async_trait]
pub trait ChatFallbackHost: Send + Sync {
    /// Read on every request, so the switch works without a proxy restart.
    fn enabled(&self) -> bool;

    /// Whether some other account could take a question now. Answers from
    /// what is already known, without a network request.
    async fn has_other_account(&self, signed_in: &SignedInAccount) -> bool;

    async fn ask_pool(&self, request: PoolRequest) -> Result<PoolAnswer, PoolError>;

    fn store(&self) -> &dyn ChatTurnStore;
}
