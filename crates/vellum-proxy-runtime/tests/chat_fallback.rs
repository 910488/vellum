//! Runs the chat fallback against a stand-in for ChatGPT that keeps a real
//! message tree, and a pool that answers from a script.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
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
use tower::ServiceExt;
use vellum_proxy_runtime::desktop_backend::{router, DesktopBackendRelay};
use vellum_proxy_runtime::desktop_chat::types::{
    ChatFallbackHost, ChatTurnStore, LocalMessage, PoolAnswer, PoolError, PoolRequest,
    SignedInAccount,
};

const CHAT: &str = "chat-1";

// ---- ChatGPT ----

#[derive(Default)]
struct ChatGpt {
    chat: Mutex<ServerChat>,
    out: AtomicBool,
    refuse_with: Mutex<Option<(u16, Value)>>,
    files: Mutex<HashMap<String, Vec<u8>>>,
    /// Requests seen, as `METHOD path`.
    seen: Mutex<Vec<String>>,
    sends: Mutex<Vec<Value>>,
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
        let chat = Self::default();
        {
            let mut tree = chat.chat.lock().unwrap();
            tree.add(
                "root",
                message("server-q1", "user", "My cat is called Mochi."),
            );
            tree.add("server-q1", message("server-a1", "assistant", "Nice name."));
        }
        Arc::new(chat)
    }

    async fn serve(self: &Arc<Self>) -> String {
        let app = Router::new()
            .route("/backend-api/conversation/init", post(init))
            .route("/backend-api/conversation/{id}", get(tree).delete(deleted))
            .route("/backend-api/conversation/id/{id}", any(deleted))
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

    fn texts(&self) -> Vec<String> {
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
    if request.headers().get("authorization").is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(request).await
}

async fn tree(State(server): State<Arc<ChatGpt>>) -> Json<Value> {
    Json(server.chat.lock().unwrap().mapping())
}

async fn page(State(server): State<Arc<ChatGpt>>) -> Json<Value> {
    let chat = server.chat.lock().unwrap();
    Json(json!({
        "conversation_id": CHAT, "messages": chat.path(), "current_node": chat.current,
        "page_info": {"has_previous_page": false, "start_cursor": null}, "title": "A chat"
    }))
}

async fn deleted() -> Json<Value> {
    Json(json!({"success": true}))
}

async fn init(State(server): State<Arc<ChatGpt>>) -> Json<Value> {
    let blocked = if server.out.load(Ordering::SeqCst) {
        let reset = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        json!([{"name": "send", "resets_after": reset, "resets_after_text": "later", "block_reason": "message_limit"}])
    } else {
        json!([])
    };
    Json(json!({"type": "conversation_detail_metadata", "blocked_features": blocked}))
}

async fn usage(State(server): State<Arc<ChatGpt>>) -> Json<Value> {
    let out = server.out.load(Ordering::SeqCst);
    Json(json!({"plan_type": "plus", "rate_limit": {
        "allowed": !out, "limit_reached": out,
        "primary_window": {"used_percent": if out { 100 } else { 10 }, "reset_after_seconds": 3600}
    }, "credits": {"has_credits": false, "unlimited": false}}))
}

async fn send(State(server): State<Arc<ChatGpt>>, Json(body): Json<Value>) -> Response {
    server.sends.lock().unwrap().push(body.clone());
    if let Some((status, body)) = server.refuse_with.lock().unwrap().clone() {
        return if status == 200 {
            (
                [("content-type", "text/event-stream")],
                format!("data: {body}\n\n"),
            )
                .into_response()
        } else {
            (StatusCode::from_u16(status).unwrap(), Json(body)).into_response()
        };
    }
    let mut chat = server.chat.lock().unwrap();
    let mut parent = body["parent_message_id"].as_str().unwrap().to_string();
    if chat.find(&parent).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"detail": {"code": "node_not_found", "message": "unknown parent"}})),
        )
            .into_response();
    }
    for sent in body["messages"].as_array().unwrap() {
        let mut stored = sent.clone();
        stored["status"] = json!("finished_successfully");
        chat.add(&parent, stored);
        parent = sent["id"].as_str().unwrap().to_string();
    }
    let id = format!("server-answer-{}", server.sends.lock().unwrap().len());
    let answer = message(&id, "assistant", "ChatGPT says hello.");
    chat.add(&parent, answer.clone());
    let events = format!(
        "event: delta_encoding\ndata: \"v1\"\n\nevent: delta\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({"p": "", "o": "add", "v": {"message": answer, "conversation_id": CHAT, "error": null}, "c": 0}),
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
    /// Says this, then waits until the stream is dropped.
    StartsWith(&'static str),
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

fn text_events(text: &str) -> Vec<u8> {
    let mut events = String::new();
    let mut event = |value: Value| {
        events.push_str(&format!(
            "event: {}\ndata: {value}\n\n",
            value["type"].as_str().unwrap()
        ));
    };
    event(
        json!({"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}}),
    );
    event(
        json!({"type": "response.output_item.added", "output_index": 0,
        "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
    );
    for word in text.split_inclusive(' ') {
        event(
            json!({"type": "response.output_text.delta", "item_id": "msg_1",
            "output_index": 0, "content_index": 0, "delta": word}),
        );
    }
    events.into_bytes()
}

fn completed_event() -> Vec<u8> {
    let done = json!({"type": "response.completed", "response": {"id": "resp_1", "status": "completed",
        "output": [], "usage": {"input_tokens": 1, "output_tokens": 1}}});
    format!("event: response.completed\ndata: {done}\n\n").into_bytes()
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
        let events = match self.answers.lock().unwrap().remove(0) {
            Script::Says(text) => {
                futures_util::stream::iter([Ok(text_events(text)), Ok(completed_event())]).boxed()
            }
            Script::StartsWith(text) => futures_util::stream::iter([Ok(text_events(text))])
                .chain(futures_util::stream::pending())
                .boxed(),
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
}

struct Reply {
    status: StatusCode,
    body: Bytes,
}

impl Reply {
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
        }
    }

    fn headers(&self) -> HeaderMap {
        let claims = json!({"https://api.openai.com/auth": {
            "chatgpt_account_id": "workspace-a", "chatgpt_user_id": self.user
        }});
        let token = format!(
            "x.{}.x",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
        headers.insert("accept-encoding", "gzip".parse().unwrap());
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
        Reply {
            status: response.status(),
            body: to_bytes(response.into_body(), usize::MAX).await.unwrap(),
        }
    }

    async fn ask(&self, parent: &str, question: Value) -> Reply {
        self.read(
            "POST",
            "/backend-api/f/conversation",
            Some(ask_body(parent, question)),
        )
        .await
    }

    async fn tree(&self) -> Value {
        self.read("GET", "/backend-api/conversation/chat-1", None)
            .await
            .json()
    }

    async fn page(&self) -> Value {
        self.read(
            "GET",
            "/backend-api/conversations/chat-1?num_turns=20",
            None,
        )
        .await
        .json()
    }

    /// What the chat shows, from both forms of the history.
    async fn shown(&self) -> Vec<String> {
        let page = self.page().await;
        let from_page = page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(text_of)
            .collect::<Vec<_>>();
        let tree = self.tree().await;
        let mut from_tree = Vec::new();
        let mut at = tree["current_node"].as_str().unwrap().to_string();
        while let Some(message) = tree["mapping"][&at]["message"].as_object() {
            from_tree.push(text_of(&Value::Object(message.clone())));
            at = tree["mapping"][&at]["parent"].as_str().unwrap().to_string();
        }
        from_tree.reverse();
        assert_eq!(from_page, from_tree);
        assert_eq!(page["current_node"], tree["current_node"]);
        from_page
    }

    async fn limits(&self) -> Value {
        let body = json!({"conversation_id": CHAT, "conversation_origin": null, "gizmo_id": null});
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

fn id_of(message: &Value) -> &str {
    message["id"].as_str().unwrap()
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
    pool.will(Script::StartsWith("Half an answer"));
    let body = ask_body("server-a1", message("q2", "user", "Tell me a story"));
    let response = desktop
        .call("POST", "/backend-api/f/conversation", Some(body))
        .await;
    let mut stream = response.into_body().into_data_stream();
    let mut received = Vec::new();
    while !String::from_utf8_lossy(&received).contains("answer\"") {
        let chunk = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
        received.extend_from_slice(&chunk.unwrap().unwrap().unwrap());
    }
    let status = desktop.read(
        "GET",
        "/backend-api/conversation/chat-1/stream_status",
        None,
    );
    assert_eq!(status.await.json()["status"], "IS_STREAMING");

    let stop = json!({"conversation_id": CHAT, "exclude_async_types": []});
    let stopped = desktop
        .read("POST", "/backend-api/stop_conversation", Some(stop))
        .await;
    assert_eq!(stopped.status, StatusCode::OK);
    drop(stream);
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
    let path = "/backend-api/conversation/chat-1/messages/q2/existence";
    assert_eq!(
        desktop.read("GET", path, None).await.json()["status"],
        "present"
    );

    pool.will(Script::Says("Mochi."));
    let mut retry = ask_body("q2", Value::Null);
    retry["action"] = json!("variant");
    retry["messages"] = json!([]);
    let reply = desktop
        .read("POST", "/backend-api/f/conversation", Some(retry))
        .await;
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
                let encoded = url.strip_prefix("data:image/png;base64,").unwrap();
                base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .unwrap()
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
        desktop.page().await["messages"][2]["content"],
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
