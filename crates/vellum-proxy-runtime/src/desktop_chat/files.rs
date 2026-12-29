//! Fetches files the signed-in account attached, which no other account can
//! open.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{self, HeaderMap, HeaderName};
use reqwest::{Client, RequestBuilder, Response, Url};
use serde_json::Value;
use url::Host;

const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
/// The endpoint's answer is a short JSON object; this only bounds memory.
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
const MAX_FILE_ID_CHARS: usize = 128;
const CACHE_BYTES: usize = 64 * 1024 * 1024;
/// Counted on top of a cached file's bytes, so empty files take room too.
const CACHE_ENTRY_OVERHEAD: usize = 1024;

/// Desktop's own waits between two `retry` answers; the last one repeats.
const RETRY_WAITS_MS: [u64; 7] = [500, 800, 1280, 2048, 1639, 1638, 2000];

/// Headers that describe the send the login was taken from, not the login.
/// On a download they would announce a body that never comes, or ask for a
/// compression this client does not undo.
const NOT_LOGIN: [HeaderName; 8] = [
    header::HOST,
    header::CONNECTION,
    header::CONTENT_LENGTH,
    header::CONTENT_TYPE,
    header::CONTENT_ENCODING,
    header::TRANSFER_ENCODING,
    header::ACCEPT,
    header::ACCEPT_ENCODING,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileContent {
    pub bytes: Vec<u8>,
    /// From the response, if it named one. Not trusted for images.
    pub media_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    TooLarge,
    /// Gone, refused or unreachable. The text is for the log and names no file.
    Unavailable(String),
}

fn unavailable(reason: impl Into<String>) -> FileError {
    FileError::Unavailable(reason.into())
}

#[async_trait]
pub trait FileSource: Send + Sync {
    async fn fetch(&self, file_id: &str) -> Result<FileContent, FileError>;
}

/// Downloads through ChatGPT's file endpoint with the login of the request
/// being answered.
pub struct ChatGptFiles {
    client: Client,
    backend: String,
    login: HeaderMap,
    patience: Patience,
}

/// How long one file may hold up the answer.
#[derive(Clone, Copy)]
struct Patience {
    /// For the endpoint to name a download address, `retry` answers included.
    ready: Duration,
    /// Between two pieces of the file.
    silence: Duration,
    /// For the file itself, start to end.
    download: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            ready: Duration::from_secs(15),
            silence: Duration::from_secs(15),
            download: Duration::from_secs(45),
        }
    }
}

impl ChatGptFiles {
    /// `login` holds the headers of Desktop's own request that identify it.
    /// `client` must not follow redirects: it would carry them along.
    pub fn new(client: Client, backend: impl Into<String>, mut login: HeaderMap) -> Self {
        for name in NOT_LOGIN {
            login.remove(name);
        }
        Self {
            client,
            backend: backend.into().trim_end_matches('/').to_string(),
            login,
            patience: Patience::default(),
        }
    }

    /// Asks the endpoint where the file is, again while it is not ready.
    async fn download_address(&self, file_id: &str) -> Result<String, FileError> {
        let url = format!(
            "{}/backend-api/files/download/{file_id}?download_intent=false&inline=true",
            self.backend
        );
        let mut waits = RETRY_WAITS_MS.iter();
        let mut wait = Duration::ZERO;
        loop {
            let request = self.client.get(&url).headers(self.login.clone());
            let answer = read_body(self.open(request).await?, MAX_ANSWER_BYTES, self.patience);
            let answer: Value = serde_json::from_slice(&answer.await?)
                .map_err(|_| unavailable("the file endpoint's answer is not JSON"))?;
            match (answer["status"].as_str(), answer["download_url"].as_str()) {
                (Some("retry"), _) => {}
                (None | Some("success"), Some(address)) => return Ok(address.to_string()),
                _ => return Err(unavailable("the file endpoint refused")),
            }
            wait = waits.next().map_or(wait, |ms| Duration::from_millis(*ms));
            tokio::time::sleep(wait).await;
        }
    }

    async fn download(&self, address: &str) -> Result<FileContent, FileError> {
        let backend = Url::parse(&self.backend).map_err(|_| unavailable("invalid backend"))?;
        let url = backend
            .join(address)
            .map_err(|_| unavailable("invalid download address"))?;
        let request = match destination(&backend, &url)? {
            Destination::Backend { login: true } => {
                self.client.get(url).headers(self.login.clone())
            }
            Destination::Backend { login: false } => self.client.get(url),
            Destination::Elsewhere { public_only } => self.request_elsewhere(url, public_only)?,
        };
        let response = self.open(request).await?;
        let media_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = read_body(response, MAX_FILE_BYTES, self.patience).await?;
        Ok(FileContent { bytes, media_type })
    }

    /// A request to a host that must learn nothing about the account. Its own
    /// client, because only there can the addresses a name resolves to be
    /// checked at the moment of connecting.
    fn request_elsewhere(&self, url: Url, public_only: bool) -> Result<RequestBuilder, FileError> {
        let mut client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(self.patience.silence);
        if public_only {
            let host = url.host_str().unwrap_or_default().to_string();
            client = client.dns_resolver(Arc::new(PublicAddresses { host }));
        }
        let client = client
            .build()
            .map_err(|_| unavailable("no client for the download"))?;
        let mut request = client.get(url);
        // Desktop's own download names the app there too.
        if let Some(agent) = self.login.get(header::USER_AGENT) {
            request = request.header(header::USER_AGENT, agent);
        }
        Ok(request)
    }

    /// The response's head. Anything but success fails, redirects included.
    async fn open(&self, request: RequestBuilder) -> Result<Response, FileError> {
        let response = tokio::time::timeout(self.patience.silence, request.send())
            .await
            .map_err(|_| unavailable("no answer in time"))?
            .map_err(|error| unavailable(describe(&error)))?;
        if response.status().is_success() {
            Ok(response)
        } else {
            let status = response.status().as_u16();
            Err(unavailable(format!("answered with status {status}")))
        }
    }
}

#[async_trait]
impl FileSource for ChatGptFiles {
    async fn fetch(&self, file_id: &str) -> Result<FileContent, FileError> {
        if !is_file_id(file_id) {
            return Err(unavailable("not a file id"));
        }
        let address = tokio::time::timeout(self.patience.ready, self.download_address(file_id))
            .await
            .map_err(|_| unavailable("the file was not ready in time"))??;
        tokio::time::timeout(self.patience.download, self.download(&address))
            .await
            .map_err(|_| unavailable("the download took too long"))?
    }
}

/// An id goes into a path, so nothing that could change the path passes.
fn is_file_id(id: &str) -> bool {
    (1..=MAX_FILE_ID_CHARS).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The error's own text names the address, and with it the file.
fn describe(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "could not connect"
    } else {
        "the connection failed"
    }
}

async fn read_body(
    mut response: Response,
    limit: usize,
    patience: Patience,
) -> Result<Vec<u8>, FileError> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(FileError::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(piece) = tokio::time::timeout(patience.silence, response.chunk())
        .await
        .map_err(|_| unavailable("the download stalled"))?
        .map_err(|error| unavailable(describe(&error)))?
    {
        if bytes.len() + piece.len() > limit {
            return Err(FileError::TooLarge);
        }
        bytes.extend_from_slice(&piece);
    }
    Ok(bytes)
}

#[derive(Debug, PartialEq, Eq)]
enum Destination {
    Backend { login: bool },
    Elsewhere { public_only: bool },
}

/// Who a download address belongs to, and so what the request may carry.
fn destination(backend: &Url, target: &Url) -> Result<Destination, FileError> {
    if target.origin() == backend.origin() {
        let login = target.path().starts_with("/backend-api/");
        return Ok(Destination::Backend { login });
    }
    let both_loopback = is_loopback(backend) && is_loopback(target);
    let allowed = match target.scheme() {
        "https" => true,
        "http" => backend.scheme() == "http" && both_loopback,
        _ => false,
    };
    if !allowed {
        return Err(unavailable("the download address is not https"));
    }
    let public_only = !is_local(backend);
    if public_only && is_local(target) {
        return Err(unavailable("the download address is not public"));
    }
    Ok(Destination::Elsewhere { public_only })
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        None => false,
    }
}

fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => !is_public(ip.into()),
        Some(Host::Ipv6(ip)) => !is_public(ip.into()),
        Some(Host::Domain(_)) => is_loopback(url),
        None => true,
    }
}

/// Whether an address lies outside this computer and its network.
///
/// 198.18.0.0/15 passes on purpose: proxy tools in "fake IP" mode answer every
/// lookup from it, and refusing it would fail each download on such a machine.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            let carrier_nat = first == 100 && (64..128).contains(&second);
            !(first == 0
                || carrier_nat
                || ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast())
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(mapped) => is_public(mapped.into()),
            None => {
                !(ip.is_unspecified()
                    || ip.is_loopback()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local()
                    || ip.is_multicast())
            }
        },
    }
}

/// Resolves `host` to its public addresses only. The connection uses exactly
/// what this returns, so a name cannot pass a check and then point elsewhere.
/// Other names, such as the system's web proxy, resolve as usual.
struct PublicAddresses {
    host: String,
}

impl Resolve for PublicAddresses {
    fn resolve(&self, name: Name) -> Resolving {
        let checked = name.as_str().eq_ignore_ascii_case(&self.host);
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| !checked || is_public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// A [`FileSource`] that asks the one behind it only for files it has not
/// seen lately. Every turn of a chat needs all its pictures again.
pub struct CachedFiles<S: FileSource> {
    inner: S,
    cache: Arc<FileCache>,
    owner: String,
}

impl<S: FileSource> CachedFiles<S> {
    pub fn new(inner: S, cache: Arc<FileCache>, owner: String) -> Self {
        Self {
            inner,
            cache,
            owner,
        }
    }
}

#[async_trait]
impl<S: FileSource> FileSource for CachedFiles<S> {
    async fn fetch(&self, file_id: &str) -> Result<FileContent, FileError> {
        if let Some(content) = self.cache.get(&self.owner, file_id) {
            return Ok((*content).clone());
        }
        let content = self.inner.fetch(file_id).await?;
        self.cache.put(&self.owner, file_id, content.clone());
        Ok(content)
    }
}

/// Files kept in memory, least recently used first out. Keyed by owner as
/// well as by file, so a file never reaches another account's chat.
pub struct FileCache {
    capacity: usize,
    shelf: Mutex<Shelf>,
}

#[derive(Default)]
struct Shelf {
    /// Least recently used first.
    files: VecDeque<CachedFile>,
    bytes: usize,
}

struct CachedFile {
    owner: String,
    file_id: String,
    content: Arc<FileContent>,
}

impl CachedFile {
    fn size(&self) -> usize {
        self.content.bytes.len() + CACHE_ENTRY_OVERHEAD
    }
}

impl Default for FileCache {
    fn default() -> Self {
        Self::with_capacity(CACHE_BYTES)
    }
}

impl FileCache {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            shelf: Mutex::default(),
        }
    }

    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, owner: &str, file_id: &str) -> Option<Arc<FileContent>> {
        let mut shelf = self.shelf();
        let file = shelf.take(owner, file_id)?;
        let content = file.content.clone();
        shelf.add(file);
        Some(content)
    }

    fn put(&self, owner: &str, file_id: &str, content: FileContent) {
        let file = CachedFile {
            owner: owner.to_string(),
            file_id: file_id.to_string(),
            content: Arc::new(content),
        };
        if file.size() > self.capacity {
            return;
        }
        let mut shelf = self.shelf();
        shelf.take(owner, file_id);
        shelf.add(file);
        while shelf.bytes > self.capacity {
            shelf.remove(0);
        }
    }
}

impl Shelf {
    fn add(&mut self, file: CachedFile) {
        self.bytes += file.size();
        self.files.push_back(file);
    }

    fn take(&mut self, owner: &str, file_id: &str) -> Option<CachedFile> {
        let index = self
            .files
            .iter()
            .position(|file| file.owner == owner && file.file_id == file_id)?;
        self.remove(index)
    }

    fn remove(&mut self, index: usize) -> Option<CachedFile> {
        let file = self.files.remove(index)?;
        self.bytes -= file.size();
        Some(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::extract::Request;
    use axum::response::{IntoResponse, Response as Answer};
    use futures_util::StreamExt;
    use reqwest::header::HeaderValue;
    use reqwest::StatusCode;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Seen {
        target: String,
        headers: HeaderMap,
    }

    struct Server {
        origin: String,
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    impl Server {
        /// `answer` gets the server's own origin, the path asked for, and how
        /// many requests came before.
        async fn start(
            answer: impl Fn(&str, &str, usize) -> Answer + Send + Sync + 'static,
        ) -> Self {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
            let (own, log, answer) = (origin.clone(), seen.clone(), Arc::new(answer));
            let router = axum::Router::new().fallback(move |request: Request| {
                let mut log = log.lock().unwrap();
                let answer = answer(&own, request.uri().path(), log.len());
                log.push(Seen {
                    target: request.uri().to_string(),
                    headers: request.headers().clone(),
                });
                std::future::ready(answer)
            });
            tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            Self { origin, seen }
        }

        async fn storage() -> Self {
            Self::start(|_, _, _| ([("content-type", "image/png")], "the bytes").into_response())
                .await
        }

        /// A backend whose endpoint always names `address`.
        async fn naming(address: String) -> Self {
            Self::start(move |_, _, _| ready_at(&address)).await
        }

        fn requests(&self) -> usize {
            self.seen.lock().unwrap().len()
        }

        fn header(&self, request: usize, name: &str) -> Option<String> {
            let seen = self.seen.lock().unwrap();
            let value = seen[request].headers.get(name)?;
            Some(value.to_str().unwrap().to_string())
        }
    }

    fn ready_at(address: &str) -> Answer {
        axum::Json(json!({"status": "success", "download_url": address})).into_response()
    }

    fn is_endpoint(path: &str) -> bool {
        path.starts_with("/backend-api/files/download/")
    }

    fn login() -> HeaderMap {
        let mut login = HeaderMap::new();
        for (name, value) in [
            ("authorization", "Bearer invented"),
            ("cookie", "session=invented"),
            ("chatgpt-account-id", "workspace-1"),
            ("user-agent", "Desktop/1"),
            ("content-length", "4096"),
            ("accept-encoding", "br"),
        ] {
            login.insert(name, HeaderValue::from_static(value));
        }
        login
    }

    fn files(backend: &str) -> ChatGptFiles {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        ChatGptFiles::new(client, backend, login())
    }

    fn reason(result: Result<FileContent, FileError>) -> String {
        match result {
            Err(FileError::Unavailable(reason)) => reason,
            other => panic!("expected an unavailable file, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn loads_a_file_kept_by_the_backend_with_the_login() {
        let backend = Server::start(|own, path, _| match path {
            "/backend-api/files/download/file_a1" => {
                ready_at(&format!("{own}/backend-api/estuary/content?id=file_a1"))
            }
            _ => ([("content-type", "image/png")], "the bytes").into_response(),
        })
        .await;

        let content = files(&format!("{}/", backend.origin))
            .fetch("file_a1")
            .await
            .unwrap();

        assert_eq!(content.bytes, b"the bytes");
        assert_eq!(content.media_type.as_deref(), Some("image/png"));
        assert_eq!(
            backend.seen.lock().unwrap()[0].target,
            "/backend-api/files/download/file_a1?download_intent=false&inline=true"
        );
        for request in [0, 1] {
            assert_eq!(
                backend.header(request, "authorization").as_deref(),
                Some("Bearer invented")
            );
            assert_eq!(
                backend.header(request, "chatgpt-account-id").as_deref(),
                Some("workspace-1")
            );
            assert_eq!(backend.header(request, "content-length"), None);
            assert_eq!(backend.header(request, "accept-encoding"), None);
        }
    }

    #[tokio::test]
    async fn accepts_an_address_without_a_host() {
        let backend = Server::start(|_, path, _| {
            if is_endpoint(path) {
                ready_at("/backend-api/estuary/content?id=file_a1")
            } else {
                "the bytes".into_response()
            }
        })
        .await;
        let content = files(&backend.origin).fetch("file_a1").await.unwrap();
        assert_eq!(content.bytes, b"the bytes");
        assert_eq!(
            backend.header(1, "authorization").as_deref(),
            Some("Bearer invented")
        );
    }

    #[tokio::test]
    async fn another_host_never_sees_the_login() {
        let storage = Server::storage().await;
        // The path alone must not earn the login.
        let backend = Server::naming(format!("{}/backend-api/content?sig=1", storage.origin)).await;

        let content = files(&backend.origin).fetch("file-a1").await.unwrap();

        assert_eq!(content.bytes, b"the bytes");
        assert_eq!(
            storage.seen.lock().unwrap()[0].target,
            "/backend-api/content?sig=1"
        );
        for name in ["authorization", "cookie", "chatgpt-account-id", "referer"] {
            assert_eq!(storage.header(0, name), None, "{name}");
        }
        assert_eq!(
            storage.header(0, "user-agent").as_deref(),
            Some("Desktop/1")
        );
    }

    #[tokio::test]
    async fn other_paths_of_the_backend_get_no_login() {
        let backend = Server::start(|own, path, _| {
            if is_endpoint(path) {
                ready_at(&format!("{own}/backend-api/../api/content"))
            } else {
                "the bytes".into_response()
            }
        })
        .await;
        files(&backend.origin).fetch("file_a1").await.unwrap();
        assert_eq!(backend.seen.lock().unwrap()[1].target, "/api/content");
        assert_eq!(backend.header(1, "authorization"), None);
        assert_eq!(backend.header(1, "cookie"), None);
    }

    #[tokio::test]
    async fn asks_again_while_the_file_is_not_ready() {
        let backend = Server::start(|own, path, earlier| match earlier {
            0 | 1 => axum::Json(json!({"status": "retry"})).into_response(),
            _ if is_endpoint(path) => ready_at(&format!("{own}/backend-api/content")),
            _ => "the bytes".into_response(),
        })
        .await;
        let content = files(&backend.origin).fetch("file_a1").await.unwrap();
        assert_eq!(content.bytes, b"the bytes");
        assert_eq!(backend.requests(), 4);
    }

    #[tokio::test]
    async fn gives_up_on_a_file_that_never_gets_ready() {
        let backend =
            Server::start(|_, _, _| axum::Json(json!({"status": "retry"})).into_response()).await;
        let mut files = files(&backend.origin);
        files.patience.ready = Duration::from_millis(900);
        assert!(reason(files.fetch("file_a1").await).contains("not ready"));
        assert_eq!(backend.requests(), 2);
    }

    #[tokio::test]
    async fn a_refusal_at_either_step_makes_the_file_unavailable() {
        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::BAD_GATEWAY,
        ] {
            let refusing = Server::start(move |_, _, _| status.into_response()).await;
            let expected = format!("status {}", status.as_u16());
            let at_endpoint = files(&refusing.origin).fetch("file_a1").await;
            assert!(reason(at_endpoint).contains(&expected));

            let backend = Server::naming(format!("{}/content", refusing.origin)).await;
            let at_download = files(&backend.origin).fetch("file_a1").await;
            assert!(reason(at_download).contains(&expected));
        }
    }

    #[tokio::test]
    async fn an_answer_without_a_usable_address_makes_the_file_unavailable() {
        for answer in [
            r#"{"status":"error","error_code":"file_not_found"}"#,
            r#"{"status":"error","download_url":"/backend-api/content"}"#,
            r#"{"status":"success"}"#,
            r#"{"status":"success","download_url":"file:///etc/hosts"}"#,
            r#"{"status":"success","download_url":"http://"}"#,
            "[]",
            "<html></html>",
        ] {
            let backend = Server::start(move |_, _, _| answer.into_response()).await;
            reason(files(&backend.origin).fetch("file_a1").await);
            assert_eq!(backend.requests(), 1, "{answer}");
        }
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let storage = Server::storage().await;
        let target = format!("{}/content", storage.origin);
        let moved = target.clone();
        let redirecting = Server::start(move |own, path, _| {
            if is_endpoint(path) {
                ready_at(&format!("{own}/backend-api/content"))
            } else {
                (StatusCode::FOUND, [("location", moved.clone())]).into_response()
            }
        })
        .await;
        let from_backend = files(&redirecting.origin).fetch("file_a1").await;
        assert!(reason(from_backend).contains("302"));

        let backend = Server::naming(format!("{}/content", redirecting.origin)).await;
        let from_elsewhere = files(&backend.origin).fetch("file_a1").await;
        assert!(reason(from_elsewhere).contains("302"));
        assert_eq!(storage.requests(), 0);
    }

    fn body_of(bytes: usize, announced: bool) -> Answer {
        if announced {
            return vec![7_u8; bytes].into_response();
        }
        let piece = 64 * 1024;
        let pieces = futures_util::stream::iter((0..bytes).step_by(piece))
            .map(move |start| Ok::<_, std::io::Error>(vec![7_u8; piece.min(bytes - start)]));
        Body::from_stream(pieces).into_response()
    }

    #[tokio::test]
    async fn a_file_over_the_limit_is_refused_announced_or_not() {
        for announced in [true, false] {
            for (bytes, fits) in [(MAX_FILE_BYTES, true), (MAX_FILE_BYTES + 1, false)] {
                let storage = Server::start(move |_, _, _| body_of(bytes, announced)).await;
                let backend = Server::naming(format!("{}/content", storage.origin)).await;
                let result = files(&backend.origin).fetch("file_a1").await;
                if fits {
                    assert_eq!(result.unwrap().bytes.len(), bytes);
                } else {
                    assert_eq!(result, Err(FileError::TooLarge));
                }
            }
        }
    }

    /// A body that sends a byte every `every`, without end.
    fn trickle(every: Duration) -> Answer {
        let bytes = futures_util::stream::repeat(()).then(move |_| async move {
            tokio::time::sleep(every).await;
            Ok::<_, std::io::Error>(vec![7_u8])
        });
        Body::from_stream(bytes).into_response()
    }

    #[tokio::test]
    async fn a_slow_file_does_not_hold_up_the_answer() {
        for (every, expected) in [
            (Duration::from_secs(60), "stalled"),
            (Duration::from_millis(50), "too long"),
        ] {
            let storage = Server::start(move |_, _, _| trickle(every)).await;
            let backend = Server::naming(format!("{}/content", storage.origin)).await;
            let mut files = files(&backend.origin);
            files.patience.silence = Duration::from_millis(400);
            files.patience.download = Duration::from_millis(800);
            assert!(reason(files.fetch("file_a1").await).contains(expected));
        }
    }

    #[tokio::test]
    async fn an_id_that_could_change_the_path_is_never_asked_for() {
        let backend = Server::storage().await;
        let long = "a".repeat(MAX_FILE_ID_CHARS + 1);
        for id in [
            "", ".", "..", "a/b", "a%2Fb", "a?b", "a#b", "a b", "a.b", "\u{e4}", &long,
        ] {
            assert_eq!(
                reason(files(&backend.origin).fetch(id).await),
                "not a file id"
            );
        }
        assert_eq!(backend.requests(), 0);
        for id in [
            "file_00000000abcd",
            "file-AbC123",
            "0b9c2a3e-1111-4222-8333-444455556666",
        ] {
            assert!(is_file_id(id), "{id}");
        }
    }

    #[tokio::test]
    async fn a_reason_names_neither_the_file_nor_the_address() {
        let closed = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        let unreachable = files(&format!("http://{closed}")).fetch("file_a1").await;
        let backend = Server::naming(format!("http://{closed}/content?id=file_a1")).await;
        let elsewhere = files(&backend.origin).fetch("file_a1").await;
        for reason in [reason(unreachable), reason(elsewhere)] {
            assert!(!reason.contains("file_a1"), "{reason}");
            assert!(!reason.contains("127.0.0.1"), "{reason}");
        }
    }

    #[test]
    fn a_public_backend_gives_its_login_to_itself_only() {
        let backend = Url::parse("https://backend.example").unwrap();
        let target = |address: &str| destination(&backend, &Url::parse(address).unwrap());

        for (address, login) in [
            ("https://backend.example/backend-api/content?id=1", true),
            ("https://BACKEND.example:443/backend-api/content", true),
            ("https://backend.example/api/content", false),
            ("https://backend.example/backend-api", false),
            ("https://backend.example/backend-apis/content", false),
            ("https://backend.example/backend-api/%2e%2e/content", false),
        ] {
            assert_eq!(
                target(address),
                Ok(Destination::Backend { login }),
                "{address}"
            );
        }
        for address in [
            "https://storage.example/backend-api/content",
            "https://backend.example.storage.example/backend-api/content",
            "https://backend.example@storage.example/backend-api/content",
            "https://backend.example:8443/backend-api/content",
            "https://sub.backend.example/backend-api/content",
        ] {
            let elsewhere = Destination::Elsewhere { public_only: true };
            assert_eq!(target(address), Ok(elsewhere), "{address}");
        }
        for address in [
            "http://storage.example/content",
            "http://backend.example/backend-api/content",
            "http://127.0.0.1/content",
            "ftp://storage.example/content",
            "https://127.0.0.1/content",
            "https://127.1/content",
            "https://2130706433/content",
            "https://localhost/content",
            "https://localhost./content",
            "https://sub.localhost/content",
            "https://10.0.0.1/content",
            "https://192.168.1.1/content",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/content",
            "https://[fe80::1]/content",
            "https://[::ffff:10.0.0.1]/content",
        ] {
            assert!(target(address).is_err(), "{address}");
        }
    }

    #[test]
    fn plain_http_needs_a_loopback_backend_on_plain_http() {
        let target = Url::parse("http://127.0.0.1:9/content").unwrap();
        for (backend, allowed) in [
            ("http://127.0.0.1:8", true),
            ("http://localhost:8", true),
            ("https://127.0.0.1:8", false),
            ("http://192.168.1.1", false),
            ("https://backend.example", false),
        ] {
            let backend = Url::parse(backend).unwrap();
            assert_eq!(destination(&backend, &target).is_ok(), allowed, "{backend}");
        }
    }

    #[test]
    fn addresses_inside_the_network_are_not_public() {
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.1.1",
            "172.16.0.1",
            "192.168.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:192.168.0.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "93.184.216.34",
            "100.128.0.1",
            "172.32.0.1",
            "198.18.0.5",
            "2001:db8::1",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn a_name_that_leads_into_the_network_is_not_connected_to() {
        let inside = Server::storage().await;
        let url = inside.origin.replace("127.0.0.1", "localhost");
        let url = Url::parse(&url).unwrap();
        let files = files("https://backend.example");

        let refused = files.request_elsewhere(url.clone(), true).unwrap();
        assert!(files.open(refused).await.is_err());
        assert_eq!(inside.requests(), 0);

        let open = files.request_elsewhere(url, false).unwrap();
        assert!(files.open(open).await.is_ok());

        // The system's web proxy may well be on this computer.
        let resolver = PublicAddresses {
            host: "storage.example".into(),
        };
        assert!(resolver.resolve("localhost".parse().unwrap()).await.is_ok());
    }

    /// Hands out `size` bytes per file and counts the requests.
    #[derive(Default)]
    struct Counting {
        size: usize,
        requests: AtomicUsize,
        failures: usize,
    }

    #[async_trait]
    impl FileSource for Arc<Counting> {
        async fn fetch(&self, file_id: &str) -> Result<FileContent, FileError> {
            if self.requests.fetch_add(1, Ordering::SeqCst) < self.failures {
                return Err(unavailable("not yet"));
            }
            Ok(content(file_id, self.size))
        }
    }

    fn content(file_id: &str, size: usize) -> FileContent {
        FileContent {
            bytes: file_id.bytes().cycle().take(size).collect(),
            media_type: Some("image/png".into()),
        }
    }

    #[tokio::test]
    async fn a_file_seen_before_is_not_fetched_again() {
        let source = Arc::new(Counting {
            size: 10,
            ..Default::default()
        });
        let cached = CachedFiles::new(source.clone(), Arc::default(), "owner-1".into());
        for _ in 0..3 {
            assert_eq!(cached.fetch("file_a1").await, Ok(content("file_a1", 10)));
        }
        assert_eq!(source.requests.load(Ordering::SeqCst), 1);
        assert_eq!(cached.fetch("file_b2").await, Ok(content("file_b2", 10)));
    }

    #[tokio::test]
    async fn one_owner_is_never_served_from_anothers_files() {
        let cache: Arc<FileCache> = Arc::default();
        let first = CachedFiles::new(
            Arc::new(Counting::default()),
            cache.clone(),
            "owner-1".into(),
        );
        first.fetch("file_a1").await.unwrap();

        let refused = Arc::new(Counting {
            failures: usize::MAX,
            ..Default::default()
        });
        let second = CachedFiles::new(refused, cache, "owner-2".into());
        assert!(second.fetch("file_a1").await.is_err());
    }

    #[tokio::test]
    async fn a_failure_is_asked_for_again() {
        let source = Arc::new(Counting {
            failures: 1,
            ..Default::default()
        });
        let cached = CachedFiles::new(source, Arc::default(), "owner-1".into());
        assert!(cached.fetch("file_a1").await.is_err());
        assert!(cached.fetch("file_a1").await.is_ok());
    }

    #[test]
    fn the_least_recently_used_file_goes_first() {
        let size = 10 * 1024;
        let cache = FileCache::with_capacity(3 * (size + CACHE_ENTRY_OVERHEAD));
        let held = |id: &str| cache.shelf().files.iter().any(|file| file.file_id == id);
        for id in ["a", "b", "c"] {
            cache.put("owner", id, content(id, size));
        }
        assert!(cache.get("owner", "a").is_some());
        cache.put("owner", "d", content("d", size));
        assert!(held("a") && held("c") && held("d"));
        assert!(!held("b"));

        // One large file can push out several.
        cache.put("owner", "e", content("e", 2 * size));
        assert!(held("d") && held("e"));
        assert_eq!(cache.shelf().files.len(), 2);
    }

    #[test]
    fn the_cache_stays_within_its_size() {
        let cache = FileCache::with_capacity(100 * 1024);
        cache.put("owner", "large", content("large", 100 * 1024));
        assert!(cache.get("owner", "large").is_none());
        for round in 0..3 {
            for id in ["a", "b", "c", "d", "e"] {
                cache.put("owner", id, content(id, (round + 1) * 10 * 1024));
                let shelf = cache.shelf();
                let held: usize = shelf.files.iter().map(CachedFile::size).sum();
                assert_eq!(shelf.bytes, held);
                assert!(held <= cache.capacity);
            }
        }
        for id in 0..1000 {
            cache.put("owner", &id.to_string(), content("", 0));
        }
        assert!(cache.shelf().files.len() <= 100);
        assert_eq!(FileCache::default().capacity, 64 * 1024 * 1024);
    }
}
