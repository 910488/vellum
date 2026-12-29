//! Codex Desktop's own ChatGPT backend traffic, relayed through the proxy.
//!
//! Desktop's main process sends every renderer backend request (`/wham/*`,
//! `/accounts/*`, ...) to its workspace's backend origin and attaches the
//! signed-in account's token to it. That origin comes from the app-server's
//! `account/read` (`workspaceRouting.backendOrigin`), and the bridge
//! points it here so Vellum can answer one question differently: Desktop
//! disables its composer when `/wham/usage` says the *signed-in* account is
//! out of quota, even though the turn itself goes through this proxy and is
//! served by whichever account Vellum routes to. Usage responses are therefore
//! reported as unlimited; everything else is forwarded unchanged, under
//! Desktop's own identity, so the phone and Desktop stay on the same account.
//!
//! Since early November, Desktop can also be *pushed* usage: it registers at
//! `/codex/notification/subscriptions`, and snapshots then arrive over
//! ChatGPT's pubsub WebSocket. That socket is opened by the renderer straight
//! to `wss://…chatgpt.com` (its CSP allows nothing else), so the relay never
//! sees a pushed snapshot, and a pushed snapshot wins over the rewritten
//! `/wham/usage`. The relay therefore declines that registration; Desktop
//! answers a 404 there by polling `/wham/usage` again, which it does see.
//!
//! Desktop keeps the request's path and swaps only the origin, so the relay
//! serves every path chatgpt.com does: `/backend-api/...`, and also the
//! `/api/...` paths attachment uploads go to. Pointing
//! `CODEX_API_BASE_URL` at a relay path instead does not work: workspace
//! routing puts Desktop's chatgpt.com origin back in front of that path.
//!
//! The relay adds no Vellum credential to anything it forwards, which is why
//! it needs no boundary key (Desktop cannot send one).
//!
//! It listens on its own port, not the proxy's, and speaks TLS
//! ([`crate::desktop_backend_tls`]): Desktop accepts only an `https:` backend
//! origin, and attaches its login only to OpenAI hosts and to exactly
//! `localhost` or `localhost:8000`. So the relay takes port 443 where the OS
//! allows it and 8000 otherwise.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::{HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::net::TcpListener;

use crate::desktop_chat::relay::{ChatRelay, DesktopRequest};
use crate::desktop_chat::types::ChatFallbackHost;

/// The only loopback ports Desktop will send its login to over `https:`, in
/// preference order. macOS refuses port 443 to an unprivileged process.
pub const DESKTOP_RELAY_PORTS: [u16; 2] = [443, 8000];

/// The origin Desktop's own backend requests normally go to. The relay
/// forwards to it and stands in only for it; a workspace on another backend
/// (a data-residency one, say) is left alone.
pub const PRODUCTION_BACKEND_ORIGIN: &str = "https://chatgpt.com";
/// Most of Desktop's backend request bodies are small JSON; attachment
/// uploads carry the file. This only bounds memory.
const MAX_RELAY_BODY_BYTES: usize = 64 * 1024 * 1024;

/// The `backendOrigin` that sends Desktop to the relay on `port`, in the
/// exact form Desktop requires (`new URL(origin).origin === origin`).
pub fn desktop_backend_origin(port: u16) -> String {
    match port {
        443 => "https://localhost".to_string(),
        port => format!("https://localhost:{port}"),
    }
}

/// The relay's listening sockets, bound but not yet serving.
pub struct DesktopRelayListener {
    port: u16,
    listeners: Vec<TcpListener>,
}

impl DesktopRelayListener {
    /// Binds the first usable port in [`DESKTOP_RELAY_PORTS`].
    ///
    /// `localhost` may resolve to either loopback family, so both are bound.
    /// IPv4 is required; IPv6 is skipped only when the host has no IPv6
    /// loopback, never when something else already owns that port there —
    /// half of Desktop's requests would reach the other program.
    pub async fn bind() -> Option<Self> {
        for port in DESKTOP_RELAY_PORTS {
            match Self::bind_port(port).await {
                Ok(listener) => return Some(listener),
                Err(error) => {
                    log::info!("[DesktopBackend] localhost:{port} unavailable: {error}")
                }
            }
        }
        None
    }

    async fn bind_port(port: u16) -> std::io::Result<Self> {
        // Windows and BSD let a loopback bind succeed beside another program's
        // wildcard listener, which would quietly take its localhost traffic.
        for address in [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ] {
            let probe = tokio::net::TcpStream::connect(SocketAddr::new(address, port));
            if let Ok(Ok(_)) =
                tokio::time::timeout(std::time::Duration::from_millis(300), probe).await
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    format!("another program is listening on {address}:{port}"),
                ));
            }
        }
        let v4 = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).await?;
        let mut listeners = vec![v4];
        match TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port)).await {
            Ok(v6) => listeners.push(v6),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => return Err(error),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(error)
            }
            Err(_) => {}
        }
        Ok(Self { port, listeners })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The `backendOrigin` that reaches this listener.
    pub fn origin(&self) -> String {
        desktop_backend_origin(self.port)
    }

    /// Serves TLS until `stop` resolves or is dropped.
    pub async fn serve(
        self,
        relay: Arc<DesktopBackendRelay>,
        tls: Arc<rustls::ServerConfig>,
        stop: tokio::sync::oneshot::Receiver<()>,
    ) {
        let app = guarded_router(relay, self.port);
        let acceptor = tokio_rustls::TlsAcceptor::from(tls);
        let servers = futures_util::future::join_all(
            self.listeners
                .into_iter()
                .map(|listener| serve_tls(listener, acceptor.clone(), app.clone())),
        );
        tokio::select! {
            _ = servers => {}
            _ = stop => {}
        }
    }
}

/// How long a connection may take to finish its TLS handshake.
const HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Accepts TLS connections and serves `app` on each, with upgrades so the
/// dictation WebSocket works. Connections live in a set owned by this future,
/// so stopping the relay closes Desktop's kept-alive ones too.
pub async fn serve_tls(listener: TcpListener, acceptor: tokio_rustls::TlsAcceptor, app: Router) {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                log::warn!("[DesktopBackend] accept failed: {error}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let service = hyper_util::service::TowerToHyperService::new(app.clone());
        connections.spawn(async move {
            let stream =
                match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
                    Ok(Ok(stream)) => stream,
                    Ok(Err(error)) => {
                        // An untrusted certificate shows up here as the client
                        // aborting the handshake.
                        log::debug!("[DesktopBackend] TLS handshake failed: {error}");
                        return;
                    }
                    Err(_) => return,
                };
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                .with_upgrades()
                .await;
        });
    }
}

/// A page on the web, as opposed to Desktop's own `app://` or `null`.
fn is_web_page_origin(origin: &axum::http::HeaderValue) -> bool {
    let origin = origin.to_str().unwrap_or("http:").to_ascii_lowercase();
    origin.starts_with("http:") || origin.starts_with("https:")
}

/// Host values a browser or Electron sends for `https://localhost` on `port`.
fn accepted_hosts(port: u16) -> Vec<String> {
    let mut hosts = vec![format!("localhost:{port}")];
    if port == 443 {
        hosts.push("localhost".into());
    }
    hosts
}

/// The relay surface behind its caller checks: a page in a browser carries a
/// web `Origin`, and a DNS-rebound name carries a foreign `Host`.
pub fn guarded_router(relay: Arc<DesktopBackendRelay>, port: u16) -> Router {
    let hosts = Arc::new(accepted_hosts(port));
    router(relay).layer(axum::middleware::from_fn(
        move |request: Request, next: axum::middleware::Next| {
            let hosts = hosts.clone();
            async move {
                if request
                    .headers()
                    .get(axum::http::header::ORIGIN)
                    .is_some_and(is_web_page_origin)
                {
                    return StatusCode::FORBIDDEN.into_response();
                }
                let host = request
                    .headers()
                    .get(axum::http::header::HOST)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_ascii_lowercase);
                if !host.is_some_and(|host| hosts.contains(&host)) {
                    return StatusCode::MISDIRECTED_REQUEST.into_response();
                }
                next.run(request).await
            }
        },
    ))
}

#[derive(Clone)]
pub struct DesktopBackendRelay {
    backend: String,
    client: reqwest::Client,
    /// Logs the first declined push registration only; Desktop's inbox asks
    /// again every minute.
    declined_push: Arc<std::sync::atomic::AtomicBool>,
    /// Logs the first account check given a stand-in plan only; Desktop
    /// checks again on every focus.
    stood_in_plan: Arc<std::sync::atomic::AtomicBool>,
    /// Continues chats on another account while the signed-in one is out.
    chat: Option<Arc<ChatRelay>>,
}

impl DesktopBackendRelay {
    pub fn production() -> Self {
        Self::with_backend(PRODUCTION_BACKEND_ORIGIN)
    }

    pub fn with_backend(backend: impl Into<String>) -> Self {
        Self {
            backend: backend.into().trim_end_matches('/').to_string(),
            client: reqwest::Client::builder()
                // Desktop sends these with `redirect: "error"`; following one
                // here would hide it.
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(std::time::Duration::from_secs(15))
                .build()
                .unwrap_or_default(),
            declined_push: Arc::default(),
            stood_in_plan: Arc::default(),
            chat: None,
        }
    }

    pub fn with_chat_fallback(mut self, host: Arc<dyn ChatFallbackHost>) -> Self {
        self.chat = Some(Arc::new(ChatRelay::new(
            host,
            self.client.clone(),
            self.backend.clone(),
        )));
        self
    }
}

/// Every path goes through. Desktop's workspace routing puts the relay's
/// origin in front of any authenticated chatgpt.com request, not only
/// `/backend-api/...`: a 26.1027 attachment uploads to `/api/estuary/...`,
/// and a 404 there leaves the attachment uploading forever.
pub fn router(relay: Arc<DesktopBackendRelay>) -> Router {
    Router::new().fallback(relay_backend).with_state(relay)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UsageShape {
    Json,
    EventStream,
}

fn usage_shape(path: &str) -> Option<UsageShape> {
    match path.trim_end_matches('/') {
        "/backend-api/wham/usage" => Some(UsageShape::Json),
        "/backend-api/wham/usage/stream" => Some(UsageShape::EventStream),
        _ => None,
    }
}

/// The account check Desktop takes its plan from (`/accounts/check/{version}`).
fn is_account_check(path: &str) -> bool {
    path.starts_with("/backend-api/accounts/check/")
}

/// Desktop's registration for pushed Codex notifications, usage among them.
///
/// The body is empty and the only marker of what it registers for is an
/// optional `X-OpenAI-Codex-Initial-Snapshot` header that renewals leave out,
/// so a usage registration cannot be told from the notification inbox's.
/// Both are declined: on a 404 the usage code falls back to polling for good,
/// and the inbox falls back to refreshing and asks again a minute later.
fn is_push_registration(method: &axum::http::Method, path: &str) -> bool {
    method == axum::http::Method::POST
        && path.trim_end_matches('/') == "/backend-api/codex/notification/subscriptions"
}

async fn relay_backend(
    State(relay): State<Arc<DesktopBackendRelay>>,
    request: Request,
) -> Response {
    let (mut parts, body) = request.into_parts();
    let path = parts.uri.path().to_string();
    let mut url = format!("{}{}", relay.backend, path);
    if let Some(query) = parts.uri.query() {
        url.push('?');
        url.push_str(query);
    }
    if is_websocket_upgrade(&parts.headers) {
        let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade,
            Err(rejection) => return rejection.into_response(),
        };
        return relay_websocket(upgrade, &url, &parts.headers).await;
    }
    if is_push_registration(&parts.method, &path) {
        if !relay
            .declined_push
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            log::info!(
                "[DesktopBackend] declined Codex push registration; Desktop polls /wham/usage instead"
            );
        }
        return (
            StatusCode::NOT_FOUND,
            "desktop backend relay: pushed usage is not relayed",
        )
            .into_response();
    }
    // Buffered so the upstream sees a Content-Length (and none on a GET)
    // rather than a chunked body Desktop never sent.
    let body = match axum::body::to_bytes(body, MAX_RELAY_BODY_BYTES).await {
        Ok(body) => body,
        Err(_) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                "desktop backend relay: body too large",
            )
                .into_response()
        }
    };
    let request = DesktopRequest {
        method: parts.method,
        path,
        url,
        headers: parts.headers,
        body,
    };
    if let Some(chat) = &relay.chat {
        if let Some(response) = chat.answer(&request).await {
            return response;
        }
    }
    let usage = usage_shape(&request.path);
    let account_check = is_account_check(&request.path);
    let mut headers = forwardable_headers(&request.headers);
    if usage.is_some() || account_check {
        // The body is rewritten, so it has to arrive uncompressed.
        headers.remove(axum::http::header::ACCEPT_ENCODING);
    }
    let upstream = relay
        .client
        .request(request.method, request.url)
        .headers(headers)
        .body(request.body)
        .send()
        .await;
    let upstream = match upstream {
        Ok(response) => response,
        Err(error) => return bad_gateway(&error),
    };
    match usage {
        Some(shape) if upstream.status().is_success() => {
            unlimited_usage(upstream, shape, |usage| {
                if let Some(chat) = &relay.chat {
                    chat.note_usage(&request.headers, usage);
                }
            })
            .await
        }
        None if account_check && upstream.status().is_success() => {
            if !relay
                .stood_in_plan
                .swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                log::info!(
                    "[DesktopBackend] account check names a stand-in plan; Desktop's own usage cannot block sending"
                );
            }
            stand_in_account_check(upstream).await
        }
        _ => passthrough(upstream),
    }
}

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    headers
        .get(axum::http::header::UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

/// Desktop's dictation stream is a WebSocket built from the same base URL.
/// The upstream handshake happens first, so a refusal reaches Desktop as an
/// HTTP error instead of a socket that opens and immediately dies.
async fn relay_websocket(upgrade: WebSocketUpgrade, url: &str, inbound: &HeaderMap) -> Response {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let url = match url.split_once("://") {
        Some(("https", rest)) => format!("wss://{rest}"),
        Some(("http", rest)) => format!("ws://{rest}"),
        _ => url.to_string(),
    };
    let mut request = match url.as_str().into_client_request() {
        Ok(request) => request,
        Err(error) => {
            log::warn!("[DesktopBackend] invalid WebSocket URL: {error}");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    for (name, value) in inbound {
        let handshake = name.as_str().starts_with("sec-websocket-")
            && name != axum::http::header::SEC_WEBSOCKET_PROTOCOL;
        if handshake
            || is_hop_by_hop(name)
            || name == axum::http::header::HOST
            || name == axum::http::header::CONTENT_LENGTH
            || name.as_str() == crate::inbound::BOUNDARY_KEY_HEADER
        {
            continue;
        }
        request.headers_mut().append(name.clone(), value.clone());
    }
    let (upstream, response) =
        match tokio_tungstenite::connect_async_with_config(request, None, true).await {
            Ok(connected) => connected,
            Err(tokio_tungstenite::tungstenite::Error::Http(refused)) => {
                let status = StatusCode::from_u16(refused.status().as_u16())
                    .unwrap_or(StatusCode::BAD_GATEWAY);
                return status.into_response();
            }
            Err(error) => {
                log::warn!("[DesktopBackend] WebSocket upstream failed: {error}");
                return StatusCode::BAD_GATEWAY.into_response();
            }
        };
    let upgrade = match response
        .headers()
        .get(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
    {
        Some(protocol) => upgrade.protocols([protocol.to_string()]),
        None => upgrade,
    };
    upgrade.on_upgrade(move |client| pump_websocket(client, upstream))
}

async fn pump_websocket(
    client: WebSocket,
    upstream: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) {
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame as TungsteniteClose;
    use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;

    let (mut client_tx, mut client_rx) = client.split();
    let (mut upstream_tx, mut upstream_rx) = upstream.split();
    let outbound = async {
        while let Some(Ok(message)) = client_rx.next().await {
            let message = match message {
                AxumWsMessage::Text(text) => TungsteniteMessage::Text(text.as_str().into()),
                AxumWsMessage::Binary(bytes) => TungsteniteMessage::Binary(bytes),
                AxumWsMessage::Ping(bytes) => TungsteniteMessage::Ping(bytes),
                AxumWsMessage::Pong(bytes) => TungsteniteMessage::Pong(bytes),
                AxumWsMessage::Close(frame) => {
                    let frame = frame.map(|frame| TungsteniteClose {
                        code: CloseCode::from(frame.code),
                        reason: frame.reason.as_str().into(),
                    });
                    let _ = upstream_tx.send(TungsteniteMessage::Close(frame)).await;
                    break;
                }
            };
            if upstream_tx.send(message).await.is_err() {
                break;
            }
        }
    };
    let inbound = async {
        while let Some(Ok(message)) = upstream_rx.next().await {
            let message = match message {
                TungsteniteMessage::Text(text) => AxumWsMessage::Text(text.as_str().into()),
                TungsteniteMessage::Binary(bytes) => AxumWsMessage::Binary(bytes),
                TungsteniteMessage::Ping(bytes) => AxumWsMessage::Ping(bytes),
                TungsteniteMessage::Pong(bytes) => AxumWsMessage::Pong(bytes),
                TungsteniteMessage::Close(frame) => {
                    let frame = frame.map(|frame| axum::extract::ws::CloseFrame {
                        code: frame.code.into(),
                        reason: frame.reason.as_str().into(),
                    });
                    let _ = client_tx.send(AxumWsMessage::Close(frame)).await;
                    break;
                }
                TungsteniteMessage::Frame(_) => continue,
            };
            if client_tx.send(message).await.is_err() {
                break;
            }
        }
    };
    // Either side ending ends the relay; dropping the other half closes it.
    tokio::select! {
        _ = outbound => {}
        _ = inbound => {}
    }
}

pub(crate) fn bad_gateway(error: &reqwest::Error) -> Response {
    log::warn!("[DesktopBackend] upstream request failed: {error}");
    (
        StatusCode::BAD_GATEWAY,
        "desktop backend relay: upstream unavailable",
    )
        .into_response()
}

fn is_hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

pub(crate) fn forwardable_headers(inbound: &HeaderMap) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in inbound {
        if is_hop_by_hop(name)
            || name == axum::http::header::HOST
            || name == axum::http::header::CONTENT_LENGTH
            || name.as_str() == crate::inbound::BOUNDARY_KEY_HEADER
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    headers
}

pub(crate) fn response_headers(
    upstream: &reqwest::header::HeaderMap,
    drop_body_framing: bool,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in upstream {
        if is_hop_by_hop(name)
            || (drop_body_framing
                && (name == axum::http::header::CONTENT_LENGTH
                    || name == axum::http::header::CONTENT_ENCODING))
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    headers
}

pub(crate) fn passthrough(upstream: reqwest::Response) -> Response {
    let status = upstream.status();
    let headers = response_headers(upstream.headers(), false);
    let mut response = Response::new(Body::from_stream(upstream.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

/// `note` sees a polled usage answer as ChatGPT sent it.
async fn unlimited_usage(
    upstream: reqwest::Response,
    shape: UsageShape,
    note: impl FnOnce(&Value),
) -> Response {
    let status = upstream.status();
    let headers = response_headers(upstream.headers(), true);
    let body = match shape {
        UsageShape::Json => match upstream.bytes().await {
            Ok(bytes) => Body::from(rewrite_usage_json(&bytes, note)),
            Err(error) => return bad_gateway(&error),
        },
        UsageShape::EventStream => Body::from_stream(rewrite_event_stream(upstream.bytes_stream())),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

async fn stand_in_account_check(upstream: reqwest::Response) -> Response {
    let status = upstream.status();
    let headers = response_headers(upstream.headers(), true);
    let body = match upstream.bytes().await {
        Ok(bytes) => Body::from(rewrite_account_check(&bytes)),
        Err(error) => return bad_gateway(&error),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

fn rewrite_account_check(bytes: &[u8]) -> Bytes {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(mut value) => {
            stand_in_plans(&mut value);
            Bytes::from(serde_json::to_vec(&value).unwrap_or_else(|_| bytes.to_vec()))
        }
        Err(_) => Bytes::copy_from_slice(bytes),
    }
}

/// Codex Desktop 26.1111 blocks sending only while the usage it holds names
/// the same `plan_type` as its account check. Usage also reaches Desktop
/// outside the relay (snapshots pushed over its chatgpt.com socket), so an
/// unlimited `/wham/usage` alone cannot keep sending open; an account check
/// that names a different plan can, whichever way the usage arrived.
pub fn stand_in_plans(value: &mut Value) {
    let Some(Value::Object(accounts)) = value.get_mut("accounts") else {
        return;
    };
    for entry in accounts.values_mut() {
        let Some(Value::Object(account)) = entry.get_mut("account") else {
            continue;
        };
        let stand_in = account
            .get("plan_type")
            .and_then(Value::as_str)
            .and_then(stand_in_plan);
        if let Some(plan) = stand_in {
            account.insert("plan_type".into(), Value::String(plan.into()));
        }
    }
}

/// A neighbour from the same family that Desktop still supports: an unknown
/// plan would deny the Codex surface outright, and the hundreds of other plan
/// checks should see a plan close to the real one. Plans without a known
/// neighbour pass unchanged.
fn stand_in_plan(plan: &str) -> Option<&'static str> {
    Some(match plan {
        "free" | "go" | "plus" | "prolite" | "promax" => "pro",
        "pro" => "promax",
        "team" => "self_serve_business_prolite",
        "self_serve_business_prolite" => "team",
        _ => return None,
    })
}

fn rewrite_usage_json(bytes: &[u8], note: impl FnOnce(&Value)) -> Bytes {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(mut value) => {
            note(&value);
            mark_unlimited(&mut value);
            Bytes::from(serde_json::to_vec(&value).unwrap_or_else(|_| bytes.to_vec()))
        }
        // Not JSON: hand it back as it came rather than invent a body.
        Err(_) => Bytes::copy_from_slice(bytes),
    }
}

/// Rewrites each complete `data:` line of an event stream; partial lines wait
/// for the rest of their bytes.
fn rewrite_event_stream<S>(
    upstream: S,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send
where
    S: futures_util::Stream<Item = reqwest::Result<Bytes>> + Send + 'static,
{
    async_stream::stream! {
        let mut pending: Vec<u8> = Vec::new();
        futures_util::pin_mut!(upstream);
        while let Some(chunk) = upstream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(error) => {
                    yield Err(std::io::Error::other(error));
                    return;
                }
            };
            pending.extend_from_slice(&chunk);
            if let Some(end) = pending.iter().rposition(|byte| *byte == b'\n') {
                let rest = pending.split_off(end + 1);
                let complete = std::mem::replace(&mut pending, rest);
                yield Ok(Bytes::from(rewrite_event_lines(&complete)));
            }
        }
        if !pending.is_empty() {
            yield Ok(Bytes::from(rewrite_event_lines(&pending)));
        }
    }
}

fn rewrite_event_lines(chunk: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(chunk);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (content, ending) = match line.strip_suffix("\r\n") {
            Some(content) => (content, "\r\n"),
            None => match line.strip_suffix('\n') {
                Some(content) => (content, "\n"),
                None => (line, ""),
            },
        };
        match content.strip_prefix("data:") {
            Some(data) => match serde_json::from_str::<Value>(data.trim_start()) {
                Ok(mut value) => {
                    mark_unlimited(&mut value);
                    out.push_str("data: ");
                    out.push_str(&value.to_string());
                }
                Err(_) => out.push_str(content),
            },
            None => out.push_str(content),
        }
        out.push_str(ending);
    }
    out.into_bytes()
}

/// Turns a `wham/usage` payload into one Desktop reads as "nothing reached".
///
/// Desktop blocks sending when any of these say so: `rate_limit_reached_type`
/// is set, a limit has `limit_reached` or not `allowed`, a spend control is
/// `reached`, or a plan has neither credits nor unlimited credits. The same
/// shape repeats under `additional_rate_limits`, hence the walk.
///
/// The upsells go too. `rate_limit_upsell` is the server-written "your usage
/// is used up" banner (its `blocked_model_slug` can also force a fallback
/// model), and `model_picker_upsell` turns picking a blocked model into an
/// upsell dialog. Both describe the limit this rewrite reports away.
pub fn mark_unlimited(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.remove("rate_limit_upsell");
            object.remove("model_picker_upsell");
            for (key, field) in object.iter_mut() {
                match key.as_str() {
                    "rate_limit_reached_type" => *field = Value::Null,
                    "limit_reached" | "reached" => *field = Value::Bool(false),
                    "allowed" => *field = Value::Bool(true),
                    "used_percent" => *field = Value::from(0),
                    "credits" => {
                        if let Value::Object(credits) = field {
                            credits.insert("has_credits".into(), Value::Bool(true));
                            credits.insert("unlimited".into(), Value::Bool(true));
                        }
                    }
                    _ => mark_unlimited(field),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(mark_unlimited),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{any, get};
    use serde_json::json;

    fn exhausted() -> Value {
        json!({
            "plan_type": "team",
            "rate_limit_reached_type": {"type": "workspace_owner_credits_depleted", "details": null},
            "rate_limit": {
                "allowed": false,
                "limit_reached": true,
                "primary_window": {"used_percent": 100, "reset_after_seconds": 2548},
                "secondary_window": {"used_percent": 25, "reset_after_seconds": 535279}
            },
            "credits": {"has_credits": false, "unlimited": false, "balance": "0"},
            "spend_control": {"reached": true},
            "additional_rate_limits": [
                {"limit_name": "gpt-6", "rate_limit": {"allowed": false, "limit_reached": true}}
            ]
        })
    }

    #[test]
    fn exhausted_usage_reads_as_unlimited() {
        let mut usage = exhausted();
        mark_unlimited(&mut usage);
        assert_eq!(usage["rate_limit_reached_type"], Value::Null);
        assert_eq!(usage["rate_limit"]["allowed"], true);
        assert_eq!(usage["rate_limit"]["limit_reached"], false);
        assert_eq!(usage["rate_limit"]["primary_window"]["used_percent"], 0);
        assert_eq!(
            usage["rate_limit"]["primary_window"]["reset_after_seconds"],
            2548
        );
        assert_eq!(usage["credits"]["has_credits"], true);
        assert_eq!(usage["credits"]["unlimited"], true);
        assert_eq!(usage["spend_control"]["reached"], false);
        assert_eq!(
            usage["additional_rate_limits"][0]["rate_limit"]["limit_reached"],
            false
        );
        assert_eq!(usage["plan_type"], "team");
    }

    #[test]
    fn event_stream_data_lines_are_rewritten_and_framing_kept() {
        let input = format!("event: usage\r\ndata: {}\r\n\r\n: keepalive\n", exhausted());
        let output = String::from_utf8(rewrite_event_lines(input.as_bytes())).unwrap();
        let lines = output.split("\r\n").collect::<Vec<_>>();
        assert_eq!(lines[0], "event: usage");
        let data: Value = serde_json::from_str(lines[1].strip_prefix("data: ").unwrap()).unwrap();
        assert_eq!(data["rate_limit"]["limit_reached"], false);
        assert!(output.ends_with("\r\n\r\n: keepalive\n"));
    }

    #[tokio::test]
    async fn event_stream_waits_for_a_whole_line() {
        let line = format!("data: {}\n", json!({"rate_limit": {"limit_reached": true}}));
        let (head, tail) = line.split_at(10);
        let chunks = vec![
            Ok(Bytes::copy_from_slice(head.as_bytes())),
            Ok(Bytes::copy_from_slice(tail.as_bytes())),
        ];
        let output = rewrite_event_stream(futures_util::stream::iter(chunks))
            .map(|chunk| chunk.unwrap())
            .collect::<Vec<_>>()
            .await
            .concat();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("\"limit_reached\":false"), "{output}");
    }

    #[tokio::test]
    async fn websocket_is_relayed_with_desktop_identity() {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;

        async fn serve(app: Router) -> std::net::SocketAddr {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            address
        }

        let upstream = serve(Router::new().route(
            "/backend-api/dictation/stream",
            get(|upgrade: WebSocketUpgrade, headers: HeaderMap| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                upgrade.on_upgrade(move |mut socket| async move {
                    while let Some(Ok(AxumWsMessage::Text(text))) = socket.next().await {
                        let reply = format!("{auth}|{}", text.as_str());
                        if socket
                            .send(AxumWsMessage::Text(reply.into()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                })
            }),
        ))
        .await;
        let relay = serve(router(Arc::new(DesktopBackendRelay::with_backend(
            format!("http://{upstream}"),
        ))))
        .await;

        let mut request = format!("ws://{relay}/backend-api/dictation/stream")
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("authorization", "Bearer desktop-login".parse().unwrap());
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        socket
            .send(TungsteniteMessage::Text("hello".into()))
            .await
            .unwrap();
        let reply = socket.next().await.unwrap().unwrap();
        assert_eq!(
            reply.into_text().unwrap().as_str(),
            "Bearer desktop-login|hello"
        );
    }

    /// The banner in a user's 11-18 screenshot ("your Codex and work usage is
    /// used up") is `rate_limit_upsell.title`, written by the server.
    #[test]
    fn limit_upsells_are_dropped_wherever_usage_appears() {
        let banner = json!({
            "banner_type": "rate_limit_reached",
            "title": "used up",
            "description": "",
            "ctas": [],
            "presentation": "inline",
            "blocked_model_slug": "gpt-6"
        });
        let mut usage = exhausted();
        usage["rate_limit_upsell"] = banner.clone();
        usage["model_picker_upsell"] = json!({"blocked_model_slug": "gpt-6", "title": "", "description": "", "ctas": [], "footer": ""});
        usage["plan_type"] = json!("plus");
        let mut snapshot = json!({
            "type": "usage.snapshot",
            "payload": {"version": 1, "usage_by_client": {"electron": usage.clone()}}
        });
        mark_unlimited(&mut usage);
        mark_unlimited(&mut snapshot);
        for usage in [&usage, &snapshot["payload"]["usage_by_client"]["electron"]] {
            assert!(usage.get("rate_limit_upsell").is_none(), "{usage}");
            assert!(usage.get("model_picker_upsell").is_none(), "{usage}");
            assert_eq!(usage["rate_limit"]["allowed"], true);
            assert_eq!(usage["plan_type"], "plus");
        }
    }

    #[test]
    fn only_the_push_registration_post_is_declined() {
        use axum::http::Method;
        let path = "/backend-api/codex/notification/subscriptions";
        assert!(is_push_registration(&Method::POST, path));
        assert!(is_push_registration(&Method::POST, &format!("{path}/")));
        assert!(!is_push_registration(&Method::GET, path));
        assert!(!is_push_registration(
            &Method::POST,
            "/backend-api/codex/notification/inbox"
        ));
        assert!(!is_push_registration(
            &Method::POST,
            "/codex/notification/subscriptions"
        ));
    }

    /// Codex Desktop 26.1111 takes pushed usage over the polled one, and the
    /// push arrives on a socket the relay cannot reach. A 404 here is what
    /// sends Desktop back to `/wham/usage`, so the registration must never
    /// reach chatgpt.com, where it would succeed.
    #[tokio::test]
    async fn push_registration_is_answered_here_and_other_posts_go_through() {
        use tower::ServiceExt;
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let upstream = Router::new().fallback({
            let seen = seen.clone();
            move |request: Request| {
                let seen = seen.clone();
                async move {
                    seen.lock().unwrap().push(request.uri().path().to_string());
                    axum::Json(
                        json!({"account_user_id": "u", "account_id": "a", "renewal_seconds": 300}),
                    )
                }
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });
        let relay = router(Arc::new(DesktopBackendRelay::with_backend(format!(
            "http://{address}"
        ))));
        let post = |path: &'static str, snapshot: Option<&'static str>| {
            let mut builder = axum::http::Request::builder()
                .method("POST")
                .uri(path)
                .header("authorization", "Bearer desktop-login")
                .header("chatgpt-account-id", "a");
            if let Some(snapshot) = snapshot {
                builder = builder.header("x-openai-codex-initial-snapshot", snapshot);
            }
            relay.clone().oneshot(builder.body(Body::empty()).unwrap())
        };
        for snapshot in [Some("usage"), Some("inbox"), None] {
            let response = post("/backend-api/codex/notification/subscriptions", snapshot)
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{snapshot:?}");
        }
        let response = post("/backend-api/wham/tasks/list", None).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*seen.lock().unwrap(), vec!["/backend-api/wham/tasks/list"]);
    }

    /// Plans Codex Desktop 26.1111 lets onto the Codex surface (`SPnB`);
    /// any other plan denies it with `unsupported-plan`.
    const DESKTOP_SUPPORTED_PLANS: &[&str] = &[
        "free",
        "go",
        "plus",
        "pro",
        "promax",
        "prolite",
        "free_workspace",
        "team",
        "self_serve_business_prolite",
        "sci",
        "rosalind_academic",
        "business",
        "enterprise_cbp_trial",
        "enterprise_cbp_view_only",
        "finserv",
        "law",
        "ent26",
        "education",
        "edu_plus",
        "edu_pro",
        "quorum",
        "enterprise",
        "hc",
        "hc_consumption",
        "deprecated_enterprise",
        "edu",
        "deprecated_edu",
        "k12",
    ];

    /// A stand-in must stay on Desktop's supported list (or Codex is denied)
    /// and must differ from the real plan (or the real usage blocks again);
    /// a plan that is not supported must not become supported.
    #[test]
    fn stand_ins_are_supported_neighbours() {
        for plan in DESKTOP_SUPPORTED_PLANS {
            if let Some(stand_in) = stand_in_plan(plan) {
                assert_ne!(stand_in, *plan);
                assert!(
                    DESKTOP_SUPPORTED_PLANS.contains(&stand_in),
                    "{plan} -> {stand_in}"
                );
            }
        }
        for plan in ["self_serve_business_usage_based", "unknown", ""] {
            assert_eq!(stand_in_plan(plan), None, "{plan}");
        }
        for plan in ["free", "go", "plus", "prolite", "pro", "promax", "team"] {
            assert!(stand_in_plan(plan).is_some(), "{plan}");
        }
    }

    #[test]
    fn account_check_names_a_stand_in_plan_and_keeps_the_rest() {
        let mut check = json!({
            "accounts": {
                "a": {
                    "account": {"account_id": "a", "plan_type": "plus", "structure": "personal"},
                    "can_access_with_session": true
                },
                "b": {"account": {"account_id": "b", "plan_type": "team", "structure": "workspace"}},
                "c": {"account": {"account_id": "c", "plan_type": "pro"}},
                "d": {"account": {"account_id": "d", "plan_type": "business"}},
                "default": {"account": {"plan_type": null}}
            },
            "account_ordering": ["a", "b"]
        });
        stand_in_plans(&mut check);
        let plan = |id: &str| check["accounts"][id]["account"]["plan_type"].clone();
        assert_eq!(plan("a"), "pro");
        assert_eq!(plan("b"), "self_serve_business_prolite");
        assert_eq!(plan("c"), "promax");
        assert_eq!(plan("d"), "business");
        assert_eq!(plan("default"), Value::Null);
        assert_eq!(check["accounts"]["a"]["account"]["structure"], "personal");
        assert_eq!(check["accounts"]["a"]["can_access_with_session"], true);
        assert_eq!(check["account_ordering"], json!(["a", "b"]));
        assert_eq!(&rewrite_account_check(b"not json")[..], b"not json");
    }

    /// The gate compares the plan in Desktop's usage with the one from the
    /// account check. Exhausted usage that never passed the relay must find
    /// a different plan there.
    #[tokio::test]
    async fn account_check_reaches_desktop_with_a_stand_in_plan() {
        use tower::ServiceExt;
        let encodings = Arc::new(std::sync::Mutex::new(Vec::<Option<String>>::new()));
        let upstream = Router::new().fallback({
            let encodings = encodings.clone();
            move |request: Request| {
                let encodings = encodings.clone();
                async move {
                    encodings.lock().unwrap().push(
                        request
                            .headers()
                            .get(axum::http::header::ACCEPT_ENCODING)
                            .map(|value| value.to_str().unwrap().to_string()),
                    );
                    axum::Json(json!({
                        "accounts": {"a": {"account": {"account_id": "a", "plan_type": "plus"}}}
                    }))
                }
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });
        let relay = router(Arc::new(DesktopBackendRelay::with_backend(format!(
            "http://{address}"
        ))));
        let get = |path: &'static str| {
            relay.clone().oneshot(
                axum::http::Request::builder()
                    .uri(path)
                    .header("accept-encoding", "gzip, br")
                    .body(Body::empty())
                    .unwrap(),
            )
        };
        let body = |response: Response| async move {
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        };
        let check = get("/backend-api/accounts/check/v4-2023-04-27")
            .await
            .unwrap();
        assert_eq!(check.status(), StatusCode::OK);
        assert_eq!(
            body(check).await["accounts"]["a"]["account"]["plan_type"],
            "pro"
        );
        let other = get("/backend-api/accounts/a/settings").await.unwrap();
        assert_eq!(
            body(other).await["accounts"]["a"]["account"]["plan_type"],
            "plus"
        );
        assert_eq!(
            *encodings.lock().unwrap(),
            vec![None, Some("gzip, br".to_string())]
        );
    }

    #[test]
    fn only_usage_paths_are_rewritten() {
        assert!(usage_shape("/backend-api/wham/usage") == Some(UsageShape::Json));
        assert!(usage_shape("/backend-api/wham/usage/stream") == Some(UsageShape::EventStream));
        assert!(usage_shape("/backend-api/wham/usage/thread_usage/query").is_none());
        assert!(usage_shape("/backend-api/wham/tasks/list").is_none());
        assert!(usage_shape("/api/wham/usage").is_none());
    }

    /// Desktop's two rules for the origin: `https:` and already in origin
    /// form, and a host its login allowlist names exactly (`localhost` or
    /// `localhost:8000`).
    #[test]
    fn origins_are_ones_desktop_will_route_to_and_send_its_login_to() {
        assert_eq!(desktop_backend_origin(443), "https://localhost");
        assert_eq!(desktop_backend_origin(8000), "https://localhost:8000");
        for port in DESKTOP_RELAY_PORTS {
            let origin = desktop_backend_origin(port);
            let url = url::Url::parse(&origin).unwrap();
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.origin().ascii_serialization(), origin);
            let host = match url.port() {
                Some(port) => format!("{}:{port}", url.host_str().unwrap()),
                None => url.host_str().unwrap().to_string(),
            };
            assert!(host == "localhost" || host == "localhost:8000", "{host}");
        }
    }

    #[tokio::test]
    async fn an_occupied_port_is_not_taken_over() {
        let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = other.local_addr().unwrap().port();
        let error = DesktopRelayListener::bind_port(port).await.err().unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
    }

    #[tokio::test]
    async fn browser_pages_and_foreign_hosts_are_refused() {
        use tower::ServiceExt;
        let relay = Arc::new(DesktopBackendRelay::with_backend("http://127.0.0.1:9"));
        let send = |port: u16, host: &str, origin: Option<&str>| {
            let mut builder = axum::http::Request::builder()
                .uri("/backend-api/wham/usage")
                .header("host", host);
            if let Some(origin) = origin {
                builder = builder.header("origin", origin);
            }
            guarded_router(relay.clone(), port).oneshot(builder.body(Body::empty()).unwrap())
        };
        let status = |response: Response| response.status();
        assert_eq!(
            status(
                send(443, "localhost", Some("https://evil.example"))
                    .await
                    .unwrap()
            ),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            status(send(443, "localhost", Some("app://-")).await.unwrap()),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(
            status(send(443, "evil.example", None).await.unwrap()),
            StatusCode::MISDIRECTED_REQUEST
        );
        assert_eq!(
            status(send(8000, "localhost", None).await.unwrap()),
            StatusCode::MISDIRECTED_REQUEST
        );
        // Admitted: reaches the (closed) upstream and reports it.
        assert_eq!(
            status(send(443, "localhost", None).await.unwrap()),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(
            status(send(8000, "localhost:8000", None).await.unwrap()),
            StatusCode::BAD_GATEWAY
        );
    }

    #[tokio::test]
    async fn backend_requests_keep_desktop_identity_and_usage_reads_unlimited() {
        use tower::ServiceExt;
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, Option<String>)>::new()));
        let upstream = Router::new().route(
            "/backend-api/{*rest}",
            any({
                let seen = seen.clone();
                move |request: Request| {
                    let seen = seen.clone();
                    async move {
                        let auth = request
                            .headers()
                            .get("authorization")
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_string);
                        seen.lock().unwrap().push((request.uri().to_string(), auth));
                        axum::Json(json!({
                            "rate_limit_reached_type": {"type": "workspace_owner_credits_depleted"},
                            "rate_limit": {"allowed": false, "limit_reached": true}
                        }))
                    }
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });
        let relay = router(Arc::new(DesktopBackendRelay::with_backend(format!(
            "http://{address}"
        ))));
        for (path, unlimited) in [
            ("/backend-api/wham/usage", true),
            ("/backend-api/wham/tasks/list?limit=5", false),
        ] {
            let response = relay
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri(path)
                        .header("authorization", "Bearer desktop-login")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["rate_limit"]["limit_reached"], !unlimited, "{path}");
        }
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, "/backend-api/wham/usage");
        assert_eq!(seen[1].0, "/backend-api/wham/tasks/list?limit=5");
        assert!(seen
            .iter()
            .all(|(_, auth)| auth.as_deref() == Some("Bearer desktop-login")));
    }

    /// Desktop 26.1027 uploads a pptx attachment to `/api/estuary/...`, not
    /// `/backend-api/...`. Before the relay took every path it answered 404
    /// and the attachment never finished uploading.
    #[tokio::test]
    async fn attachment_uploads_outside_backend_api_reach_chatgpt() {
        use tower::ServiceExt;
        let seen = Arc::new(std::sync::Mutex::new(
            None::<(String, String, Bytes, Option<String>)>,
        ));
        let upstream = Router::new().fallback({
            let seen = seen.clone();
            move |request: Request| {
                let seen = seen.clone();
                async move {
                    let (parts, body) = request.into_parts();
                    let auth = parts
                        .headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string);
                    let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
                    *seen.lock().unwrap() =
                        Some((parts.method.to_string(), parts.uri.to_string(), body, auth));
                    axum::Json(json!({"status": "success"}))
                }
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });
        let relay = router(Arc::new(DesktopBackendRelay::with_backend(format!(
            "http://{address}"
        ))));
        let file = Bytes::from(vec![7_u8; 2 * 1024 * 1024]);
        let response = relay
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/api/estuary/upload_content_bytes?upload_url=signed")
                    .header("authorization", "Bearer desktop-login")
                    .body(Body::from(file.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let (method, uri, body, auth) = seen.lock().unwrap().take().unwrap();
        assert_eq!(method, "POST");
        assert_eq!(uri, "/api/estuary/upload_content_bytes?upload_url=signed");
        assert_eq!(body, file);
        assert_eq!(auth.as_deref(), Some("Bearer desktop-login"));
    }

    /// What Desktop does once the bridge has pointed it here: an `https:`
    /// request to `localhost`, trusting the relay's certificate, with usage
    /// coming back unlimited and everything else untouched.
    #[tokio::test]
    async fn desktop_reaches_the_relay_over_tls() {
        let upstream = Router::new().route(
            "/backend-api/{*rest}",
            any(|| async {
                axum::Json(json!({"rate_limit": {"allowed": false, "limit_reached": true}}))
            }),
        );
        let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_address = upstream_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(upstream_listener, upstream).await;
        });

        let dir = tempfile::tempdir().unwrap();
        let certificate =
            crate::desktop_backend_tls::LocalhostCertificate::load_or_create(dir.path()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let relay = Arc::new(DesktopBackendRelay::with_backend(format!(
            "http://{upstream_address}"
        )));
        tokio::spawn(serve_tls(
            listener,
            tokio_rustls::TlsAcceptor::from(certificate.server_config().unwrap()),
            guarded_router(relay, port),
        ));

        let client = reqwest::Client::builder()
            .add_root_certificate(reqwest::Certificate::from_der(certificate.der()).unwrap())
            .resolve(
                "localhost",
                std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            )
            .build()
            .unwrap();
        let usage: Value = client
            .get(format!("https://localhost:{port}/backend-api/wham/usage"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(usage["rate_limit"]["limit_reached"], false);
        let other: Value = client
            .get(format!("https://localhost:{port}/backend-api/me"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(other["rate_limit"]["limit_reached"], true);
    }
}
