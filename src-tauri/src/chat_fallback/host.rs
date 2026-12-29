//! What the backend relay's chat fallback asks of Vellum.

use super::store::ChatFallbackStore;
use crate::state::AppState;
use async_trait::async_trait;
use std::sync::Arc;
use vellum_proxy_runtime::desktop_chat::types::{
    ChatFallbackHost, ChatTurnStore, PoolAnswer, PoolError, PoolRequest, SignedInAccount,
};

struct AppHost {
    state: AppState,
    store: Arc<ChatFallbackStore>,
}

pub fn host(state: AppState) -> Arc<dyn ChatFallbackHost> {
    Arc::new(AppHost {
        store: state.chat_fallback_store(),
        state,
    })
}

#[async_trait]
impl ChatFallbackHost for AppHost {
    fn enabled(&self) -> bool {
        self.state.chat_fallback_settings().enabled
    }

    async fn has_other_account(&self, signed_in: &SignedInAccount) -> bool {
        self.state
            .codex_oauth()
            .has_other_chat_account(&signed_in.credential_id)
            .await
    }

    async fn ask_pool(&self, request: PoolRequest) -> Result<PoolAnswer, PoolError> {
        // Looked up for each question: a restarted proxy brings a new runtime,
        // and stopping it takes the old one away.
        let Some(runtime) = self.state.proxy_runtime() else {
            return Err(PoolError::Failed("the proxy is not running".into()));
        };
        runtime.answer_chat(request).await
    }

    fn store(&self) -> &dyn ChatTurnStore {
        self.store.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_fallback::ChatFallbackSettings;
    use serde_json::json;
    use vellum_proxy_runtime::desktop_chat::types::{LocalMessage, LocalMessageState, Standing};

    fn question() -> PoolRequest {
        PoolRequest {
            request_id: "request-1".into(),
            conversation_id: "conversation-1".into(),
            signed_in: signed_in(),
            chat_model: "auto".into(),
            thinking_effort: None,
            input: Vec::new(),
            estimated_input_tokens: 1,
        }
    }

    fn signed_in() -> SignedInAccount {
        SignedInAccount {
            credential_id: "chatgpt-signed-in".into(),
            workspace_id: "workspace-1".into(),
        }
    }

    #[test]
    fn the_switch_is_read_on_every_request() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::with_test_fixtures(dir.path().to_path_buf());
        let host = host(state.clone());
        assert!(!host.enabled());
        for enabled in [true, false] {
            state
                .set_chat_fallback_settings(ChatFallbackSettings { enabled })
                .unwrap();
            assert_eq!(host.enabled(), enabled);
        }
    }

    #[tokio::test]
    async fn without_a_managed_account_there_is_nobody_else_to_ask() {
        let dir = tempfile::tempdir().unwrap();
        let host = host(AppState::with_test_fixtures(dir.path().to_path_buf()));
        assert!(!host.has_other_account(&signed_in()).await);
    }

    #[tokio::test]
    async fn questions_go_to_the_running_proxy_and_fail_once_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::with_test_fixtures(dir.path().to_path_buf());
        let host = host(state.clone());
        let stopped = PoolError::Failed("the proxy is not running".into());
        assert_eq!(host.ask_pool(question()).await.err(), Some(stopped.clone()));

        let bridge =
            crate::proxy_runtime_bridge::DesktopProxyRuntimeState::new(state.clone()).unwrap();
        state.install_proxy_runtime(bridge.proxy_runtime_handle());
        // Asked twice, because asking must leave the runtime where it is.
        for _ in 0..2 {
            let error = host.ask_pool(question()).await.err();
            assert!(error.is_some(), "no account is signed in here");
            assert_ne!(error, Some(stopped.clone()));
        }

        state.take_proxy_runtime();
        assert_eq!(host.ask_pool(question()).await.err(), Some(stopped));
    }

    #[test]
    fn a_restarted_proxy_finds_the_messages_kept_before() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::with_test_fixtures(dir.path().to_path_buf());
        let message = LocalMessage {
            id: "message-1".into(),
            parent_id: "server-1".into(),
            conversation_id: "conversation-1".into(),
            sequence: 0,
            message: json!({"id": "message-1"}),
            state: LocalMessageState::Complete,
            write_attempts: 0,
            sent: false,
            standing: Standing::Current,
            beside: Vec::new(),
        };
        host(state.clone()).store().save("owner", &message).unwrap();
        let kept = host(state).store().load("owner", "conversation-1").unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "message-1");
    }
}
