//! Reads Desktop's `POST /backend-api/f/conversation` body.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendAction {
    /// A new question (also an edited one).
    Next,
    /// Another answer to an existing question.
    Variant,
}

/// A send the fallback can answer. Anything else (Work chats, projects, custom
/// GPTs, temporary chats, new chats, steering) does not parse into one.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatSend {
    pub action: SendAction,
    pub conversation_id: String,
    /// For [`SendAction::Variant`], the question to answer again.
    pub parent_message_id: String,
    /// The request's messages as sent, hidden system ones included. Empty for
    /// a plain variant.
    pub messages: Vec<Value>,
    pub model: String,
    pub thinking_effort: Option<String>,
    /// The client reads delta encoding v1 (`supported_encodings`).
    pub delta_encoding: bool,
}

impl ChatSend {
    pub fn parse(body: &Value) -> Option<Self> {
        if !is_ordinary_chat(body) {
            return None;
        }
        let action = match body["action"].as_str()? {
            "next" => SendAction::Next,
            "variant" => SendAction::Variant,
            _ => return None,
        };
        let messages = match &body["messages"] {
            Value::Null => Vec::new(),
            Value::Array(messages) => messages.clone(),
            _ => return None,
        };
        let send = Self {
            action,
            conversation_id: text(body, "conversation_id")?,
            // Desktop's special edits name no parent. They rest on the
            // server's own history revision, so only the server can take them.
            parent_message_id: text(body, "parent_message_id")?,
            messages,
            model: text(body, "model").unwrap_or_else(|| "auto".into()),
            thinking_effort: text(body, "thinking_effort"),
            delta_encoding: body["supported_encodings"]
                .as_array()
                .is_some_and(|encodings| encodings.iter().any(|encoding| encoding == "v1")),
        };
        // Without a question there is nothing to answer, and without its id
        // nothing to store it under.
        let answerable = action == SendAction::Variant
            || send
                .question()
                .is_some_and(|question| text(question, "id").is_some());
        answerable.then_some(send)
    }

    /// The question: the last message a user wrote. `None` for a variant.
    pub fn question(&self) -> Option<&Value> {
        if self.action == SendAction::Variant {
            return None;
        }
        // Hidden instructions can follow the question.
        self.messages.iter().rev().find(|message| {
            message["author"]["role"] == "user"
                && message["metadata"]["is_visually_hidden_from_conversation"] != true
        })
    }

    /// The id of the question to answer, new or not.
    pub fn question_id(&self) -> &str {
        self.question()
            .and_then(|question| question["id"].as_str())
            .unwrap_or(&self.parent_message_id)
    }

    /// What the user wants to be different about another answer. Desktop sends
    /// it as a hidden message.
    pub fn feedback(&self) -> Option<&Value> {
        self.messages.iter().find(|message| {
            message["author"]["role"] == "user"
                && message["metadata"]["is_contextual_retry_user_message"] == true
        })
    }
}

fn is_ordinary_chat(body: &Value) -> bool {
    let mode = &body["conversation_mode"];
    body["conversation_origin"].is_null()
        && body["gizmo_id"].is_null()
        && (mode.is_null() || mode["kind"] == "primary_assistant" && mode["gizmo_id"].is_null())
        && body["history_and_training_disabled"] != true
}

fn text(object: &Value, key: &str) -> Option<String> {
    object[key]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user_message(id: &str, words: &str) -> Value {
        json!({
            "id": id,
            "author": {"role": "user", "name": null, "metadata": {}},
            "content": {"content_type": "text", "parts": [words]},
            "metadata": {}
        })
    }

    fn hidden(mut message: Value, role: &str) -> Value {
        message["author"]["role"] = role.into();
        message["metadata"] = json!({"is_visually_hidden_from_conversation": true});
        message
    }

    fn plain_send() -> Value {
        json!({
            "action": "next",
            "messages": [user_message("question-1", "What is a tide?")],
            "conversation_id": "conversation-1",
            "parent_message_id": "answer-0",
            "model": "gpt-6-2-thinking",
            "thinking_effort": "extended",
            "supported_encodings": ["v1"],
            "client_prepare_state": "success"
        })
    }

    fn with(key: &str, value: Value) -> Value {
        let mut body = plain_send();
        body[key] = value;
        body
    }

    fn without(key: &str) -> Value {
        let mut body = plain_send();
        body.as_object_mut().unwrap().remove(key);
        body
    }

    #[test]
    fn a_question_in_an_existing_chat_is_read_completely() {
        assert_eq!(
            ChatSend::parse(&plain_send()),
            Some(ChatSend {
                action: SendAction::Next,
                conversation_id: "conversation-1".into(),
                parent_message_id: "answer-0".into(),
                messages: vec![user_message("question-1", "What is a tide?")],
                model: "gpt-6-2-thinking".into(),
                thinking_effort: Some("extended".into()),
                delta_encoding: true,
            })
        );
    }

    #[test]
    fn fields_desktop_leaves_out_have_plain_defaults() {
        let mut body = plain_send();
        for key in ["model", "thinking_effort", "supported_encodings"] {
            body.as_object_mut().unwrap().remove(key);
        }
        let send = ChatSend::parse(&body).unwrap();
        assert_eq!(send.model, "auto");
        assert_eq!(send.thinking_effort, None);
        assert!(!send.delta_encoding);

        let other_encoding = with("supported_encodings", json!(["v2"]));
        assert!(!ChatSend::parse(&other_encoding).unwrap().delta_encoding);
    }

    #[test]
    fn chats_marked_ordinary_or_unmarked_are_eligible() {
        for body in [
            with("conversation_origin", Value::Null),
            with("gizmo_id", Value::Null),
            with("conversation_mode", Value::Null),
            with("conversation_mode", json!({"kind": "primary_assistant"})),
            with(
                "conversation_mode",
                json!({"kind": "primary_assistant", "gizmo_id": null}),
            ),
            with("history_and_training_disabled", json!(false)),
            with("history_and_training_disabled", Value::Null),
        ] {
            assert!(ChatSend::parse(&body).is_some(), "{body}");
        }
    }

    #[test]
    fn other_kinds_of_chat_are_left_to_the_server() {
        for body in [
            without("conversation_id"),
            with("conversation_id", Value::Null),
            with("conversation_id", json!("")),
            with("conversation_origin", json!("tpp")),
            with("conversation_origin", json!("flora")),
            with("gizmo_id", json!("g-p-1")),
            with(
                "conversation_mode",
                json!({"kind": "gizmo_interaction", "gizmo_id": "g-1"}),
            ),
            with(
                "conversation_mode",
                json!({"kind": "primary_assistant", "gizmo_id": "g-1"}),
            ),
            with("conversation_mode", json!({})),
            with("history_and_training_disabled", json!(true)),
            with("action", json!("continue")),
            with("action", Value::Null),
            without("action"),
            json!([]),
            json!("next"),
            Value::Null,
        ] {
            assert_eq!(ChatSend::parse(&body), None, "{body}");
        }
    }

    #[test]
    fn edits_that_need_the_servers_history_are_left_to_it() {
        let mut body = without("parent_message_id");
        body["edit"] = json!({
            "mode": "replace_latest", "prompt_id": "question-0", "history_revision": "7"
        });
        assert_eq!(ChatSend::parse(&body), None);
    }

    #[test]
    fn a_new_question_without_anything_to_answer_is_not_taken() {
        let mut without_id = user_message("question-1", "Who am I?");
        without_id.as_object_mut().unwrap().remove("id");
        for messages in [
            json!([]),
            Value::Null,
            json!("not a list"),
            json!([hidden(user_message("note-1", "context"), "user")]),
            json!([hidden(user_message("note-1", "context"), "system")]),
            json!([user_message("", "Who am I?")]),
            json!([without_id]),
        ] {
            let body = with("messages", messages);
            assert_eq!(ChatSend::parse(&body), None, "{body}");
        }
    }

    #[test]
    fn the_question_is_the_last_visible_user_message() {
        let messages = json!([
            user_message("question-1", "first"),
            user_message("question-2", "second"),
            hidden(user_message("note-1", "context"), "user"),
            hidden(user_message("note-2", "instructions"), "system"),
        ]);
        let send = ChatSend::parse(&with("messages", messages)).unwrap();
        assert_eq!(send.question().unwrap()["id"], "question-2");
        assert_eq!(send.messages.len(), 4);
    }

    #[test]
    fn a_question_with_images_keeps_its_attachments() {
        let mut message = user_message("question-1", "");
        message["content"] = json!({"content_type": "multimodal_text", "parts": [
            {"content_type": "image_asset_pointer", "asset_pointer": "sediment://file_1"},
            "What is this?"
        ]});
        message["metadata"] = json!({"attachments": [{"id": "file_1", "name": "a.png"}]});
        let send = ChatSend::parse(&with("messages", json!([message]))).unwrap();
        assert_eq!(send.question(), Some(&message));
    }

    #[test]
    fn a_variant_names_the_question_and_has_none_of_its_own() {
        let feedback = hidden(user_message("feedback-1", "Shorter, please."), "user");
        let visible = user_message("feedback-1", "Shorter, please.");
        for messages in [json!([]), Value::Null, json!([feedback]), json!([visible])] {
            let mut body = with("messages", messages.clone());
            body["action"] = "variant".into();
            body["parent_message_id"] = "question-1".into();
            let send = ChatSend::parse(&body).unwrap();
            assert_eq!(send.action, SendAction::Variant);
            assert_eq!(send.parent_message_id, "question-1");
            assert_eq!(send.question(), None);
            assert_eq!(send.messages.len(), messages.as_array().map_or(0, Vec::len));
        }
    }
}
