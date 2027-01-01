//! Tells what one message of an MCP client is: a request, a notification, a
//! response, a batch or none of these.
//!
//! The thread that reads the input and the loop that answers both use it, so
//! they always agree about a line.

use serde_json::Value;

use crate::mcp::JsonRpcRequest;

/// The one JSON-RPC version of MCP.
pub(crate) const JSON_RPC_VERSION: &str = "2.0";

#[derive(Debug, PartialEq)]
pub(crate) enum Message {
    Request {
        id: Value,
        method: String,
        params: Option<Value>,
    },
    Notification {
        method: String,
        params: Option<Value>,
    },
    /// A result or an error for a request of the server.
    Response(Value),
    /// The entries of a JSON array.
    Batch(Vec<Value>),
    /// JSON that is none of the above, with its id when that is usable.
    Invalid {
        id: Option<Value>,
    },
    NotJson,
}

/// True for an id a request can have.
fn is_id(id: &Value) -> bool {
    id.is_string() || id.is_number()
}

impl Message {
    /// The message in one line of input.
    pub(crate) fn read(line: &str) -> Self {
        match serde_json::from_str(line.trim()) {
            Ok(value) => Self::of(value),
            // No value holds half a character. A field purple does not read
            // can have one, and then the rest of the line still counts.
            Err(_) => match JsonRpcRequest::from_line(line) {
                Some(request) if request.jsonrpc == JSON_RPC_VERSION => {
                    Self::from_parts(request.id, request.method, request.params)
                }
                _ => Self::NotJson,
            },
        }
    }

    /// The message a JSON value stands for.
    pub(crate) fn of(value: Value) -> Self {
        let mut fields = match value {
            Value::Object(fields) => fields,
            Value::Array(entries) => return Self::Batch(entries),
            _ => return Self::Invalid { id: None },
        };
        let answers = fields.contains_key("result") || fields.contains_key("error");
        if answers && !fields.contains_key("method") {
            return Self::Response(Value::Object(fields));
        }
        let id = fields.remove("id");
        let versioned = fields.get("jsonrpc").and_then(Value::as_str) == Some(JSON_RPC_VERSION);
        match fields.remove("method") {
            Some(Value::String(method)) if versioned => {
                let params = fields.remove("params").filter(|params| !params.is_null());
                Self::from_parts(id, method, params)
            }
            _ => Self::invalid(id),
        }
    }

    /// Null counts as no id, so a cancel that carries one still stops its
    /// call.
    fn from_parts(id: Option<Value>, method: String, params: Option<Value>) -> Self {
        match id {
            None | Some(Value::Null) => Self::Notification { method, params },
            Some(id) if is_id(&id) => Self::Request { id, method, params },
            id => Self::invalid(id),
        }
    }

    fn invalid(id: Option<Value>) -> Self {
        Self::Invalid {
            id: id.filter(is_id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(value: Value) -> Message {
        Message::read(&value.to_string())
    }

    #[test]
    fn requests_and_notifications_are_told_apart_by_their_id() {
        for id in [json!(1), json!("one"), json!(1.5)] {
            let request = read(json!({"jsonrpc": "2.0", "id": id, "method": "ping"}));
            let expected = Message::Request {
                id,
                method: "ping".into(),
                params: None,
            };
            assert_eq!(request, expected);
        }
        let note = json!({"jsonrpc": "2.0", "method": "note", "params": {"a": 1}});
        let mut with_null = note.clone();
        with_null["id"] = Value::Null;
        for note in [note, with_null] {
            let expected = Message::Notification {
                method: "note".into(),
                params: Some(json!({"a": 1})),
            };
            assert_eq!(read(note), expected);
        }
    }

    #[test]
    fn json_that_is_no_request_is_invalid_and_keeps_a_usable_id() {
        let cases = [
            (json!(5), Value::Null),
            (json!("text"), Value::Null),
            (json!(null), Value::Null),
            (json!({}), Value::Null),
            (json!({"id": 7, "method": "ping"}), json!(7)),
            (
                json!({"jsonrpc": "1.0", "id": "a", "method": "ping"}),
                json!("a"),
            ),
            (json!({"jsonrpc": 2.0, "id": 7, "method": "ping"}), json!(7)),
            (json!({"jsonrpc": "2.0", "id": 7}), json!(7)),
            (json!({"jsonrpc": "2.0", "id": 7, "method": 5}), json!(7)),
            (json!({"id": null, "method": "ping"}), Value::Null),
            (
                json!({"jsonrpc": "2.0", "id": {}, "method": "ping"}),
                Value::Null,
            ),
            (
                json!({"jsonrpc": "2.0", "id": [7], "method": "ping"}),
                Value::Null,
            ),
            (
                json!({"jsonrpc": "2.0", "id": true, "method": "ping"}),
                Value::Null,
            ),
        ];
        // Null stands for no usable id.
        for (value, id) in cases {
            let id = Some(id).filter(|id| !id.is_null());
            assert_eq!(read(value.clone()), Message::Invalid { id }, "{value}");
        }
    }

    #[test]
    fn a_result_or_an_error_without_a_method_is_a_response() {
        for value in [
            json!({"jsonrpc": "2.0", "id": 1, "result": {}}),
            json!({"id": 1, "error": {"code": -1}}),
        ] {
            assert_eq!(read(value.clone()), Message::Response(value));
        }
    }

    #[test]
    fn an_array_is_a_batch_and_other_text_is_no_json() {
        assert_eq!(read(json!([])), Message::Batch(Vec::new()));
        assert_eq!(
            read(json!([1, {}])),
            Message::Batch(vec![json!(1), json!({})])
        );
        for text in ["not json", "{\"jsonrpc\":", "[1, 2"] {
            assert_eq!(Message::read(text), Message::NotJson, "{text}");
        }
    }

    #[test]
    fn half_a_character_in_a_field_nobody_reads_does_not_spoil_the_line() {
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"ping","extra":"\ud800"}"#;
        assert!(serde_json::from_str::<Value>(line).is_err());
        let expected = Message::Request {
            id: json!(7),
            method: "ping".into(),
            params: None,
        };
        assert_eq!(Message::read(line), expected);
        let other = line.replace("2.0", "1.0");
        assert_eq!(Message::read(&other), Message::NotJson);
    }
}
