//! Runs the chat fallback against a stand-in for ChatGPT that keeps a real
//! message tree, and a pool that answers from a script.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use base64::Engine as _;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tower::ServiceExt;
use vellum_proxy_runtime::desktop_backend::{router, DesktopBackendRelay};
use vellum_proxy_runtime::desktop_chat::types::{
    ChatFallbackHost, ChatTurnStore, LocalMessage, PoolAnswer, PoolError, PoolRequest,
    SignedInAccount,
};

const CHAT: &str = "chat-1";
const WORK_MODEL: &str = "gpt-6.2-sol-wm";
/// What a Work chat is left with once the account is out.
const USED_UP_MODEL: &str = "gpt-instant-fallback";
/// The signature of a login that ChatGPT never gave out.
const MADE_UP: &str = ".made-up";

// ---- ChatGPT ----

#[derive(Default)]
struct ChatGpt {
    chat: Mutex<ServerChat>,
    /// The chat is a Work chat, whose limits look different.
    is_work: AtomicBool,
    /// Messages are used up, as `init`, usage and each answer's end say.
    out: AtomicBool,
    /// Only `/wham/usage` says that something is used up.
    usage_out: AtomicBool,
    refuse_with: Mutex<Option<(u16, Value)>>,
    /// A refused send is in the chat all the same.
    keeps_refused: AtomicBool,
    /// Of the messages in one send, only the last one is kept.
    forgets_history: AtomicBool,
    /// Takes a question only without earlier messages in front of it.
    rejects_history: AtomicBool,
    fails_deleting: AtomicBool,
    fails_reading: AtomicBool,
    /// The user deleted the chat on another device.
    is_deleted: AtomicBool,
    /// Has the question, but keeps Desktop waiting for the answer.
    is_slow: AtomicBool,
    /// Keeps whoever reads the whole chat waiting.
    is_slow_to_read: AtomicBool,
    /// The connection breaks after the first words of an answer.
    breaks_off: AtomicBool,
    /// How many of the newest messages a page has; 0 stands for all.
    page_size: AtomicUsize,
    /// How many seconds this server's clock runs ahead of Desktop's.
    clock_ahead: f64,
    files: Mutex<HashMap<String, Vec<u8>>>,
    /// Requests seen, as `METHOD path`.
    seen: Mutex<Vec<String>>,
    sends: Mutex<Vec<Value>>,
    /// What came in and what went out, byte for byte.
    wire: Mutex<Vec<(Bytes, Bytes)>>,
    /// Ids that were sent although the chat already had them.
    doubled: Mutex<Vec<String>>,
    origin: Mutex<String>,
}

#[derive(Default)]
struct ServerChat {
    /// In the order they were stored: (parent, message).
    messages: Vec<(String, Value)>,
    current: String,
}

impl ServerChat {
    fn add(&mut self, parent: &str, message: Value) {
        self.current = message["id"].as_str().unwrap().to_string();
        self.messages
            .retain(|(_, known)| known["id"] != message["id"]);
        self.messages.push((parent.to_string(), message));
    }

    fn find(&self, id: &str) -> Option<&(String, Value)> {
        self.messages
            .iter()
            .find(|(_, message)| message["id"] == id)
    }

    fn path(&self) -> Vec<Value> {
        let mut path = Vec::new();
        let mut at = self.current.clone();
        while let Some((parent, message)) = self.find(&at) {
            path.push(message.clone());
            at = parent.clone();
        }
        path.reverse();
        path
    }

    fn mapping(&self) -> Value {
        let mut nodes = serde_json::Map::new();
        nodes.insert(
            "root".into(),
            json!({"id": "root", "parent": null, "children": [], "message": null}),
        );
        for (parent, message) in &self.messages {
            let id = message["id"].as_str().unwrap();
            nodes.insert(
                id.into(),
                json!({"id": id, "parent": parent, "children": [], "message": message}),
            );
        }
        for (parent, message) in &self.messages {
            nodes[parent]["children"]
                .as_array_mut()
                .unwrap()
                .push(message["id"].clone());
        }
        json!({
            "conversation_id": CHAT, "title": "A chat", "create_time": 1.0,
            "mapping": nodes, "current_node": self.current, "async_status": null
        })
    }
}

fn message(id: &str, role: &str, text: &str) -> Value {
    json!({
        "id": id, "author": {"role": role}, "create_time": now(), "status": "finished_successfully",
        "content": {"content_type": "text", "parts": [text]}, "recipient": "all", "metadata": {}
    })
}

fn now() -> f64 {
    chrono::Utc::now().timestamp_micros() as f64 / 1e6
}

impl ChatGpt {
    fn with_history() -> Arc<Self> {
        Self::with_clock(0.0)
    }

    fn with_clock(clock_ahead: f64) -> Arc<Self> {
        let chat = Self {
            clock_ahead,
            ..Self::default()
        };
        chat.has(
            "root",
            message("server-q1", "user", "My cat is called Mochi."),
        );
        chat.has("server-q1", message("server-a1", "assistant", "Nice name."));
        Arc::new(chat)
    }

    /// Puts a message of the server's own into the chat.
    fn has(&self, parent: &str, mut message: Value) -> Value {
        message["create_time"] = json!(now() + self.clock_ahead);
        self.chat.lock().unwrap().add(parent, message.clone());
        message
    }

    fn has_file(&self, id: &str, bytes: &[u8]) {
        let mut files = self.files.lock().unwrap();
        files.insert(id.into(), bytes.to_vec());
    }

    /// Stores what a send brings. Returns the message its answer follows, or
    /// `None` when the chat does not have the one the send follows.
    fn keep(&self, send: &Value) -> Option<String> {
        let mut chat = self.chat.lock().unwrap();
        let mut parent = send["parent_message_id"].as_str()?.to_string();
        if parent != "root" {
            chat.find(&parent)?;
        }
        let mut messages = send["messages"].as_array()?.as_slice();
        if self.forgets_history.load(Ordering::SeqCst) {
            messages = &messages[messages.len().saturating_sub(1)..];
        }
        for sent in messages {
            let id = id_of(sent).to_string();
            if chat.find(&id).is_some() {
                self.doubled.lock().unwrap().push(id.clone());
            }
            let mut stored = sent.clone();
            stored["status"] = json!("finished_successfully");
            chat.add(&parent, stored);
            parent = id;
        }
        Some(parent)
    }

    fn blocked_features(&self) -> Value {
        if !self.out.load(Ordering::SeqCst) {
            return json!([]);
        }
        let reset = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        let block = |name: &str, reason: &str| json!({"name": name, "resets_after": reset, "resets_after_text": "later", "block_reason": reason});
        if self.is_work.load(Ordering::SeqCst) {
            return json!([
                block("premium", "codex_rate_limit"),
                block("tpp_send", "codex_rate_limit")
            ]);
        }
        json!([block("send", "message_limit")])
    }

    fn refuses(&self, status: u16, body: Value) {
        *self.refuse_with.lock().unwrap() = Some((status, body));
    }

    fn takes_messages_again(&self) {
        *self.refuse_with.lock().unwrap() = None;
        self.out.store(false, Ordering::SeqCst);
        self.usage_out.store(false, Ordering::SeqCst);
    }

    async fn serve(self: &Arc<Self>) -> String {
        let app = Router::new()
            .route("/backend-api/conversation/init", post(init))
            .route("/backend-api/conversation/{id}", get(tree).delete(deleted))
            .route("/backend-api/conversation/id/{id}", any(deleted))
            .route("/backend-api/conversation/{id}/stream_status", get(status))
            .route(
                "/backend-api/conversation/{id}/messages/{message}/existence",
                get(existence),
            )
            .route("/backend-api/conversations/{id}", get(page))
            .route("/backend-api/f/conversation", post(send))
            .route("/backend-api/files/download/{id}", get(file_link))
            .route("/backend-api/estuary/content", get(file_bytes))
            .route("/backend-api/wham/usage", get(usage))
            .fallback(|| async { (StatusCode::NOT_FOUND, "nothing here") })
            .layer(axum::middleware::from_fn_with_state(self.clone(), note))
            .with_state(self.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        *self.origin.lock().unwrap() = origin.clone();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        origin
    }

    fn sends(&self) -> Vec<Value> {
        self.sends.lock().unwrap().clone()
    }

    /// The messages of the last send.
    fn last_sent(&self) -> Vec<Value> {
        let send = self.sends().pop().unwrap();
        send["messages"].as_array().unwrap().clone()
    }

    fn times_sent(&self, id: &str) -> usize {
        let has_it = |send: &&Value| {
            let messages = send["messages"].as_array().unwrap();
            messages.iter().any(|message| message["id"] == id)
        };
        self.sends().iter().filter(has_it).count()
    }

    /// The chat as ChatGPT has it. No message may have arrived there twice.
    fn texts(&self) -> Vec<String> {
        assert_eq!(*self.doubled.lock().unwrap(), Vec::<String>::new());
        self.chat
            .lock()
            .unwrap()
            .path()
            .iter()
            .map(text_of)
            .collect()
    }
}

fn text_of(message: &Value) -> String {
    message["content"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

/// Stands for compression: no reader understands it without undoing it.
fn packed(bytes: &[u8]) -> Bytes {
    bytes.iter().map(|byte| !byte).collect()
}

/// Keeps a record, turns strangers away, and compresses the answer for anyone
/// who says he can read that, as the servers in front of ChatGPT do.
async fn note(
    State(server): State<Arc<ChatGpt>>,
    request: Request<Body>,
    next: axum::middleware::Next,
) -> Response {
    server
        .seen
        .lock()
        .unwrap()
        .push(format!("{} {}", request.method(), request.uri().path()));
    let login = request.headers().get("authorization");
    if login.is_none_or(|login| login.to_str().unwrap().ends_with(MADE_UP)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if server.breaks_off.load(Ordering::SeqCst) && request.uri().path().ends_with("/f/conversation")
    {
        let words = Bytes::from("event: delta_encoding\ndata: \"v1\"\n\n");
        let broken = Err(std::io::Error::other("the connection broke"));
        let events = futures_util::stream::iter([Ok(words), broken]);
        // The first words go out before the connection breaks.
        let events = events.then(|event| async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            event
        });
        return Body::from_stream(events).into_response();
    }
    let packs = request.headers().get("accept-encoding").is_some();
    let (head, body) = request.into_parts();
    let came_in = to_bytes(body, usize::MAX).await.unwrap();
    let request = Request::from_parts(head, Body::from(came_in.clone()));
    let (mut head, body) = next.run(request).await.into_parts();
    let mut goes_out = to_bytes(body, usize::MAX).await.unwrap();
    if packs {
        goes_out = packed(&goes_out);
        head.headers
            .insert("content-encoding", "gzip".parse().unwrap());
        head.headers.remove("content-length");
    }
    let mut wire = server.wire.lock().unwrap();
    wire.push((came_in, goes_out.clone()));
    Response::from_parts(head, Body::from(goes_out))
}

async fn tree(State(server): State<Arc<ChatGpt>>) -> Response {
    while server.is_slow_to_read.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    if server.fails_reading.load(Ordering::SeqCst) {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    if server.is_deleted.load(Ordering::SeqCst) {
        return not_there();
    }
    Json(server.chat.lock().unwrap().mapping()).into_response()
}

fn not_there() -> Response {
    let detail = json!({"detail": {"code": "conversation_deleted"}});
    (StatusCode::NOT_FOUND, Json(detail)).into_response()
}

async fn page(State(server): State<Arc<ChatGpt>>) -> Response {
    if server.is_deleted.load(Ordering::SeqCst) {
        return not_there();
    }
    let chat = server.chat.lock().unwrap();
    let mut messages = chat.path();
    let size = match server.page_size.load(Ordering::SeqCst) {
        0 => messages.len(),
        size => size.min(messages.len()),
    };
    let earlier = messages.len() - size;
    messages.drain(..earlier);
    Json(json!({
        "conversation_id": CHAT, "messages": messages, "current_node": chat.current,
        "page_info": {"has_previous_page": earlier > 0, "start_cursor": null}, "title": "A chat"
    }))
    .into_response()
}

async fn status() -> Json<Value> {
    Json(json!({"status": "COMPLETE"}))
}

async fn existence(
    State(server): State<Arc<ChatGpt>>,
    Path((_, id)): Path<(String, String)>,
) -> Json<Value> {
    let known = server.chat.lock().unwrap().find(&id).is_some();
    let status = if known { "present" } else { "absent" };
    Json(json!({"conversation_id": CHAT, "message_id": id, "status": status}))
}

async fn deleted(State(server): State<Arc<ChatGpt>>) -> Response {
    if server.fails_deleting.load(Ordering::SeqCst) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if server.is_deleted.load(Ordering::SeqCst) {
        return not_there();
    }
    Json(json!({"success": true})).into_response()
}

async fn init(State(server): State<Arc<ChatGpt>>) -> Json<Value> {
    let mut limits = json!({
        "type": "conversation_detail_metadata", "blocked_features": server.blocked_features()
    });
    if server.is_work.load(Ordering::SeqCst) {
        let is_out = server.out.load(Ordering::SeqCst);
        let default = if is_out { USED_UP_MODEL } else { WORK_MODEL };
        limits["default_model_slug"] = json!(default);
        limits["intended_default_model_slug"] = json!(WORK_MODEL);
        limits["banner_info"] = if is_out {
            json!({"name": "tpp_send", "call_to_action": ["add_credits"]})
        } else {
            Value::Null
        };
    }
    Json(limits)
}

async fn usage(State(server): State<Arc<ChatGpt>>) -> Json<Value> {
    let out = server.out.load(Ordering::SeqCst) || server.usage_out.load(Ordering::SeqCst);
    Json(json!({"plan_type": "plus", "rate_limit": {
        "allowed": !out, "limit_reached": out,
        "primary_window": {"used_percent": if out { 100 } else { 10 }, "reset_after_seconds": 3600}
    }, "credits": {"has_credits": false, "unlimited": false}}))
}

async fn send(State(server): State<Arc<ChatGpt>>, body: Bytes) -> Response {
    let body = serde_json::from_slice::<Value>(&body).unwrap();
    server.sends.lock().unwrap().push(body.clone());
    let rejects = server.rejects_history.load(Ordering::SeqCst);
    if rejects && server.last_sent().len() > 1 {
        let detail = json!({"detail": "Only one message is allowed."});
        return (StatusCode::BAD_REQUEST, Json(detail)).into_response();
    }
    let refusal = server.refuse_with.lock().unwrap().clone();
    let is_kept = refusal.is_none() || server.keeps_refused.load(Ordering::SeqCst);
    let question = is_kept.then(|| server.keep(&body)).flatten();
    if let Some((status, refusal)) = refusal {
        if let (Some(question), true) = (&question, refusal["message"].is_object()) {
            server.has(question, refusal["message"].clone());
        }
        return if status == 200 {
            (
                [("content-type", "text/event-stream")],
                format!("data: {refusal}\n\n"),
            )
                .into_response()
        } else {
            (StatusCode::from_u16(status).unwrap(), Json(refusal)).into_response()
        };
    }
    let Some(question) = question else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"detail": {"code": "node_not_found", "message": "unknown parent"}})),
        )
            .into_response();
    };
    let id = format!("server-answer-{}", server.sends().len());
    let mut answer = message(&id, "assistant", "ChatGPT says hello.");
    answer["end_turn"] = json!(true);
    let answer = server.has(&question, answer);
    while server.is_slow.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let events = format!(
        "event: delta_encoding\ndata: \"v1\"\n\nevent: delta\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({"p": "", "o": "add", "v": {"message": answer, "conversation_id": CHAT, "error": null}, "c": 0}),
        json!({"type": "conversation_detail_metadata", "conversation_id": CHAT,
            "blocked_features": server.blocked_features()}),
        json!({"type": "message_stream_complete", "conversation_id": CHAT}),
    );
    ([("content-type", "text/event-stream")], events).into_response()
}

async fn file_link(State(server): State<Arc<ChatGpt>>, Path(id): Path<String>) -> Json<Value> {
    if !server.files.lock().unwrap().contains_key(&id) {
        return Json(json!({"status": "error", "error_code": "file_not_found"}));
    }
    let origin = server.origin.lock().unwrap().clone();
    Json(json!({
        "status": "success",
        "download_url": format!("{origin}/backend-api/estuary/content?id={id}")
    }))
}

async fn file_bytes(
    State(server): State<Arc<ChatGpt>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    match server.files.lock().unwrap().get(&query["id"]) {
        Some(bytes) => ([("content-type", "image/png")], bytes.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- The pool ----

#[derive(Default)]
struct Pool {
    enabled: AtomicBool,
    other_account: AtomicBool,
    store: MemoryStore,
    asked: Mutex<Vec<PoolRequest>>,
    answers: Mutex<Vec<Script>>,
}

enum Script {
    Says(&'static str),
    /// Says what the test feeds it.
    Fed(mpsc::UnboundedReceiver<Vec<u8>>),
    /// Accepts the question only when the test says so.
    Later(oneshot::Receiver<()>, &'static str),
    /// Does not even accept the question.
    Hangs,
    Fails(PoolError),
    /// Accepts the question and breaks off before the first word.
    BreaksOff,
}

impl Pool {
    fn ready() -> Arc<Self> {
        let pool = Self::default();
        pool.enabled.store(true, Ordering::SeqCst);
        pool.other_account.store(true, Ordering::SeqCst);
        Arc::new(pool)
    }

    fn will(&self, script: Script) {
        self.answers.lock().unwrap().push(script);
    }

    fn times_asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    fn kept(&self) -> usize {
        self.store.messages.lock().unwrap().len()
    }

    /// Waits until a message with this text is stored. An answer that is still
    /// arriving is stored about once a second.
    async fn has_stored(&self, text: &str) {
        let is_there = || {
            let messages = self.store.messages.lock().unwrap();
            messages
                .iter()
                .any(|(_, kept)| text_of(&kept.message) == text)
        };
        for _ in 0..500 {
            if is_there() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{text} was never stored");
    }

    fn asked_texts(&self, index: usize) -> Vec<String> {
        self.asked.lock().unwrap()[index]
            .input
            .iter()
            .filter(|item| item["role"] != "developer")
            .flat_map(|item| item["content"].as_array().unwrap().clone())
            .filter_map(|part| part["text"].as_str().map(str::to_string))
            .collect()
    }
}

fn event(value: Value) -> Vec<u8> {
    let name = value["type"].as_str().unwrap();
    format!("event: {name}\ndata: {value}\n\n").into_bytes()
}

fn opening_events() -> Vec<u8> {
    [
        event(json!({"type": "response.created", "response": {"id": "resp_1"}})),
        event(
            json!({"type": "response.output_item.added", "output_index": 0,
            "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
        ),
    ]
    .concat()
}

fn text_events(text: &str) -> Vec<u8> {
    text.split_inclusive(' ')
        .flat_map(|word| {
            event(
                json!({"type": "response.output_text.delta", "item_id": "msg_1",
                "output_index": 0, "content_index": 0, "delta": word}),
            )
        })
        .collect()
}

fn completed_event() -> Vec<u8> {
    event(
        json!({"type": "response.completed", "response": {"id": "resp_1", "status": "completed",
        "output": [], "usage": {"input_tokens": 1, "output_tokens": 1}}}),
    )
}

/// An answer whose words come when the test says so.
struct Feed(mpsc::UnboundedSender<Vec<u8>>);

impl Feed {
    fn new() -> (Self, Script) {
        let (feed, events) = mpsc::unbounded_channel();
        feed.send(opening_events()).unwrap();
        (Self(feed), Script::Fed(events))
    }

    fn says(&self, text: &str) {
        self.0.send(text_events(text)).unwrap();
    }

    fn ends(&self) {
        self.0.send(completed_event()).unwrap();
    }
}

#[async_trait]
impl ChatFallbackHost for Pool {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    async fn has_other_account(&self, _signed_in: &SignedInAccount) -> bool {
        self.other_account.load(Ordering::SeqCst)
    }

    async fn ask_pool(&self, request: PoolRequest) -> Result<PoolAnswer, PoolError> {
        self.asked.lock().unwrap().push(request);
        let mut script = self.answers.lock().unwrap().remove(0);
        if let Script::Later(accept, text) = script {
            accept.await.unwrap();
            script = Script::Says(text);
        }
        let events = match script {
            Script::Says(text) => {
                let events = [opening_events(), text_events(text), completed_event()];
                futures_util::stream::iter(events.map(Ok)).boxed()
            }
            Script::Fed(mut events) => {
                futures_util::stream::poll_fn(move |context| events.poll_recv(context))
                    .map(Ok)
                    .boxed()
            }
            Script::Hangs | Script::Later(..) => return std::future::pending().await,
            Script::BreaksOff => {
                futures_util::stream::iter([Err("connection reset".to_string())]).boxed()
            }
            Script::Fails(error) => return Err(error),
        };
        Ok(PoolAnswer {
            model: "pool-model".into(),
            events,
        })
    }

    fn store(&self) -> &dyn ChatTurnStore {
        &self.store
    }
}

#[derive(Default)]
struct MemoryStore {
    messages: Mutex<Vec<(String, LocalMessage)>>,
}

impl ChatTurnStore for MemoryStore {
    fn load(&self, owner: &str, conversation_id: &str) -> Result<Vec<LocalMessage>, String> {
        let messages = self.messages.lock().unwrap();
        Ok(messages
            .iter()
            .filter(|(o, message)| o == owner && message.conversation_id == conversation_id)
            .map(|(_, message)| message.clone())
            .collect())
    }

    fn save(&self, owner: &str, message: &LocalMessage) -> Result<(), String> {
        let mut messages = self.messages.lock().unwrap();
        let next = messages.len() as u64 + 1;
        let known = messages
            .iter_mut()
            .find(|(o, known)| o == owner && known.id == message.id);
        match known {
            Some((_, known)) => {
                let sequence = known.sequence;
                *known = message.clone();
                known.sequence = sequence;
            }
            None => {
                let mut message = message.clone();
                message.sequence = next;
                messages.push((owner.to_string(), message));
            }
        }
        Ok(())
    }

    fn remove(&self, owner: &str, _conversation_id: &str, ids: &[String]) -> Result<(), String> {
        self.messages
            .lock()
            .unwrap()
            .retain(|(o, message)| o != owner || !ids.contains(&message.id));
        Ok(())
    }

    fn forget_conversation(&self, owner: &str, conversation_id: &str) -> Result<(), String> {
        self.messages
            .lock()
            .unwrap()
            .retain(|(o, message)| o != owner || message.conversation_id != conversation_id);
        Ok(())
    }
}

// ---- Desktop ----

#[derive(Clone)]
struct Desktop {
    relay: Router,
    user: &'static str,
    /// The `chatgpt-account-id` header, for a login with several workspaces.
    workspace: Option<&'static str>,
    accept_encoding: Option<&'static str>,
    signature: &'static str,
    /// The open chat is a Work chat.
    is_work: bool,
}

struct Reply {
    status: StatusCode,
    /// As it arrived.
    raw: Bytes,
    body: Bytes,
}

/// An answer that is still arriving.
struct OpenAnswer {
    stream: axum::body::BodyDataStream,
    received: Vec<u8>,
}

impl OpenAnswer {
    async fn until(&mut self, text: &str) {
        while !String::from_utf8_lossy(&self.received).contains(text) {
            let chunk = tokio::time::timeout(Duration::from_secs(5), self.stream.next()).await;
            self.received.extend(chunk.unwrap().unwrap().unwrap());
        }
    }

    fn answer(&self) -> Value {
        let body = Bytes::from(self.received.clone());
        Reply::plain(body).answer()
    }
}

impl Reply {
    fn plain(body: Bytes) -> Self {
        Self {
            status: StatusCode::OK,
            raw: body.clone(),
            body,
        }
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn text(&self) -> String {
        String::from_utf8(self.body.to_vec()).unwrap()
    }

    /// The last message the stream leaves behind.
    fn answer(&self) -> Value {
        let mut payload = Value::Null;
        let (mut path, mut op) = (String::new(), "add".to_string());
        for block in self.text().split("\n\n") {
            let Some(data) = block.lines().find_map(|line| line.strip_prefix("data: ")) else {
                continue;
            };
            let Ok(event) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            assert!(event.get("error").is_none_or(Value::is_null), "{data}");
            if !block.starts_with("event: delta\n") {
                continue;
            }
            path = event["p"].as_str().map_or(path, str::to_string);
            op = event["o"].as_str().map_or(op, str::to_string);
            apply(&mut payload, &path, &op, &event["v"]);
        }
        payload["message"].clone()
    }
}

fn apply(target: &mut Value, path: &str, op: &str, value: &Value) {
    match op {
        "patch" => {
            for step in value.as_array().unwrap() {
                let path = format!("{path}{}", step["p"].as_str().unwrap());
                apply(target, &path, step["o"].as_str().unwrap(), &step["v"]);
            }
        }
        "append" if value.is_string() => {
            let slot = target.pointer_mut(path).unwrap();
            *slot = json!(format!(
                "{}{}",
                slot.as_str().unwrap(),
                value.as_str().unwrap()
            ));
        }
        "append" => {
            let slot = target.pointer_mut(path).unwrap().as_object_mut().unwrap();
            slot.extend(value.as_object().unwrap().clone());
        }
        "add" | "replace" => match target.pointer_mut(path) {
            Some(slot) => *slot = value.clone(),
            None => {
                let (parent, key) = path.rsplit_once('/').unwrap();
                target.pointer_mut(parent).unwrap()[key] = value.clone();
            }
        },
        other => panic!("unexpected delta operation {other}"),
    }
}

impl Desktop {
    async fn signed_in(server: &Arc<ChatGpt>, pool: &Arc<Pool>) -> Self {
        let relay = DesktopBackendRelay::with_backend(server.serve().await)
            .with_chat_fallback(pool.clone());
        Self {
            relay: router(Arc::new(relay)),
            user: "user-a",
            workspace: None,
            accept_encoding: Some("gzip"),
            signature: ".x",
            is_work: server.is_work.load(Ordering::SeqCst),
        }
    }

    fn headers(&self) -> HeaderMap {
        let claims = json!({"https://api.openai.com/auth": {
            "chatgpt_account_id": "workspace-a", "chatgpt_user_id": self.user
        }});
        let token = format!(
            "x.{}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string()),
            self.signature
        );
        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
        for (name, value) in [
            ("accept-encoding", self.accept_encoding),
            ("chatgpt-account-id", self.workspace),
        ] {
            if let Some(value) = value {
                headers.insert(name, value.parse().unwrap());
            }
        }
        headers
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Response {
        let mut request = Request::builder().method(method).uri(path);
        *request.headers_mut().unwrap() = self.headers();
        let body = body.map_or(Body::empty(), |body| Body::from(body.to_string()));
        let request = request
            .header("content-type", "application/json")
            .body(body)
            .unwrap();
        self.relay.clone().oneshot(request).await.unwrap()
    }

    async fn read(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let response = self.call(method, path, body).await;
        let status = response.status();
        let is_packed = response.headers().contains_key("content-encoding");
        let raw = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = if is_packed { packed(&raw) } else { raw.clone() };
        Reply { status, raw, body }
    }

    async fn send(&self, mut body: Value) -> Reply {
        if self.is_work {
            body["conversation_origin"] = json!("tpp");
            body["is_merged_picker"] = json!(true);
            body["model"] = json!(WORK_MODEL);
        }
        self.read("POST", "/backend-api/f/conversation", Some(body))
            .await
    }

    async fn ask(&self, parent: &str, question: Value) -> Reply {
        self.send(ask_body(parent, question)).await
    }

    /// Asks for another answer to `question`.
    async fn again(&self, question: &str) -> Reply {
        self.send(again_body(question)).await
    }

    /// Asks and leaves the answer running.
    async fn start(&self, parent: &str, question: Value) -> OpenAnswer {
        let body = Some(ask_body(parent, question));
        let response = self.call("POST", "/backend-api/f/conversation", body).await;
        OpenAnswer {
            stream: response.into_body().into_data_stream(),
            received: Vec::new(),
        }
    }

    async fn stop(&self) -> Reply {
        let body = json!({"conversation_id": CHAT, "exclude_async_types": []});
        self.read("POST", "/backend-api/stop_conversation", Some(body))
            .await
    }

    async fn status(&self) -> String {
        let path = "/backend-api/conversation/chat-1/stream_status";
        let answer = self.read("GET", path, None).await.json();
        answer["status"].as_str().unwrap().to_string()
    }

    /// Waits until no answer runs any more.
    async fn finished(&self) {
        let complete = async {
            while self.status().await != "COMPLETE" {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let waited = tokio::time::timeout(Duration::from_secs(5), complete);
        waited.await.unwrap();
    }

    async fn has(&self, message: &str) -> bool {
        let path = format!("/backend-api/conversation/chat-1/messages/{message}/existence");
        match self.read("GET", &path, None).await.json()["status"].as_str() {
            Some("present") => true,
            Some("absent") => false,
            other => panic!("unexpected status {other:?}"),
        }
    }

    async fn tree(&self) -> Value {
        self.read("GET", "/backend-api/conversation/chat-1", None)
            .await
            .json()
    }

    async fn page(&self) -> Reply {
        let path = "/backend-api/conversations/chat-1?num_turns=20";
        self.read("GET", path, None).await
    }

    /// The messages the chat shows. Whatever Desktop can ask about them has to
    /// give the same picture: both forms of the history, the delivery check
    /// and the state of the answer.
    async fn messages(&self) -> Vec<Value> {
        let tree = self.tree().await;
        let mut messages = Vec::new();
        let mut at = tree["current_node"].as_str().unwrap();
        while let Some(message) = tree["mapping"][at].get("message").filter(|m| m.is_object()) {
            assert_eq!(id_of(message), at);
            messages.push(message.clone());
            at = tree["mapping"][at]["parent"].as_str().unwrap();
        }
        messages.reverse();

        let page = self.page().await;
        // Desktop reads the tree instead of a page that fails.
        if page.status != StatusCode::INTERNAL_SERVER_ERROR {
            let page = page.json();
            assert_eq!(page["messages"], json!(messages));
            assert_eq!(page["current_node"], tree["current_node"]);
        }
        for message in &messages {
            assert!(self.has(id_of(message)).await);
        }
        let is_running = self.status().await == "IS_STREAMING";
        let in_progress = messages.iter().filter(|m| m["status"] == "in_progress");
        assert!(in_progress.count() <= usize::from(is_running));
        messages
    }

    /// The text of the messages the chat shows.
    async fn shown(&self) -> Vec<String> {
        self.messages().await.iter().map(text_of).collect()
    }

    async fn limits(&self) -> Value {
        let origin = self.is_work.then_some("tpp");
        let body =
            json!({"conversation_id": CHAT, "conversation_origin": origin, "gizmo_id": null});
        self.read("POST", "/backend-api/conversation/init", Some(body))
            .await
            .json()
    }
}

fn ask_body(parent: &str, question: Value) -> Value {
    json!({
        "action": "next", "conversation_id": CHAT, "parent_message_id": parent,
        "messages": [question], "model": "gpt-6-2-thinking", "supported_encodings": ["v1"],
        "timezone": "Asia/Taipei"
    })
}

fn again_body(question: &str) -> Value {
    let mut body = ask_body(question, Value::Null);
    body["action"] = json!("variant");
    body["messages"] = json!([]);
    body
}

fn id_of(message: &Value) -> &str {
    message["id"].as_str().unwrap()
}

async fn set_up() -> (Arc<ChatGpt>, Arc<Pool>, Desktop) {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    (server, pool, desktop)
}

impl Desktop {
    /// Learns that the account is out, as when the chat is opened.
    async fn runs_out(&self, server: &ChatGpt) {
        server.out.store(true, Ordering::SeqCst);
        self.limits().await;
    }

    async fn has_quota_again(&self, server: &ChatGpt) {
        server.takes_messages_again();
        self.limits().await;
    }

    /// Asks a question that the pool answers. Returns the answer's id.
    async fn ask_pool(&self, pool: &Pool, parent: &str, id: &str, answer: &'static str) -> String {
        let question = message(id, "user", &format!("Question {id}"));
        pool.will(Script::Says(answer));
        let reply = self.ask(parent, question).await.answer();
        assert_eq!(text_of(&reply), answer);
        id_of(&reply).to_string()
    }

    /// Asks a question that ChatGPT answers. Returns the answer's id.
    async fn ask_chatgpt(&self, parent: &str, id: &str) -> String {
        let question = message(id, "user", &format!("Question {id}"));
        let reply = self.ask(parent, question).await.answer();
        assert_eq!(text_of(&reply), "ChatGPT says hello.");
        id_of(&reply).to_string()
    }
}

// ---- Behaviour ----

#[tokio::test]
async fn an_account_with_quota_is_answered_by_chatgpt_and_nothing_is_kept() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Hello"))
        .await;
    assert_eq!(text_of(&reply.answer()), "ChatGPT says hello.");
    assert_eq!(
        server.sends()[0],
        ask_body("server-a1", server.sends()[0]["messages"][0].clone())
    );
    assert!(pool.asked.lock().unwrap().is_empty());
    assert!(pool.store.messages.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_chat_goes_on_while_the_account_is_out_and_is_handed_back_afterwards() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    server.out.store(true, Ordering::SeqCst);
    assert_eq!(desktop.limits().await["blocked_features"], json!([]));

    pool.will(Script::Says("Your cat is Mochi."));
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Name of my cat?"))
        .await;
    let first = reply.answer();
    assert_eq!(text_of(&first), "Your cat is Mochi.");
    assert_eq!(first["status"], "finished_successfully");
    assert!(reply.text().ends_with("data: [DONE]\n\n"));
    assert_eq!(
        pool.asked_texts(0),
        ["My cat is called Mochi.", "Nice name.", "Name of my cat?"]
    );

    pool.will(Script::Says("You are welcome."));
    let reply = desktop
        .ask(id_of(&first), message("q3", "user", "Thanks"))
        .await;
    let second = reply.answer();
    assert_eq!(pool.asked_texts(1).len(), 5);
    let all = [
        "My cat is called Mochi.",
        "Nice name.",
        "Name of my cat?",
        "Your cat is Mochi.",
        "Thanks",
        "You are welcome.",
    ];
    assert_eq!(desktop.shown().await, all);
    assert!(
        server.sends().is_empty(),
        "ChatGPT is not asked while the account is out"
    );

    server.out.store(false, Ordering::SeqCst);
    desktop.limits().await;
    let reply = desktop
        .ask(id_of(&second), message("q4", "user", "Back again"))
        .await;
    assert_eq!(text_of(&reply.answer()), "ChatGPT says hello.");
    let expected = [&all[..], &["Back again", "ChatGPT says hello."]].concat();
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
    assert!(pool.store.messages.lock().unwrap().is_empty());
}

/// The events are the ones the Codex backend sent for a question that needed a
/// search.
#[tokio::test]
async fn an_answer_from_the_web_keeps_its_links_in_the_chat_and_at_chatgpt() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let answer =
        "Three days off. ([example.com](https://example.com/days?utm_source=openai#page=1))";
    let words = "I will look it up.";
    let message_item = |id: &str, phase: &str, content: Value| {
        json!({"id": id, "type": "message", "role": "assistant", "phase": phase,
            "content": content})
    };
    let text = |text: &str| json!([{"type": "output_text", "text": text, "annotations": []}]);
    let delta = |index: u64, id: &str, text: &str| {
        json!({"type": "response.output_text.delta", "item_id": id, "output_index": index,
            "content_index": 0, "delta": text})
    };
    let search = |status: &str| json!({"id": "ws_1", "type": "web_search_call", "status": status});
    let events = [
        json!({"type": "response.created", "response": {"id": "resp_1"}}),
        json!({"type": "response.output_item.added", "output_index": 0,
            "item": message_item("msg_0", "commentary", json!([]))}),
        delta(0, "msg_0", words),
        json!({"type": "response.output_item.done", "output_index": 0,
            "item": message_item("msg_0", "commentary", text(words))}),
        json!({"type": "response.output_item.added", "output_index": 1,
            "item": search("in_progress")}),
        json!({"type": "response.web_search_call.in_progress", "item_id": "ws_1",
            "output_index": 1}),
        json!({"type": "response.web_search_call.searching", "item_id": "ws_1",
            "output_index": 1}),
        json!({"type": "response.web_search_call.completed", "item_id": "ws_1",
            "output_index": 1}),
        json!({"type": "response.output_item.done", "output_index": 1,
            "item": search("completed")}),
        json!({"type": "response.output_item.added", "output_index": 2,
            "item": message_item("msg_2", "final_answer", json!([]))}),
        delta(2, "msg_2", &answer[..16]),
        delta(2, "msg_2", &answer[16..]),
        json!({"type": "response.output_text.annotation.added", "item_id": "msg_2",
            "output_index": 2, "content_index": 0, "annotation_index": 0,
            "annotation": {"type": "url_citation", "start_index": 16, "end_index": 80,
                "title": "Days off", "url": "https://example.com/days"}}),
        json!({"type": "response.metadata", "response_id": "resp_1", "metadata": {}}),
        json!({"type": "response.output_item.done", "output_index": 2,
            "item": message_item("msg_2", "final_answer", text(answer))}),
    ];
    let (feed, script) = mpsc::unbounded_channel();
    for value in events {
        feed.send(event(value)).unwrap();
    }
    feed.send(completed_event()).unwrap();
    pool.will(Script::Fed(script));

    let question = message("q2", "user", "How long is the holiday?");
    let reply = desktop.ask("server-a1", question).await;
    assert!(!reply.text().contains(words));
    let reply = reply.answer();
    assert_eq!(text_of(&reply), answer);
    assert_eq!(reply["status"], "finished_successfully");
    assert_eq!(desktop.shown().await.last().unwrap(), answer);
    let told = pool.asked.lock().unwrap()[0].input[0].to_string();
    assert!(told.contains("Asia/Taipei"), "{told}");

    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(id_of(&reply), "q3").await;
    assert!(server.texts().contains(&answer.to_string()));
}

async fn set_up_work() -> (Arc<ChatGpt>, Arc<Pool>, Desktop) {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    server.is_work.store(true, Ordering::SeqCst);
    let desktop = Desktop::signed_in(&server, &pool).await;
    (server, pool, desktop)
}

/// Desktop starts every cloud chat as a Work chat.
#[tokio::test]
async fn a_work_chat_goes_on_while_the_account_is_out_and_is_handed_back_afterwards() {
    let (server, pool, desktop) = set_up_work().await;
    // An answer that took tools to find.
    let mut thought = message("work-1", "assistant", "Let me look that up.");
    thought["channel"] = json!("commentary");
    let mut call = message("work-2", "assistant", "search(weather)");
    call["recipient"] = json!("web.run");
    let mut answer = message("work-4", "assistant", "It rains.");
    answer["channel"] = json!("final");
    let mut parent = "server-a1".to_string();
    for step in [
        message("work-0", "user", "Weather?"),
        thought,
        call,
        message("work-3", "tool", "rain, 17 degrees"),
        answer,
    ] {
        parent = id_of(&server.has(&parent, step)).to_string();
    }

    server.out.store(true, Ordering::SeqCst);
    let limits = desktop.limits().await;
    assert_eq!(limits["blocked_features"], json!([]));
    assert_eq!(limits["banner_info"], Value::Null);
    assert_eq!(limits["default_model_slug"], WORK_MODEL);

    pool.will(Script::Says("Yes, take one."));
    let question = message("q2", "user", "Do I need an umbrella?");
    let answer = desktop.ask("work-4", question).await.answer();
    assert_eq!(text_of(&answer), "Yes, take one.");
    assert_eq!(answer["metadata"]["model_slug"], WORK_MODEL);
    assert_eq!(pool.asked.lock().unwrap()[0].chat_model, WORK_MODEL);
    assert_eq!(
        pool.asked_texts(0),
        [
            "My cat is called Mochi.",
            "Nice name.",
            "Weather?",
            "It rains.",
            "Do I need an umbrella?"
        ],
        "the steps in between are not part of the talk"
    );
    let shown = desktop.shown().await;
    assert_eq!(shown.len(), 9);
    assert!(shown.ends_with(&["Do I need an umbrella?".into(), "Yes, take one.".into()]));
    assert!(server.sends().is_empty());

    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(id_of(&answer), "q3").await;
    let sent = server.sends().pop().unwrap();
    assert_eq!(sent["conversation_origin"], "tpp");
    assert_eq!(sent["model"], WORK_MODEL);
    let expected = [
        &shown[..],
        &["Question q3".into(), "ChatGPT says hello.".into()],
    ]
    .concat();
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
    assert_eq!(pool.kept(), 0);
}

#[tokio::test]
async fn a_refused_work_message_is_answered_by_the_pool_in_the_same_request() {
    let (server, pool, desktop) = set_up_work().await;
    let limit = json!({"code": "work_usage_limit_exceeded", "message": "limit"});
    server.refuses(429, json!({"detail": limit}));
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    // Now it is known, so ChatGPT is not asked again.
    desktop.ask_pool(&pool, &last, "q3", "Three.").await;
    assert_eq!(server.sends().len(), 1);
}

#[tokio::test]
async fn the_answer_that_uses_up_the_work_quota_hands_over_to_the_pool() {
    let (server, pool, desktop) = set_up_work().await;
    server.out.store(true, Ordering::SeqCst);
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Hello"))
        .await;
    assert!(
        !reply.text().contains("codex_rate_limit"),
        "{}",
        reply.text()
    );
    let last = desktop
        .ask_pool(&pool, id_of(&reply.answer()), "q3", "Three.")
        .await;
    // Plain chats have a quota of their own.
    let mut plain = desktop.clone();
    plain.is_work = false;
    plain.ask_chatgpt(&last, "q4").await;
    assert_eq!((pool.times_asked(), server.sends().len()), (1, 2));
}

#[tokio::test]
async fn a_refused_send_is_answered_by_the_pool_in_the_same_request() {
    for refusal in [
        (
            429,
            json!({"detail": {"code": "usage_limit", "message": "limit"}}),
        ),
        (200, json!({"error": "limit", "error_code": "usage_limit"})),
    ] {
        let (server, pool) = (ChatGpt::with_history(), Pool::ready());
        let desktop = Desktop::signed_in(&server, &pool).await;
        *server.refuse_with.lock().unwrap() = Some(refusal);
        pool.will(Script::Says("From the pool."));
        let reply = desktop
            .ask("server-a1", message("q2", "user", "Hello"))
            .await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(text_of(&reply.answer()), "From the pool.");
    }
}

#[tokio::test]
async fn when_nobody_has_quota_chatgpt_speaks_for_itself() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    let refusal = json!({"detail": {"code": "usage_limit", "message": "limit"}});
    *server.refuse_with.lock().unwrap() = Some((429, refusal.clone()));
    pool.will(Script::Fails(PoolError::AllExhausted {
        resets_at_ms: None,
    }));
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Hello"))
        .await;
    assert_eq!(
        (reply.status, reply.json()),
        (StatusCode::TOO_MANY_REQUESTS, refusal)
    );
    assert!(pool.store.messages.lock().unwrap().is_empty());
    assert_eq!(server.sends().len(), 1);
}

#[tokio::test]
async fn a_stopped_answer_keeps_its_text() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    server.out.store(true, Ordering::SeqCst);
    desktop.limits().await;
    let (feed, script) = Feed::new();
    pool.will(script);
    feed.says("Half an answer");
    let question = message("q2", "user", "Tell me a story");
    let mut answer = desktop.start("server-a1", question).await;
    answer.until("answer\"").await;
    assert_eq!(desktop.status().await, "IS_STREAMING");
    assert_eq!(desktop.stop().await.status, StatusCode::OK);
    drop(answer);
    assert_eq!(desktop.shown().await[3], "Half an answer");
    let tree = desktop.tree().await;
    let current = tree["current_node"].as_str().unwrap();
    let last = &tree["mapping"][current]["message"];
    assert_eq!(last["status"], "finished_partial_completion");
    assert_eq!(last["end_turn"], true);
}

#[tokio::test]
async fn a_question_whose_answer_broke_off_can_be_retried() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    server.out.store(true, Ordering::SeqCst);
    desktop.limits().await;
    pool.will(Script::BreaksOff);
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Name of my cat?"))
        .await;
    assert!(reply.text().contains("\"error\""));
    assert!(desktop.has("q2").await);

    pool.will(Script::Says("Mochi."));
    let reply = desktop.again("q2").await;
    assert_eq!(text_of(&reply.answer()), "Mochi.");
    assert_eq!(pool.asked_texts(1).last().unwrap(), "Name of my cat?");
    assert_eq!(desktop.shown().await[2..], ["Name of my cat?", "Mochi."]);
}

// ---- Pictures ----

fn png(shade: u8) -> Vec<u8> {
    let picture = image::RgbImage::from_pixel(6, 4, image::Rgb([shade, 20, 30]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn picture_question(id: &str, file: &str, text: &str) -> Value {
    let mut question = message(id, "user", text);
    question["content"] = json!({"content_type": "multimodal_text", "parts": [
        {"content_type": "image_asset_pointer", "asset_pointer": format!("sediment://{file}"),
         "width": 6, "height": 4, "size_bytes": 80},
        text
    ]});
    question["metadata"] = json!({"attachments": [
        {"id": file, "name": "cat.png", "mime_type": "image/png", "size": 80, "width": 6, "height": 4}
    ]});
    question
}

impl Pool {
    fn asked_pictures(&self, index: usize) -> Vec<Vec<u8>> {
        self.asked.lock().unwrap()[index]
            .input
            .iter()
            .flat_map(|item| item["content"].as_array().unwrap().clone())
            .filter(|part| part["type"] == "input_image")
            .map(|part| {
                let url = part["image_url"].as_str().unwrap().to_string();
                let (kind, encoded) = url.split_once(";base64,").unwrap();
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .unwrap();
                let format = image::guess_format(&bytes).unwrap();
                assert_eq!(kind, format!("data:{}", format.to_mime_type()));
                bytes
            })
            .collect()
    }
}

#[tokio::test]
async fn a_picture_reaches_the_pool_stays_in_the_chat_and_goes_back_with_it() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    server.out.store(true, Ordering::SeqCst);
    desktop.limits().await;
    let bytes = png(200);
    server
        .files
        .lock()
        .unwrap()
        .insert("file_cat".into(), bytes.clone());

    pool.will(Script::Says("That is Mochi."));
    let question = picture_question("q2", "file_cat", "Who is this?");
    let reply = desktop.ask("server-a1", question.clone()).await;
    let answer = reply.answer();
    assert_eq!(text_of(&answer), "That is Mochi.");
    assert_eq!(pool.asked_pictures(0), std::slice::from_ref(&bytes));

    let tree = desktop.tree().await;
    let shown = &tree["mapping"]["q2"]["message"];
    assert_eq!(shown["content"], question["content"]);
    assert_eq!(
        shown["metadata"]["attachments"],
        question["metadata"]["attachments"]
    );
    assert_eq!(
        desktop.page().await.json()["messages"][2]["content"],
        question["content"]
    );

    pool.will(Script::Says("Ginger."));
    let reply = desktop
        .ask(id_of(&answer), message("q3", "user", "What colour?"))
        .await;
    assert_eq!(pool.asked_pictures(1), [bytes]);

    server.out.store(false, Ordering::SeqCst);
    desktop.limits().await;
    desktop
        .ask(id_of(&reply.answer()), message("q4", "user", "Thanks"))
        .await;
    let sent = server.sends().pop().unwrap();
    assert_eq!(sent["parent_message_id"], "server-a1");
    assert_eq!(sent["messages"].as_array().unwrap().len(), 5);
    assert_eq!(sent["messages"][0]["content"], question["content"]);
    assert_eq!(
        sent["messages"][0]["metadata"]["attachments"],
        question["metadata"]["attachments"]
    );
    assert_eq!(desktop.shown().await.len(), 8);
}

#[tokio::test]
async fn a_picture_that_cannot_be_read_is_not_answered_blindly() {
    let (server, pool) = (ChatGpt::with_history(), Pool::ready());
    let desktop = Desktop::signed_in(&server, &pool).await;
    server.out.store(true, Ordering::SeqCst);
    desktop.limits().await;
    let question = picture_question("q2", "file_gone", "Who is this?");
    let reply = desktop.ask("server-a1", question).await;
    assert!(reply.text().contains("The picture could not be read"));
    assert!(pool.asked.lock().unwrap().is_empty());
}

// ---- What ChatGPT does with the turns it gets back ----

const START: [&str; 2] = ["My cat is called Mochi.", "Nice name."];

fn after_start(rest: &[&str]) -> Vec<String> {
    let start = START.iter().chain(rest);
    start.map(|text| text.to_string()).collect()
}

#[tokio::test]
async fn turns_chatgpt_ignores_stay_in_their_places_and_are_sent_three_times_at_most() {
    let (server, pool, desktop) = set_up().await;
    server.forgets_history.store(true, Ordering::SeqCst);
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    let last = desktop.ask_chatgpt(&last, "q3").await;
    let mut expected = after_start(&["Question q2", "Two.", "Question q3", "ChatGPT says hello."]);
    assert_eq!(desktop.shown().await, expected);

    desktop.runs_out(&server).await;
    let mut last = desktop.ask_pool(&pool, &last, "q4", "Four.").await;
    expected.push("Question q4".into());
    assert_eq!(pool.asked_texts(1), expected);
    expected.push("Four.".into());
    assert_eq!(desktop.shown().await, expected);

    desktop.has_quota_again(&server).await;
    for id in ["q5", "q6", "q7", "q8"] {
        last = desktop.ask_chatgpt(&last, id).await;
        expected.extend([format!("Question {id}"), "ChatGPT says hello.".into()]);
        assert_eq!(desktop.shown().await, expected);
    }
    assert_eq!((server.times_sent("q2"), server.times_sent("q4")), (3, 3));
    assert_eq!(server.last_sent().len(), 1);
    assert_eq!(server.texts().len(), 2 + 5 * 2);
}

#[tokio::test]
async fn a_chat_goes_on_even_if_chatgpt_rejects_the_turns_sent_along() {
    let (server, pool, desktop) = set_up().await;
    server.rejects_history.store(true, Ordering::SeqCst);
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    let mut statuses = Vec::new();
    for _ in 0..5 {
        let reply = desktop.ask(&last, message("q3", "user", "Question q3"));
        statuses.push(reply.await.status.as_u16());
    }
    assert!(statuses.contains(&200), "{statuses:?}");
}

#[tokio::test]
async fn a_chat_goes_on_even_if_the_rejected_turns_are_further_up() {
    let (server, pool, desktop) = set_up().await;
    server.rejects_history.store(true, Ordering::SeqCst);
    desktop.runs_out(&server).await;
    desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    server.has("server-a1", message("phone-q", "user", "From the phone"));
    server.has("phone-q", message("phone-a", "assistant", "Hello, phone."));
    desktop.ask_chatgpt("phone-a", "q3").await;
    let expected = after_start(&[
        "Question q2",
        "Two.",
        "From the phone",
        "Hello, phone.",
        "Question q3",
        "ChatGPT says hello.",
    ]);
    assert_eq!(desktop.shown().await, expected);
}

#[tokio::test]
async fn a_page_that_does_not_reach_back_to_the_local_turns_makes_way_for_the_tree() {
    let (server, pool, desktop) = set_up().await;
    server.forgets_history.store(true, Ordering::SeqCst);
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    let last = desktop.ask_chatgpt(&last, "q3").await;
    desktop.ask_chatgpt(&last, "q4").await;
    for (size, status) in [(4, StatusCode::INTERNAL_SERVER_ERROR), (5, StatusCode::OK)] {
        server.page_size.store(size, Ordering::SeqCst);
        assert_eq!(desktop.page().await.status, status, "with {size} messages");
    }
    server.page_size.store(0, Ordering::SeqCst);
    assert_eq!(desktop.shown().await.len(), 8);
}

#[tokio::test]
async fn turns_chatgpt_takes_at_the_second_try_are_in_the_chat_once() {
    let (server, pool, desktop) = set_up().await;
    server.forgets_history.store(true, Ordering::SeqCst);
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    let last = desktop.ask_chatgpt(&last, "q3").await;
    server.forgets_history.store(false, Ordering::SeqCst);
    let last = desktop.ask_chatgpt(&last, "q4").await;
    desktop.ask_chatgpt(&last, "q5").await;
    let mut shown = desktop.shown().await;
    assert_eq!(shown, server.texts());
    assert_eq!(pool.kept(), 0);
    shown.sort();
    shown.dedup();
    assert_eq!(
        shown.len(),
        2 + 4 + 2,
        "each question and each answer is there"
    );
}

/// The forms in which ChatGPT can say that nothing is left.
fn refusals() -> [(u16, Value); 3] {
    let mut notice = message("refusal-1", "assistant", "You have hit your limit.");
    notice["metadata"] = json!({"error_metadata": {"error_code": "usage_limit"}});
    [
        (
            429,
            json!({"detail": {"code": "usage_limit", "message": "limit"}}),
        ),
        (200, json!({"error": "limit", "error_code": "usage_limit"})),
        (
            200,
            json!({"message": notice, "conversation_id": CHAT, "error": null}),
        ),
    ]
}

#[tokio::test]
async fn a_question_chatgpt_refused_but_kept_is_in_the_chat_once() {
    for (status, refusal) in refusals() {
        let (server, pool, desktop) = set_up().await;
        server.keeps_refused.store(true, Ordering::SeqCst);
        server.refuses(status, refusal.clone());
        let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        let expected = after_start(&["Question q2", "Two."]);
        assert_eq!(desktop.shown().await, expected, "after {refusal}");
        // Without reading the history in between, as when the chat stays open.
        let last = desktop.ask_pool(&pool, &last, "q3", "Three.").await;
        assert_eq!(pool.asked_texts(1).len(), 5);

        desktop.has_quota_again(&server).await;
        let last = desktop.ask_chatgpt(&last, "q4").await;
        let expected = after_start(&[
            "Question q2",
            "Two.",
            "Question q3",
            "Three.",
            "Question q4",
            "ChatGPT says hello.",
        ]);
        assert_eq!(server.texts(), expected);
        assert_eq!(desktop.shown().await, expected);
        assert_eq!(pool.kept(), 0);

        // The turns that were sent along with a refused question stay too.
        server.refuses(status, refusal.clone());
        let last = desktop.ask_pool(&pool, &last, "q5", "Five.").await;
        server.keeps_refused.store(false, Ordering::SeqCst);
        desktop.limits().await;
        let last = desktop.ask_pool(&pool, &last, "q6", "Six.").await;
        desktop.has_quota_again(&server).await;
        desktop.ask_chatgpt(&last, "q7").await;
        assert_eq!(server.texts().len(), 14);
        assert_eq!(desktop.shown().await, server.texts());
    }
}

#[tokio::test]
async fn a_question_chatgpt_kept_while_nobody_had_quota_can_be_retried() {
    let (server, pool, desktop) = set_up().await;
    let (status, refusal) = refusals()[0].clone();
    server.refuses(status, refusal);
    server.keeps_refused.store(true, Ordering::SeqCst);
    pool.will(Script::Fails(PoolError::NoOtherAccount));
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Question q2"))
        .await;
    assert_eq!(reply.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(desktop.has("q2").await);
    pool.will(Script::Says("Two."));
    desktop.again("q2").await;
    assert_eq!(desktop.shown().await, after_start(&["Question q2", "Two."]));
}

#[tokio::test]
async fn messages_chatgpt_refused_for_quota_still_reach_it_later() {
    let (server, pool, desktop) = set_up().await;
    let (status, refusal) = refusals()[0].clone();
    server.refuses(status, refusal);
    let mut last = "server-a1".to_string();
    // `init` sees no limit, so ChatGPT is tried first every time.
    for id in ["q2", "q3", "q4", "q5", "q6"] {
        desktop.limits().await;
        last = desktop.ask_pool(&pool, &last, id, "From the pool.").await;
    }
    assert_eq!(server.sends().len(), 5);
    let before = desktop.shown().await;
    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(&last, "q7").await;
    assert_eq!(
        server.texts().len(),
        before.len() + 2,
        "{:?}",
        server.texts()
    );
}

// ---- Branches ----

fn children(tree: &Value, id: &str) -> Vec<String> {
    let children = tree["mapping"][id]["children"].as_array().unwrap();
    children
        .iter()
        .map(|id| id.as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn an_edited_local_question_takes_the_first_ones_place() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let old = desktop.ask_pool(&pool, "server-a1", "q2", "Old.").await;
    let new = desktop.ask_pool(&pool, "server-a1", "q2b", "New.").await;
    assert_eq!(pool.asked_texts(1), after_start(&["Question q2b"]));
    let edited = after_start(&["Question q2b", "New."]);
    assert_eq!(desktop.shown().await, edited);

    desktop.has_quota_again(&server).await;
    let last = desktop.ask_chatgpt(&new, "q3").await;
    assert_eq!(server.times_sent("q2"), 0);
    for _ in 0..2 {
        let expected = [
            &edited[..],
            &["Question q3".into(), "ChatGPT says hello.".into()],
        ]
        .concat();
        assert_eq!(desktop.shown().await, expected);
        assert_eq!(server.texts(), expected);
        let tree = desktop.tree().await;
        let mut branches = children(&tree, "server-a1");
        branches.sort();
        assert_eq!(branches, ["q2", "q2b"], "the first question is still there");
        assert_eq!(children(&tree, "q2"), std::slice::from_ref(&old));
    }

    desktop.ask_chatgpt(&last, "q4").await;
    assert_eq!(desktop.shown().await, server.texts());
    // Going back to the first question and on from there.
    desktop.ask_chatgpt(&old, "q5").await;
    let expected = after_start(&["Question q2", "Old.", "Question q5", "ChatGPT says hello."]);
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
}

#[tokio::test]
async fn a_local_question_edited_with_quota_back_is_gone_from_the_chat() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let first = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let old = desktop.ask_pool(&pool, &first, "q3", "Three.").await;
    desktop.has_quota_again(&server).await;

    // The second question, whose answer above it ChatGPT does not have yet.
    let last = desktop.ask_chatgpt(&first, "q3b").await;
    let edited = ["Question q2", "Two.", "Question q3b", "ChatGPT says hello."];
    assert_eq!(server.texts(), after_start(&edited));
    assert_eq!(desktop.shown().await, after_start(&edited));
    assert_eq!(desktop.tree().await["mapping"][&old]["parent"], "q3");
    desktop.ask_chatgpt(&last, "q4").await;
    assert_eq!(desktop.shown().await, server.texts());

    // And the first one, for which there is nothing to bring along.
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    let last = desktop.ask_chatgpt("server-a1", "q2b").await;
    assert_eq!(server.last_sent().len(), 1);
    let edited = after_start(&["Question q2b", "ChatGPT says hello."]);
    assert_eq!(desktop.shown().await, edited);
    assert_eq!(children(&desktop.tree().await, "server-a1").len(), 2);
    desktop.ask_chatgpt(&last, "q3").await;
    assert_eq!(server.last_sent().len(), 1);
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn a_question_of_chatgpts_can_be_edited_while_the_account_is_out() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let last = desktop
        .ask_pool(&pool, "root", "q1b", "Another start.")
        .await;
    assert_eq!(pool.asked_texts(0), ["Question q1b"]);
    assert_eq!(desktop.shown().await, ["Question q1b", "Another start."]);
    assert_eq!(
        children(&desktop.tree().await, "root"),
        ["server-q1", "q1b"]
    );

    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(&last, "q2").await;
    assert_eq!(server.texts().len(), 4);
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn regenerating_a_local_answer_from_the_pool_keeps_both() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let first = desktop.ask_pool(&pool, "server-a1", "q2", "First.").await;
    pool.will(Script::Says("Second."));
    let second = desktop.again("q2").await.answer();
    assert_eq!(pool.asked_texts(1), after_start(&["Question q2"]));
    assert_eq!(
        desktop.shown().await,
        after_start(&["Question q2", "Second."])
    );
    let answers = [first.as_str(), id_of(&second)];
    assert_eq!(children(&desktop.tree().await, "q2"), answers);

    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(id_of(&second), "q3").await;
    let expected = after_start(&[
        "Question q2",
        "Second.",
        "Question q3",
        "ChatGPT says hello.",
    ]);
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
}

#[tokio::test]
async fn regenerating_chatgpts_answer_from_the_pool_replaces_it_in_the_chat() {
    for is_known_to_be_out in [true, false] {
        let (server, pool, desktop) = set_up().await;
        if is_known_to_be_out {
            desktop.runs_out(&server).await;
        } else {
            let (status, refusal) = refusals()[0].clone();
            server.refuses(status, refusal);
        }
        pool.will(Script::Says("Mochi is a good name."));
        let answer = desktop.again("server-q1").await.answer();
        assert_eq!(pool.asked_texts(0), [START[0]]);
        let expected = [START[0], "Mochi is a good name."];
        assert_eq!(desktop.shown().await, expected);
        let answers = ["server-a1", id_of(&answer)];
        assert_eq!(children(&desktop.tree().await, "server-q1"), answers);

        let last = desktop.ask_pool(&pool, id_of(&answer), "q2", "Two.").await;
        desktop.has_quota_again(&server).await;
        desktop.ask_chatgpt(&last, "q3").await;
        let expected = [
            &expected[..],
            &["Question q2", "Two.", "Question q3", "ChatGPT says hello."],
        ]
        .concat();
        assert_eq!(server.texts(), expected);
        assert_eq!(desktop.shown().await, expected);
    }
}

#[tokio::test]
async fn regenerating_a_local_answer_with_quota_back_brings_the_question_to_chatgpt() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let first = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.ask_pool(&pool, &first, "q3", "Three.").await;
    desktop.has_quota_again(&server).await;
    let mut body = again_body("q3");
    body["regeneration_source"] = json!("try_again");
    body["variant_purpose"] = json!("none");
    let reply = desktop.send(body).await;
    assert_eq!(text_of(&reply.answer()), "ChatGPT says hello.");

    let sent = server.sends().pop().unwrap();
    assert_eq!(
        (&sent["action"], &sent["parent_message_id"]),
        (&json!("next"), &json!("server-a1"))
    );
    assert!(sent.get("regeneration_source").is_none() && sent.get("variant_purpose").is_none());
    let expected = after_start(&["Question q2", "Two.", "Question q3", "ChatGPT says hello."]);
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
    let last = reply.answer();
    desktop.ask_chatgpt(id_of(&last), "q4").await;
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn regenerating_an_earlier_local_answer_with_quota_back_leaves_the_rest_behind() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let first = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let second = desktop.ask_pool(&pool, &first, "q3", "Three.").await;
    desktop.has_quota_again(&server).await;
    let answer = desktop.again("q2").await.answer();
    let expected = after_start(&["Question q2", "ChatGPT says hello."]);
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
    assert_eq!(desktop.tree().await["mapping"][&second]["parent"], "q3");
    desktop.ask_chatgpt(id_of(&answer), "q4").await;
    assert_eq!(server.last_sent().len(), 1);
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn an_unanswered_question_asked_again_leaves_the_later_ones_behind() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    pool.will(Script::BreaksOff);
    desktop
        .ask("server-a1", message("q2", "user", "Question q2"))
        .await;
    desktop.ask_pool(&pool, "q2", "q3", "Three.").await;
    desktop.has_quota_again(&server).await;
    desktop.again("q2").await;
    assert_eq!(
        server.texts(),
        after_start(&["Question q2", "ChatGPT says hello."])
    );
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn a_chat_with_turns_chatgpt_ignored_can_be_edited_and_regenerated() {
    let expected = |rest: &[&str]| after_start(&[&["Question q2", "Two."], rest].concat());
    for is_out in [true, false] {
        let (server, pool, desktop) = set_up().await;
        server.forgets_history.store(true, Ordering::SeqCst);
        desktop.runs_out(&server).await;
        let local = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        desktop.has_quota_again(&server).await;
        desktop.ask_chatgpt(&local, "q3").await;
        assert_eq!(desktop.tree().await["mapping"]["q3"]["parent"], local);

        let answer = if is_out {
            "From the pool."
        } else {
            "ChatGPT says hello."
        };
        if is_out {
            desktop.runs_out(&server).await;
            pool.will(Script::Says(answer));
        }
        desktop.again("q3").await;
        assert_eq!(desktop.shown().await, expected(&["Question q3", answer]));
        // Desktop takes the parent from the history it was shown.
        if is_out {
            desktop.ask_pool(&pool, &local, "q3b", answer).await;
        } else {
            desktop.ask_chatgpt(&local, "q3b").await;
        }
        assert_eq!(desktop.shown().await, expected(&["Question q3b", answer]));
    }
}

#[tokio::test]
async fn a_branch_the_user_went_back_to_stays_even_if_chatgpt_ignores_it() {
    let (server, pool, desktop) = set_up().await;
    server.forgets_history.store(true, Ordering::SeqCst);
    desktop.runs_out(&server).await;
    let old = desktop.ask_pool(&pool, "server-a1", "q2", "Old.").await;
    desktop.ask_pool(&pool, "server-a1", "q2b", "New.").await;
    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(&old, "q3").await;
    let expected = after_start(&["Question q2", "Old.", "Question q3", "ChatGPT says hello."]);
    assert_eq!(desktop.shown().await, expected);
}

/// ChatGPT has an edited question, but what came after the send went wrong.
/// Returns what the chat shows then.
async fn shown_after_an_edit(trouble: &str) -> Vec<String> {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    desktop.ask_pool(&pool, "server-a1", "q2", "Old.").await;
    desktop.has_quota_again(&server).await;
    let edited = message("q2b", "user", "Question q2b");
    match trouble {
        "Desktop stops before the first word" => {
            server.is_slow.store(true, Ordering::SeqCst);
            let asking = tokio::spawn({
                let desktop = desktop.clone();
                async move { desktop.ask("server-a1", edited).await }
            });
            while server.sends().is_empty() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            asking.abort();
            assert!(asking.await.is_err());
            server.is_slow.store(false, Ordering::SeqCst);
        }
        "the history could not be read" => {
            server.fails_reading.store(true, Ordering::SeqCst);
            desktop.ask_chatgpt("server-a1", "q2b").await;
            server.fails_reading.store(false, Ordering::SeqCst);
        }
        _ => {
            let (status, refusal) = refusals()[0].clone();
            server.refuses(status, refusal);
            server.keeps_refused.store(true, Ordering::SeqCst);
            pool.will(Script::Fails(PoolError::Failed("no connection".into())));
            desktop.ask("server-a1", edited).await;
        }
    }
    assert!(server.texts().contains(&"Question q2b".to_string()));
    desktop.shown().await
}

#[tokio::test]
async fn an_edited_question_stays_gone_whatever_happens_to_the_answer() {
    let mut came_back = Vec::new();
    for trouble in [
        "Desktop stops before the first word",
        "the history could not be read",
        "ChatGPT refuses it and the pool fails",
    ] {
        let shown = shown_after_an_edit(trouble).await;
        if shown.contains(&"Question q2".to_string()) {
            came_back.push((trouble, shown));
        }
    }
    assert!(came_back.is_empty(), "{came_back:#?}");
}

#[tokio::test]
async fn feedback_on_an_answer_reaches_the_pool() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    desktop.ask_pool(&pool, "server-a1", "q2", "First.").await;
    let mut feedback = message("feedback-1", "user", "Shorter, please.");
    feedback["metadata"] = json!({
        "is_visually_hidden_from_conversation": true, "is_contextual_retry_user_message": true
    });
    let mut body = again_body("q2");
    body["messages"] = json!([feedback]);
    pool.will(Script::Says("Second."));
    let reply = desktop.send(body).await;
    assert_eq!(text_of(&reply.answer()), "Second.");
    assert_eq!(
        desktop.shown().await,
        after_start(&["Question q2", "Second."])
    );
    let asked = pool.asked_texts(1).concat();
    assert!(asked.contains("Shorter, please."), "{asked}");
}

// ---- Who answers ----

#[tokio::test]
async fn sending_too_much_at_once_is_not_taken_for_a_lack_of_quota() {
    let (server, pool, desktop) = set_up().await;
    server.usage_out.store(true, Ordering::SeqCst);
    desktop.read("GET", "/backend-api/wham/usage", None).await;
    // The chat itself has no limit, so ChatGPT is asked first.
    desktop.limits().await;
    for reason in [
        "Too many concurrent requests. Try again in a moment.",
        "Unusual activity has been detected from your device.",
    ] {
        let refusal = json!({ "detail": reason });
        server.refuses(429, refusal.clone());
        let question = message("q2", "user", "Hello");
        let reply = desktop.ask("server-a1", question).await;
        assert_eq!(
            (reply.status, reply.json()),
            (StatusCode::TOO_MANY_REQUESTS, refusal)
        );
        assert_eq!((pool.times_asked(), pool.kept()), (0, 0));
    }

    // Any other 429 now means that the account is out.
    server.refuses(429, json!({"detail": "Something new."}));
    desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    assert_eq!(server.sends().len(), 3);
    desktop.ask_pool(&pool, "server-a1", "q3", "Three.").await;
    assert_eq!(
        server.sends().len(),
        3,
        "ChatGPT is not tried again at once"
    );
}

#[tokio::test]
async fn used_up_codex_usage_alone_leaves_the_chat_with_chatgpt() {
    let (server, pool, desktop) = set_up().await;
    server.usage_out.store(true, Ordering::SeqCst);
    desktop.read("GET", "/backend-api/wham/usage", None).await;
    desktop.ask_chatgpt("server-a1", "q2").await;
    assert_eq!(pool.times_asked(), 0);
}

#[tokio::test]
async fn a_used_up_model_leaves_the_others_with_chatgpt() {
    let (server, pool, desktop) = set_up().await;
    server.refuses(429, json!({"detail": {"code": "model_cap_exceeded"}}));
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    server.takes_messages_again();
    // Still used up as far as anyone knows.
    let last = desktop.ask_pool(&pool, &last, "q3", "Three.").await;
    assert_eq!(server.sends().len(), 1);
    let mut body = ask_body(&last, message("q4", "user", "Question q4"));
    body["model"] = json!("gpt-6-2-instant");
    let reply = desktop.send(body).await;
    assert_eq!(text_of(&reply.answer()), "ChatGPT says hello.");
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn an_answer_that_breaks_off_at_once_is_not_a_failed_request() {
    let (server, _pool, desktop) = set_up().await;
    server.breaks_off.store(true, Ordering::SeqCst);
    let body = ask_body("server-a1", message("q2", "user", "Hello"));
    let response = desktop
        .call("POST", "/backend-api/f/conversation", Some(body))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut events = response.into_body().into_data_stream();
    let first = events.next().await.unwrap().unwrap();
    assert!(first.starts_with(b"event: delta_encoding"));
    assert!(events.next().await.unwrap().is_err());
}

#[tokio::test]
async fn a_429_that_says_nothing_known_is_passed_on_while_usage_is_left() {
    let (server, pool, desktop) = set_up().await;
    desktop.read("GET", "/backend-api/wham/usage", None).await;
    let refusal = json!({"detail": "Something new."});
    server.refuses(429, refusal.clone());
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Hello"))
        .await;
    assert_eq!(
        (reply.status, reply.json()),
        (StatusCode::TOO_MANY_REQUESTS, refusal)
    );
    assert_eq!((pool.times_asked(), pool.kept()), (0, 0));
}

#[tokio::test]
async fn the_answer_that_uses_up_the_last_message_hands_over_to_the_pool() {
    let (server, pool, desktop) = set_up().await;
    server.out.store(true, Ordering::SeqCst);
    let reply = desktop
        .ask("server-a1", message("q2", "user", "Hello"))
        .await;
    assert_eq!(text_of(&reply.answer()), "ChatGPT says hello.");
    assert!(!reply.text().contains("message_limit"), "{}", reply.text());
    desktop
        .ask_pool(&pool, id_of(&reply.answer()), "q3", "Three.")
        .await;
    assert_eq!(server.sends().len(), 1);
    assert_eq!(desktop.shown().await.len(), 6);
}

#[tokio::test]
async fn while_nobody_has_quota_the_chat_stays_as_it_is() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let (status, refusal) = refusals()[0].clone();
    server.refuses(status, refusal.clone());
    for _ in 0..2 {
        pool.will(Script::Fails(PoolError::AllExhausted {
            resets_at_ms: None,
        }));
        let reply = desktop.ask(&last, message("q3", "user", "Hello")).await;
        assert_eq!(
            (reply.status, reply.json()),
            (StatusCode::TOO_MANY_REQUESTS, refusal.clone())
        );
        assert!(!desktop.has("q3").await, "Desktop may send it again");
        assert_eq!(desktop.shown().await, after_start(&["Question q2", "Two."]));
    }
    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(&last, "q3").await;
    let expected = after_start(&["Question q2", "Two.", "Question q3", "ChatGPT says hello."]);
    assert_eq!(desktop.shown().await, expected);
    assert_eq!(server.texts(), expected);
}

#[tokio::test]
async fn asking_in_vain_does_not_cost_chatgpt_the_earlier_turns() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let (status, refusal) = refusals()[0].clone();
    server.refuses(status, refusal);
    for _ in 0..3 {
        pool.will(Script::Fails(PoolError::AllExhausted {
            resets_at_ms: None,
        }));
        desktop.ask(&last, message("q3", "user", "Hello")).await;
    }
    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(&last, "q3").await;
    assert_eq!(
        server.texts(),
        desktop.shown().await,
        "ChatGPT knows what was said before"
    );
}

/// Sends that only ChatGPT can take.
fn other_sends() -> Vec<Value> {
    let question = message("q2", "user", "Hello");
    let with = |field: &str, value: Value| {
        let mut body = ask_body("server-a1", question.clone());
        body[field] = value;
        body
    };
    let mut new_chat = ask_body("client-created-root", question.clone());
    new_chat.as_object_mut().unwrap().remove("conversation_id");
    let mut steering = with("action", json!("continue"));
    steering["messages"] = json!([]);
    let mut special_edit = with(
        "edit",
        json!({"mode": "replace_latest", "prompt_id": "server-q1"}),
    );
    special_edit
        .as_object_mut()
        .unwrap()
        .remove("parent_message_id");
    let mut on_this_computer = with(
        "conversation_execution_target",
        json!({"kind": "local_executor", "installation_id": "i", "cwd": "C:/work"}),
    );
    on_this_computer["conversation_origin"] = json!("tpp");
    vec![
        new_chat,
        steering,
        special_edit,
        with("action", json!("something_new")),
        with("conversation_origin", json!("flora")),
        on_this_computer,
        with("gizmo_id", json!("g-p-1")),
        with(
            "conversation_mode",
            json!({"kind": "gizmo_interaction", "gizmo_id": "g-1"}),
        ),
        with("history_and_training_disabled", json!(true)),
    ]
}

impl Desktop {
    /// Makes a request that has to pass through the relay byte for byte.
    async fn passes(&self, server: &ChatGpt, method: &str, path: &str, body: Option<Value>) {
        let sent = body.as_ref().map(Value::to_string).unwrap_or_default();
        let before = server.wire.lock().unwrap().len();
        let reply = self.read(method, path, body).await;
        let wire = server.wire.lock().unwrap();
        assert_eq!(wire.len(), before + 1, "{method} {path} makes one request");
        let (came_in, went_out) = wire.last().unwrap();
        assert_eq!(*came_in, sent, "{method} {path}");
        assert_eq!(reply.raw, *went_out, "{method} {path}");
        let seen = server.seen.lock().unwrap();
        let path = path.split('?').next().unwrap();
        assert_eq!(*seen.last().unwrap(), format!("{method} {path}"));
    }
}

#[tokio::test]
async fn anything_but_an_ordinary_chat_passes_unchanged_while_the_account_is_out() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let (status, refusal) = refusals()[0].clone();
    server.refuses(status, refusal);
    for body in other_sends() {
        desktop
            .passes(&server, "POST", "/backend-api/f/conversation", Some(body))
            .await;
    }
    for asked in [
        json!({"conversation_id": CHAT, "conversation_origin": "flora"}),
        json!({"conversation_id": CHAT, "gizmo_id": "g-1"}),
        json!({"conversation_id": null, "history_and_training_disabled": true}),
    ] {
        desktop
            .passes(
                &server,
                "POST",
                "/backend-api/conversation/init",
                Some(asked),
            )
            .await;
    }
    // A new chat cannot go on elsewhere, so its limit stays in sight.
    for asked in [json!({}), json!({"conversation_origin": "tpp"})] {
        let init = desktop.read("POST", "/backend-api/conversation/init", Some(asked));
        assert_eq!(init.await.json()["blocked_features"][0]["name"], "send");
    }
    assert_eq!((pool.times_asked(), pool.kept()), (0, 0));
}

#[tokio::test]
async fn without_the_switch_or_another_account_every_request_passes_unchanged() {
    let (server, pool, desktop) = set_up().await;
    let chat = "/backend-api/conversation/chat-1";
    let send = "/backend-api/f/conversation";
    let init = "/backend-api/conversation/init";
    for (enabled, other_account) in [(false, true), (true, false)] {
        pool.enabled.store(enabled, Ordering::SeqCst);
        pool.other_account.store(other_account, Ordering::SeqCst);
        for is_out in [false, true] {
            server.takes_messages_again();
            server.out.store(is_out, Ordering::SeqCst);
            if !enabled {
                let asked = json!({"conversation_id": CHAT});
                desktop.passes(&server, "POST", init, Some(asked)).await;
            }
            let question = message("q2", "user", "Hello");
            let mut bodies = other_sends();
            bodies.extend([ask_body("server-a1", question), again_body("server-q1")]);
            let (status, refusal) = refusals()[0].clone();
            for refused in [false, true] {
                if refused {
                    server.refuses(status, refusal.clone());
                }
                for body in &bodies {
                    desktop
                        .passes(&server, "POST", send, Some(body.clone()))
                        .await;
                }
            }
        }
        let stop = json!({"conversation_id": CHAT, "exclude_async_types": []});
        desktop
            .passes(
                &server,
                "POST",
                "/backend-api/stop_conversation",
                Some(stop),
            )
            .await;
        for path in ["", "/stream_status", "/messages/q2/existence"] {
            desktop
                .passes(&server, "GET", &format!("{chat}{path}"), None)
                .await;
        }
        let page = "/backend-api/conversations/chat-1?num_turns=20";
        desktop.passes(&server, "GET", page, None).await;
        desktop
            .passes(
                &server,
                "DELETE",
                "/backend-api/conversation/id/chat-1",
                None,
            )
            .await;
    }
    assert_eq!((pool.times_asked(), pool.kept()), (0, 0));
}

/// Desktop with a chat that has a turn from the pool, and nobody to continue
/// it from here on. Returns that turn's answer.
async fn switched_off(desktop: &Desktop, server: &ChatGpt, pool: &Pool) -> String {
    desktop.runs_out(server).await;
    let last = desktop.ask_pool(pool, "server-a1", "q2", "Two.").await;
    pool.enabled.store(false, Ordering::SeqCst);
    let kept = after_start(&["Question q2", "Two."]);
    assert_eq!(desktop.shown().await, kept);
    let limits = desktop.limits().await;
    assert_eq!(limits["blocked_features"][0]["name"], "send");
    last
}

#[tokio::test]
async fn turned_off_the_local_turns_stay_and_still_go_back_to_chatgpt() {
    let (server, pool, mut desktop) = set_up().await;
    desktop.accept_encoding = None;
    let last = switched_off(&desktop, &server, &pool).await;

    // Out as before: ChatGPT's refusal is what Desktop gets.
    let (status, refusal) = refusals()[0].clone();
    server.refuses(status, refusal.clone());
    let reply = desktop.ask(&last, message("q3", "user", "Hello")).await;
    assert_eq!(
        (reply.status, reply.json()),
        (StatusCode::TOO_MANY_REQUESTS, refusal)
    );
    assert_eq!(pool.times_asked(), 1);
    assert_eq!(desktop.shown().await.len(), 4);

    server.takes_messages_again();
    desktop.ask_chatgpt(&last, "q3").await;
    let expected = after_start(&["Question q2", "Two.", "Question q3", "ChatGPT says hello."]);
    assert_eq!(server.texts(), expected);
    assert_eq!(desktop.shown().await, expected);
    assert_eq!(pool.kept(), 0);
}

#[tokio::test]
async fn turned_off_a_compressed_answer_can_still_be_read() {
    let (server, pool, desktop) = set_up().await;
    let last = switched_off(&desktop, &server, &pool).await;
    server.takes_messages_again();
    let reply = desktop.ask(&last, message("q3", "user", "Hello")).await;
    assert_eq!(server.texts().len(), 6);
    let readable = String::from_utf8(reply.body.to_vec()).is_ok_and(|text| text.contains("hello"));
    assert!(readable, "Desktop got {:?}", &reply.raw[..8]);
}

// ---- Several accounts ----

#[tokio::test]
async fn accounts_never_see_each_others_turns() {
    let (server, pool, first) = set_up().await;
    let own_workspace = Desktop {
        workspace: Some("workspace-a"),
        ..first.clone()
    };
    let others = [
        Desktop {
            user: "user-b",
            ..first.clone()
        },
        Desktop {
            workspace: Some("workspace-b"),
            ..first.clone()
        },
    ];
    first.runs_out(&server).await;
    let last = first.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let (feed, script) = Feed::new();
    pool.will(script);
    feed.says("Three");
    let mut answer = first
        .start(&last, message("q3", "user", "Question q3"))
        .await;
    answer.until("Three").await;

    server.out.store(false, Ordering::SeqCst);
    for (n, other) in others.iter().enumerate() {
        assert_eq!(other.shown().await, server.texts());
        assert!(!other.has("q2").await && !other.has("q3").await);
        assert_eq!(other.status().await, "COMPLETE");
        assert_eq!(other.stop().await.status, StatusCode::NOT_FOUND);
        // This one still has quota.
        let before = server.sends().len();
        other.ask_chatgpt("server-a1", &format!("other-{n}")).await;
        assert_eq!(server.sends().len(), before + 1);
        assert_eq!(server.last_sent().len(), 1);
        assert_eq!(other.shown().await, server.texts());
        let route = "/backend-api/conversation/id/chat-1";
        assert_eq!(
            other.read("DELETE", route, None).await.status,
            StatusCode::OK
        );
    }
    assert_eq!(first.status().await, "IS_STREAMING");
    feed.ends();
    first.finished().await;
    // The header names the login's own workspace, so nothing changes.
    for desktop in [&first, &own_workspace] {
        assert!(desktop.has("q2").await && desktop.has("q3").await);
        assert_eq!(desktop.tree().await["mapping"]["q3"]["parent"], last);
    }
}

#[tokio::test]
async fn a_made_up_login_learns_and_changes_nothing() {
    let (server, pool, desktop) = set_up().await;
    let made_up = Desktop {
        signature: MADE_UP,
        ..desktop.clone()
    };
    desktop.runs_out(&server).await;
    let question = message("q0", "user", "Hello");
    let reply = made_up.ask("server-a1", question.clone()).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!((pool.times_asked(), pool.kept()), (0, 0));

    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let (feed, script) = Feed::new();
    pool.will(script);
    feed.says("Three");
    let mut answer = desktop
        .start(&last, message("q3", "user", "Question q3"))
        .await;
    answer.until("Three").await;
    pool.has_stored("Three").await;
    let kept = pool.kept();
    let chat = "/backend-api/conversation/chat-1";
    for (method, path) in [
        ("GET", chat.to_string()),
        ("GET", format!("{chat}/stream_status")),
        ("GET", format!("{chat}/messages/q2/existence")),
        ("DELETE", chat.to_string()),
    ] {
        let reply = made_up.read(method, &path, None).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
    assert_eq!(made_up.stop().await.status, StatusCode::UNAUTHORIZED);
    let reply = made_up.ask(&last, question).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!((pool.times_asked(), pool.kept()), (2, kept));
    assert_eq!(desktop.status().await, "IS_STREAMING");
}

// ---- Answers that do not run straight to their end ----

#[tokio::test]
async fn an_answer_is_there_later_even_if_desktop_left_before_it_began() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let (accept, accepted) = oneshot::channel();
    pool.will(Script::Later(accepted, "Two."));
    let asking = tokio::spawn({
        let desktop = desktop.clone();
        let question = message("q2", "user", "Question q2");
        async move { desktop.ask("server-a1", question).await }
    });
    while pool.times_asked() == 0 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    asking.abort();
    assert!(asking.await.is_err());
    accept.send(()).unwrap();
    desktop.finished().await;
    assert_eq!(desktop.shown().await, after_start(&["Question q2", "Two."]));
}

#[tokio::test]
async fn a_stop_counts_even_before_anybody_was_asked() {
    for is_out in [true, false] {
        let (server, pool, desktop) = set_up().await;
        desktop.runs_out(&server).await;
        let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        if !is_out {
            desktop.has_quota_again(&server).await;
        }
        server.is_slow_to_read.store(true, Ordering::SeqCst);
        let is_read = "GET /backend-api/conversation/chat-1".to_string();
        let times_read = || {
            let seen = server.seen.lock().unwrap();
            seen.iter().filter(|request| **request == is_read).count()
        };
        let before = times_read();
        let asking = tokio::spawn({
            let desktop = desktop.clone();
            let question = message("q3", "user", "Question q3");
            async move { desktop.ask(&last, question).await }
        });
        while times_read() == before {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let stopping = tokio::spawn({
            let desktop = desktop.clone();
            async move { desktop.stop().await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        server.is_slow_to_read.store(false, Ordering::SeqCst);
        assert_eq!(stopping.await.unwrap().status, StatusCode::OK);
        assert_eq!(asking.await.unwrap().text(), "data: [DONE]\n\n");
        assert_eq!((pool.times_asked(), server.sends().len()), (1, 0));
        let mut expected = after_start(&["Question q2", "Two."]);
        if is_out {
            expected.push("Question q3".into());
        }
        assert_eq!(desktop.shown().await, expected);
    }
}

#[tokio::test]
async fn a_stop_is_for_chatgpt_after_a_send_only_it_can_take() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    let mut body = ask_body(&last, message("q3", "user", "Hello"));
    body["action"] = json!("continue");
    desktop.send(body).await;
    desktop.stop().await;
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.last().unwrap(), "POST /backend-api/stop_conversation");
}

#[tokio::test]
async fn an_answer_goes_on_when_desktop_closes_the_stream() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let (feed, script) = Feed::new();
    pool.will(script);
    feed.says("Once upon");
    let question = message("q2", "user", "Question q2");
    let mut answer = desktop.start("server-a1", question).await;
    answer.until("upon\"").await;
    let id = id_of(&answer.answer()).to_string();
    drop(answer);
    feed.says(" a time.");
    feed.ends();
    desktop.finished().await;
    let messages = desktop.messages().await;
    let last = messages.last().unwrap();
    assert_eq!(
        (id_of(last), text_of(last)),
        (id.as_str(), "Once upon a time.".into())
    );
    assert_eq!(last["status"], "finished_successfully");
    assert_eq!(last["end_turn"], true);
}

#[tokio::test]
async fn a_reload_shows_the_answer_as_far_as_it_has_come() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let (feed, script) = Feed::new();
    pool.will(script);
    let question = message("q2", "user", "Question q2");
    let mut answer = desktop.start("server-a1", question).await;
    answer.until("in_progress").await;
    assert_eq!(desktop.shown().await, after_start(&["Question q2"]));
    assert_eq!(desktop.status().await, "IS_STREAMING");

    for (words, so_far) in [("Once", "Once"), (" upon", "Once upon")] {
        feed.says(words);
        pool.has_stored(so_far).await;
        let last = desktop.messages().await.pop().unwrap();
        assert_eq!(text_of(&last), so_far);
        assert_eq!(
            (&last["status"], &last["end_turn"]),
            (&json!("in_progress"), &Value::Null)
        );
    }
    feed.ends();
    answer.until("[DONE]").await;
    let last = desktop.messages().await.pop().unwrap();
    assert_eq!(last, answer.answer());
    assert_eq!(desktop.status().await, "COMPLETE");
}

#[tokio::test]
async fn an_answer_cut_off_by_a_restart_keeps_its_text() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let (feed, script) = Feed::new();
    pool.will(script);
    feed.says("Half an answer");
    let question = message("q2", "user", "Question q2");
    let mut answer = desktop.start("server-a1", question).await;
    answer.until("answer\"").await;
    pool.has_stored("Half an answer").await;

    let desktop = Desktop::signed_in(&server, &pool).await;
    let last = desktop.messages().await.pop().unwrap();
    assert_eq!(text_of(&last), "Half an answer");
    assert_eq!(last["status"], "finished_partial_completion");
    assert_eq!(last["end_turn"], true);
    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(id_of(&last), "q3").await;
    assert_eq!(server.texts()[3], "Half an answer");
    assert_eq!(desktop.shown().await, server.texts());
}

#[tokio::test]
async fn stopping_before_the_first_word_leaves_the_question() {
    for accepts in [true, false] {
        let (server, pool, desktop) = set_up().await;
        desktop.runs_out(&server).await;
        let (_feed, script) = Feed::new();
        pool.will(if accepts { script } else { Script::Hangs });
        let asking = tokio::spawn({
            let desktop = desktop.clone();
            let question = message("q2", "user", "Question q2");
            async move { desktop.start("server-a1", question).await }
        });
        while pool.times_asked() == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(desktop.status().await, "IS_STREAMING");
        assert_eq!(desktop.stop().await.status, StatusCode::OK);
        drop(asking.await.unwrap());
        assert_eq!(desktop.status().await, "COMPLETE");
        assert_eq!(desktop.shown().await, after_start(&["Question q2"]));

        // Another try, and a different question instead.
        pool.will(Script::Says("Two."));
        desktop.again("q2").await;
        assert_eq!(desktop.shown().await, after_start(&["Question q2", "Two."]));
        let last = desktop.ask_pool(&pool, "q2", "q3", "Three.").await;
        let shown = after_start(&["Question q2", "Question q3", "Three."]);
        assert_eq!(desktop.shown().await, shown);
        desktop.has_quota_again(&server).await;
        desktop.ask_chatgpt(&last, "q4").await;
        assert_eq!(server.texts().len(), 7);
        assert_eq!(desktop.shown().await, server.texts());
    }
}

#[tokio::test]
async fn a_new_question_ends_the_answer_that_still_runs() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let (feed, script) = Feed::new();
    pool.will(script);
    feed.says("Once upon");
    let question = message("q2", "user", "Question q2");
    let mut answer = desktop.start("server-a1", question).await;
    answer.until("upon\"").await;
    let id = id_of(&answer.answer()).to_string();
    desktop.ask_pool(&pool, &id, "q3", "Three.").await;
    let expected = after_start(&["Question q2", "Once upon", "Question q3"]);
    assert_eq!(pool.asked_texts(1), expected);
    let messages = desktop.messages().await;
    assert_eq!(messages[3]["status"], "finished_partial_completion");
    assert_eq!(text_of(messages.last().unwrap()), "Three.");
    assert!(
        feed.0.is_closed(),
        "the first answer is not paid for any longer"
    );
}

#[tokio::test]
async fn a_stop_is_for_chatgpt_once_it_answers_again() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(&last, "q3").await;
    desktop.stop().await;
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.last().unwrap(), "POST /backend-api/stop_conversation");
}

#[tokio::test]
async fn a_stop_is_for_chatgpt_as_soon_as_it_has_the_question() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
    desktop.has_quota_again(&server).await;
    server.is_slow.store(true, Ordering::SeqCst);
    let asking = tokio::spawn({
        let desktop = desktop.clone();
        async move { desktop.ask_chatgpt(&last, "q3").await }
    });
    while server.sends().is_empty() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    desktop.stop().await;
    server.is_slow.store(false, Ordering::SeqCst);
    asking.await.unwrap();
    let seen = server.seen.lock().unwrap();
    assert!(seen.contains(&"POST /backend-api/stop_conversation".to_string()));
}

#[tokio::test]
async fn deleting_a_chat_forgets_its_local_turns_unless_it_fails() {
    for route in ["conversation/id/chat-1", "conversation/chat-1"] {
        let (server, pool, desktop) = set_up().await;
        let route = format!("/backend-api/{route}");
        let delete = || desktop.read("DELETE", &route, None);
        desktop.runs_out(&server).await;
        let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        let (feed, script) = Feed::new();
        pool.will(script);
        feed.says("Three");
        let mut answer = desktop
            .start(&last, message("q3", "user", "Question q3"))
            .await;
        answer.until("Three").await;
        pool.has_stored("Three").await;

        server.fails_deleting.store(true, Ordering::SeqCst);
        assert_eq!(delete().await.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(desktop.status().await, "IS_STREAMING");
        assert_eq!(
            desktop.shown().await,
            after_start(&["Question q2", "Two.", "Question q3", "Three"])
        );

        server.fails_deleting.store(false, Ordering::SeqCst);
        assert_eq!(delete().await.status, StatusCode::OK);
        assert_eq!(pool.kept(), 0);
        assert!(feed.0.is_closed());
        assert_eq!(desktop.shown().await, START);
    }
}

#[tokio::test]
async fn a_chat_deleted_on_another_device_is_forgotten_here_too() {
    for request in ["page", "tree", "delete", "send"] {
        let (server, pool, desktop) = set_up().await;
        desktop.runs_out(&server).await;
        let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        server.is_deleted.store(true, Ordering::SeqCst);
        let chat = "/backend-api/conversation/chat-1";
        let reply = match request {
            "page" => desktop.page().await,
            "tree" => desktop.read("GET", chat, None).await,
            "delete" => desktop.read("DELETE", chat, None).await,
            _ => desktop.ask(&last, message("q3", "user", "Hello")).await,
        };
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{request}");
        assert_eq!(pool.kept(), 0, "{request}");
    }
}

/// Width and height of a picture that can be opened.
fn size_of(picture: &[u8]) -> (u32, u32) {
    let picture = image::load_from_memory(picture).unwrap();
    (picture.width(), picture.height())
}

fn encoded(picture: image::RgbImage, format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

/// A picture that does not compress.
fn noise(width: u32, height: u32) -> image::RgbImage {
    let mut state = 1_u32;
    image::RgbImage::from_fn(width, height, |_, _| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [red, green, blue, _] = state.to_be_bytes();
        image::Rgb([red, green, blue])
    })
}

#[tokio::test]
async fn two_pictures_in_one_question_arrive_in_their_order() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let mut question = picture_question("q2", "file_1", "Which one is Mochi?");
    let other = picture_question("q2", "file_2", "");
    let part = other["content"]["parts"][0].clone();
    question["content"]["parts"]
        .as_array_mut()
        .unwrap()
        .insert(1, part);
    let attached = other["metadata"]["attachments"][0].clone();
    question["metadata"]["attachments"]
        .as_array_mut()
        .unwrap()
        .push(attached);
    server.has_file("file_1", &png(10));
    server.has_file("file_2", &png(250));
    pool.will(Script::Says("The second."));
    let answer = desktop.ask("server-a1", question.clone()).await.answer();
    assert_eq!(pool.asked_pictures(0), [png(10), png(250)]);
    assert_eq!(pool.asked_texts(0).last().unwrap(), "Which one is Mochi?");

    desktop.has_quota_again(&server).await;
    desktop.ask_chatgpt(id_of(&answer), "q3").await;
    let messages = desktop.messages().await;
    assert_eq!(messages.len(), 6);
    let sent = &server.last_sent()[0];
    for message in [sent, &messages[2]] {
        assert_eq!(message["content"], question["content"]);
        assert_eq!(
            message["metadata"]["attachments"],
            question["metadata"]["attachments"]
        );
    }
}

#[tokio::test]
async fn a_picture_chatgpt_answered_before_is_there_for_the_next_question() {
    let (server, pool, desktop) = set_up().await;
    server.has_file("file_old", &png(90));
    server.has(
        "server-a1",
        picture_question("server-q2", "file_old", "My cat"),
    );
    server.has("server-q2", message("server-a2", "assistant", "Cute."));
    desktop.runs_out(&server).await;
    let last = desktop.ask_pool(&pool, "server-a2", "q3", "Grey.").await;
    assert_eq!(pool.asked_pictures(0), [png(90)]);
    // Every question needs it again, but it is fetched only once.
    let last = desktop.ask_pool(&pool, &last, "q4", "Yes.").await;
    assert_eq!(pool.asked_pictures(1), [png(90)]);
    let seen = server.seen.lock().unwrap().clone();
    let fetched = seen.iter().filter(|path| path.contains("/files/download/"));
    assert_eq!(fetched.count(), 1);

    // One that is gone, or is no picture, does not stop the chat.
    server.has_file("file_odd", b"no picture");
    let mut last = last;
    for (id, file) in [("q5", "file_gone"), ("q6", "file_odd")] {
        server.has_file("file_new", &png(1));
        let mut old = message(&format!("{id}-old"), "user", "");
        old["content"] = picture_question("x", file, "Look")["content"].clone();
        old["metadata"] = picture_question("x", file, "Look")["metadata"].clone();
        server.has("server-a2", old);
        last = desktop
            .ask_pool(&pool, &format!("{id}-old"), id, "I cannot see it.")
            .await;
        let index = pool.times_asked() - 1;
        assert_eq!(pool.asked_pictures(index), [png(90)]);
        let asked = pool.asked_texts(index);
        assert!(asked.contains(&"[Picture \"cat.png\" is not included here.]".to_string()));
        assert_eq!(asked.last().unwrap(), &format!("Question {id}"));
    }
    assert!(desktop.has(&last).await);
}

#[tokio::test]
async fn pictures_of_any_kind_and_size_arrive_in_a_form_the_pool_can_open() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    let small = image::RgbImage::from_pixel(64, 48, image::Rgb([1, 200, 30]));
    let jpeg = encoded(small, image::ImageFormat::Jpeg);
    let wide = image::RgbImage::from_pixel(3000, 600, image::Rgb([9, 9, 200]));
    let heavy = encoded(noise(700, 700), image::ImageFormat::Png);
    assert!(heavy.len() > 1024 * 1024);
    let mut last = "server-a1".to_string();
    for (n, (picture, size)) in [
        (jpeg.clone(), (64, 48)),
        (encoded(wide, image::ImageFormat::Png), (2048, 410)),
        (heavy, (700, 700)),
    ]
    .into_iter()
    .enumerate()
    {
        let file = format!("file_{n}");
        server.has_file(&file, &picture);
        pool.will(Script::Says("I see."));
        let question = picture_question(&format!("picture-{n}"), &file, "What is this?");
        last = id_of(&desktop.ask(&last, question).await.answer()).to_string();
        let asked = pool.asked_pictures(n);
        assert_eq!(asked.len(), n + 1);
        assert_eq!(size_of(&asked[n]), size);
        assert!(asked[n].len() <= 1024 * 1024, "{} bytes", asked[n].len());
        assert_eq!(asked[0], jpeg, "a picture that needs no change gets none");
    }
    let pixels = image::load_from_memory(&pool.asked_pictures(2)[1])
        .unwrap()
        .to_rgb8();
    let [red, _, blue] = pixels.get_pixel(1000, 200).0;
    assert!(red < 30 && blue > 180, "still the same picture");
}

#[tokio::test]
async fn regenerating_the_answer_to_a_picture_shows_the_picture_again() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    server.has_file("file_cat", &png(7));
    let question = picture_question("q2", "file_cat", "Who is this?");
    for answer in ["A dog.", "That is Mochi."] {
        pool.will(Script::Says(answer));
    }
    desktop.ask("server-a1", question.clone()).await;
    desktop.again("q2").await;
    assert_eq!(pool.asked_pictures(1), [png(7)]);
    assert_eq!(pool.asked_texts(1).last().unwrap(), "Who is this?");
    assert_eq!(
        desktop.shown().await[2..],
        ["Who is this?", "That is Mochi."]
    );

    // With quota back, ChatGPT gets the picture as well.
    desktop.has_quota_again(&server).await;
    desktop.again("q2").await;
    let sent = server.last_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["content"], question["content"]);
    assert_eq!(
        sent[0]["metadata"]["attachments"],
        question["metadata"]["attachments"]
    );
    assert_eq!(
        desktop.shown().await[2..],
        ["Who is this?", "ChatGPT says hello."]
    );
}

fn question_with_file(id: &str, file: &str, name: &str, kind: &str) -> Value {
    let mut question = message(id, "user", &format!("Question {id}"));
    question["metadata"] = json!({"attachments": [
        {"id": file, "name": name, "mime_type": kind, "size": 30, "source": "local"}
    ]});
    question
}

#[tokio::test]
async fn a_text_file_is_read_and_a_pdf_waits_for_chatgpt() {
    let (server, pool, desktop) = set_up().await;
    desktop.runs_out(&server).await;
    server.has_file("file_note", "Mochi eats at seven.\n".as_bytes());
    pool.will(Script::Says("At seven."));
    let note = question_with_file("q2", "file_note", "notes.txt", "text/plain");
    let answer = desktop.ask("server-a1", note.clone()).await.answer();
    let asked = pool.asked_texts(0);
    assert_eq!(
        asked[2],
        "Attached file \"notes.txt\":\nMochi eats at seven.\n"
    );
    assert_eq!(asked[3], "Question q2");

    server.has_file("file_pdf", b"%PDF-1.7");
    let pdf = question_with_file("q3", "file_pdf", "report.pdf", "application/pdf");
    let reply = desktop.ask(id_of(&answer), pdf.clone()).await;
    assert!(reply.text().contains("report.pdf"), "{}", reply.text());
    assert!(reply.text().contains("\"can_retry\":true"));
    assert_eq!(pool.times_asked(), 1);
    let shown = after_start(&["Question q2", "At seven.", "Question q3"]);
    assert_eq!(desktop.shown().await, shown);
    assert_eq!(desktop.status().await, "COMPLETE");

    // With quota back a retry brings the files to ChatGPT.
    desktop.has_quota_again(&server).await;
    let last = desktop.again("q3").await.answer();
    let sent = server.last_sent();
    assert_eq!(sent.len(), 3);
    for (sent, question) in [(&sent[0], &note), (&sent[2], &pdf)] {
        assert_eq!(sent["content"], question["content"]);
        assert_eq!(
            sent["metadata"]["attachments"],
            question["metadata"]["attachments"]
        );
    }
    assert_eq!(desktop.shown().await, server.texts());

    // Out again, the chat goes on, and the model knows what it does not see.
    desktop.runs_out(&server).await;
    desktop
        .ask_pool(&pool, id_of(&last), "q4", "I cannot read it.")
        .await;
    let missing = "[Attached file \"report.pdf\" is not included here.]";
    assert!(pool.asked_texts(1).contains(&missing.to_string()));
    assert!(pool.asked_texts(1)[2].contains("Mochi eats at seven."));
}

// ---- Clocks ----

#[tokio::test]
async fn clocks_that_differ_do_not_move_or_hide_turns() {
    for (ahead, forgets) in [
        (600.0, false),
        (600.0, true),
        (-600.0, false),
        (-600.0, true),
    ] {
        let (server, pool) = (ChatGpt::with_clock(ahead), Pool::ready());
        let desktop = Desktop::signed_in(&server, &pool).await;
        server.forgets_history.store(forgets, Ordering::SeqCst);
        desktop.runs_out(&server).await;
        let last = desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        let last = desktop.ask_pool(&pool, &last, "q3", "Three.").await;
        let mut expected = after_start(&["Question q2", "Two.", "Question q3", "Three."]);
        assert_eq!(desktop.shown().await, expected, "{ahead} {forgets}");
        desktop.has_quota_again(&server).await;
        let last = desktop.ask_chatgpt(&last, "q4").await;
        expected.extend(["Question q4".to_string(), "ChatGPT says hello.".into()]);
        assert_eq!(desktop.shown().await, expected, "{ahead} {forgets}");
        desktop.runs_out(&server).await;
        desktop.ask_pool(&pool, &last, "q5", "Five.").await;
        expected.extend(["Question q5".to_string(), "Five.".into()]);
        assert_eq!(desktop.shown().await, expected, "{ahead} {forgets}");
    }
}

#[tokio::test]
async fn clocks_that_differ_do_not_matter_to_other_answers_and_other_devices() {
    for ahead in [600.0, -600.0] {
        let (server, pool) = (ChatGpt::with_clock(ahead), Pool::ready());
        let desktop = Desktop::signed_in(&server, &pool).await;
        desktop.runs_out(&server).await;
        pool.will(Script::Says("Better."));
        desktop.again("server-q1").await;
        let better = ["My cat is called Mochi.", "Better."].map(String::from);
        assert_eq!(desktop.shown().await, better, "{ahead}");

        let (server, pool) = (ChatGpt::with_clock(ahead), Pool::ready());
        let desktop = Desktop::signed_in(&server, &pool).await;
        desktop.runs_out(&server).await;
        desktop.ask_pool(&pool, "server-a1", "q2", "Two.").await;
        server.has("server-a1", message("phone-q", "user", "From the phone"));
        server.has("phone-q", message("phone-a", "assistant", "Hello, phone."));
        let expected = after_start(&["Question q2", "Two.", "From the phone", "Hello, phone."]);
        assert_eq!(desktop.shown().await, expected, "{ahead}");
    }
}

#[tokio::test]
async fn an_edited_question_without_an_answer_stands_alone() {
    for ahead in [0.0, 600.0, -600.0] {
        let (server, pool) = (ChatGpt::with_clock(ahead), Pool::ready());
        let desktop = Desktop::signed_in(&server, &pool).await;
        desktop.runs_out(&server).await;
        pool.will(Script::BreaksOff);
        let edited = message("q1b", "user", "Question q1b");
        desktop.ask("root", edited).await;
        assert_eq!(desktop.shown().await, ["Question q1b"], "{ahead}");
    }
}
