//! How the bridge classifies App Server methods for routing.

pub fn is_remote_control(method: &str) -> bool {
    method.starts_with("remoteControl/")
}

/// Thread attachments are Desktop metadata. They never run a turn, so the
/// request does not need a thread the bridge already bound.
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
