use std::sync::Arc;

use axum::Router;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::inbound::InboundAccessPolicy;
use crate::server::build_headless_router;
use crate::state::ProxyRuntimeState;

/// Serve until `shutdown` fires, then stop accepting immediately. When
/// `on_stop` is set it runs as soon as shutdown is observed so the caller
/// can cancel the current generation's in-flight work instead of waiting
/// for a drain timeout. The serve future is dropped rather than drained:
/// in-flight handlers are cancelled instead of waiting out upstream I/O.
pub async fn serve_proxy_with_router_until(
    listener: TcpListener,
    app: Router,
    shutdown: oneshot::Receiver<()>,
    on_stop: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
) -> Result<(), String> {
    let server = axum::serve(listener, app);
    tokio::select! {
        result = server => result.map_err(|error| format!("proxy serve failed: {error}")),
        _ = shutdown => {
            if let Some(on_stop) = on_stop {
                on_stop();
            }
            Ok(())
        }
    }
}

pub async fn serve_proxy<S>(
    state: Arc<S>,
    listener: TcpListener,
    access_policy: InboundAccessPolicy,
    shutdown: oneshot::Receiver<()>,
) -> Result<(), String>
where
    S: ProxyRuntimeState,
{
    let on_stop = {
        let runtime = state.proxy_runtime();
        Some(std::sync::Arc::new(move || {
            let _ = runtime.cancel_all_in_flight_for_stop();
        }) as std::sync::Arc<dyn Fn() + Send + Sync>)
    };
    let app = build_headless_router(state, access_policy);
    serve_proxy_with_router_until(listener, app, shutdown, on_stop).await
}
