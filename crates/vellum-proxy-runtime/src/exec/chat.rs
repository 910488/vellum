//! Answers a ChatGPT chat question with an account of the pool
//! ([`crate::desktop_chat`]).
//!
//! Not part of [`ProxyRuntime::execute`], which writes the exchange into the
//! Codex history store, may send it with the caller's own login, and does not
//! say which account ran out of quota.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Bytes;
use futures_util::stream::{BoxStream, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{
    drain_upstream_error_body, finish_terminal_once_with_record_raw, hashed_account_identity,
    json_upstream_headers, map_transport_error, new_execution_id,
    official_refresh_matches_snapshot, outcome_for_error, provider_error_for_status,
    provider_error_from_terminal_event, provider_error_from_upstream, provider_error_message,
    provider_name, take_until_cancel, upstream_endpoint, ParentCancelRegistry, ProxyRuntime,
    OFFICIAL_STREAM_IDLE_TIMEOUT,
};
use crate::auth::ResolvedAuth;
use crate::desktop_chat::model::{choose_model, ChosenModel, PoolModel};
use crate::desktop_chat::types::{PoolAnswer, PoolError, PoolRequest, SignedInAccount};
use crate::diagnostics::DiagnosticsSink;
use crate::environment::ExecutionEnvironment;
use crate::error::RuntimeError;
use crate::official_auth::{
    managed_execution_identity, OfficialAuthDecision, OfficialAuthorization, OfficialRoutingContext,
};
use crate::request::{
    IncomingAuthContext, OfficialCacheAffinity, OfficialSocketAffinity, RequestMetadata,
    RuntimeEndpoint, RuntimeRequest,
};
use crate::route::{RuntimeModelRoute, RuntimeProviderKind, RuntimeWireFormat};
use crate::snapshot::RuntimeSnapshot;
use crate::sse::{append_utf8_safe, take_sse_block};
use crate::streaming::parse_sse_value;
use crate::transport::{TransportError, UpstreamRequest, UpstreamStream};
use crate::usage::{usage_details_from_response, UsageRecord, UsageStore};

/// How often one question may move on to the next account.
const MAX_ACCOUNT_SWITCHES: usize = 2;

/// The error codes that say an account has no quota left. Any other 429 is
/// about the moment, not about the account.
const OUT_OF_QUOTA_CODES: [&str; 3] = [
    "usage_limit_reached",
    "usage_limit_exceeded",
    "insufficient_quota",
];

impl ProxyRuntime {
    /// Answers a ChatGPT chat question with an account of the pool other than
    /// the signed-in one. Returns once the upstream has started to answer, so
    /// that a refusal can still move the question to another account.
    pub async fn answer_chat(&self, request: PoolRequest) -> Result<PoolAnswer, PoolError> {
        let lifecycle = self
            .begin_lifecycle()
            .map_err(|error| PoolError::Failed(error.category().into()))?;
        let execution_id = new_execution_id();
        let (cancel_guard, cancel) = self.register_request_cancel(&execution_id);
        let mut usage = ChatUsage::start(self, execution_id, &request);
        let opened = tokio::select! {
            biased;
            _ = self.stopped() => {
                let stopped = RuntimeError::ProxyStopped("user stopped proxy".into());
                let answer = PoolError::Failed(stopped.category().into());
                usage.fail(stopped);
                Err(answer)
            }
            opened = self.open_chat(&request, &mut usage) => opened,
        };
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                usage.refuse(&error);
                return Err(error);
            }
        };
        let model = opened.model.clone();
        let events = take_until_cancel(chat_events(opened, usage), cancel, cancel_guard, lifecycle);
        Ok(PoolAnswer {
            model,
            events: events
                .map(|chunk| {
                    chunk
                        .map(|bytes| bytes.to_vec())
                        .map_err(|error| error.to_string())
                })
                .boxed(),
        })
    }

    /// Tries accounts, and once another model, until one takes the question.
    async fn open_chat(
        &self,
        request: &PoolRequest,
        usage: &mut ChatUsage,
    ) -> Result<OpenedChat, PoolError> {
        let mut routes =
            visible_official_routes(&RuntimeSnapshot::capture_from(self.catalog.as_ref()));
        let (mut route, mut model) = chosen_route(request, &routes)
            .ok_or_else(|| PoolError::Failed("no ChatGPT model is configured".into()))?;
        let metadata = chat_metadata(request);
        let context = routing_context(&route, request, &metadata);
        let mut open_accounts = context.clone();
        let mut account = self
            .other_account(&route, &request.signed_in, &open_accounts)
            .await?;
        let mut switches = 0;
        let mut model_replaced = false;
        let mut can_search = true;
        loop {
            usage.begin_attempt(&route, &account);
            let body = chat_body(&model, request, can_search)
                .map_err(|error| PoolError::Failed(error.category().into()))?;
            let refusal = match self
                .send_chat(&route, &model, &body, &metadata, &mut account, usage)
                .await
            {
                Ok(opened) => return Ok(opened),
                Err(refusal) => refusal,
            };
            log::info!(
                "[ChatFallback] event=refused execution={} kind={:?} reason=\"{}\" switches={switches}",
                usage.execution_id,
                refusal.kind,
                refusal.log
            );
            usage.fail(refusal.error);
            let answer = match refusal.kind {
                RefusalKind::OutOfQuota { resets_at_ms } => {
                    self.mark_out_of_quota(&route, &account, resets_at_ms, &context)
                        .await;
                    PoolError::AllExhausted { resets_at_ms: None }
                }
                RefusalKind::Busy => PoolError::Failed(refusal.log),
                RefusalKind::ModelUnavailable if !model_replaced => {
                    model_replaced = true;
                    routes.retain(|other| other.upstream_model != route.upstream_model);
                    (route, model) =
                        chosen_route(request, &routes).ok_or(PoolError::Failed(refusal.log))?;
                    continue;
                }
                // Not every model is known to take the search tool, and an
                // answer without a search beats none.
                RefusalKind::BadRequest if can_search => {
                    can_search = false;
                    continue;
                }
                RefusalKind::ModelUnavailable | RefusalKind::BadRequest | RefusalKind::Other => {
                    return Err(PoolError::Failed(refusal.log))
                }
            };
            if switches == MAX_ACCOUNT_SWITCHES {
                return Err(self.when_all_are_out(&context, answer).await);
            }
            switches += 1;
            exclude(&mut open_accounts, &account.identity);
            exclude(&mut open_accounts, &account.workspace);
            account = match self
                .other_account(&route, &request.signed_in, &open_accounts)
                .await
            {
                Ok(account) => account,
                Err(_) => return Err(self.when_all_are_out(&context, answer).await),
            };
        }
    }

    async fn other_account(
        &self,
        route: &RuntimeModelRoute,
        signed_in: &SignedInAccount,
        context: &OfficialRoutingContext,
    ) -> Result<PoolAccount, PoolError> {
        match self
            .official_auth
            .authorize_with_context(&route.route_id, context)
            .await
        {
            Ok(OfficialAuthDecision::Managed(authorization)) => {
                PoolAccount::other_than(signed_in, context, authorization)
                    .ok_or(PoolError::NoOtherAccount)
            }
            Ok(OfficialAuthDecision::PreserveIncoming) => Err(PoolError::NoOtherAccount),
            // The provider's own text names accounts, so it is left out.
            Err(_) => {
                let failed = PoolError::Failed("no pool account could be authorized".into());
                Err(self.when_all_are_out(context, failed).await)
            }
        }
    }

    /// `AllExhausted` when every account `context` leaves open is known to be
    /// out of quota, otherwise `answer`.
    async fn when_all_are_out(
        &self,
        context: &OfficialRoutingContext,
        answer: PoolError,
    ) -> PoolError {
        match self.official_auth.exhausted_until(context).await {
            Some(until) => PoolError::AllExhausted {
                resets_at_ms: i64::try_from(until).ok(),
            },
            None => answer,
        }
    }

    /// Only records the limit. The next account comes from `other_account`,
    /// because the provider's own retry gives up when no reading proves that
    /// another account has room.
    async fn mark_out_of_quota(
        &self,
        route: &RuntimeModelRoute,
        account: &PoolAccount,
        resets_at_ms: Option<u64>,
        context: &OfficialRoutingContext,
    ) {
        let marked = self
            .official_auth
            .retry_after_quota(
                &route.route_id,
                &hashed_account_identity(&account.identity),
                resets_at_ms,
                context,
                false,
            )
            .await;
        if marked.is_err() {
            log::warn!("[ChatFallback] event=mark_failed");
        }
    }

    /// Sends the question once, and once more with a new token when the first
    /// one was rejected.
    async fn send_chat(
        &self,
        route: &RuntimeModelRoute,
        model: &ChosenModel,
        body: &[u8],
        metadata: &RequestMetadata,
        account: &mut PoolAccount,
        usage: &mut ChatUsage,
    ) -> Result<OpenedChat, Refusal> {
        let mut upstream = self.post_chat(route, account, metadata, body).await?;
        if matches!(upstream.status, 401 | 403) {
            if let Some(refreshed) = self.refreshed(route, account).await? {
                *account = refreshed;
                upstream = self.post_chat(route, account, metadata, body).await?;
            }
        }
        if !(200..300).contains(&upstream.status) {
            let body = drain_upstream_error_body(&mut upstream).await?;
            return Err(Refusal::from_response(&upstream, &body));
        }
        let mut opened = OpenedChat {
            model: model.slug.clone(),
            body: upstream.body,
            head: Vec::new(),
            reader: EventReader::default(),
        };
        opened.read_head(usage).await?;
        Ok(opened)
    }

    async fn post_chat(
        &self,
        route: &RuntimeModelRoute,
        account: &PoolAccount,
        metadata: &RequestMetadata,
        body: &[u8],
    ) -> Result<UpstreamStream, RuntimeError> {
        let mut headers = json_upstream_headers(
            &account.auth(),
            route,
            &Value::Null,
            "",
            body,
            Some(metadata),
        );
        headers.push(("accept".into(), "text/event-stream".into()));
        self.open_upstream_stream(&UpstreamRequest {
            method: "POST".into(),
            url: upstream_endpoint(&route.base_url, route.wire),
            headers,
            body: body.to_vec(),
            timeout: None,
            max_response_bytes: None,
        })
        .await
    }

    /// The same account with a new token, or `None` when it cannot get one.
    async fn refreshed(
        &self,
        route: &RuntimeModelRoute,
        account: &PoolAccount,
    ) -> Result<Option<PoolAccount>, RuntimeError> {
        let Ok(authorization) = self
            .official_auth
            .refresh_after_rejection(&route.route_id, &account.authorization)
            .await
        else {
            return Ok(None);
        };
        if !official_refresh_matches_snapshot(&account.authorization, &authorization) {
            return Err(RuntimeError::AuthenticationFailed(
                "official token refresh changed or failed to verify the execution account".into(),
            ));
        }
        Ok(Some(PoolAccount {
            authorization,
            ..account.clone()
        }))
    }
}

/// An account that was checked against the signed-in one. Nothing is sent
/// without one of these.
#[derive(Clone)]
struct PoolAccount {
    authorization: OfficialAuthorization,
    /// The key the pool holds the account under.
    identity: String,
    workspace: String,
}

impl PoolAccount {
    /// `None` for the signed-in account and for one `context` already rules
    /// out. A host that knows a single login ignores the context and offers
    /// the same account every time.
    fn other_than(
        signed_in: &SignedInAccount,
        context: &OfficialRoutingContext,
        authorization: OfficialAuthorization,
    ) -> Option<Self> {
        let workspace = authorization.account_id.clone()?;
        let identity = managed_execution_identity(&authorization.access_token, Some(&workspace))?;
        let is_signed_in =
            identity == signed_in.credential_id || identity == signed_in.workspace_id;
        (!is_signed_in && !context.excludes(&identity)).then_some(Self {
            authorization,
            identity,
            workspace,
        })
    }

    fn auth(&self) -> ResolvedAuth {
        ResolvedAuth::OfficialManaged {
            token: self.authorization.access_token.clone(),
            account_id: self.authorization.account_id.clone(),
            selection_revision: self.authorization.selection_revision,
            selection_verified: self.authorization.selection_verified,
        }
    }
}

fn exclude(context: &mut OfficialRoutingContext, account_id: &str) {
    context
        .excluded_accounts
        .push(OfficialSocketAffinity::hash_account(account_id));
}

fn visible_official_routes(snapshot: &RuntimeSnapshot) -> Vec<RuntimeModelRoute> {
    snapshot
        .routes
        .iter()
        .filter(|entry| {
            entry.route.provider_kind == RuntimeProviderKind::Official
                && entry.route.wire == RuntimeWireFormat::Responses
        })
        // Hidden entries are models Codex keeps for itself, such as its
        // reviewer. A catalog that ships no entry says nothing either way.
        .filter(|entry| {
            entry
                .catalog_entry
                .get("visibility")
                .and_then(Value::as_str)
                .is_none_or(|visibility| visibility == "list")
        })
        .map(|entry| entry.route.clone())
        .collect()
}

fn chosen_route(
    request: &PoolRequest,
    routes: &[RuntimeModelRoute],
) -> Option<(RuntimeModelRoute, ChosenModel)> {
    let available = routes
        .iter()
        .map(|route| PoolModel {
            slug: route.upstream_model.clone(),
            efforts: route.reasoning_capabilities.reasoning_efforts.clone(),
        })
        .collect::<Vec<_>>();
    let model = choose_model(
        &request.chat_model,
        request.thinking_effort.as_deref(),
        &available,
    )?;
    let route = routes
        .iter()
        .find(|route| route.upstream_model == model.slug)?;
    Some((route.clone(), model))
}

fn chat_metadata(request: &PoolRequest) -> RequestMetadata {
    RequestMetadata {
        request_id: request.request_id.clone(),
        official_cache_affinity: OfficialCacheAffinity {
            session_id: Some(request.conversation_id.clone()),
            session_id_legacy: None,
        },
        // An account saved by an early version is kept under its workspace id.
        excluded_accounts: vec![
            OfficialSocketAffinity::hash_account(&request.signed_in.credential_id),
            OfficialSocketAffinity::hash_account(&request.signed_in.workspace_id),
        ],
        ..Default::default()
    }
}

/// The context every other Official request gets, with the caller's token
/// count: counting bytes would take an inlined image for a huge prompt.
fn routing_context(
    route: &RuntimeModelRoute,
    request: &PoolRequest,
    metadata: &RequestMetadata,
) -> OfficialRoutingContext {
    let context = OfficialRoutingContext::from_request(
        route,
        &RuntimeRequest {
            body: json!({
                "model": route.upstream_model,
                "prompt_cache_key": request.conversation_id,
            }),
            endpoint: RuntimeEndpoint::ResponsesStream,
            incoming_auth: IncomingAuthContext::default(),
            execution_environment: ExecutionEnvironment::posix_reference(),
            metadata: metadata.clone(),
        },
    );
    OfficialRoutingContext {
        estimated_input_tokens: request.estimated_input_tokens,
        ..context
    }
}

#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    store: bool,
    stream: bool,
    prompt_cache_key: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ChatReasoning<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Value>,
    input: &'a [Value],
}

#[derive(Serialize)]
struct ChatReasoning<'a> {
    effort: &'a str,
}

/// With `can_search` OpenAI runs the web searches itself, as part of the one
/// response, and puts the sources into the text as Markdown links.
fn chat_body(
    model: &ChosenModel,
    request: &PoolRequest,
    can_search: bool,
) -> Result<Vec<u8>, RuntimeError> {
    serde_json::to_vec(&ChatBody {
        model: &model.slug,
        store: false,
        stream: true,
        prompt_cache_key: &request.conversation_id,
        reasoning: model
            .effort
            .as_deref()
            .map(|effort| ChatReasoning { effort }),
        tools: can_search.then(|| json!([{"type": "web_search", "external_web_access": true}])),
        input: &request.input,
    })
    .map_err(|error| RuntimeError::Internal(format!("encode chat question: {error}")))
}

/// Why the upstream did not take the question.
struct Refusal {
    kind: RefusalKind,
    /// For the usage row, which the user can read.
    error: RuntimeError,
    /// For the log: status and code only, never the upstream's text.
    log: String,
}

#[derive(Debug, PartialEq, Eq)]
enum RefusalKind {
    OutOfQuota {
        resets_at_ms: Option<u64>,
    },
    Busy,
    ModelUnavailable,
    /// Something in the request was not accepted, possibly the search tool.
    BadRequest,
    Other,
}

impl From<RuntimeError> for Refusal {
    fn from(error: RuntimeError) -> Self {
        Self {
            kind: RefusalKind::Other,
            log: error.category().into(),
            error,
        }
    }
}

impl Refusal {
    fn from_response(upstream: &UpstreamStream, body: &[u8]) -> Self {
        let status = upstream.status;
        let parsed = serde_json::from_slice::<Value>(body).unwrap_or_default();
        let detail = ErrorDetail::of(&parsed);
        let message = provider_error_message(body, status);
        Self {
            kind: detail.kind(Some(status), &message),
            error: provider_error_from_upstream(status, body, &upstream.headers),
            log: detail.log_text(Some(status)),
        }
    }

    /// From an `error` or `response.failed` event.
    fn from_event(event: &Value) -> Self {
        let detail = ErrorDetail::of(event);
        let status = event
            .get("status")
            .and_then(Value::as_u64)
            .and_then(|status| u16::try_from(status).ok());
        let message = detail.text("message").unwrap_or("upstream failure");
        let kind = detail.kind(status, message);
        let error = match kind {
            RefusalKind::OutOfQuota { .. } | RefusalKind::Busy => {
                provider_error_for_status(429, message)
            }
            _ => provider_error_from_terminal_event(&json!({
                "status": status,
                "error": detail.0,
            })),
        };
        Self {
            kind,
            error,
            log: detail.log_text(status),
        }
    }
}

/// The error object of a response body or event. Some events carry its fields
/// themselves.
struct ErrorDetail<'a>(&'a Value);

impl<'a> ErrorDetail<'a> {
    fn of(value: &'a Value) -> Self {
        Self(
            ["/response/error", "/error"]
                .into_iter()
                .filter_map(|path| value.pointer(path))
                .find(|error| !error.is_null())
                .unwrap_or(value),
        )
    }

    fn text(&self, field: &str) -> Option<&'a str> {
        self.0.get(field).and_then(Value::as_str)
    }

    fn has_code(&self, codes: &[&str]) -> bool {
        ["type", "code"]
            .into_iter()
            .filter_map(|field| self.text(field))
            .any(|code| codes.contains(&code))
    }

    fn kind(&self, status: Option<u16>, message: &str) -> RefusalKind {
        if self.has_code(&OUT_OF_QUOTA_CODES) {
            return RefusalKind::OutOfQuota {
                resets_at_ms: self
                    .0
                    .get("resets_at")
                    .and_then(Value::as_u64)
                    .and_then(|seconds| seconds.checked_mul(1000)),
            };
        }
        if status == Some(429) || self.has_code(&["rate_limit_error", "rate_limit_exceeded"]) {
            return RefusalKind::Busy;
        }
        let message = message.to_ascii_lowercase();
        // "Tool 'web_search' is not supported with model ..." is not about the
        // model as such.
        let is_about_search = message.contains("web_search");
        if self.has_code(&["model_not_found"])
            || (message.contains("model") && message.contains("not supported") && !is_about_search)
        {
            return RefusalKind::ModelUnavailable;
        }
        if status == Some(400) || is_about_search {
            return RefusalKind::BadRequest;
        }
        RefusalKind::Other
    }

    fn log_text(&self, status: Option<u16>) -> String {
        let code = ["code", "type"]
            .into_iter()
            .filter_map(|field| self.text(field))
            .find(|code| {
                code.len() <= 64
                    && code
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
            })
            .unwrap_or("no error code");
        match status {
            Some(status) => format!("upstream status {status}, {code}"),
            None => format!("upstream event, {code}"),
        }
    }
}

/// An answer the upstream has begun.
struct OpenedChat {
    model: String,
    body: BoxStream<'static, Result<Bytes, TransportError>>,
    /// What was read to rule out a refusal, still to be passed on.
    head: Vec<Bytes>,
    reader: EventReader,
}

impl OpenedChat {
    /// Reads up to the first event that is more than an acknowledgement. A
    /// usage limit can still arrive in place of that event.
    async fn read_head(&mut self, usage: &mut ChatUsage) -> Result<(), Refusal> {
        loop {
            let chunk = next_chunk(&mut self.body).await?;
            usage.note_first_byte();
            let events = self.reader.push(&chunk);
            self.head.push(chunk);
            let mut started = false;
            for (name, event) in &events {
                if !started && is_failure(name) {
                    return Err(Refusal::from_event(event));
                }
                started |= begins_answer(name);
                usage.observe(name, event);
            }
            if started {
                return Ok(());
            }
        }
    }
}

fn is_failure(event: &str) -> bool {
    matches!(event, "error" | "response.failed")
}

/// Acknowledgements, keep-alives and rate limit notes do not count.
fn begins_answer(event: &str) -> bool {
    event.starts_with("response.")
        && !matches!(
            event,
            "response.created" | "response.queued" | "response.in_progress"
        )
}

#[derive(Default)]
struct EventReader {
    text: String,
    remainder: Vec<u8>,
}

impl EventReader {
    fn push(&mut self, bytes: &[u8]) -> Vec<(String, Value)> {
        append_utf8_safe(&mut self.text, &mut self.remainder, bytes);
        std::iter::from_fn(|| take_sse_block(&mut self.text))
            .filter_map(|block| parse_sse_value(&block))
            .collect()
    }
}

async fn next_chunk(
    body: &mut BoxStream<'static, Result<Bytes, TransportError>>,
) -> Result<Bytes, RuntimeError> {
    match tokio::time::timeout(OFFICIAL_STREAM_IDLE_TIMEOUT, body.next()).await {
        Ok(Some(chunk)) => chunk.map_err(map_transport_error),
        Ok(None) => Err(RuntimeError::ProviderUnavailable(
            "upstream closed before the answer ended".into(),
        )),
        Err(_) => Err(RuntimeError::ProviderUnavailable(format!(
            "upstream sent nothing for {}s",
            OFFICIAL_STREAM_IDLE_TIMEOUT.as_secs()
        ))),
    }
}

/// The answer's bytes as they came. The usage row must not be written before
/// the last of them is out: writing it releases the cancel registration,
/// which ends the stream.
fn chat_events(
    opened: OpenedChat,
    mut usage: ChatUsage,
) -> BoxStream<'static, Result<Bytes, RuntimeError>> {
    let OpenedChat {
        mut body,
        head,
        mut reader,
        ..
    } = opened;
    async_stream::stream! {
        for chunk in head {
            yield Ok(chunk);
        }
        while !usage.has_ended() {
            match next_chunk(&mut body).await {
                Ok(chunk) => {
                    for (name, event) in reader.push(&chunk) {
                        usage.observe(&name, &event);
                    }
                    yield Ok(chunk);
                }
                Err(error) => {
                    usage.fail(error.clone());
                    yield Err(error);
                }
            }
        }
    }
    .boxed()
}

/// Writes the request's one usage row when dropped, the only thing that
/// happens to every request: answered, refused, or given up by the user at
/// any point.
struct ChatUsage {
    store: Arc<dyn UsageStore>,
    diagnostics: Arc<dyn DiagnosticsSink>,
    registry: Arc<Mutex<ParentCancelRegistry>>,
    execution_id: String,
    started: Instant,
    row: UsageRecord,
    end: Option<ChatEnd>,
}

enum ChatEnd {
    Answered,
    Failed(RuntimeError),
}

impl ChatUsage {
    fn start(runtime: &ProxyRuntime, execution_id: String, request: &PoolRequest) -> Self {
        Self {
            store: Arc::clone(&runtime.usage),
            diagnostics: Arc::clone(&runtime.diagnostics),
            registry: Arc::clone(&runtime.parent_cancel),
            execution_id,
            started: Instant::now(),
            row: UsageRecord {
                provider: provider_name(RuntimeProviderKind::Official),
                model: request.chat_model.clone(),
                request_id: Some(request.request_id.clone()),
                review_reason: Some("chat_fallback".into()),
                conversation_identity: Some(format!(
                    "chat:{:x}",
                    Sha256::digest(request.conversation_id.as_bytes())
                )),
                control_account_hash: Some(hashed_account_identity(
                    &request.signed_in.credential_id,
                )),
                upstream_attempted: Some(false),
                ..Default::default()
            },
            end: None,
        }
    }

    fn begin_attempt(&mut self, route: &RuntimeModelRoute, account: &PoolAccount) {
        self.row.route_id = route.route_id.clone();
        self.row.model = route.upstream_model.clone();
        self.row.execution_account_hash = Some(hashed_account_identity(&account.identity));
        self.row.selection_revision = account.authorization.selection_revision;
        self.row.upstream_attempted = Some(true);
        self.row.first_byte_ms = None;
        self.end = None;
    }

    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn note_first_byte(&mut self) {
        let elapsed = self.elapsed_ms();
        self.row.first_byte_ms.get_or_insert(elapsed);
    }

    fn observe(&mut self, name: &str, event: &Value) {
        match name {
            "response.completed" => self.end = Some(ChatEnd::Answered),
            "response.incomplete" => {
                let reason = event
                    .pointer("/response/incomplete_details/reason")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                self.row.error = Some(format!("response incomplete: {reason}"));
                self.end = Some(ChatEnd::Answered);
            }
            _ if is_failure(name) => self.fail(Refusal::from_event(event).error),
            _ => return,
        }
        if let Some(response) = event.get("response") {
            let details = usage_details_from_response(response);
            self.row.input_tokens = details.input_tokens;
            self.row.output_tokens = details.output_tokens;
            self.row.cached_input_tokens = details.cached_input_tokens;
            self.row.reasoning_tokens = details.reasoning_tokens;
        }
    }

    fn has_ended(&self) -> bool {
        self.end.is_some()
    }

    fn fail(&mut self, error: RuntimeError) {
        self.end = Some(ChatEnd::Failed(error));
    }

    /// The question is not going to be answered. What the last account said
    /// explains it best; without one, the reason no account was asked does.
    fn refuse(&mut self, answer: &PoolError) {
        if self.has_ended() {
            return;
        }
        self.fail(match answer {
            PoolError::NoOtherAccount => RuntimeError::ProviderUnavailable(
                "the pool has no account besides the signed-in one".into(),
            ),
            PoolError::AllExhausted { .. } => RuntimeError::provider_quota(
                "every other account of the pool is out of quota",
                None,
                false,
            ),
            PoolError::Failed(reason) => RuntimeError::ProviderUnavailable(reason.clone()),
        });
    }
}

impl Drop for ChatUsage {
    fn drop(&mut self) {
        let mut row = std::mem::take(&mut self.row);
        row.duration_ms = self.elapsed_ms();
        let outcome = match self.end.take() {
            Some(ChatEnd::Answered) => {
                row.status = 200;
                "success"
            }
            Some(ChatEnd::Failed(error)) => {
                row.status = error.http_status().as_u16();
                row.error = Some(error.to_string());
                row.error_category = Some(error.category().into());
                outcome_for_error(&error)
            }
            None => {
                row.status = 499;
                row.error = Some("client closed".into());
                row.error_category = Some("client_disconnect".into());
                "client_disconnect"
            }
        };
        row.outcome = Some(outcome.into());
        finish_terminal_once_with_record_raw(
            &self.registry,
            &self.diagnostics,
            &self.store,
            &self.execution_id,
            outcome,
            row,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine as _;

    use super::*;
    use crate::credentials::MemoryCredentialProvider;
    use crate::history::{HistoryStore, MemoryHistoryStore};
    use crate::lifecycle::CountingRequestLifecycle;
    use crate::official_auth::OfficialAuthProvider;
    use crate::route::{ResolvedRoute, RouteCatalog, RuntimeAuthKind};
    use crate::transport::{UpstreamResponse, UpstreamTransport};
    use crate::usage::MemoryUsageStore;

    const RESET_SECONDS: u64 = 4_102_444_800;
    const CREATED: &str = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n";
    const DELTA: &str = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"h\u{e9}llo\"}\n\n";
    const COMPLETED: &str = "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"usage\":{\"input_tokens\":100,\"input_tokens_details\":{\"cached_tokens\":40},\"output_tokens\":20,\"output_tokens_details\":{\"reasoning_tokens\":5}}}}\n\n";

    /// An invented login of its own workspace.
    #[derive(Clone)]
    struct Login {
        credential_id: String,
        workspace: String,
        token: String,
    }

    fn login(name: &str) -> Login {
        let workspace = format!("workspace-{name}");
        let token = token(name, &workspace, "first");
        Login {
            credential_id: crate::chatgpt_identity_from_jwt(&token)
                .unwrap()
                .credential_id,
            workspace,
            token,
        }
    }

    fn token(user: &str, workspace: &str, signature: &str) -> String {
        let payload = URL_SAFE_NO_PAD.encode(
            json!({
                "sub": user,
                "chatgpt_account_id": workspace,
                "chatgpt_plan_type": "plus",
            })
            .to_string(),
        );
        format!("header.{payload}.{signature}")
    }

    /// Offers its logins in order, the way the pool does: skips excluded and
    /// marked ones, and has nothing to say when none is left.
    #[derive(Default)]
    struct FakePool {
        logins: Vec<Login>,
        /// Hands out a login whatever the context says.
        ignores_context: bool,
        refresh_to: Option<String>,
        marks: Mutex<Vec<(String, Option<u64>)>>,
        contexts: Mutex<Vec<OfficialRoutingContext>>,
        refreshes: Mutex<usize>,
    }

    impl FakePool {
        fn mark_of(&self, login: &Login) -> Option<Option<u64>> {
            let hash = hashed_account_identity(&login.credential_id);
            let marks = self.marks.lock().unwrap();
            marks
                .iter()
                .find(|(marked, _)| *marked == hash)
                .map(|(_, reset)| *reset)
        }

        fn open(&self, context: &OfficialRoutingContext) -> Vec<&Login> {
            self.logins
                .iter()
                .filter(|login| self.ignores_context || !context.excludes(&login.credential_id))
                .collect()
        }
    }

    #[async_trait::async_trait]
    impl OfficialAuthProvider for FakePool {
        async fn authorize(&self, _route_id: &str) -> Result<OfficialAuthDecision, String> {
            unreachable!("a chat question always carries a context")
        }

        async fn authorize_with_context(
            &self,
            _route_id: &str,
            context: &OfficialRoutingContext,
        ) -> Result<OfficialAuthDecision, String> {
            self.contexts.lock().unwrap().push(context.clone());
            let open = self.open(context);
            if open.is_empty() {
                return Ok(OfficialAuthDecision::PreserveIncoming);
            }
            open.into_iter()
                .find(|login| self.mark_of(login).is_none())
                .map(|login| {
                    OfficialAuthDecision::Managed(OfficialAuthorization {
                        access_token: login.token.clone(),
                        account_id: Some(login.workspace.clone()),
                        selection_revision: Some(7),
                        selection_verified: true,
                    })
                })
                .ok_or_else(|| "secret-account-name is out".into())
        }

        async fn retry_after_quota(
            &self,
            _route_id: &str,
            account_hash: &str,
            reset_at: Option<u64>,
            _context: &OfficialRoutingContext,
            allow_retry: bool,
        ) -> Result<Option<OfficialAuthorization>, String> {
            assert!(!allow_retry);
            self.marks
                .lock()
                .unwrap()
                .push((account_hash.into(), reset_at));
            Ok(None)
        }

        async fn exhausted_until(&self, context: &OfficialRoutingContext) -> Option<u64> {
            self.open(context)
                .into_iter()
                .map(|login| self.mark_of(login).flatten())
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .min()
        }

        async fn refresh_after_rejection(
            &self,
            _route_id: &str,
            rejected: &OfficialAuthorization,
        ) -> Result<OfficialAuthorization, String> {
            *self.refreshes.lock().unwrap() += 1;
            let access_token = self.refresh_to.clone().ok_or("login was revoked")?;
            Ok(OfficialAuthorization {
                access_token,
                ..rejected.clone()
            })
        }
    }

    enum Step {
        Bytes(Vec<u8>),
        Broken,
        /// Stays open without sending anything more.
        Silent,
    }

    struct Reply {
        status: u16,
        steps: Vec<Step>,
    }

    fn stream(parts: &[&str]) -> Reply {
        Reply {
            status: 200,
            steps: parts
                .iter()
                .map(|part| Step::Bytes(part.as_bytes().to_vec()))
                .collect(),
        }
    }

    fn then(mut reply: Reply, step: Step) -> Reply {
        reply.steps.push(step);
        reply
    }

    fn refusal(status: u16, body: Value) -> Reply {
        Reply {
            status,
            steps: vec![Step::Bytes(body.to_string().into_bytes())],
        }
    }

    fn usage_limit(resets_at: Option<u64>) -> Value {
        json!({"error": {
            "type": "usage_limit_reached",
            "message": "The usage limit has been reached",
            "resets_at": resets_at,
        }})
    }

    fn unsupported_model() -> Reply {
        refusal(
            400,
            json!({"detail": "The 'gpt-6.2-sol' model is not supported when using Codex with a ChatGPT account."}),
        )
    }

    #[derive(Default)]
    struct Upstream {
        replies: Mutex<std::collections::VecDeque<Reply>>,
        requests: Mutex<Vec<UpstreamRequest>>,
    }

    #[async_trait::async_trait]
    impl UpstreamTransport for Upstream {
        async fn execute(
            &self,
            _request: &UpstreamRequest,
        ) -> Result<UpstreamResponse, TransportError> {
            unreachable!("a chat answer is always streamed")
        }

        async fn execute_streaming(
            &self,
            request: &UpstreamRequest,
        ) -> Result<UpstreamStream, TransportError> {
            self.requests.lock().unwrap().push(request.clone());
            let Some(reply) = self.replies.lock().unwrap().pop_front() else {
                // Headers that never come.
                return std::future::pending().await;
            };
            let body = futures_util::stream::iter(reply.steps)
                .then(|step| async {
                    match step {
                        Step::Bytes(bytes) => Ok(Bytes::from(bytes)),
                        Step::Broken => Err(TransportError::ResponseRead("reset".into())),
                        Step::Silent => std::future::pending().await,
                    }
                })
                .boxed();
            Ok(UpstreamStream {
                status: reply.status,
                headers: Vec::new(),
                body,
            })
        }
    }

    impl Upstream {
        fn header(&self, request: usize, name: &str) -> Option<String> {
            self.requests.lock().unwrap()[request]
                .headers
                .iter()
                .find(|(header, _)| header.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        }

        fn body(&self, request: usize) -> Value {
            serde_json::from_slice(&self.requests.lock().unwrap()[request].body).unwrap()
        }

        fn workspaces(&self) -> Vec<String> {
            let requests = self.requests.lock().unwrap().len();
            (0..requests)
                .map(|request| self.header(request, "ChatGPT-Account-Id").unwrap())
                .collect()
        }
    }

    struct Catalog {
        routes: Vec<RuntimeModelRoute>,
        visibility: HashMap<String, &'static str>,
    }

    impl RouteCatalog for Catalog {
        fn active_models(&self) -> Vec<RuntimeModelRoute> {
            self.routes.clone()
        }

        fn resolve_model(&self, catalog_id: &str) -> Option<ResolvedRoute> {
            self.routes
                .iter()
                .find(|route| route.catalog_id == catalog_id)
                .cloned()
                .map(|route| ResolvedRoute { route })
        }

        fn catalog_entry(&self, catalog_id: &str) -> Option<Value> {
            self.visibility
                .get(catalog_id)
                .map(|visibility| json!({"slug": catalog_id, "visibility": visibility}))
        }
    }

    fn official_route(slug: &str) -> RuntimeModelRoute {
        RuntimeModelRoute {
            route_id: "openai-official".into(),
            catalog_id: slug.into(),
            name: "Official".into(),
            base_url: "http://127.0.0.1:0/codex".into(),
            provider_kind: RuntimeProviderKind::Official,
            auth_kind: RuntimeAuthKind::ChatGpt,
            wire: RuntimeWireFormat::Responses,
            server_side_resume: false,
            streaming: true,
            reasoning: true,
            vision: true,
            upstream_model: slug.into(),
            context_window: Some(300_000),
            reasoning_capabilities: crate::route::RuntimeReasoningCapabilities {
                reasoning_efforts: vec!["low".into(), "medium".into(), "high".into()],
                ..Default::default()
            },
            compaction_capabilities: Default::default(),
            compaction_policy: Default::default(),
            tool_capabilities: Default::default(),
            credential_id: None,
            insecure_http_policy: crate::outbound::InsecureHttpPolicy::Deny,
            provider_profile: None,
            access_mode: None,
            chat_capabilities: Default::default(),
        }
    }

    struct Bench {
        runtime: ProxyRuntime,
        pool: Arc<FakePool>,
        upstream: Arc<Upstream>,
        lifecycle: Arc<CountingRequestLifecycle>,
        usage: Arc<MemoryUsageStore>,
        history: Arc<MemoryHistoryStore>,
    }

    impl Bench {
        fn new(pool: FakePool, replies: Vec<Reply>) -> Self {
            let slugs = ["gpt-6.2-sol", "gpt-6.1-sol", "gpt-6.1-luna"];
            Self::with_catalog(
                Catalog {
                    routes: slugs.into_iter().map(official_route).collect(),
                    visibility: HashMap::new(),
                },
                pool,
                replies,
            )
        }

        fn with_catalog(catalog: Catalog, pool: FakePool, replies: Vec<Reply>) -> Self {
            let pool = Arc::new(pool);
            let upstream = Arc::new(Upstream {
                replies: Mutex::new(replies.into()),
                requests: Mutex::default(),
            });
            let lifecycle = Arc::new(CountingRequestLifecycle::new());
            let usage = Arc::new(MemoryUsageStore::new());
            let history = Arc::new(MemoryHistoryStore::new());
            Self {
                runtime: ProxyRuntime::new(
                    Arc::new(catalog),
                    Arc::new(MemoryCredentialProvider::new()),
                    pool.clone(),
                    lifecycle.clone(),
                    upstream.clone(),
                )
                .with_usage_store(usage.clone())
                .with_history_store(history.clone()),
                pool,
                upstream,
                lifecycle,
                usage,
                history,
            }
        }

        async fn ask(&self) -> Result<PoolAnswer, PoolError> {
            self.runtime.answer_chat(question()).await
        }

        /// The one row the request must have left.
        fn row(&self) -> UsageRecord {
            let mut rows = self.usage.records();
            assert_eq!(rows.len(), 1, "{rows:?}");
            rows.remove(0)
        }
    }

    fn pool(names: &[&str]) -> FakePool {
        FakePool {
            logins: names.iter().map(|name| login(name)).collect(),
            ..Default::default()
        }
    }

    fn question() -> PoolRequest {
        let signed_in = login("signed-in");
        PoolRequest {
            request_id: "chat-request-1".into(),
            conversation_id: "chat-one".into(),
            signed_in: SignedInAccount {
                credential_id: signed_in.credential_id,
                workspace_id: signed_in.workspace,
            },
            chat_model: "gpt-6-2-thinking".into(),
            thinking_effort: Some("extended".into()),
            input: vec![json!({
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": "an invented question"}],
            })],
            estimated_input_tokens: 1234,
        }
    }

    async fn text_of(answer: PoolAnswer) -> String {
        let chunks = answer.events.collect::<Vec<_>>().await;
        let bytes = chunks
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .concat();
        String::from_utf8(bytes).unwrap()
    }

    fn error_of(result: Result<PoolAnswer, PoolError>) -> PoolError {
        result.err().expect("the question must be refused")
    }

    #[tokio::test]
    async fn a_question_goes_out_as_a_plain_responses_request_of_a_pool_account() {
        let bench = Bench::new(pool(&["b"]), vec![stream(&[CREATED, DELTA, COMPLETED])]);

        let answer = bench.ask().await.unwrap();
        assert_eq!(answer.model, "gpt-6.2-sol");
        text_of(answer).await;

        assert_eq!(
            bench.upstream.body(0),
            json!({
                "model": "gpt-6.2-sol",
                "store": false,
                "stream": true,
                "prompt_cache_key": "chat-one",
                "reasoning": {"effort": "high"},
                "tools": [{"type": "web_search", "external_web_access": true}],
                "input": question().input,
            })
        );
        let header = |name| bench.upstream.header(0, name);
        let b = login("b");
        assert_eq!(header("authorization"), Some(format!("Bearer {}", b.token)));
        assert_eq!(header("ChatGPT-Account-Id"), Some(b.workspace));
        assert_eq!(header("session-id").as_deref(), Some("chat-one"));
        assert_eq!(header("accept").as_deref(), Some("text/event-stream"));
        assert_eq!(header("content-type").as_deref(), Some("application/json"));
        assert_eq!(
            bench.upstream.requests.lock().unwrap()[0].url,
            "http://127.0.0.1:0/codex/responses"
        );
    }

    #[tokio::test]
    async fn the_pool_is_told_whom_to_avoid_and_the_callers_token_count() {
        let bench = Bench::new(pool(&["b"]), vec![stream(&[DELTA, COMPLETED])]);
        text_of(bench.ask().await.unwrap()).await;

        let contexts = bench.pool.contexts.lock().unwrap();
        let signed_in = question().signed_in;
        assert!(contexts[0].excludes(&signed_in.credential_id));
        assert!(contexts[0].excludes(&signed_in.workspace_id));
        assert!(!contexts[0].excludes(&login("b").credential_id));
        assert_eq!(contexts[0].estimated_input_tokens, 1234);
        assert_eq!(contexts[0].request_id, "chat-request-1");
        assert!(contexts[0].session_key.is_some());
        assert!(!format!("{contexts:?}").contains("chat-one"));
    }

    #[tokio::test]
    async fn the_answer_passes_through_byte_for_byte_however_it_is_split() {
        let whole = format!(": keep-alive\n\n{CREATED}{DELTA}{COMPLETED}");
        for size in [1, 7, 64, whole.len()] {
            let steps = whole
                .as_bytes()
                .chunks(size)
                .map(|chunk| Step::Bytes(chunk.to_vec()))
                .collect();
            let bench = Bench::new(pool(&["b"]), vec![Reply { status: 200, steps }]);
            assert_eq!(text_of(bench.ask().await.unwrap()).await, whole, "{size}");
            assert_eq!(bench.row().status, 200, "{size}");
        }
    }

    #[tokio::test]
    async fn an_answered_question_leaves_one_labelled_row_and_no_history() {
        let bench = Bench::new(pool(&["b"]), vec![stream(&[CREATED, DELTA, COMPLETED])]);
        text_of(bench.ask().await.unwrap()).await;

        let row = bench.row();
        assert_eq!(row.route_id, "openai-official");
        assert_eq!(row.model, "gpt-6.2-sol");
        assert_eq!(row.status, 200);
        assert_eq!(row.outcome.as_deref(), Some("success"));
        assert_eq!(row.error, None);
        assert_eq!(
            (row.input_tokens, row.cached_input_tokens),
            (100, 40),
            "{row:?}"
        );
        assert_eq!((row.output_tokens, row.reasoning_tokens), (20, 5));
        assert_eq!(row.request_id.as_deref(), Some("chat-request-1"));
        assert_eq!(row.review_reason.as_deref(), Some("chat_fallback"));
        assert_eq!(row.upstream_attempted, Some(true));
        assert_eq!(row.selection_revision, Some(7));
        assert!(row.first_byte_ms.is_some());
        assert_eq!(
            row.execution_account_hash,
            Some(hashed_account_identity(&login("b").credential_id))
        );
        assert_eq!(
            row.control_account_hash,
            Some(hashed_account_identity(&login("signed-in").credential_id))
        );
        let identity = row.conversation_identity.unwrap();
        let digest = identity.strip_prefix("chat:").unwrap();
        assert_eq!(digest.len(), 64);
        assert!(bench
            .history
            .get_chain("resp_1")
            .map_or(true, |chain| chain.is_empty()));
    }

    #[tokio::test]
    async fn an_answer_cut_short_by_a_length_limit_still_counts_its_tokens() {
        let incomplete = "data: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"usage\":{\"input_tokens\":9,\"output_tokens\":3}}}\n\n";
        let bench = Bench::new(pool(&["b"]), vec![stream(&[DELTA, incomplete])]);
        assert!(text_of(bench.ask().await.unwrap())
            .await
            .ends_with(incomplete));
        let row = bench.row();
        assert_eq!(
            (row.status, row.input_tokens, row.output_tokens),
            (200, 9, 3)
        );
        assert_eq!(
            row.error.as_deref(),
            Some("response incomplete: max_output_tokens")
        );
    }

    #[tokio::test]
    async fn the_signed_in_account_never_answers() {
        // A host that ignores the exclusion, and one with a login saved under
        // its workspace id, whose token names no user.
        let mut nameless = login("signed-in");
        nameless.token = "not-a-jwt".into();
        for offered in [login("signed-in"), nameless] {
            let authorization = OfficialAuthorization {
                access_token: offered.token.clone(),
                account_id: Some(offered.workspace.clone()),
                selection_revision: None,
                selection_verified: true,
            };
            assert!(
                PoolAccount::other_than(
                    &question().signed_in,
                    &OfficialRoutingContext::default(),
                    authorization,
                )
                .is_none(),
                "refused even when the context does not name it"
            );
            let bench = Bench::new(
                FakePool {
                    logins: vec![offered],
                    ignores_context: true,
                    ..Default::default()
                },
                vec![stream(&[DELTA, COMPLETED])],
            );
            assert_eq!(error_of(bench.ask().await), PoolError::NoOtherAccount);
            assert!(bench.upstream.requests.lock().unwrap().is_empty());
            let row = bench.row();
            assert_eq!(row.upstream_attempted, Some(false));
            assert_eq!(row.execution_account_hash, None);
        }
    }

    #[tokio::test]
    async fn without_a_pool_nothing_is_sent_with_the_callers_own_login() {
        let bench = Bench::new(pool(&[]), vec![stream(&[DELTA, COMPLETED])]);
        assert_eq!(error_of(bench.ask().await), PoolError::NoOtherAccount);
        assert!(bench.upstream.requests.lock().unwrap().is_empty());
        assert_eq!(bench.row().status, 503);
    }

    #[tokio::test]
    async fn a_usage_limit_moves_the_question_to_the_next_account() {
        let limit = usage_limit(Some(RESET_SECONDS));
        let nested = json!({"type": "response.failed", "response": {"error": {
            "code": "usage_limit_exceeded",
            "message": "limit",
            "resets_at": RESET_SECONDS,
        }}});
        let flat = json!({
            "type": "error",
            "code": "insufficient_quota",
            "message": "limit",
            "resets_at": RESET_SECONDS,
        });
        for (name, reply) in [
            ("http 429", refusal(429, limit.clone())),
            ("other status", refusal(403, limit.clone())),
            (
                "first event",
                stream(&[&format!("event: error\ndata: {limit}\n\n")]),
            ),
            (
                "after the acknowledgement",
                stream(&[CREATED, &format!("data: {nested}\n\n")]),
            ),
            (
                "fields in the event itself",
                stream(&[
                    "data: {\"type\":\"keepalive\"}\n\n",
                    &format!("data: {flat}\n\n"),
                ]),
            ),
        ] {
            let bench = Bench::new(
                pool(&["b", "c"]),
                vec![reply, stream(&[CREATED, DELTA, COMPLETED])],
            );
            let answer = bench.ask().await.unwrap_or_else(|_| panic!("{name}"));
            assert_eq!(
                text_of(answer).await,
                format!("{CREATED}{DELTA}{COMPLETED}"),
                "{name}"
            );
            assert_eq!(
                bench.upstream.workspaces().last().unwrap(),
                "workspace-c",
                "{name}"
            );
            assert_eq!(
                *bench.pool.marks.lock().unwrap(),
                [(
                    hashed_account_identity(&login("b").credential_id),
                    Some(RESET_SECONDS * 1000)
                )],
                "{name}"
            );
            let row = bench.row();
            assert_eq!((row.status, row.error), (200, None), "{name}");
            assert_eq!(
                row.execution_account_hash,
                Some(hashed_account_identity(&login("c").credential_id)),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn another_429_switches_without_marking_the_account() {
        for reply in [
            refusal(429, json!({"error": {"code": "rate_limit_exceeded"}})),
            refusal(429, json!({"detail": "slow down"})),
            Reply {
                status: 429,
                steps: Vec::new(),
            },
            stream(&["data: {\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\"}}\n\n"]),
        ] {
            let bench = Bench::new(pool(&["b", "c"]), vec![reply, stream(&[DELTA, COMPLETED])]);
            text_of(bench.ask().await.unwrap()).await;
            assert_eq!(bench.upstream.workspaces(), ["workspace-b", "workspace-c"]);
            assert!(bench.pool.marks.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn a_busy_only_account_is_not_reported_as_out_of_quota() {
        let bench = Bench::new(
            pool(&["b"]),
            vec![refusal(
                429,
                json!({"error": {"code": "rate_limit_exceeded"}}),
            )],
        );
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("upstream status 429, rate_limit_exceeded".into())
        );
        assert_eq!(
            bench.row().error_category.as_deref(),
            Some("provider_quota")
        );
    }

    #[tokio::test]
    async fn at_most_two_switches_are_made() {
        let limit = |reset| refusal(429, usage_limit(Some(reset)));
        let bench = Bench::new(
            pool(&["b", "c", "d", "e"]),
            vec![limit(300), limit(200), limit(400), stream(&[COMPLETED])],
        );
        // One account was never asked, so no time is claimed.
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::AllExhausted { resets_at_ms: None }
        );
        assert_eq!(
            bench.upstream.workspaces(),
            ["workspace-b", "workspace-c", "workspace-d"]
        );
        assert_eq!(bench.pool.marks.lock().unwrap().len(), 3);
        assert_eq!(bench.row().status, 429);
    }

    #[tokio::test]
    async fn when_every_account_is_out_the_earliest_reset_is_reported() {
        let bench = Bench::new(
            pool(&["b", "c"]),
            vec![
                refusal(429, usage_limit(Some(300))),
                refusal(429, usage_limit(Some(200))),
            ],
        );
        let expected = PoolError::AllExhausted {
            resets_at_ms: Some(200_000),
        };
        assert_eq!(error_of(bench.ask().await), expected);

        // The next question asks nobody.
        assert_eq!(error_of(bench.ask().await), expected);
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), 2);
        let rows = bench.usage.records();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].status, 429);
        assert_eq!(rows[1].upstream_attempted, Some(false));
    }

    #[tokio::test]
    async fn an_account_that_cannot_log_in_is_a_failure_without_its_name() {
        let bench = Bench::new(pool(&["b"]), Vec::new());
        // Marked without a known end, so the pool offers nothing and cannot
        // say when.
        bench
            .pool
            .marks
            .lock()
            .unwrap()
            .push((hashed_account_identity(&login("b").credential_id), None));
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("no pool account could be authorized".into())
        );
        assert!(!format!("{:?}", bench.row()).contains("secret-account-name"));
    }

    #[tokio::test]
    async fn a_rejected_token_is_refreshed_once_for_the_same_account() {
        for status in [401, 403] {
            let mut pool = pool(&["b"]);
            let fresh = token("b", "workspace-b", "second");
            pool.refresh_to = Some(fresh.clone());
            let bench = Bench::new(
                pool,
                vec![
                    refusal(status, json!({"detail": "expired"})),
                    stream(&[DELTA, COMPLETED]),
                ],
            );
            text_of(bench.ask().await.unwrap()).await;
            assert_eq!(*bench.pool.refreshes.lock().unwrap(), 1);
            assert_eq!(bench.upstream.workspaces(), ["workspace-b", "workspace-b"]);
            assert_eq!(
                bench.upstream.header(1, "authorization"),
                Some(format!("Bearer {fresh}"))
            );
            assert_eq!(bench.row().status, 200);
        }
    }

    #[tokio::test]
    async fn a_token_that_stays_rejected_ends_the_question() {
        let rejected = || refusal(401, json!({"error": {"code": "token_expired"}}));
        let expected = PoolError::Failed("upstream status 401, token_expired".into());

        let mut refreshable = pool(&["b", "c"]);
        refreshable.refresh_to = Some(login("b").token);
        let bench = Bench::new(refreshable, vec![rejected(), rejected(), rejected()]);
        assert_eq!(error_of(bench.ask().await), expected);
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), 2);
        assert_eq!(bench.row().status, 401);

        let bench = Bench::new(pool(&["b"]), vec![rejected(), rejected()]);
        assert_eq!(error_of(bench.ask().await), expected);
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_refresh_that_returns_another_account_is_not_used() {
        let mut pool = pool(&["b"]);
        pool.refresh_to = Some(token("signed-in", "workspace-b", "second"));
        let bench = Bench::new(
            pool,
            vec![
                refusal(401, json!({"detail": "expired"})),
                stream(&[DELTA, COMPLETED]),
            ],
        );
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("authentication_failed".into())
        );
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_model_the_account_lacks_is_replaced_once() {
        let bench = Bench::new(
            pool(&["b", "c"]),
            vec![unsupported_model(), stream(&[DELTA, COMPLETED])],
        );
        let answer = bench.ask().await.unwrap();
        assert_eq!(answer.model, "gpt-6.1-sol");
        text_of(answer).await;
        assert_eq!(bench.upstream.workspaces(), ["workspace-b", "workspace-b"]);
        assert_eq!(bench.upstream.body(1)["model"], "gpt-6.1-sol");
        assert_eq!(bench.row().model, "gpt-6.1-sol");

        let bench = Bench::new(
            pool(&["b", "c"]),
            vec![
                unsupported_model(),
                unsupported_model(),
                stream(&[COMPLETED]),
            ],
        );
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("upstream status 400, no error code".into())
        );
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), 2);
        assert_eq!(bench.row().status, 400);
    }

    #[tokio::test]
    async fn a_question_refused_with_the_search_tool_is_asked_again_without_it() {
        let named = refusal(
            400,
            json!({"error": {
                "code": "invalid_request_error", "param": "tools",
                "message": "Tool 'web_search' is not supported with model gpt-6.2-sol.",
            }}),
        );
        let unnamed = refusal(400, json!({"detail": "Bad Request"}));
        let in_the_stream = stream(&[
            CREATED,
            "data: {\"type\":\"error\",\"error\":{\"message\":\"web_search is not enabled\"}}\n\n",
        ]);
        for refused in [named, unnamed, in_the_stream] {
            let bench = Bench::new(
                pool(&["b", "c"]),
                vec![refused, stream(&[DELTA, COMPLETED])],
            );
            let answer = bench.ask().await.unwrap();
            assert_eq!(answer.model, "gpt-6.2-sol");
            text_of(answer).await;

            let mut without_search = bench.upstream.body(0);
            assert!(without_search
                .as_object_mut()
                .unwrap()
                .remove("tools")
                .is_some());
            assert_eq!(bench.upstream.body(1), without_search);
            assert_eq!(bench.upstream.workspaces(), ["workspace-b", "workspace-b"]);
            assert_eq!(bench.row().status, 200);
        }
    }

    #[tokio::test]
    async fn the_next_account_and_model_are_asked_without_the_refused_tool() {
        let bad_request = || refusal(400, json!({"detail": "Bad Request"}));
        let bench = Bench::new(
            pool(&["b", "c"]),
            vec![
                bad_request(),
                refusal(429, usage_limit(None)),
                unsupported_model(),
                stream(&[DELTA, COMPLETED]),
            ],
        );
        text_of(bench.ask().await.unwrap()).await;
        let has_tools = |index| bench.upstream.body(index).get("tools").is_some();
        assert_eq!([0, 1, 2, 3].map(has_tools), [true, false, false, false]);
        assert_eq!(bench.upstream.workspaces().last().unwrap(), "workspace-c");
    }

    #[tokio::test]
    async fn an_unsupported_model_without_another_one_fails() {
        let bench = Bench::with_catalog(
            Catalog {
                routes: vec![official_route("gpt-6.2-sol")],
                visibility: HashMap::new(),
            },
            pool(&["b"]),
            vec![unsupported_model(), stream(&[COMPLETED])],
        );
        assert!(matches!(error_of(bench.ask().await), PoolError::Failed(_)));
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn only_listed_official_models_are_used() {
        let mut other_provider = official_route("gpt-6.2-sol");
        other_provider.provider_kind = RuntimeProviderKind::OpenAiCompatible;
        let bench = Bench::with_catalog(
            Catalog {
                routes: vec![
                    other_provider.clone(),
                    official_route("gpt-6.2-astra"),
                    official_route("gpt-6.1-sol"),
                ],
                visibility: HashMap::from([
                    ("gpt-6.2-astra".into(), "hide"),
                    ("gpt-6.1-sol".into(), "list"),
                ]),
            },
            pool(&["b"]),
            vec![stream(&[DELTA, COMPLETED])],
        );
        assert_eq!(bench.ask().await.unwrap().model, "gpt-6.1-sol");

        let bench = Bench::with_catalog(
            Catalog {
                routes: vec![other_provider],
                visibility: HashMap::new(),
            },
            pool(&["b"]),
            Vec::new(),
        );
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("no ChatGPT model is configured".into())
        );
        assert_eq!(bench.row().model, "gpt-6-2-thinking");
    }

    #[tokio::test]
    async fn another_refusal_is_final_and_its_text_stays_out_of_the_log() {
        let private = json!({"code": "context_length_exceeded", "message": "private words"});
        let unusable = json!({"code": "private words with spaces"});
        // A 400 may be about the search tool, so it takes a second one.
        for (status, error, requests, log) in [
            (400, &private, 2, "400, context_length_exceeded"),
            (400, &unusable, 2, "400, no error code"),
            (500, &private, 1, "500, context_length_exceeded"),
        ] {
            let refused = || refusal(status, json!({ "error": error }));
            let bench = Bench::new(pool(&["b", "c"]), vec![refused(), refused(), refused()]);
            assert_eq!(
                error_of(bench.ask().await),
                PoolError::Failed(format!("upstream status {log}"))
            );
            assert_eq!(bench.upstream.workspaces(), vec!["workspace-b"; requests]);
        }
    }

    #[tokio::test]
    async fn a_failure_after_the_answer_began_is_passed_on_and_recorded() {
        let failed = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"server_error\",\"message\":\"broke\"}}}\n\n";
        for parts in [
            vec![CREATED.to_string(), DELTA.into(), failed.into()],
            vec![format!("{CREATED}{DELTA}{failed}")],
        ] {
            let parts = parts.iter().map(String::as_str).collect::<Vec<_>>();
            let bench = Bench::new(pool(&["b", "c"]), vec![stream(&parts)]);
            assert_eq!(text_of(bench.ask().await.unwrap()).await, parts.concat());
            assert_eq!(bench.upstream.requests.lock().unwrap().len(), 1);
            let row = bench.row();
            assert_eq!(row.outcome.as_deref(), Some("provider_failure"));
            assert_eq!(row.status, 503);
        }
    }

    #[tokio::test]
    async fn an_upstream_that_breaks_off_is_reported_after_what_it_sent() {
        for reply in [
            stream(&[CREATED, DELTA]),
            then(stream(&[CREATED, DELTA]), Step::Broken),
        ] {
            let bench = Bench::new(pool(&["b"]), vec![reply]);
            let mut chunks = bench.ask().await.unwrap().events.collect::<Vec<_>>().await;
            assert!(chunks.pop().unwrap().is_err());
            assert_eq!(chunks.len(), 2);
            assert_eq!(bench.row().status, 503);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_upstream_is_given_up() {
        for reply in [
            then(stream(&[CREATED]), Step::Silent),
            then(stream(&[CREATED, DELTA]), Step::Silent),
        ] {
            let bench = Bench::new(pool(&["b"]), vec![reply]);
            match bench.ask().await {
                Ok(answer) => {
                    let last = answer.events.collect::<Vec<_>>().await.pop().unwrap();
                    assert!(last.unwrap_err().contains("120s"));
                }
                Err(error) => assert_eq!(error, PoolError::Failed("provider_unavailable".into())),
            }
            assert_eq!(bench.row().status, 503);
            assert_eq!(bench.lifecycle.active_count(), 0);
        }
        // Headers that never arrive end the same way.
        let bench = Bench::new(pool(&["b"]), Vec::new());
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("stream_open_timeout".into())
        );
        assert_eq!(bench.row().status, 504);
    }

    #[tokio::test]
    async fn a_stream_dropped_early_leaves_one_499_row() {
        // Before the first chunk is taken, and after it.
        for taken in [0, 1] {
            let bench = Bench::new(
                pool(&["b"]),
                vec![then(stream(&[CREATED, DELTA]), Step::Silent)],
            );
            let mut answer = bench.ask().await.unwrap();
            for _ in 0..taken {
                answer.events.next().await.unwrap().unwrap();
            }
            assert_eq!(bench.lifecycle.active_count(), 1);
            assert!(bench.usage.records().is_empty());
            drop(answer);
            let row = bench.row();
            assert_eq!(row.status, 499);
            assert_eq!(row.outcome.as_deref(), Some("client_disconnect"));
            assert_eq!(row.review_reason.as_deref(), Some("chat_fallback"));
            assert_eq!(bench.lifecycle.active_count(), 0);
        }
    }

    #[tokio::test]
    async fn an_answer_dropped_after_its_last_event_counts_as_answered() {
        let bench = Bench::new(
            pool(&["b"]),
            vec![then(stream(&[DELTA, COMPLETED]), Step::Silent)],
        );
        let mut answer = bench.ask().await.unwrap();
        answer.events.next().await.unwrap().unwrap();
        answer.events.next().await.unwrap().unwrap();
        drop(answer);
        let row = bench.row();
        assert_eq!((row.status, row.output_tokens), (200, 20));
    }

    #[tokio::test]
    async fn a_question_given_up_while_it_waits_leaves_one_499_row() {
        let bench = Bench::new(pool(&["b", "c"]), vec![refusal(429, usage_limit(None))]);
        // The first account refuses, the second never answers.
        tokio::select! {
            biased;
            _ = bench.ask() => panic!("nothing can answer"),
            _ = async {
                while bench.upstream.requests.lock().unwrap().len() < 2 {
                    tokio::task::yield_now().await;
                }
            } => {}
        }
        assert_eq!(bench.row().status, 499);
        assert_eq!(bench.lifecycle.active_count(), 0);
    }

    #[tokio::test]
    async fn the_request_counts_as_active_until_the_stream_is_gone() {
        let bench = Bench::new(pool(&["b"]), vec![stream(&[DELTA, COMPLETED])]);
        let mut answer = bench.ask().await.unwrap();
        assert_eq!(bench.lifecycle.active_count(), 1);
        while answer.events.next().await.is_some() {}
        drop(answer);
        assert_eq!(bench.lifecycle.active_count(), 0);
    }

    #[tokio::test]
    async fn a_draining_proxy_takes_no_question() {
        let bench = Bench::new(pool(&["b"]), vec![stream(&[COMPLETED])]);
        bench.lifecycle.begin_drain();
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("lifecycle_draining".into())
        );
        assert!(bench.upstream.requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stopping_the_proxy_ends_the_answer_and_keeps_one_row() {
        let bench = Bench::new(
            pool(&["b"]),
            vec![then(stream(&[CREATED, DELTA]), Step::Silent)],
        );
        let mut answer = bench.ask().await.unwrap();
        answer.events.next().await.unwrap().unwrap();
        bench.runtime.cancel_all_in_flight_for_stop();
        assert!(answer.events.next().await.is_none());
        drop(answer);
        assert_eq!(bench.row().outcome.as_deref(), Some("user_stopped_proxy"));

        // A question asked after the stop is refused before anything is sent.
        let requests = bench.upstream.requests.lock().unwrap().len();
        assert_eq!(
            error_of(bench.ask().await),
            PoolError::Failed("proxy_stopped".into())
        );
        assert_eq!(bench.upstream.requests.lock().unwrap().len(), requests);
        assert_eq!(bench.usage.records().len(), 2);
    }
}
