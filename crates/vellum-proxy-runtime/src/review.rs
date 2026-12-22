//! Recognizes Codex's approval reviews ("Guardian" requests).
//!
//! An approval review is routed like any other request, by the model it names.
//! It only has to be told apart where a rule for ordinary turns must not apply
//! to it.

use serde_json::Value;

/// The model id Codex uses for its approval reviews.
pub const AUTO_REVIEW_MODEL: &str = "codex-auto-review";

/// Codex Desktop may keep the thread model id for Guardian requests, so model
/// name alone is not sufficient. These instruction markers are the stable
/// approval-review contract used by Codex.
pub fn is_guardian_request(body: &Value) -> bool {
    if body.get("model").and_then(Value::as_str) == Some(AUTO_REVIEW_MODEL) {
        return true;
    }
    let instructions = match body.get("instructions") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(Value::as_str)
                    .or_else(|| part.as_str())
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    instructions.contains("You are judging one planned coding-agent action.")
        && instructions.contains("# User Authorization Scoring")
        && instructions.contains("# Outcome Policy")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guardian_request_is_detected_by_model_and_markers() {
        assert!(is_guardian_request(&json!({"model": AUTO_REVIEW_MODEL})));
        let markers = json!({
            "model": "thread-model",
            "instructions": [
                {"type": "text", "text": "You are judging one planned coding-agent action."},
                {"type": "text", "text": "# User Authorization Scoring"},
                {"type": "text", "text": "# Outcome Policy"}
            ]
        });
        assert!(is_guardian_request(&markers));
        assert!(!is_guardian_request(
            &json!({"model": "plain", "instructions": []})
        ));
    }
}
