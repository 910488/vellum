//! Who sends one of Desktop's requests, as far as the login in it tells.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use axum::http::{header, HeaderMap};
use sha2::{Digest, Sha256};

use super::turns::ChatKey;
use super::types::SignedInAccount;

/// Logins change every few days, so this many are never in use at once.
const MOST_LOGINS: usize = 100;

/// The account Desktop is signed in to, and the key its chats are kept under.
/// A login only claims to be this account until ChatGPT has accepted it.
pub struct Caller {
    pub account: SignedInAccount,
    pub owner: String,
    login: [u8; 32],
}

impl Caller {
    pub fn of(headers: &HeaderMap) -> Option<Self> {
        let token = headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .split_once(' ')
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))?
            .1
            .trim();
        let identity = crate::chatgpt_identity_from_jwt(token)?;
        // One login can open several workspaces, each with its own chats.
        let workspace = headers
            .get("chatgpt-account-id")
            .and_then(|value| value.to_str().ok())
            .unwrap_or(&identity.workspace_id);
        let mut digest = Sha256::new();
        digest.update(b"vellum-chat-owner-v1\0");
        digest.update(identity.credential_id.as_bytes());
        digest.update(b"\0");
        digest.update(workspace.as_bytes());
        Some(Self {
            owner: hex::encode(digest.finalize()),
            account: SignedInAccount {
                credential_id: identity.credential_id,
                workspace_id: identity.workspace_id,
            },
            login: Sha256::digest(token).into(),
        })
    }

    pub fn key(&self, conversation_id: &str) -> ChatKey {
        ChatKey {
            owner: self.owner.clone(),
            conversation_id: conversation_id.to_string(),
        }
    }
}

/// The logins ChatGPT accepted. Any program on this computer can reach the
/// relay and make up a login, so nothing is answered from here for another one.
#[derive(Default)]
pub struct AcceptedLogins(Mutex<HashSet<[u8; 32]>>);

impl AcceptedLogins {
    pub fn add(&self, caller: &Caller) {
        let mut accepted = self.lock();
        if accepted.len() >= MOST_LOGINS {
            accepted.clear();
        }
        accepted.insert(caller.login);
    }

    pub fn has(&self, caller: &Caller) -> bool {
        self.lock().contains(&caller.login)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<[u8; 32]>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
