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
//! Only ordinary chats that already exist on the server take part: Work chats,
//! projects, custom GPTs, temporary chats and brand-new chats pass through.
//!
//! The modules below are pure conversions; [`relay`] is the only one that
//! holds state and talks to the network.

pub mod files;
pub mod limits;
pub mod model;
pub mod overlay;
pub mod prompt;
pub mod relay;
pub mod send;
pub mod stream;
pub mod types;
