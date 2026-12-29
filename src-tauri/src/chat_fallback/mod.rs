//! The application side of the chat fallback
//! ([`vellum_proxy_runtime::desktop_chat`]): its switch, its storage and its
//! way to the account pool.

mod host;
mod store;

pub use host::host;
pub use store::{ChatFallbackStore, FILE_NAME};

use serde::{Deserialize, Serialize};

/// Off unless the user turned it on: an answer from another account stays on
/// this computer until the signed-in account has quota again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFallbackSettings {
    #[serde(default)]
    pub enabled: bool,
}
