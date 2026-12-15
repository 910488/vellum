//! Explicit limit on a third-party model repeating one tool call.
//!
//! A small model can fall into copying its own last step: it issues a tool
//! call, gets a result, and issues the byte-identical call again, round after
//! round, until the context window fills. qwen4-35b ran one PowerShell check
//! 593 times in a row this way, each round about four seconds apart and each
//! result identical to the one before.
//!
//! The limit is a plain count over the request Codex already sent. When the
//! current turn ends with `limit` completed calls that are identical in tool,
//! arguments and result, Vellum fails the request with a visible error instead
//! of asking the model for another step. Nothing is injected into the
//! conversation, no tool is withheld, and the next user message starts a fresh
//! count, so the user decides what happens next.

use std::collections::HashMap;

use serde_json::Value;

use crate::compaction::{is_tool_call, is_tool_output};
use crate::error::RuntimeError;
use crate::trajectory::canonicalize_json_for_fingerprint;

/// Identical consecutive tool calls a third-party turn may make before Vellum
/// stops it. Measured on this machine's rollouts: every third-party run that
/// reached ten went on to at least thirteen, and most to fifty or more.
pub const DEFAULT_IDENTICAL_TOOL_CALL_LIMIT: usize = 10;

/// Tools whose purpose is to wait on something already running. Polling one
/// with the same arguments and getting "still running" back is the intended
/// use, so these neither count toward a run nor continue one.
const WAIT_TOOLS: &[&str] = &["write_stdin", "wait", "wait_agent"];

/// The trailing run of identical tool exchanges in the current turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdenticalToolRun {
    pub tool_name: String,
    pub count: usize,
}

/// Count how many completed tool exchanges at the end of the current turn are
/// identical to the last one. The turn starts after the last user message, so
/// a user's reply always resets the count. Returns `None` when the request
/// does not end on a tool result.
pub fn trailing_identical_tool_run(items: &[Value]) -> Option<IdenticalToolRun> {
    let turn_start = items
        .iter()
        .rposition(is_user_message)
        .map_or(0, |index| index + 1);
    let turn = &items[turn_start..];
    if !turn.last().is_some_and(is_tool_output) {
        return None;
    }
    let exchanges = pair_exchanges(turn);
    let last = exchanges.last()?;
    let tool_name = tool_name(&turn[last.call]);
    if !last.counts(turn) {
        return None;
    }
    let key = exchange_key(turn, last);
    let count = exchanges
        .iter()
        .rev()
        .take_while(|exchange| exchange.counts(turn) && exchange_key(turn, exchange) == key)
        .count();
    Some(IdenticalToolRun {
        tool_name: tool_name.to_string(),
        count,
    })
}

/// Fail the request when the current turn already made `limit` identical
/// calls. A limit of zero disables the check.
pub fn enforce_identical_tool_call_limit(
    items: &[Value],
    limit: usize,
) -> Result<(), RuntimeError> {
    if limit == 0 {
        return Ok(());
    }
    match trailing_identical_tool_run(items) {
        Some(run) if run.count >= limit => Err(RuntimeError::ToolRepetitionLimit(format!(
            "the model called `{}` {} times in a row with the same arguments and got the same \
             result each time, so Vellum stopped this turn instead of asking it for another \
             identical call (limit: {limit}). Send a message to continue or to change course.",
            run.tool_name, run.count
        ))),
        _ => Ok(()),
    }
}

fn is_user_message(item: &Value) -> bool {
    item.get("role").and_then(Value::as_str) == Some("user")
}

fn tool_name(item: &Value) -> &str {
    item.get("name").and_then(Value::as_str).unwrap_or("tool")
}

fn call_id(item: &Value) -> Option<&str> {
    item.get("call_id").and_then(Value::as_str)
}

/// One call occurrence and the outputs that answered it.
struct Exchange {
    call: usize,
    outputs: Vec<usize>,
}

impl Exchange {
    /// Completed, and not a tool whose job is to wait.
    fn counts(&self, items: &[Value]) -> bool {
        !self.outputs.is_empty() && !WAIT_TOOLS.contains(&tool_name(&items[self.call]))
    }
}

/// Pair calls with their outputs in one pass, in call order. An output goes
/// to the latest earlier call occurrence with its `call_id`, so parallel calls
/// and a reused id both pair correctly; an output with no id goes to the call
/// right before it when that call has no id either.
fn pair_exchanges(items: &[Value]) -> Vec<Exchange> {
    let mut exchanges: Vec<Exchange> = Vec::new();
    let mut open: HashMap<&str, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if is_tool_call(item) {
            if let Some(id) = call_id(item) {
                open.insert(id, exchanges.len());
            }
            exchanges.push(Exchange {
                call: index,
                outputs: Vec::new(),
            });
        } else if is_tool_output(item) {
            let slot = match call_id(item) {
                Some(id) => open.get(id).copied(),
                None => exchanges
                    .len()
                    .checked_sub(1)
                    .filter(|&last| call_id(&items[exchanges[last].call]).is_none()),
            };
            if let Some(slot) = slot {
                exchanges[slot].outputs.push(index);
            }
        }
    }
    exchanges
}

/// Fields that say what a call asked for. Everything else on the item (ids,
/// status, the per-item metadata Codex attaches) differs between two runs of
/// the same call and is left out.
const CALL_FIELDS: &[&str] = &["type", "namespace", "name", "arguments", "input", "action"];

/// Fields that say what a call returned.
const OUTPUT_FIELDS: &[&str] = &["type", "output", "content", "success"];

/// Identity of one exchange: what was called with which arguments, and what
/// came back, without the per-run timing Codex stamps on exec results.
fn exchange_key(items: &[Value], exchange: &Exchange) -> String {
    let mut call = pick(&items[exchange.call], CALL_FIELDS);
    if let Some(arguments) = call.get_mut("arguments") {
        if let Some(parsed) = arguments
            .as_str()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        {
            *arguments = parsed;
        }
    }
    let outputs: Vec<Value> = exchange
        .outputs
        .iter()
        .map(|&index| {
            let mut output = pick(&items[index], OUTPUT_FIELDS);
            strip_volatile_strings(&mut output);
            output
        })
        .collect();
    let key = Value::Array(vec![call, Value::Array(outputs)]);
    canonicalize_json_for_fingerprint(&key).to_string()
}

fn pick(item: &Value, fields: &[&str]) -> Value {
    let mut picked = serde_json::Map::new();
    for field in fields {
        if let Some(value) = item.get(*field) {
            picked.insert((*field).to_string(), value.clone());
        }
    }
    Value::Object(picked)
}

fn strip_volatile_strings(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some(stable) = stable_tool_text(text) {
                *text = stable;
            }
        }
        Value::Array(values) => values.iter_mut().for_each(strip_volatile_strings),
        Value::Object(object) => object.values_mut().for_each(strip_volatile_strings),
        _ => {}
    }
}

/// Codex stamps every exec result with a fresh chunk id and wall time:
///
/// ```text
/// Chunk ID: 4f1c2a
/// Wall time: 0.2852 seconds
/// Process exited with code 0
/// Original token count: 39
/// Output:
/// ...
/// ```
///
/// Older shell results are JSON with `metadata.duration_seconds`. Both change
/// on every run of the same command, so they are dropped before comparing.
/// The exit code and the output itself stay part of the identity.
fn stable_tool_text(text: &str) -> Option<String> {
    if let Some(header_end) = text.find("\nOutput:") {
        let (header, body) = text.split_at(header_end);
        let volatile =
            |line: &&str| line.starts_with("Chunk ID:") || line.starts_with("Wall time:");
        if header.lines().any(|line| volatile(&line)) {
            let kept: Vec<&str> = header.lines().filter(|line| !volatile(line)).collect();
            return Some(format!("{}{body}", kept.join("\n")));
        }
        return None;
    }
    if text.starts_with('{') {
        let mut parsed = serde_json::from_str::<Value>(text).ok()?;
        let metadata = parsed.get_mut("metadata")?.as_object_mut()?;
        metadata.remove("duration_seconds")?;
        return Some(parsed.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Codex attaches per-item metadata that differs on every item, the way
    /// a real rollout carries it.
    fn exec_call(id: &str, cmd: &str) -> Value {
        json!({
            "type": "function_call",
            "id": format!("fc_{id}"),
            "call_id": id,
            "status": "completed",
            "name": "exec_command",
            "arguments": json!({"cmd": cmd, "shell": "powershell"}).to_string(),
            "internal_chat_message_metadata_passthrough": {"turn_id": "turn-1"},
        })
    }

    fn exec_output(id: &str, chunk: &str, wall: &str, exit: i32, body: &str) -> Value {
        json!({
            "type": "function_call_output",
            "id": format!("fco_{id}"),
            "call_id": id,
            "internal_chat_message_metadata_passthrough": {"create_time": chunk, "turn_id": "turn-1"},
            "output": format!(
                "Chunk ID: {chunk}\nWall time: {wall} seconds\nProcess exited with code {exit}\n\
                 Original token count: 12\nOutput:\n{body}"
            ),
        })
    }

    fn user(text: &str) -> Value {
        json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]})
    }

    /// A turn that ran `cmd` `times` times, each with a fresh chunk id and
    /// wall time but the same exit code and output.
    fn repeated(cmd: &str, times: usize) -> Vec<Value> {
        let mut items = vec![user("check the build")];
        for n in 0..times {
            let id = format!("call_{n}");
            items.push(exec_call(&id, cmd));
            items.push(exec_output(
                &id,
                &format!("{n:06x}"),
                &format!("0.{:04}", 2800 + n),
                0,
                "nothing changed",
            ));
        }
        items
    }

    #[test]
    fn identical_calls_with_fresh_exec_timing_count_as_one_run() {
        let run = trailing_identical_tool_run(&repeated("Get-Status", 7)).unwrap();
        assert_eq!(run.tool_name, "exec_command");
        assert_eq!(run.count, 7);
    }

    #[test]
    fn the_limit_stops_the_turn_with_a_visible_category_and_message() {
        let items = repeated("Get-Status", 10);
        assert!(enforce_identical_tool_call_limit(&items[..items.len() - 2], 10).is_ok());
        let error = enforce_identical_tool_call_limit(&items, 10).unwrap_err();
        assert_eq!(error.category(), "tool_repetition_limit");
        let message = error.to_string();
        assert!(message.contains("`exec_command` 10 times"), "{message}");
        assert!(message.contains("limit: 10"), "{message}");
        // Codex retries a failed response unless the code says the input
        // itself is the problem; resending this request would hit the limit
        // again, so it must be the non-retryable code.
        assert_eq!(
            error.to_response_failed_event()["response"]["error"]["code"],
            "invalid_prompt"
        );
    }

    #[test]
    fn zero_disables_the_limit() {
        assert!(enforce_identical_tool_call_limit(&repeated("Get-Status", 50), 0).is_ok());
    }

    #[test]
    fn a_changed_result_is_progress_and_restarts_the_count() {
        let mut items = repeated("Get-Status", 6);
        items.push(exec_call("call_new", "Get-Status"));
        items.push(exec_output(
            "call_new",
            "abcdef",
            "0.3",
            0,
            "build finished",
        ));
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 1);
    }

    #[test]
    fn a_changed_exit_code_is_progress() {
        let mut items = repeated("Get-Status", 6);
        items.push(exec_call("call_new", "Get-Status"));
        items.push(exec_output(
            "call_new",
            "abcdef",
            "0.3",
            1,
            "nothing changed",
        ));
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 1);
    }

    #[test]
    fn changed_arguments_restart_the_count() {
        let mut items = repeated("Get-Status", 6);
        items.push(exec_call("call_new", "Get-Status -Verbose"));
        items.push(exec_output(
            "call_new",
            "abcdef",
            "0.3",
            0,
            "nothing changed",
        ));
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 1);
    }

    #[test]
    fn argument_key_order_does_not_hide_a_repeat() {
        let mut items = repeated("Get-Status", 3);
        items.push(json!({
            "type": "function_call", "call_id": "call_reordered", "name": "exec_command",
            "arguments": "{\"shell\":\"powershell\",\"cmd\":\"Get-Status\"}",
        }));
        items.push(exec_output(
            "call_reordered",
            "abcdef",
            "0.3",
            0,
            "nothing changed",
        ));
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 4);
    }

    #[test]
    fn a_user_message_starts_a_new_count() {
        let mut items = repeated("Get-Status", 12);
        items.push(user("keep going"));
        assert_eq!(trailing_identical_tool_run(&items), None);
        items.push(exec_call("call_after", "Get-Status"));
        items.push(exec_output(
            "call_after",
            "abcdef",
            "0.3",
            0,
            "nothing changed",
        ));
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 1);
        assert!(enforce_identical_tool_call_limit(&items, 10).is_ok());
    }

    #[test]
    fn a_request_that_does_not_end_on_a_tool_result_is_not_counted() {
        let mut items = repeated("Get-Status", 12);
        items.push(json!({
            "type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "done"}],
        }));
        assert_eq!(trailing_identical_tool_run(&items), None);
    }

    #[test]
    fn waiting_on_a_running_session_is_never_counted() {
        let mut items = vec![user("run the tests")];
        for n in 0..20 {
            let id = format!("poll_{n}");
            items.push(json!({
                "type": "function_call", "call_id": id, "name": "write_stdin",
                "arguments": "{\"session_id\":7,\"chars\":\"\",\"yield_time_ms\":30000}",
            }));
            items.push(exec_output(&id, &format!("{n:06x}"), "30.0", 0, ""));
        }
        assert_eq!(trailing_identical_tool_run(&items), None);
        assert!(enforce_identical_tool_call_limit(&items, 10).is_ok());
    }

    #[test]
    fn a_wait_between_identical_calls_ends_the_run() {
        let mut items = repeated("Get-Status", 5);
        items.push(json!({
            "type": "function_call", "call_id": "poll", "name": "write_stdin",
            "arguments": "{\"session_id\":7,\"chars\":\"\"}",
        }));
        items.push(exec_output("poll", "abcdef", "5.0", 0, ""));
        for n in 0..3 {
            let id = format!("again_{n}");
            items.push(exec_call(&id, "Get-Status"));
            items.push(exec_output(
                &id,
                &format!("{n:06x}"),
                "0.3",
                0,
                "nothing changed",
            ));
        }
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 3);
    }

    #[test]
    fn identical_parallel_calls_in_one_response_count_individually() {
        let mut items = vec![user("check")];
        for n in 0..3 {
            items.push(exec_call(&format!("p{n}"), "Get-Status"));
        }
        for n in 0..3 {
            items.push(exec_output(
                &format!("p{n}"),
                &format!("{n:06x}"),
                "0.3",
                0,
                "same",
            ));
        }
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 3);
    }

    #[test]
    fn different_freeform_patches_are_different_calls() {
        let mut items = vec![user("edit")];
        for n in 0..12 {
            let id = format!("patch_{n}");
            items.push(json!({
                "type": "custom_tool_call", "call_id": id, "name": "apply_patch",
                "input": format!("*** Begin Patch\n*** Update File: a.rs\n+line {n}\n*** End Patch"),
            }));
            items.push(json!({
                "type": "custom_tool_call_output", "call_id": id,
                "output": "Success. Updated the following files:\nM a.rs",
            }));
        }
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 1);
    }

    #[test]
    fn legacy_shell_duration_is_ignored_but_its_exit_code_is_not() {
        let output = |id: &str, seconds: f64, exit: i32| {
            json!({
                "type": "function_call_output", "call_id": id,
                "output": json!({
                    "output": "same",
                    "metadata": {"exit_code": exit, "duration_seconds": seconds},
                }).to_string(),
            })
        };
        let mut items = vec![user("check")];
        for (n, seconds) in [0.1, 0.4, 0.2].into_iter().enumerate() {
            let id = format!("s{n}");
            items.push(json!({
                "type": "function_call", "call_id": id, "name": "shell",
                "arguments": "{\"command\":[\"git\",\"status\"]}",
            }));
            items.push(output(&id, seconds, 0));
        }
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 3);
        items.push(json!({
            "type": "function_call", "call_id": "s_fail", "name": "shell",
            "arguments": "{\"command\":[\"git\",\"status\"]}",
        }));
        items.push(output("s_fail", 0.1, 128));
        assert_eq!(trailing_identical_tool_run(&items).unwrap().count, 1);
    }

    #[test]
    fn output_text_that_merely_mentions_wall_time_is_compared_verbatim() {
        assert_eq!(stable_tool_text("Wall time: 3s\nresult"), None);
        assert_eq!(stable_tool_text("plain text"), None);
        assert_eq!(
            stable_tool_text(
                "Chunk ID: a\nWall time: 1 seconds\nProcess exited with code 0\nOutput:\nx"
            )
            .as_deref(),
            Some("Process exited with code 0\nOutput:\nx")
        );
    }
}
