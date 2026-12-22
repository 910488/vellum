//! Desktop proxy entrypoint after the M11 strangler cutover.
//!
//! Production contains only the shared-runtime service adapter. The previous
//! Desktop provider pipeline (`proxy_legacy.rs`) was deleted with the Vellum
//! Canonical surface it implemented; only the pure protocol-replay helpers in
//! `proxy_replay.rs` survive it, and those have no provider dispatch path.

use std::net::SocketAddr;
use std::sync::Arc;

use tokio::sync::oneshot;

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use vellum_proxy_runtime::{BoundaryKey, InboundAccessPolicy, BOUNDARY_CREDENTIAL_ID};

#[path = "proxy_replay.rs"]
mod replay;

pub(crate) use replay::{
    replay_compaction_materialization, replay_grok_to_official_compaction,
    replay_official_canonical_compaction, replay_server_side_canonical_compaction,
    replay_websocket_shape, replay_zstd_rebuild,
};

pub async fn run_local_proxy(
    state: AppState,
    address: SocketAddr,
    shutdown: oneshot::Receiver<()>,
) -> AppResult<()> {
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|error| AppError::Message(format!("無法監聽本機代理 {address}：{error}")))?;
    let boundary_key = ensure_boundary_key(&state.data_root())?;
    serve_local_proxy(state, listener, boundary_key, shutdown).await
}

/// Load this install's proxy boundary key, generating one on first start.
///
/// The key is deliberately stable across restarts: it has to keep matching the
/// header Vellum wrote into the user's Codex config, and rotating it silently
/// would break a running Codex session with an authentication failure it has no
/// way to explain. It is stored through the same encrypted credential store as
/// every other secret, under a reserved ID.
pub fn ensure_boundary_key(data_root: &std::path::Path) -> AppResult<BoundaryKey> {
    if let Some(stored) = crate::credentials::load(data_root, BOUNDARY_CREDENTIAL_ID)? {
        match BoundaryKey::parse(&stored) {
            Ok(key) => return Ok(key),
            Err(error) => {
                // An unusable stored key authenticates nothing, so there is no
                // session to protect by keeping it. Replacing it is the only
                // way forward, and the Codex config is rewritten on this same
                // start, so the new key reaches Codex with it.
                log::warn!("[Proxy] 已儲存的 boundary key 無法使用，將重新產生：{error}");
            }
        }
    }
    let key = BoundaryKey::generate().map_err(AppError::Message)?;
    crate::credentials::save(data_root, BOUNDARY_CREDENTIAL_ID, key.expose_for_storage())?;
    Ok(key)
}

pub async fn serve_local_proxy(
    state: AppState,
    listener: tokio::net::TcpListener,
    boundary_key: BoundaryKey,
    shutdown: oneshot::Receiver<()>,
) -> AppResult<()> {
    let port = listener
        .local_addr()
        .map_err(|error| AppError::Message(format!("無法讀取本機代理埠：{error}")))?
        .port();
    let runtime_started = std::time::Instant::now();
    let runtime = Arc::new(
        crate::proxy_runtime_bridge::DesktopProxyRuntimeState::new(state.clone())
            .map_err(AppError::Message)?,
    );
    #[cfg(test)]
    eprintln!(
        "[serve] DesktopProxyRuntimeState::new {}ms",
        runtime_started.elapsed().as_millis()
    );
    let _ = runtime_started;
    state.install_proxy_runtime(runtime.proxy_runtime_handle());
    let access_policy =
        InboundAccessPolicy::authenticated(BOUNDARY_CREDENTIAL_ID, boundary_key, port);
    vellum_proxy_runtime::serve_proxy(runtime, listener, access_policy, shutdown)
        .await
        .map_err(AppError::Message)
}
