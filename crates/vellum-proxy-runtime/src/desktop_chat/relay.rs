//! Decides, for each of Desktop's chat requests, whether ChatGPT or the pool
//! answers it.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use futures_util::stream::{self, BoxStream};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use super::answer::{with_store, Answering};
use super::files::{CachedFiles, ChatGptFiles, FileCache};
use super::limits::{
    clear_quota_blocks, is_too_many_at_once, read_quota_block, read_refusal_body,
    read_stream_start, read_usage, QuotaReading, StreamBlockFilter, StreamStart,
};
use super::overlay::{
    newest_time, overlay_mapping, overlay_page, path_to, replaced_by, write_back, Overlaid,
    OverlayError,
};
use super::prompt::{build_prompt, PromptError};
use super::quota::QuotaBook;
use super::send::{ChatSend, SendAction};
use super::stream::{error_stream, AnswerHead};
use super::turns::{ChatKey, TurnState, Turns};
use super::types::{
    ChatFallbackHost, LocalMessage, LocalMessageState, PoolAnswer, PoolError, PoolRequest,
    SignedInAccount,
};
use crate::desktop_backend::{bad_gateway, forwardable_headers, passthrough, response_headers};

/// The model ChatGPT puts in place of the chosen one once the better models
/// are used up. Asking for it means the account is out.
const USED_UP_MODEL: &str = "gpt-instant-fallback";
/// Desktop gives up on a request without response headers after 60 seconds.
const HEADERS_WITHIN: Duration = Duration::from_secs(50);
/// How long ChatGPT's answer is held back to see whether it is a refusal.
const HOLD_LIMIT: Duration = Duration::from_secs(15);
/// Fits every model the pool offers, with room for the answer.
const MAX_PROMPT_TOKENS: u64 = 200_000;

/// One request of Desktop's, read completely.
pub struct DesktopRequest {
    pub method: Method,
    pub path: String,
    /// The same request on ChatGPT's own origin.
    pub url: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

pub struct ChatRelay {
    host: Arc<dyn ChatFallbackHost>,
    client: reqwest::Client,
    backend: String,
    quota: Arc<QuotaBook>,
    turns: Turns,
    files: Arc<FileCache>,
}

enum ChatRoute<'a> {
    Send,
    Limits,
    /// The newest turns, as a list.
    Page(&'a str),
    /// The whole conversation, as a tree.
    Tree(&'a str),
    StreamStatus(&'a str),
    Existence {
        conversation: &'a str,
        message: &'a str,
    },
    Stop,
    Delete(&'a str),
}

fn chat_route<'a>(method: &Method, path: &'a str) -> Option<ChatRoute<'a>> {
    let path = path.strip_prefix("/backend-api/")?.trim_end_matches('/');
    let segments = path.split('/').collect::<Vec<_>>();
    Some(match (method.as_str(), segments.as_slice()) {
        ("POST", ["f", "conversation"]) => ChatRoute::Send,
        ("POST", ["conversation", "init"]) => ChatRoute::Limits,
        ("POST", ["stop_conversation"]) => ChatRoute::Stop,
        ("GET", ["conversations", id]) => ChatRoute::Page(id),
        ("GET", ["conversation", id]) => ChatRoute::Tree(id),
        ("GET", ["conversation", id, "stream_status"]) => ChatRoute::StreamStatus(id),
        ("GET", ["conversation", id, "messages", message, "existence"]) => ChatRoute::Existence {
            conversation: id,
            message,
        },
        ("DELETE", ["conversation", "id", id] | ["conversation", id]) => ChatRoute::Delete(id),
        _ => return None,
    })
}

/// Who asks: the account Desktop is signed in to, and the key its chats are
/// kept under.
struct Caller {
    account: SignedInAccount,
    owner: String,
}

impl Caller {
    fn of(headers: &HeaderMap) -> Option<Self> {
        let token = headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .split_once(' ')
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))?
            .1;
        let identity = crate::chatgpt_identity_from_jwt(token.trim())?;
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
        })
    }

    fn key(&self, conversation_id: &str) -> ChatKey {
        ChatKey {
            owner: self.owner.clone(),
            conversation_id: conversation_id.to_string(),
        }
    }
}

/// A send on its way through the relay.
struct Sending<'a> {
    request: &'a DesktopRequest,
    caller: &'a Caller,
    key: ChatKey,
    chat: ChatSend,
    /// When Desktop has to have an answer's headers.
    deadline: Instant,
}

/// ChatGPT's answer to a send, once its beginning is known.
enum Held {
    /// Out of quota. The response is what ChatGPT said, still unsent.
    Refused(QuotaReading, Response),
    Passed(Response),
}

impl ChatRelay {
    pub fn new(
        host: Arc<dyn ChatFallbackHost>,
        client: reqwest::Client,
        backend: impl Into<String>,
    ) -> Self {
        Self {
            host,
            client,
            backend: backend.into(),
            quota: Arc::default(),
            turns: Turns::default(),
            files: Arc::default(),
        }
    }

    /// Reads a `/wham/usage` answer before it is rewritten for Desktop.
    pub fn note_usage(&self, headers: &HeaderMap, usage: &Value) {
        let now = now_ms();
        if let (Some(caller), Some(reading)) = (Caller::of(headers), read_usage(usage, now)) {
            self.quota.note_usage(&caller.owner, reading, now);
        }
    }

    /// `None` leaves the request to be forwarded unchanged.
    pub async fn answer(&self, request: &DesktopRequest) -> Option<Response> {
        let route = chat_route(&request.method, &request.path)?;
        let caller = Caller::of(&request.headers)?;
        match route {
            ChatRoute::Send => self.send(request, &caller).await,
            ChatRoute::Limits => self.limits(request, &caller).await,
            ChatRoute::Page(id) => self.history(request, &caller.key(id), overlay_page).await,
            ChatRoute::Tree(id) => {
                self.history(request, &caller.key(id), overlay_mapping)
                    .await
            }
            ChatRoute::StreamStatus(id) => {
                let status = match self.turns.state(&caller.key(id))? {
                    TurnState::Running => "IS_STREAMING",
                    TurnState::Finished => "COMPLETE",
                };
                Some(json_response(&json!({ "status": status })))
            }
            ChatRoute::Existence {
                conversation,
                message,
            } => {
                let local = self.local(&caller.key(conversation)).await?;
                local.iter().any(|kept| kept.id == message).then(|| {
                    json_response(&json!({
                        "conversation_id": conversation,
                        "message_id": message,
                        "status": "present",
                    }))
                })
            }
            ChatRoute::Stop => {
                let body = serde_json::from_slice::<Value>(&request.body).ok()?;
                let key = caller.key(body["conversation_id"].as_str()?);
                self.turns
                    .stop(&key)
                    .await
                    .then(|| json_response(&json!({ "status": "success" })))
            }
            ChatRoute::Delete(id) => Some(self.delete(request, &caller.key(id)).await),
        }
    }

    async fn send(&self, request: &DesktopRequest, caller: &Caller) -> Option<Response> {
        let body = serde_json::from_slice::<Value>(&request.body).ok()?;
        let chat = ChatSend::parse(&body)?;
        let key = caller.key(&chat.conversation_id);
        // Whatever still runs here ends with a new message, and what it had is
        // stored by then.
        self.turns.stop(&key).await;
        let mut local = self.local(&key).await?;
        let can_switch = self.can_switch(caller).await;
        if local.is_empty() && !can_switch {
            self.turns.forget(&key);
            return None;
        }
        let sending = Sending {
            request,
            caller,
            deadline: Instant::now() + HEADERS_WITHIN,
            key,
            chat,
        };
        let Sending { key, chat, .. } = &sending;
        let is_out = chat.model == USED_UP_MODEL || self.quota.is_out(&caller.owner, now_ms());
        let mut may_ask_pool = can_switch;
        if may_ask_pool && is_out {
            if let Some(answer) = self.ask_pool(&sending, &mut local, false).await {
                return Some(answer);
            }
            // Nobody else has quota either. ChatGPT says so in its own words.
            may_ask_pool = false;
        }

        // Messages that were sent along before may have arrived by now. Sending
        // them again would double them.
        let follows_local = local.iter().any(|kept| kept.id == chat.parent_message_id);
        let tree = if follows_local || local.iter().any(|message| !message.replaced) {
            self.read_tree(request, key, &mut local).await
        } else {
            None
        };
        let missing = write_back(&body, &local, tree.as_ref());
        let sent = match &missing {
            Some(missing) => match serde_json::to_vec(&missing.body) {
                Ok(bytes) => Bytes::from(bytes),
                Err(_) => return None,
            },
            None => request.body.clone(),
        };
        let upstream = match self.forward(request, sent, can_switch).await {
            Ok(upstream) => upstream,
            Err(error) => return Some(bad_gateway(&error)),
        };
        let filter = can_switch.then(|| (self.quota.clone(), caller.owner.clone()));
        // With local messages about, a refusal has to be told from an answer
        // even if nobody else could take over.
        let response = if may_ask_pool || !local.is_empty() {
            let usage_is_out = self.quota.usage_is_out(&caller.owner, now_ms());
            match hold(upstream, usage_is_out, filter).await {
                Held::Passed(response) => response,
                Held::Refused(reading, refusal) => {
                    self.quota.note_chat(&caller.owner, reading, now_ms());
                    // It may have kept the messages all the same.
                    if let Some(missing) = missing {
                        self.count_attempt(key, &mut local, &missing.carried).await;
                    }
                    if !may_ask_pool {
                        return Some(refusal);
                    }
                    let answer = self.ask_pool(&sending, &mut local, true).await;
                    return Some(answer.unwrap_or(refusal));
                }
            }
        } else {
            pass_on(upstream, Vec::new(), filter)
        };
        if response.status().is_success() {
            self.turns.forget(key);
            if let Some(missing) = missing {
                self.count_attempt(key, &mut local, &missing.carried).await;
            }
            if let Some(tree) = tree {
                self.note_replaced(key, chat, &tree, &mut local).await;
            }
        }
        Some(response)
    }

    async fn count_attempt(&self, key: &ChatKey, local: &mut [LocalMessage], carried: &[String]) {
        log::info!(
            "[ChatFallback] sent {} earlier messages along to ChatGPT",
            carried.len()
        );
        self.change(key, local, |message| {
            let was_sent = carried.contains(&message.id);
            message.write_attempts += u32::from(was_sent);
            was_sent
        })
        .await;
    }

    /// Marks the branches the chat no longer runs through once this send has an
    /// answer. Without the mark they would come back into it as soon as the
    /// question is no longer kept here.
    async fn note_replaced(
        &self,
        key: &ChatKey,
        chat: &ChatSend,
        tree: &Value,
        local: &mut [LocalMessage],
    ) {
        let parent = &chat.parent_message_id;
        let question = chat
            .question()
            .map_or(Some(parent.as_str()), |message| message["id"].as_str());
        let Some(question) = question else { return };
        let replaced = replaced_by(local, tree, parent, question);
        self.change(key, local, |message| {
            let is_new = !message.replaced && replaced.contains(&message.id);
            message.replaced |= is_new;
            is_new
        })
        .await;
    }

    /// Stores those messages again for which `change` returns true.
    async fn change(
        &self,
        key: &ChatKey,
        local: &mut [LocalMessage],
        mut change: impl FnMut(&mut LocalMessage) -> bool,
    ) {
        let changed = local
            .iter_mut()
            .filter_map(|message| change(message).then(|| message.clone()))
            .collect::<Vec<_>>();
        if changed.is_empty() {
            return;
        }
        let owner = key.owner.clone();
        let saved = with_store(&self.host, move |store| {
            changed
                .iter()
                .try_for_each(|message| store.save(&owner, message))
        });
        if let Err(error) = saved.await {
            log::warn!("[ChatFallback] could not update messages: {error}");
        }
    }

    /// Answers the send from another account. `None` when none can, with
    /// nothing kept of the attempt. `was_sent` says that ChatGPT refused it
    /// before.
    async fn ask_pool(
        &self,
        sending: &Sending<'_>,
        local: &mut Vec<LocalMessage>,
        was_sent: bool,
    ) -> Option<Response> {
        let Sending {
            request, key, chat, ..
        } = sending;
        let mut turn = self.turns.begin(key).await;
        let language = Language::of(&request.headers);
        // Kept before anything else, as ChatGPT does, so the question stays in
        // the chat and can be retried whatever happens next.
        let question_id = match chat.action {
            SendAction::Variant => chat.parent_message_id.clone(),
            SendAction::Next => {
                let message = chat.question()?.clone();
                let question = LocalMessage {
                    id: message["id"].as_str()?.to_string(),
                    parent_id: chat.parent_message_id.clone(),
                    conversation_id: chat.conversation_id.clone(),
                    sequence: 0,
                    message,
                    state: LocalMessageState::Complete,
                    write_attempts: u32::from(was_sent),
                    replaced: false,
                };
                let id = question.id.clone();
                let owner = key.owner.clone();
                let saved = with_store(&self.host, move |store| store.save(&owner, &question));
                if let Err(error) = saved.await {
                    log::warn!("[ChatFallback] could not store a question: {error}");
                    self.turns.forget(key);
                    return None;
                }
                id
            }
        };
        let prepared = tokio::select! {
            _ = turn.stopped() => return Some(event_stream(Body::from("data: [DONE]\n\n"))),
            prepared = tokio::time::timeout_at(sending.deadline, self.prepare(sending, local))
                => prepared.unwrap_or_else(|_| Err(NoAnswer::Failed("it took too long".into()))),
        };
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(NoAnswer::NobodyLeft) => {
                let known = local.iter().any(|message| message.id == question_id);
                if chat.action == SendAction::Next && !known {
                    self.drop_messages(key, vec![question_id]).await;
                }
                self.turns.forget(key);
                return None;
            }
            Err(NoAnswer::Say(text)) => {
                return Some(event_stream(Body::from(error_stream(&text))));
            }
            Err(NoAnswer::Failed(reason)) => {
                log::warn!("[ChatFallback] no answer from another account: {reason}");
                return Some(event_stream(Body::from(error_stream(language.failed()))));
            }
        };
        let answering = Answering {
            host: self.host.clone(),
            key: key.clone(),
            head: AnswerHead {
                conversation_id: chat.conversation_id.clone(),
                question_id,
                answer_id: new_message_id(),
                model_slug: chat.model.clone(),
                delta_encoding: chat.delta_encoding,
                created_at: prepared.created_at,
            },
            events: prepared.events,
            turn,
            failure_text: language.failed().to_string(),
        };
        Some(event_stream(Body::from_stream(answering.start())))
    }

    async fn prepare(
        &self,
        sending: &Sending<'_>,
        local: &mut Vec<LocalMessage>,
    ) -> Result<Prepared, NoAnswer> {
        let Sending {
            request,
            caller,
            key,
            chat,
            deadline,
        } = sending;
        let failed = |reason: &str| NoAnswer::Failed(reason.to_string());
        let tree = self
            .read_tree(request, key, local)
            .await
            .ok_or_else(|| failed("the chat could not be read"))?;
        let mut path = path_to(&tree, &chat.parent_message_id)
            .ok_or_else(|| failed("the chat does not contain the message this one follows"))?;
        if let (SendAction::Next, Some(question)) = (chat.action, chat.question()) {
            path.push(question.clone());
        }
        let files = CachedFiles::new(
            ChatGptFiles::new(
                self.client.clone(),
                self.backend.clone(),
                login_headers(&request.headers),
            ),
            self.files.clone(),
            caller.owner.clone(),
        );
        let language = Language::of(&request.headers);
        let prompt = build_prompt(&path, &files, MAX_PROMPT_TOKENS)
            .await
            .map_err(|error| match error {
                PromptError::ImageUnavailable => NoAnswer::Say(language.no_image().to_string()),
                PromptError::UnsupportedFile { name } => {
                    NoAnswer::Say(language.unsupported_file(&name))
                }
                PromptError::Empty => failed("the question is empty"),
            })?;
        let question = PoolRequest {
            request_id: new_message_id(),
            conversation_id: chat.conversation_id.clone(),
            signed_in: caller.account.clone(),
            chat_model: chat.model.clone(),
            thinking_effort: chat.thinking_effort.clone(),
            input: prompt.input,
            estimated_input_tokens: prompt.estimated_tokens,
        };
        let host = self.host.clone();
        let asking = async move { host.ask_pool(question).await };
        // Leaves a moment to get the headers out.
        let patience = *deadline - Duration::from_secs(1);
        let events = answer_or_wait(asking, patience).await?;
        self.note_replaced(key, chat, &tree, local).await;
        // The server's clock may run ahead of this one. The newest message has
        // to be this answer all the same.
        let now = now_ms() as f64 / 1000.0;
        let created_at = newest_time(&tree).map_or(now, |newest| now.max(newest + 0.001));
        Ok(Prepared { events, created_at })
    }

    /// Reports a block to the quota book, and lifts it for an ordinary chat
    /// that another account can continue.
    async fn limits(&self, request: &DesktopRequest, caller: &Caller) -> Option<Response> {
        if !self.host.enabled() {
            return None;
        }
        let asked = serde_json::from_slice::<Value>(&request.body).ok()?;
        let is_plain = asked["conversation_origin"].is_null()
            && asked["gizmo_id"].is_null()
            && asked["history_and_training_disabled"] != true;
        if !is_plain {
            return None;
        }
        let upstream = match self.forward(request, request.body.clone(), true).await {
            Ok(upstream) => upstream,
            Err(error) => return Some(bad_gateway(&error)),
        };
        if !upstream.status().is_success() {
            return Some(passthrough(upstream));
        }
        let continues = asked["conversation_id"].is_string() && self.can_switch(caller).await;
        Some(
            rewrite_json(upstream, |limits| {
                let now = now_ms();
                if let Some(reading) = read_quota_block(limits, now) {
                    self.quota.note_chat(&caller.owner, reading, now);
                }
                Ok(continues && clear_quota_blocks(limits))
            })
            .await,
        )
    }

    /// Lays the local messages over a history answer. This goes on after the
    /// feature is switched off, for as long as ChatGPT lacks them.
    async fn history(
        &self,
        request: &DesktopRequest,
        key: &ChatKey,
        overlay: fn(&mut Value, &[LocalMessage]) -> Result<Overlaid, OverlayError>,
    ) -> Option<Response> {
        let local = self.local(key).await?;
        if local.is_empty() {
            return None;
        }
        let upstream = match self.forward(request, request.body.clone(), true).await {
            Ok(upstream) => upstream,
            Err(error) => return Some(bad_gateway(&error)),
        };
        if !upstream.status().is_success() {
            return Some(passthrough(upstream));
        }
        let mut confirmed = Vec::new();
        let is_page = request.path.starts_with("/backend-api/conversations/");
        let response = rewrite_json(upstream, |history| match overlay(history, &local) {
            Ok(overlaid) => {
                confirmed = overlaid.confirmed;
                Ok(overlaid.changed)
            }
            // Desktop reads the whole conversation when this fails.
            Err(OverlayError::AnchorNotOnPage) if is_page => Err(()),
            Err(error) => {
                log::warn!("[ChatFallback] local messages do not fit the chat: {error:?}");
                Ok(false)
            }
        })
        .await;
        self.drop_messages(key, confirmed).await;
        Some(response)
    }

    async fn delete(&self, request: &DesktopRequest, key: &ChatKey) -> Response {
        let upstream = match self.forward(request, request.body.clone(), false).await {
            Ok(upstream) => upstream,
            Err(error) => return bad_gateway(&error),
        };
        if upstream.status().is_success() {
            self.turns.stop(key).await;
            self.turns.forget(key);
            let gone = key.clone();
            let forgotten = with_store(&self.host, move |store| {
                store.forget_conversation(&gone.owner, &gone.conversation_id)
            });
            if let Err(error) = forgotten.await {
                log::warn!("[ChatFallback] could not forget a deleted chat: {error}");
            }
        }
        passthrough(upstream)
    }

    async fn can_switch(&self, caller: &Caller) -> bool {
        self.host.enabled() && self.host.has_other_account(&caller.account).await
    }

    /// The conversation's local messages. `None` when they cannot be read;
    /// the request then goes on as if the feature did not exist.
    async fn local(&self, key: &ChatKey) -> Option<Vec<LocalMessage>> {
        let running = self.turns.state(key) == Some(TurnState::Running);
        let key = key.clone();
        let loaded = with_store(&self.host, move |store| {
            let mut messages = store.load(&key.owner, &key.conversation_id)?;
            for message in &mut messages {
                // Vellum ended while this answer was arriving.
                if message.state == LocalMessageState::Streaming && !running {
                    interrupt(message);
                    store.save(&key.owner, message)?;
                }
            }
            Ok(messages)
        });
        match loaded.await {
            Ok(messages) => Some(messages),
            Err(error) => {
                log::warn!("[ChatFallback] local messages are unreadable: {error}");
                None
            }
        }
    }

    /// The whole conversation with the local messages laid over it. Messages
    /// ChatGPT turns out to have leave the store and `local`.
    async fn read_tree(
        &self,
        request: &DesktopRequest,
        key: &ChatKey,
        local: &mut Vec<LocalMessage>,
    ) -> Option<Value> {
        let id = &key.conversation_id;
        if !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return None;
        }
        let read = async {
            self.client
                .get(format!("{}/backend-api/conversation/{id}", self.backend))
                .headers(login_headers(&request.headers))
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await
        };
        let mut tree = match read.await {
            Ok(tree) => tree,
            Err(error) => {
                log::warn!(
                    "[ChatFallback] the chat could not be read: {}",
                    error.without_url()
                );
                return None;
            }
        };
        match overlay_mapping(&mut tree, local) {
            Ok(overlaid) => {
                local.retain(|message| !overlaid.confirmed.contains(&message.id));
                self.drop_messages(key, overlaid.confirmed).await;
            }
            Err(error) => {
                log::warn!("[ChatFallback] local messages do not fit the chat: {error:?}")
            }
        }
        Some(tree)
    }

    async fn drop_messages(&self, key: &ChatKey, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        let key = key.clone();
        let removed = with_store(&self.host, move |store| {
            store.remove(&key.owner, &key.conversation_id, &ids)
        });
        if let Err(error) = removed.await {
            log::warn!("[ChatFallback] could not remove messages: {error}");
        }
    }

    /// `readable` asks for an answer this relay can read and change: complete
    /// and uncompressed.
    async fn forward(
        &self,
        request: &DesktopRequest,
        body: Bytes,
        readable: bool,
    ) -> reqwest::Result<reqwest::Response> {
        let mut headers = forwardable_headers(&request.headers);
        if readable {
            headers.remove(header::ACCEPT_ENCODING);
            headers.remove(header::IF_NONE_MATCH);
            headers.remove(header::IF_MODIFIED_SINCE);
        }
        self.client
            .request(request.method.clone(), &request.url)
            .headers(headers)
            .body(body)
            .send()
            .await
    }
}

struct Prepared {
    events: BoxStream<'static, Result<Vec<u8>, String>>,
    created_at: f64,
}

/// Why the pool gave no answer.
enum NoAnswer {
    NobodyLeft,
    /// Something the user can act on.
    Say(String),
    Failed(String),
}

impl From<PoolError> for NoAnswer {
    fn from(error: PoolError) -> Self {
        match error {
            PoolError::NoOtherAccount | PoolError::AllExhausted { .. } => Self::NobodyLeft,
            PoolError::Failed(reason) => Self::Failed(reason),
        }
    }
}

/// The pool's answer once it begins. A model may think for minutes before its
/// first word, so after `patience` the wait goes on inside the stream, where
/// Desktop can be kept from giving up.
async fn answer_or_wait(
    asking: impl Future<Output = Result<PoolAnswer, PoolError>> + Send + 'static,
    patience: Instant,
) -> Result<BoxStream<'static, Result<Vec<u8>, String>>, NoAnswer> {
    let mut asking = Box::pin(asking);
    if let Ok(answer) = tokio::time::timeout_at(patience, &mut asking).await {
        let answer = answer?;
        log::info!("[ChatFallback] another account answers, {}", answer.model);
        return Ok(answer.events);
    }
    let late = async move {
        match asking.await {
            Ok(answer) => answer.events,
            Err(error) => stream::iter([Err(format!("{error:?}"))]).boxed(),
        }
    };
    Ok(stream::once(late).flatten().boxed())
}

/// Watches the start of ChatGPT's answer until it is clear whether it refuses
/// for lack of quota. Nothing has reached Desktop until then.
async fn hold(
    upstream: reqwest::Response,
    usage_is_out: bool,
    filter: Option<BlockFilter>,
) -> Held {
    let status = upstream.status();
    if !status.is_success() {
        let headers = response_headers(upstream.headers(), true);
        let body = match upstream.bytes().await {
            Ok(body) => body,
            Err(error) => return Held::Passed(bad_gateway(&error)),
        };
        // The exact form of a refusal has not been seen for every plan. A 429
        // while the account's usage is known to be spent is one.
        let reading = read_refusal_body(status.as_u16(), &body, now_ms()).or((usage_is_out
            && status == StatusCode::TOO_MANY_REQUESTS
            && !is_too_many_at_once(&body))
        .then_some(QuotaReading::Exhausted { resets_at_ms: None }));
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = status;
        *response.headers_mut() = headers;
        return match reading {
            Some(reading) => Held::Refused(reading, response),
            None => {
                log::info!(
                    "[ChatFallback] ChatGPT refused a message with status {status}, not for quota"
                );
                Held::Passed(response)
            }
        };
    }
    let mut upstream = upstream;
    let mut received = Vec::new();
    let deadline = tokio::time::Instant::now() + HOLD_LIMIT;
    loop {
        match tokio::time::timeout_at(deadline, upstream.chunk()).await {
            Ok(Ok(Some(chunk))) => received.extend_from_slice(&chunk),
            Ok(Ok(None)) | Err(_) => return Held::Passed(pass_on(upstream, received, filter)),
            Ok(Err(error)) => return Held::Passed(bad_gateway(&error)),
        }
        match read_stream_start(&received, now_ms()) {
            StreamStart::Undecided => {}
            StreamStart::Answering => return Held::Passed(pass_on(upstream, received, filter)),
            StreamStart::QuotaRefusal(reading) => {
                return Held::Refused(reading, pass_on(upstream, received, None))
            }
        }
    }
}

/// Where the blocks found in a stream are noted, and for which owner.
type BlockFilter = (Arc<QuotaBook>, String);

/// Passes ChatGPT's answer on, starting with what was already `received`.
/// With a filter, quota blocks are taken out on the way: Desktop keeps one it
/// saw in a stream until its reset time, whatever it reads later.
fn pass_on(
    upstream: reqwest::Response,
    received: Vec<u8>,
    filter: Option<BlockFilter>,
) -> Response {
    let status = upstream.status();
    let headers = response_headers(upstream.headers(), true);
    let start = stream::iter((!received.is_empty()).then(|| Ok(received.into())));
    let bytes = start.chain(upstream.bytes_stream());
    let body = match filter {
        Some(filter) => Body::from_stream(without_blocks(bytes, filter)),
        None => Body::from_stream(bytes),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

fn without_blocks(
    upstream: impl Stream<Item = reqwest::Result<Bytes>> + Send + 'static,
    (quota, owner): BlockFilter,
) -> impl Stream<Item = reqwest::Result<Bytes>> + Send {
    async_stream::stream! {
        let mut filter = StreamBlockFilter::default();
        futures_util::pin_mut!(upstream);
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(chunk) => {
                    let now = now_ms();
                    let (bytes, reading) = filter.push(&chunk, now);
                    if let Some(reading) = reading {
                        quota.note_chat(&owner, reading, now);
                    }
                    if !bytes.is_empty() {
                        yield Ok(Bytes::from(bytes));
                    }
                }
                Err(error) => {
                    yield Err(error);
                    return;
                }
            }
        }
        let rest = filter.finish();
        if !rest.is_empty() {
            yield Ok(Bytes::from(rest));
        }
    }
}

/// Answers with the upstream's JSON after `change` had a look at it. Without a
/// change, or if it is no JSON, the original bytes go on. `Err` from `change`
/// becomes a failed request.
async fn rewrite_json(
    upstream: reqwest::Response,
    change: impl FnOnce(&mut Value) -> Result<bool, ()>,
) -> Response {
    let status = upstream.status();
    let mut headers = response_headers(upstream.headers(), true);
    let bytes = match upstream.bytes().await {
        Ok(bytes) => bytes,
        Err(error) => return bad_gateway(&error),
    };
    let body = match serde_json::from_slice::<Value>(&bytes) {
        Ok(mut value) => match change(&mut value) {
            Ok(true) => {
                // They name the unchanged answer.
                headers.remove(header::ETAG);
                headers.remove(header::LAST_MODIFIED);
                serde_json::to_vec(&value).map_or(bytes, Bytes::from)
            }
            Ok(false) => bytes,
            Err(()) => {
                let mut response = Response::new(Body::empty());
                *response.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                return response;
            }
        },
        Err(_) => bytes,
    };
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

fn json_response(value: &Value) -> Response {
    let mut response = Response::new(Body::from(value.to_string()));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

fn event_stream(body: Body) -> Response {
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

/// The headers that identify Desktop, without those that belong to the one
/// request they came with.
fn login_headers(inbound: &HeaderMap) -> HeaderMap {
    const KEPT: [&str; 8] = [
        "authorization",
        "chatgpt-account-id",
        "cookie",
        "oai-did",
        "oai-device-id",
        "oai-language",
        "originator",
        "user-agent",
    ];
    inbound
        .iter()
        .filter(|(name, _)| KEPT.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// Gives a half-received answer the ending of one the user stopped.
fn interrupt(message: &mut LocalMessage) {
    message.state = LocalMessageState::Interrupted;
    if let Some(fields) = message.message.as_object_mut() {
        fields.insert("status".into(), json!("finished_partial_completion"));
        fields.insert("end_turn".into(), json!(true));
        if let Some(metadata) = fields.get_mut("metadata").and_then(Value::as_object_mut) {
            metadata.insert("finish_details".into(), json!({ "type": "interrupted" }));
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// A random UUID, the form of ChatGPT's own message ids.
fn new_message_id() -> String {
    let mut bytes = ulid::Ulid::new().to_bytes();
    // Without randomness from the system a time-ordered id still is unique.
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// The languages Vellum speaks, for the few texts that show up in the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    Japanese,
    SimplifiedChinese,
    TraditionalChinese,
}

impl Language {
    fn of(headers: &HeaderMap) -> Self {
        let tag = headers
            .get("oai-language")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match tag.as_str() {
            tag if tag.starts_with("ja") => Self::Japanese,
            tag if ["zh-tw", "zh-hk", "zh-mo", "zh-hant"]
                .iter()
                .any(|traditional| tag.starts_with(traditional)) =>
            {
                Self::TraditionalChinese
            }
            tag if tag.starts_with("zh") => Self::SimplifiedChinese,
            _ => Self::English,
        }
    }

    fn failed(self) -> &'static str {
        match self {
            Self::English => "Another account could not answer this time. Please try again.",
            Self::Japanese => {
                "別のアカウントから回答を取得できませんでした。もう一度お試しください。"
            }
            Self::SimplifiedChinese => "这次没能从其他账号取得回答，请再试一次。",
            Self::TraditionalChinese => "這次沒能從其他帳號取得回答，請再試一次。",
        }
    }

    fn no_image(self) -> &'static str {
        match self {
            Self::English => "The picture could not be read, so it was not sent to another account. Please try again.",
            Self::Japanese => "画像を読み込めなかったため、別のアカウントには送信していません。もう一度お試しください。",
            Self::SimplifiedChinese => "图片读取失败，没有发给其他账号。请再试一次。",
            Self::TraditionalChinese => "圖片讀取失敗，沒有送給其他帳號。請再試一次。",
        }
    }

    fn unsupported_file(self, name: &str) -> String {
        match self {
            Self::English => format!("Another account cannot read “{name}”. Send it again once this account has quota, or paste its text."),
            Self::Japanese => format!("別のアカウントでは「{name}」を読み取れません。このアカウントの利用枠が戻ってから送り直すか、本文を貼り付けてください。"),
            Self::SimplifiedChinese => format!("其他账号无法读取“{name}”。请等这个账号恢复额度后再发送，或直接粘贴文字内容。"),
            Self::TraditionalChinese => format!("其他帳號無法讀取「{name}」。請等這個帳號恢復額度後再送出，或直接貼上文字內容。"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn thinks_first(
        answer: Result<&'static str, PoolError>,
    ) -> Result<PoolAnswer, PoolError> {
        tokio::time::sleep(Duration::from_millis(50)).await;
        answer.map(|text| PoolAnswer {
            model: "pool-model".into(),
            events: stream::iter([Ok(text.as_bytes().to_vec())]).boxed(),
        })
    }

    #[tokio::test]
    async fn a_model_that_thinks_for_long_answers_inside_the_stream() {
        let soon = Instant::now() + Duration::from_millis(5);
        let events = answer_or_wait(thinks_first(Ok("words")), soon).await;
        let events = events.ok().unwrap().collect::<Vec<_>>().await;
        assert_eq!(events, [Ok(b"words".to_vec())]);

        let refusal = PoolError::AllExhausted { resets_at_ms: None };
        let events = answer_or_wait(thinks_first(Err(refusal.clone())), soon).await;
        let events = events.ok().unwrap().collect::<Vec<_>>().await;
        assert!(matches!(events.as_slice(), [Err(_)]));

        // In time, a refusal can still go to somebody else.
        let later = Instant::now() + Duration::from_secs(60);
        let refused = answer_or_wait(thinks_first(Err(refusal)), later).await;
        assert!(matches!(refused, Err(NoAnswer::NobodyLeft)));
    }
}
