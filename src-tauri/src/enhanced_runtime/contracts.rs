//! Bridge-owned protocol dependencies, shared by routing and qualification.
use serde_json::{json, Value};

pub const CONTRACT_VERSION: u32 = 2;
pub const REQUIRED_METHODS: &[&str] = &[
    "initialize",
    "thread/start",
    "thread/read",
    "thread/resume",
    "thread/fork",
    "turn/start",
    "turn/steer",
    "turn/interrupt",
    "turn/completed",
    "item/started",
    "item/completed",
    "item/agentMessage/delta",
    "item/commandExecution/requestApproval",
    "item/fileChange/requestApproval",
    "item/tool/call",
    "model/list",
    "account/read",
    "config/read",
];

/// Explicit response dependencies: response types have no method discriminator.
/// `true` means the native core writes the response; approvals travel backwards.
pub const RESPONSES: &[(&str, &str, bool)] = &[
    ("initialize", "InitializeResponse", true),
    ("thread/start", "ThreadStartResponse", true),
    ("thread/read", "ThreadReadResponse", true),
    ("thread/resume", "ThreadResumeResponse", true),
    ("thread/fork", "ThreadForkResponse", true),
    ("thread/list", "ThreadListResponse", true),
    ("turn/start", "TurnStartResponse", true),
    ("turn/steer", "TurnSteerResponse", true),
    ("turn/interrupt", "TurnInterruptResponse", true),
    (
        "item/commandExecution/requestApproval",
        "CommandExecutionRequestApprovalResponse",
        false,
    ),
    (
        "item/fileChange/requestApproval",
        "FileChangeRequestApprovalResponse",
        false,
    ),
    ("item/tool/call", "DynamicToolCallResponse", false),
];

/// Responses the bridge rewrites before the pinned core reads them, with the
/// arm of Desktop's schema the rewrite always produces. Compatibility is
/// judged against that arm: the other arms never reach the core.
pub const NORMALIZED_RESPONSES: &[(&str, &str)] =
    &[("item/tool/call", "DynamicToolCallContentItems")];

/// Codex 0.178 lets a client answer `item/tool/call` with `errorMessage` or
/// `structuredContent` instead of `contentItems`. The pinned core predates
/// both and reads only `contentItems`: anything else it replaces with "dynamic
/// tool response was invalid", so the model never sees the real error. Rewrite
/// either form into the content-items reply that core does read.
pub fn legacy_dynamic_tool_reply(result: &mut Value) {
    let Some(object) = result.as_object_mut() else {
        return;
    };
    if object.contains_key("contentItems") {
        return;
    }
    let text = if let Some(message) = object.remove("errorMessage") {
        object.insert("success".into(), Value::Bool(false));
        match message {
            Value::String(message) => message,
            other => other.to_string(),
        }
    } else if let Some(structured) = object.remove("structuredContent") {
        structured.to_string()
    } else {
        return;
    };
    object.insert(
        "contentItems".into(),
        json!([{"type": "inputText", "text": text}]),
    );
}

pub fn is_remote_control(method: &str) -> bool {
    method.starts_with("remoteControl/")
}

pub fn is_global_official(method: &str) -> bool {
    matches!(method, "model/list" | "account/read" | "config/read")
}

/// Thread attachments are Desktop metadata that only the official core knows
/// about; the pinned Enhanced core rejects them as an unknown variant. They
/// never run a turn, so the thread's execution owner does not matter.
pub fn is_official_thread_metadata(method: &str) -> bool {
    method.starts_with("thread/attachment/") || method.starts_with("thread/attachmentOwner/")
}

/// These methods must never reach a runtime without a thread owner.
pub fn requires_thread(method: &str) -> bool {
    method.starts_with("turn/")
        || matches!(
            method,
            "thread/read"
                | "thread/resume"
                | "thread/fork"
                | "thread/unsubscribe"
                | "thread/rollback"
                | "thread/compact/start"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_message_reply_reaches_the_pinned_core_as_content_items() {
        let mut reply = json!({"success": false, "errorMessage": "browser is closed"});
        legacy_dynamic_tool_reply(&mut reply);
        assert_eq!(
            reply,
            json!({
                "success": false,
                "contentItems": [{"type": "inputText", "text": "browser is closed"}]
            })
        );
    }

    #[test]
    fn a_structured_reply_reaches_the_pinned_core_as_its_json_text() {
        let mut reply = json!({"success": true, "structuredContent": {"rows": 2}});
        legacy_dynamic_tool_reply(&mut reply);
        assert_eq!(reply["success"], true);
        assert_eq!(reply["contentItems"][0]["text"], r#"{"rows":2}"#);
        assert!(reply.get("structuredContent").is_none());
    }

    #[test]
    fn a_content_items_reply_is_left_alone() {
        let original = json!({"success": true, "contentItems": [], "errorMessage": "x"});
        let mut reply = original.clone();
        legacy_dynamic_tool_reply(&mut reply);
        assert_eq!(reply, original);
    }
}
