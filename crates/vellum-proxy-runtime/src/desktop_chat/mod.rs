//! Keeps Codex Desktop's ChatGPT chats going when the signed-in account is
//! out of quota.
//!
//! Chat history lives on ChatGPT's servers under the signed-in account, so a
//! chat cannot simply move to another account. Instead, while that account
//! has no quota left, a send is answered by another account of Vellum's pool
//! over the Codex responses endpoint, converted to the chat stream Desktop
//! expects, and kept here. Those turns are laid over the history Desktop
//! reads, and written into the real conversation with the next send the
//! signed-in account can take.
//!
//! Only chats that already exist on the server take part, plain ones and the
//! Work chats Desktop starts since it merged the two. Projects, custom GPTs,
//! temporary chats, brand-new chats and work on this computer pass through.
//!
//! [`relay`] makes the decisions, with [`caller`] to tell who asks, [`held`] to
//! judge ChatGPT's answers, and [`answer`], [`turns`] and [`quota`] to run an
//! answer and remember where things stand. The rest are conversions without
//! state.

pub mod answer;
pub mod caller;
pub mod files;
pub mod held;
pub mod limits;
pub mod model;
pub mod overlay;
pub mod prompt;
pub mod quota;
pub mod relay;
pub mod send;
pub mod stream;
pub mod turns;
pub mod types;
pub mod wording;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
