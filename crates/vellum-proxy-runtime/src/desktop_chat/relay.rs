//! Decides, for each of Desktop's chat requests, whether ChatGPT or the pool
//! answers it.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use futures_util::stream::{self, BoxStream};
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::time::Instant;

use super::answer::{with_store, Answering};
use super::caller::{AcceptedLogins, Caller};
use super::files::{CachedFiles, ChatGptFiles, FileCache};
use super::held::{hold, Held};
use super::limits::{
    clear_quota_blocks, describe_blocks, read_quota_block, read_usage, USED_UP_MODEL,
};
use super::now_ms;
use super::overlay::{
    answer_to, beside, branches_at, newest_time, overlay_mapping, overlay_page, path_to,
    write_back, Branches, Overlaid, OverlayError,
};
use super::prompt::{build_prompt, PromptError};
use super::quota::QuotaBook;
use super::send::{ChatKind, ChatSend, SendAction};
use super::stream::{error_stream, AnswerHead};
use super::turns::{ChatKey, RunningTurn, TurnState, Turns};
use super::types::{
    ChatFallbackHost, LocalMessage, LocalMessageState, PoolAnswer, PoolError, PoolRequest, Standing,
};
use super::wording::Language;
use crate::desktop_backend::{bad_gateway, forwardable_headers, passthrough, response_headers};

/// Desktop gives up on a request without response headers after 60 seconds.
const HEADERS_WITHIN: Duration = Duration::from_secs(50);
/// Leaves time for an answer once the chat turns out to be unreadable.
const TREE_WITHIN: Duration = Duration::from_secs(20);
/// Fits every model the pool offers, with room for the answer.
const MAX_PROMPT_TOKENS: u64 = 200_000;

/// One request of Desktop's, read completely.
#[derive(Clone)]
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
    accepted: AcceptedLogins,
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

/// A send on its way through the relay.
struct Sending {
    request: DesktopRequest,
    caller: Caller,
    key: ChatKey,
    body: Value,
    chat: ChatSend,
    language: Language,
    /// Whether another account may answer.
    can_switch: bool,
    /// When Desktop has to have an answer's headers.
    deadline: Instant,
}

impl Sending {
    fn branches(&self, local: &[LocalMessage], tree: Option<&Value>) -> Branches {
        let chat = &self.chat;
        branches_at(local, tree, &chat.parent_message_id, chat.question_id())
    }

    /// Marks what the question takes the place of. That only counts once the
    /// question is in the chat. One that is asked again already is, so its
    /// marks have to wait for the answer.
    fn mark(&self, message: &mut LocalMessage, branches: &Branches) {
        if self.chat.action == SendAction::Next
            && message.standing != Standing::Replaced
            && branches.left.contains(&message.id)
        {
            message.standing = Standing::ReplacedBy(self.chat.question_id().to_string());
        }
    }
}

/// The send has its answer, so the chat goes on from there.
fn settle(message: &mut LocalMessage, branches: &Branches) {
    if branches.left.contains(&message.id) {
        message.standing = Standing::Replaced;
    } else if branches.kept.contains(&message.id) {
        message.standing = Standing::Current;
    }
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
            accepted: AcceptedLogins::default(),
        }
    }

    /// Reads a `/wham/usage` answer before it is rewritten for Desktop.
    pub fn note_usage(&self, headers: &HeaderMap, usage: &Value) {
        let now = now_ms();
        let Some(caller) = Caller::of(headers) else {
            return;
        };
        self.accepted.add(&caller);
        if let Some(reading) = read_usage(usage, now) {
            self.quota.note_usage(&caller.owner, reading, now);
        }
    }

    /// `None` leaves the request to be forwarded unchanged.
    pub async fn answer(self: &Arc<Self>, request: &DesktopRequest) -> Option<Response> {
        let route = chat_route(&request.method, &request.path)?;
        let caller = Caller::of(&request.headers)?;
        match route {
            ChatRoute::Send => self.send(request, caller).await,
            ChatRoute::Limits => self.limits(request, &caller).await,
            ChatRoute::Page(id) => self.history(request, &caller, id, overlay_page).await,
            ChatRoute::Tree(id) => self.history(request, &caller, id, overlay_mapping).await,
            ChatRoute::StreamStatus(id) => {
                let key = caller.key(id);
                let status = match self.turns.state(&key)? {
                    TurnState::Running => "IS_STREAMING",
                    TurnState::JustFinished => "COMPLETE",
                };
                let is_accepted = self.is_accepted(request, &caller, &key).await;
                is_accepted.then(|| json_response(&json!({ "status": status })))
            }
            ChatRoute::Existence {
                conversation,
                message,
            } => {
                let key = caller.key(conversation);
                let local = self.local(&key).await?;
                let is_here = local.iter().any(|kept| kept.id == message)
                    && self.is_accepted(request, &caller, &key).await;
                is_here.then(|| {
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
                let is_stopped = self.turns.knows(&key)
                    && self.is_accepted(request, &caller, &key).await
                    && self.turns.stop(&key).await;
                is_stopped.then(|| json_response(&json!({ "status": "success" })))
            }
            ChatRoute::Delete(id) => Some(self.delete(request, &caller, id).await),
        }
    }

    /// Whether the login is real. Usually ChatGPT has answered it before.
    async fn is_accepted(&self, request: &DesktopRequest, caller: &Caller, key: &ChatKey) -> bool {
        if self.accepted.has(caller) {
            return true;
        }
        let path = format!("{}/stream_status", key.conversation_id);
        let Some(asking) = self.ask_about(request, &path) else {
            return false;
        };
        let is_accepted = asking.send().await.is_ok_and(|answer| {
            // ChatGPT looks for the chat only after it has accepted the login.
            answer.status().is_success() || answer.status() == StatusCode::NOT_FOUND
        });
        if is_accepted {
            self.accepted.add(caller);
        }
        is_accepted
    }

    async fn send(self: &Arc<Self>, request: &DesktopRequest, caller: Caller) -> Option<Response> {
        let body = serde_json::from_slice::<Value>(&request.body).ok()?;
        let Some(chat) = ChatSend::parse(&body) else {
            // The next answer to stop or to ask about is ChatGPT's.
            if let Some(id) = body["conversation_id"].as_str() {
                self.turns.forget_finished(&caller.key(id));
            }
            return None;
        };
        let key = caller.key(&chat.conversation_id);
        if self.turns.knows(&key) || !self.local(&key).await?.is_empty() {
            if !self.is_accepted(request, &caller, &key).await {
                return None;
            }
            // Whatever still runs here ends with a new message, and what it
            // had is stored by then.
            self.turns.stop(&key).await;
        }
        let local = self.local(&key).await?;
        let can_switch = self.host.enabled() && self.host.has_other_account(&caller.account).await;
        if local.is_empty() && !can_switch {
            self.turns.forget(&key);
            return None;
        }
        // From here on a stop finds the turn, however early it comes.
        let turn = self.turns.begin(&key).await;
        let sending = Sending {
            language: Language::of(&request.headers),
            request: request.clone(),
            caller,
            key,
            body,
            chat,
            can_switch,
            deadline: Instant::now() + HEADERS_WITHIN,
        };
        // Desktop drops the request when the user leaves the chat. The answer
        // goes on all the same, as it does on ChatGPT's side.
        let relay = self.clone();
        let answering = tokio::spawn(async move { relay.answer_send(&sending, turn, local).await });
        Some(answering.await.unwrap_or_else(|error| {
            log::error!("[ChatFallback] a send failed: {error}");
            empty_response(StatusCode::INTERNAL_SERVER_ERROR)
        }))
    }

    async fn answer_send(
        &self,
        sending: &Sending,
        turn: RunningTurn,
        mut local: Vec<LocalMessage>,
    ) -> Response {
        let chat = &sending.chat;
        let owner = &sending.caller.owner;
        let is_out = chat.model == USED_UP_MODEL
            || self.quota.is_out(owner, chat.kind, &chat.model, now_ms());
        let asks_pool_first = sending.can_switch && is_out;
        // Messages that were sent along before may have arrived by now. Sending
        // them again would double them.
        let has_open = local.iter().any(|message| {
            message.id == chat.parent_message_id || message.standing != Standing::Replaced
        });
        let tree = if asks_pool_first || has_open {
            match self.read_tree(sending, &mut local).await {
                Ok(tree) => Some(tree),
                Err(Unread::Refused(response))
                    if asks_pool_first || response.status() == StatusCode::UNAUTHORIZED =>
                {
                    return *response;
                }
                Err(_) => None,
            }
        } else {
            None
        };
        let mut turn = turn;
        let mut may_ask_pool = sending.can_switch;
        if let (true, Some(tree)) = (asks_pool_first, &tree) {
            turn = match self.ask_pool(sending, turn, tree, &mut local, false).await {
                Ok(response) => return response,
                Err(turn) => turn,
            };
            // Nobody else has quota either. ChatGPT says so in its own words.
            may_ask_pool = false;
        }
        self.ask_chatgpt(sending, turn, tree, local, may_ask_pool)
            .await
    }

    /// Passes the send on, with the turns ChatGPT lacks. If it refuses for lack
    /// of quota, the pool answers.
    async fn ask_chatgpt(
        &self,
        sending: &Sending,
        turn: RunningTurn,
        tree: Option<Value>,
        mut local: Vec<LocalMessage>,
        may_ask_pool: bool,
    ) -> Response {
        let Sending {
            caller,
            key,
            body,
            chat,
            ..
        } = sending;
        let branches = sending.branches(&local, tree.as_ref());
        let complete = write_back(body, &local, tree.as_ref(), false);
        let alone = write_back(body, &local, tree.as_ref(), true);
        let (complete, carried) = match complete {
            Some(sent) => (sent.body, sent.carried),
            None => (body.clone(), Vec::new()),
        };
        let alone = alone.map_or_else(|| body.clone(), |sent| sent.body);
        self.change(key, &mut local, |message| {
            message.sent |= carried.contains(&message.id);
            sending.mark(message, &branches);
        })
        .await;
        let Some(mut held) = self.forward_send(sending, &turn, &complete).await else {
            return stopped();
        };
        if matches!(held, Held::Rejected(_)) && complete != alone {
            // The chat has to go on, even without its earlier turns.
            held = match self.forward_send(sending, &turn, &alone).await {
                Some(held) => held,
                None => return stopped(),
            };
        }
        let (refusal, response) = match held {
            Held::Passed(response) | Held::Rejected(response) => {
                if response.status().is_success() {
                    self.accepted.add(caller);
                    self.count_attempt(key, &mut local, &carried).await;
                    self.change(key, &mut local, |message| settle(message, &branches))
                        .await;
                }
                return response;
            }
            Held::Refused(refusal, response) => (refusal, response),
        };
        let owner = &caller.owner;
        self.quota
            .note_refusal(owner, chat.kind, &chat.model, refusal, now_ms());
        if !may_ask_pool || !turn.take_back() {
            return response;
        }
        // It may have kept the question all the same.
        let Ok(tree) = self.read_tree(sending, &mut local).await else {
            return response;
        };
        let answered = self.ask_pool(sending, turn, &tree, &mut local, true).await;
        answered.unwrap_or(response)
    }

    /// Sends Desktop's request with this body. `None` when the user has stopped
    /// the turn.
    async fn forward_send(
        &self,
        sending: &Sending,
        turn: &RunningTurn,
        body: &Value,
    ) -> Option<Held> {
        if !turn.hand_over() {
            return None;
        }
        let owner = &sending.caller.owner;
        let body = if *body == sending.body {
            sending.request.body.clone()
        } else {
            body.to_string().into()
        };
        let upstream = match self.forward(&sending.request, body).await {
            Ok(upstream) => upstream,
            Err(error) => return Some(Held::Passed(bad_gateway(&error))),
        };
        let usage_is_out = self.quota.usage_is_out(owner, now_ms());
        let filter = sending
            .can_switch
            .then(|| (self.quota.clone(), owner.clone(), sending.chat.kind));
        Some(hold(upstream, usage_is_out, filter).await)
    }

    async fn count_attempt(&self, key: &ChatKey, local: &mut [LocalMessage], carried: &[String]) {
        if carried.is_empty() {
            return;
        }
        log::info!(
            "[ChatFallback] sent {} earlier messages along to ChatGPT",
            carried.len()
        );
        self.change(key, local, |message| {
            message.write_attempts += u32::from(carried.contains(&message.id));
        })
        .await;
    }

    /// Changes messages and stores those that are different then.
    async fn change(
        &self,
        key: &ChatKey,
        local: &mut [LocalMessage],
        mut change: impl FnMut(&mut LocalMessage),
    ) {
        let changed = local
            .iter_mut()
            .filter_map(|message| {
                let before = message.clone();
                change(message);
                (*message != before).then(|| message.clone())
            })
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

    /// Answers the send from another account. Gives the turn back when none
    /// can, with nothing kept of the attempt. `was_sent` says that ChatGPT
    /// refused it before.
    async fn ask_pool(
        &self,
        sending: &Sending,
        mut turn: RunningTurn,
        tree: &Value,
        local: &mut [LocalMessage],
        was_sent: bool,
    ) -> Result<Response, RunningTurn> {
        let Sending {
            key,
            chat,
            language,
            ..
        } = sending;
        let question_id = chat.question_id().to_string();
        let Some(mut path) = path_to(tree, &chat.parent_message_id) else {
            log::warn!("[ChatFallback] the chat lacks the message this one follows");
            return Err(turn);
        };
        let branches = sending.branches(local, Some(tree));
        let is_in_chat = path_to(tree, &question_id).is_some();
        let beside = beside(
            tree,
            if is_in_chat {
                &question_id
            } else {
                &chat.parent_message_id
            },
        );
        if let Some(message) = chat.question() {
            path.push(message.clone());
            // Kept before anything else, as ChatGPT does, so the question stays
            // in the chat and can be retried whatever happens next.
            if !is_in_chat {
                let question = LocalMessage {
                    id: question_id.clone(),
                    parent_id: chat.parent_message_id.clone(),
                    conversation_id: chat.conversation_id.clone(),
                    sequence: 0,
                    message: message.clone(),
                    state: LocalMessageState::Complete,
                    write_attempts: 0,
                    sent: was_sent,
                    standing: Standing::Current,
                    beside: beside.clone(),
                };
                let owner = key.owner.clone();
                let saved = with_store(&self.host, move |store| store.save(&owner, &question));
                if let Err(error) = saved.await {
                    log::warn!("[ChatFallback] could not store a question: {error}");
                    return Err(turn);
                }
            }
        } else if let Some(feedback) = chat.feedback() {
            path.extend(answer_to(tree, &question_id));
            // Its marks would leave it out of the prompt.
            path.push(json!({ "author": feedback["author"], "content": feedback["content"] }));
        }
        self.change(key, local, |message| {
            message.sent |= was_sent && message.id == question_id;
            sending.mark(message, &branches);
        })
        .await;
        let prepared = tokio::select! {
            biased;
            _ = turn.stopped() => return Ok(stopped()),
            prepared = tokio::time::timeout_at(sending.deadline, self.prepare(sending, path))
                => prepared.unwrap_or_else(|_| Err(NoAnswer::Failed("it took too long".into()))),
        };
        let events = match prepared {
            Ok(events) => events,
            Err(NoAnswer::NobodyLeft) => {
                if !is_in_chat {
                    self.drop_messages(key, vec![question_id]).await;
                }
                return Err(turn);
            }
            Err(NoAnswer::Say(text)) => {
                return Ok(event_stream(Body::from(error_stream(&text))));
            }
            Err(NoAnswer::Failed(reason)) => {
                log::warn!("[ChatFallback] no answer from another account: {reason}");
                return Ok(event_stream(Body::from(error_stream(language.failed()))));
            }
        };
        self.change(key, local, |message| settle(message, &branches))
            .await;
        // The server's clock may run ahead of this one. The newest message has
        // to be this answer all the same.
        let now = now_ms() as f64 / 1000.0;
        let created_at = newest_time(tree).map_or(now, |newest| now.max(newest + 0.001));
        let answering = Answering {
            host: self.host.clone(),
            key: key.clone(),
            head: AnswerHead {
                conversation_id: chat.conversation_id.clone(),
                question_id,
                answer_id: new_message_id(),
                model_slug: chat.model.clone(),
                delta_encoding: chat.delta_encoding,
                created_at,
            },
            events,
            turn,
            beside,
            failure_text: language.failed().to_string(),
        };
        Ok(event_stream(Body::from_stream(answering.start())))
    }

    /// Asks another account to go on from `path`.
    async fn prepare(&self, sending: &Sending, path: Vec<Value>) -> Result<PoolEvents, NoAnswer> {
        let Sending {
            request,
            caller,
            chat,
            language,
            ..
        } = sending;
        let files = CachedFiles::new(
            ChatGptFiles::new(
                self.client.clone(),
                self.backend.clone(),
                login_headers(&request.headers),
            ),
            self.files.clone(),
            caller.owner.clone(),
        );
        let time_zone = chat.time_zone.as_deref();
        let prompt = build_prompt(&path, &files, time_zone, MAX_PROMPT_TOKENS)
            .await
            .map_err(|error| match error {
                PromptError::ImageUnavailable => NoAnswer::Say(language.no_image().to_string()),
                PromptError::UnsupportedFile { name } => {
                    NoAnswer::Say(language.unsupported_file(&name))
                }
                PromptError::Empty => NoAnswer::Failed("the question is empty".into()),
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
        let patience = sending.deadline - Duration::from_secs(1);
        answer_or_wait(asking, patience).await
    }

    /// Reports a block to the quota book, and lifts it for a chat that another
    /// account can continue.
    async fn limits(&self, request: &DesktopRequest, caller: &Caller) -> Option<Response> {
        if !self.host.enabled() {
            return None;
        }
        let asked = serde_json::from_slice::<Value>(&request.body).ok()?;
        let kind = ChatKind::of(&asked)?;
        let upstream = match self.forward(request, request.body.clone()).await {
            Ok(upstream) => upstream,
            Err(error) => return Some(bad_gateway(&error)),
        };
        if !upstream.status().is_success() {
            return Some(passthrough(upstream));
        }
        self.accepted.add(caller);
        let continues = asked["conversation_id"].is_string()
            && self.host.has_other_account(&caller.account).await;
        let limits = match Received::all_of(upstream).await {
            Ok(limits) => limits,
            Err(error) => return Some(bad_gateway(&error)),
        };
        Some(limits.changed(|limits| {
            let now = now_ms();
            if let Some(reading) = read_quota_block(limits, kind, now) {
                if self.quota.note_chat(&caller.owner, kind, reading, now) {
                    // Which blocks ChatGPT sets has not been seen for every plan.
                    log::info!(
                        "[ChatFallback] out of quota for {kind:?} chats, another account can go on: {continues}, blocks: {}",
                        describe_blocks(limits)
                    );
                }
            }
            Ok(continues && clear_quota_blocks(limits, kind))
        }))
    }

    /// Lays the local messages over a history answer. This goes on after the
    /// feature is switched off, for as long as ChatGPT lacks them.
    async fn history(
        &self,
        request: &DesktopRequest,
        caller: &Caller,
        conversation_id: &str,
        overlay: fn(&mut Value, &[LocalMessage]) -> Result<Overlaid, OverlayError>,
    ) -> Option<Response> {
        let key = caller.key(conversation_id);
        let local = self.local(&key).await?;
        if local.is_empty() {
            return None;
        }
        let received = match self.forward(request, request.body.clone()).await {
            Ok(upstream) => Received::all_of(upstream).await,
            Err(error) => Err(error),
        };
        let received = match received {
            Ok(received) => received,
            Err(error) => return Some(bad_gateway(&error)),
        };
        if !received.status.is_success() {
            if received.says_deleted() {
                self.forget_chat(&key).await;
            }
            return Some(received.into_response());
        }
        self.accepted.add(caller);
        let mut confirmed = Vec::new();
        let is_page = request.path.starts_with("/backend-api/conversations/");
        let response = received.changed(|history| match overlay(history, &local) {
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
        });
        self.drop_messages(&key, confirmed).await;
        Some(response)
    }

    async fn delete(
        &self,
        request: &DesktopRequest,
        caller: &Caller,
        conversation_id: &str,
    ) -> Response {
        let received = match self.forward(request, request.body.clone()).await {
            Ok(upstream) => Received::all_of(upstream).await,
            Err(error) => Err(error),
        };
        let received = match received {
            Ok(received) => received,
            Err(error) => return bad_gateway(&error),
        };
        if received.status.is_success() || received.says_deleted() {
            self.forget_chat(&caller.key(conversation_id)).await;
        }
        received.into_response()
    }

    async fn forget_chat(&self, key: &ChatKey) {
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
        sending: &Sending,
        local: &mut Vec<LocalMessage>,
    ) -> Result<Value, Unread> {
        let key = &sending.key;
        let asking = self
            .ask_about(&sending.request, &key.conversation_id)
            .ok_or(Unread::Failed)?;
        let within = sending.deadline.min(Instant::now() + TREE_WITHIN);
        let reading = async { Received::all_of(asking.send().await?).await };
        let received = match tokio::time::timeout_at(within, reading).await {
            Ok(Ok(received)) => received,
            Ok(Err(error)) => {
                let error = error.without_url();
                log::warn!("[ChatFallback] the chat could not be read: {error}");
                return Err(Unread::Failed);
            }
            Err(_) => {
                log::warn!("[ChatFallback] reading the chat took too long");
                return Err(Unread::Failed);
            }
        };
        if !received.status.is_success() {
            let status = received.status;
            log::warn!("[ChatFallback] the chat could not be read: {status}");
            if received.says_deleted() {
                self.drop_all(key, local).await;
            }
            return Err(match status.as_u16() {
                401 | 403 | 404 => Unread::Refused(received.into_response().into()),
                _ => Unread::Failed,
            });
        }
        self.accepted.add(&sending.caller);
        let mut tree =
            serde_json::from_slice::<Value>(&received.bytes).map_err(|_| Unread::Failed)?;
        self.change(key, local, |message| {
            if let Standing::ReplacedBy(question) = &message.standing {
                if tree["mapping"].get(question).is_some() {
                    message.standing = Standing::Replaced;
                }
            }
        })
        .await;
        match overlay_mapping(&mut tree, local) {
            Ok(overlaid) => {
                local.retain(|message| !overlaid.confirmed.contains(&message.id));
                self.drop_messages(key, overlaid.confirmed).await;
            }
            Err(error) => {
                log::warn!("[ChatFallback] local messages do not fit the chat: {error:?}")
            }
        }
        Ok(tree)
    }

    /// The chat is gone from ChatGPT.
    async fn drop_all(&self, key: &ChatKey, local: &mut Vec<LocalMessage>) {
        let ids = local.drain(..).map(|message| message.id).collect();
        self.drop_messages(key, ids).await;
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

    /// Asks for an answer this relay can read and change: complete and
    /// uncompressed.
    async fn forward(
        &self,
        request: &DesktopRequest,
        body: Bytes,
    ) -> reqwest::Result<reqwest::Response> {
        let mut headers = forwardable_headers(&request.headers);
        headers.remove(header::ACCEPT_ENCODING);
        headers.remove(header::IF_NONE_MATCH);
        headers.remove(header::IF_MODIFIED_SINCE);
        self.client
            .request(request.method.clone(), &request.url)
            .headers(headers)
            .body(body)
            .send()
            .await
    }

    /// A request of the relay's own about a conversation, with Desktop's login.
    /// `None` for an id that would lead elsewhere.
    fn ask_about(&self, request: &DesktopRequest, path: &str) -> Option<reqwest::RequestBuilder> {
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/');
        let url = format!("{}/backend-api/conversation/{path}", self.backend);
        path.bytes().all(is_plain).then(|| {
            self.client
                .get(url)
                .headers(login_headers(&request.headers))
        })
    }
}

/// Why there is no tree.
enum Unread {
    /// ChatGPT does not give it to this login, or does not have it.
    Refused(Box<Response>),
    Failed,
}

type PoolEvents = BoxStream<'static, Result<Vec<u8>, String>>;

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
) -> Result<PoolEvents, NoAnswer> {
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

/// An answer of ChatGPT's, read completely.
struct Received {
    status: StatusCode,
    headers: HeaderMap,
    bytes: Bytes,
}

impl Received {
    async fn all_of(upstream: reqwest::Response) -> reqwest::Result<Self> {
        Ok(Self {
            status: upstream.status(),
            headers: response_headers(upstream.headers(), true),
            bytes: upstream.bytes().await?,
        })
    }

    /// Whether the chat was deleted, here or on another device.
    fn says_deleted(&self) -> bool {
        let is_deleted = |body: Value| {
            let detail = &body["detail"];
            [
                &detail["code"],
                detail,
                &body["code"],
                &body["error"]["code"],
            ]
            .iter()
            .any(|code| **code == "conversation_deleted")
        };
        self.status == StatusCode::NOT_FOUND
            && serde_json::from_slice(&self.bytes).is_ok_and(is_deleted)
    }

    /// The answer after `change` had a look at it. Without a change, or if it
    /// is no JSON, the original bytes go on. `Err` from `change` becomes a
    /// failed request.
    fn changed(mut self, change: impl FnOnce(&mut Value) -> Result<bool, ()>) -> Response {
        if let Ok(mut value) = serde_json::from_slice::<Value>(&self.bytes) {
            match change(&mut value) {
                Ok(true) => {
                    // They name the unchanged answer.
                    self.headers.remove(header::ETAG);
                    self.headers.remove(header::LAST_MODIFIED);
                    self.bytes = value.to_string().into();
                }
                Ok(false) => {}
                Err(()) => return empty_response(StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        self.into_response()
    }

    fn into_response(self) -> Response {
        let mut response = Response::new(Body::from(self.bytes));
        *response.status_mut() = self.status;
        *response.headers_mut() = self.headers;
        response
    }
}

fn empty_response(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response
}

/// The end of an answer the user stopped before it began.
fn stopped() -> Response {
    event_stream(Body::from("data: [DONE]\n\n"))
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
