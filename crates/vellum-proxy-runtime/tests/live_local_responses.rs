//! Live check against a local llama.cpp server, on the Responses wire and on
//! the Chat wire. Requires `VELLUM_LIVE_LOCAL_BASE` (for example
//! `http://127.0.0.1:8090/v1`) and optionally `VELLUM_LIVE_LOCAL_MODEL`;
//! skipped when unset so `cargo test` stays offline.
//!
//! It drives the whole runtime the way Codex does (streaming, then the next
//! request carrying back the items Codex recorded) and asserts only on
//! counts: whether the server's `reasoning_text` survives the round trip, and
//! how much of each prompt the server's cache served.

use std::sync::Arc;

use futures_util::StreamExt;
use serde_json::{json, Value};
use vellum_proxy_runtime::config::RuntimeCompactionPolicy;
use vellum_proxy_runtime::credentials::MemoryCredentialProvider;
use vellum_proxy_runtime::environment::ExecutionEnvironment;
use vellum_proxy_runtime::exec::{ProxyRuntime, RuntimeResponse};
use vellum_proxy_runtime::lifecycle::CountingRequestLifecycle;
use vellum_proxy_runtime::official_auth::UnconfiguredOfficialAuthProvider;
use vellum_proxy_runtime::request::{
    IncomingAuthContext, RequestMetadata, RuntimeEndpoint, RuntimeRequest,
};
use vellum_proxy_runtime::route::{
    ResolvedRoute, RouteCatalog, RuntimeAuthKind, RuntimeChatCapabilities,
    RuntimeCompactionCapabilities, RuntimeModelRoute, RuntimeProviderKind,
    RuntimeReasoningCapabilities, RuntimeReasoningEffortTransport, RuntimeToolCapabilities,
    RuntimeWireFormat,
};
use vellum_proxy_runtime::ReqwestTransport;

const CATALOG_ID: &str = "vlm-live-local";

fn live_base() -> Option<String> {
    std::env::var("VELLUM_LIVE_LOCAL_BASE")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
}

fn local_route(
    base_url: String,
    wire: RuntimeWireFormat,
    chat_capabilities: RuntimeChatCapabilities,
) -> RuntimeModelRoute {
    RuntimeModelRoute {
        route_id: "local".into(),
        catalog_id: CATALOG_ID.into(),
        name: "local".into(),
        base_url,
        provider_kind: RuntimeProviderKind::OpenAiCompatible,
        auth_kind: RuntimeAuthKind::None,
        wire,
        server_side_resume: false,
        streaming: true,
        reasoning: true,
        vision: false,
        upstream_model: std::env::var("VELLUM_LIVE_LOCAL_MODEL")
            .unwrap_or_else(|_| "qwen4-35b-a3b-uncensored-q6k".into()),
        context_window: Some(262_144),
        reasoning_capabilities: RuntimeReasoningCapabilities {
            supports_persisted_reasoning: false,
            preserves_reasoning_in_compaction: false,
            reasoning_efforts: Vec::new(),
            default_reasoning_effort: None,
            reasoning_effort_transport: match wire {
                RuntimeWireFormat::Responses => RuntimeReasoningEffortTransport::ResponsesObject,
                RuntimeWireFormat::Chat => RuntimeReasoningEffortTransport::ChatObject,
            },
        },
        compaction_capabilities: RuntimeCompactionCapabilities {
            supports_server_side_compaction: false,
            supports_standalone_compaction: true,
            compact_threshold_tokens: None,
        },
        compaction_policy: RuntimeCompactionPolicy::default(),
        tool_capabilities: RuntimeToolCapabilities { tool_calling: true },
        credential_id: None,
        insecure_http_policy: vellum_proxy_runtime::InsecureHttpPolicy::Deny,
        provider_profile: None,
        access_mode: None,
        chat_capabilities,
    }
}

struct LiveCatalog {
    route: RuntimeModelRoute,
}

impl RouteCatalog for LiveCatalog {
    fn active_models(&self) -> Vec<RuntimeModelRoute> {
        vec![self.route.clone()]
    }
    fn resolve_model(&self, catalog_id: &str) -> Option<ResolvedRoute> {
        (self.route.catalog_id == catalog_id).then(|| ResolvedRoute {
            route: self.route.clone(),
        })
    }
    fn resolve_review_model(&self, catalog_id: &str) -> Option<ResolvedRoute> {
        self.resolve_model(catalog_id)
    }
}

fn runtime(route: RuntimeModelRoute) -> ProxyRuntime {
    ProxyRuntime::new(
        Arc::new(LiveCatalog { route }),
        Arc::new(MemoryCredentialProvider::new()),
        Arc::new(UnconfiguredOfficialAuthProvider),
        Arc::new(CountingRequestLifecycle::new()),
        Arc::new(ReqwestTransport::new()),
    )
}

fn request(body: Value, id: &str) -> RuntimeRequest {
    RuntimeRequest {
        body,
        endpoint: RuntimeEndpoint::Responses,
        incoming_auth: IncomingAuthContext::default(),
        execution_environment: ExecutionEnvironment::posix_reference(),
        metadata: RequestMetadata {
            request_id: id.into(),
            ..Default::default()
        },
    }
}

/// What Codex keeps from one streamed response: the items it records from
/// `response.output_item.done`, and the usage on `response.completed`.
struct Turn {
    items: Vec<Value>,
    usage: Value,
    status: String,
}

async fn stream_turn(runtime: &ProxyRuntime, body: Value, id: &str) -> Turn {
    let stream = match runtime.execute(request(body, id), "live_local").await {
        Ok(RuntimeResponse::Sse(stream)) => stream,
        Ok(RuntimeResponse::Json(value)) => panic!(
            "expected a stream, got JSON with status {:?}",
            value.get("status")
        ),
        Ok(RuntimeResponse::Raw { status, .. }) => panic!("expected a stream, got HTTP {status}"),
        Err(error) => panic!("local request failed: {error}"),
    };
    let bytes = stream
        .map(|chunk| chunk.expect("stream chunk"))
        .collect::<Vec<_>>()
        .await
        .concat();
    let text = String::from_utf8(bytes).expect("utf-8 stream");
    let mut turn = Turn {
        items: Vec::new(),
        usage: Value::Null,
        status: String::new(),
    };
    for block in text.split("\n\n") {
        let Some(data) = block.lines().find_map(|line| line.strip_prefix("data: ")) else {
            continue;
        };
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("response.output_item.done") => turn.items.push(event["item"].clone()),
            Some("response.completed" | "response.incomplete" | "response.failed") => {
                turn.usage = event["response"]["usage"].clone();
                turn.status = event["response"]["status"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
            }
            _ => {}
        }
    }
    turn
}

fn input_tokens(turn: &Turn) -> u64 {
    turn.usage["input_tokens"].as_u64().unwrap_or(0)
}

fn cached_tokens(turn: &Turn) -> u64 {
    turn.usage
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

fn notice() -> Value {
    json!({"type": "message", "role": "developer", "content": [
        {"type": "input_text", "text": "<command_sessions>running 4242</command_sessions>"}
    ]})
}

/// `run` opens the instructions so no prompt matches one a server kept in
/// its RAM prompt cache from an earlier run, which would hide a miss.
fn body(run: &str, input: Vec<Value>) -> Value {
    json!({
        "model": CATALOG_ID,
        "instructions": format!(
            "Session {run}. You are a coding agent. Use the shell_command tool to run commands."
        ),
        "input": input,
        "tools": [{
            "type": "function",
            "name": "shell_command",
            "description": "Run a shell command and return its output.",
            "parameters": {
                "type": "object",
                "properties": {"command": {"type": "string"}},
                "required": ["command"]
            }
        }],
        "tool_choice": "auto",
        "parallel_tool_calls": false,
        "reasoning": {"effort": "medium"},
        "store": false,
        "stream": true,
        "max_output_tokens": 4096,
        "prompt_cache_key": "live-local-responses"
    })
}

#[tokio::test]
async fn live_local_responses_reasoning_round_trip_and_prefix_cache() {
    let Some(base) = live_base() else {
        eprintln!("skip live local: VELLUM_LIVE_LOCAL_BASE is unset");
        return;
    };
    round_trip(
        "responses",
        runtime(local_route(
            base,
            RuntimeWireFormat::Responses,
            RuntimeChatCapabilities::default(),
        )),
    )
    .await;
}

#[tokio::test]
async fn live_local_chat_reasoning_round_trip_and_prefix_cache() {
    let Some(base) = live_base() else {
        eprintln!("skip live local: VELLUM_LIVE_LOCAL_BASE is unset");
        return;
    };
    round_trip(
        "chat",
        runtime(local_route(
            base,
            RuntimeWireFormat::Chat,
            RuntimeChatCapabilities::tool_call_bound_reasoning(),
        )),
    )
    .await;
}

async fn round_trip(wire: &str, runtime: ProxyRuntime) {
    let run = format!(
        "{wire}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );

    // About 12K tokens of inert context, so a cache miss is measurable.
    let inventory = (1..=800)
        .map(|n| {
            format!(
                "Inventory record {n:04}: crate alpha-{n:04} holds {} parts in bay {}.",
                n % 97,
                n % 13
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let opening = vec![
        json!({"type": "message", "role": "developer", "content": [
            {"type": "input_text", "text": "<permissions instructions>Commands run in a sandbox.</permissions instructions>"}
        ]}),
        json!({"type": "message", "role": "user", "content": [
            {"type": "input_text", "text": format!(
                "Reference data:\n{inventory}\n\nRun `echo vellum-live` with the shell_command tool. Do not answer in text first."
            )}
        ]}),
    ];

    let first = stream_turn(&runtime, body(&run, opening.clone()), "live_local_1").await;
    let reasoning = first
        .items
        .iter()
        .filter(|item| item["type"] == "reasoning")
        .collect::<Vec<_>>();
    let call = first
        .items
        .iter()
        .find(|item| item["type"] == "function_call")
        .expect("the model must call the tool");
    // The Responses wire hands back the server's own `reasoning_text`; the
    // Chat adapter builds the item from `reasoning_content` as a summary.
    let reasoning_chars = reasoning
        .iter()
        .filter_map(|item| {
            item.pointer("/content/0/text")
                .or_else(|| item.pointer("/summary/0/text"))
                .and_then(Value::as_str)
        })
        .map(|text| text.chars().count())
        .sum::<usize>();
    let summarized = reasoning.iter().all(|item| {
        item.pointer("/summary/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.trim().is_empty())
    });
    eprintln!(
        "{wire} turn 1: status={} input={} cached={} reasoning_items={} reasoning_chars={} summarized={}",
        first.status,
        input_tokens(&first),
        cached_tokens(&first),
        reasoning.len(),
        reasoning_chars,
        summarized
    );
    assert!(
        !reasoning.is_empty(),
        "the model produced no reasoning item"
    );
    assert!(reasoning_chars > 0, "reasoning_text did not reach Codex");
    assert!(summarized, "reasoning_text was not folded into the summary");

    let output = json!({
        "type": "function_call_output",
        "call_id": call["call_id"].clone(),
        "output": "vellum-live\n"
    });
    let continued = |with_reasoning: bool, notice_at_start: bool| {
        let mut input = Vec::new();
        if notice_at_start {
            input.push(notice());
        }
        input.extend(opening.iter().cloned());
        input.extend(
            first
                .items
                .iter()
                .filter(|item| with_reasoning || item["type"] != "reasoning")
                .cloned(),
        );
        input.push(output.clone());
        if !notice_at_start {
            input.push(notice());
        }
        body(&run, input)
    };

    // What Codex sends next: the recorded items, the tool result, and the
    // `<command_sessions>` notice it adds after the step.
    let second = stream_turn(&runtime, continued(true, false), "live_local_2").await;
    eprintln!(
        "{wire} turn 2 (notice in place): status={} input={} cached={}",
        second.status,
        input_tokens(&second),
        cached_tokens(&second)
    );

    // Same turn without the reasoning items: the token difference is the
    // thinking the template rendered back.
    let bare = stream_turn(&runtime, continued(false, false), "live_local_3").await;
    eprintln!(
        "{wire} turn 2 without reasoning: status={} input={} cached={}",
        bare.status,
        input_tokens(&bare),
        cached_tokens(&bare)
    );

    // The notice as an opening developer item folds into `instructions`,
    // which is what every mid-turn notice used to do.
    let hoisted = stream_turn(&runtime, continued(true, true), "live_local_4").await;
    eprintln!(
        "{wire} turn 2 (notice hoisted, old behaviour): status={} input={} cached={}",
        hoisted.status,
        input_tokens(&hoisted),
        cached_tokens(&hoisted)
    );

    assert_eq!(second.status, "completed");
    assert!(
        cached_tokens(&second) * 10 >= input_tokens(&first) * 9,
        "the in-place notice should leave the earlier prompt cached"
    );
    assert!(
        input_tokens(&second) > input_tokens(&bare),
        "the replayed reasoning should be rendered into the prompt"
    );
    assert!(
        cached_tokens(&hoisted) * 2 < input_tokens(&first),
        "the hoisted control should miss the cache"
    );
}
