//! Reads the arguments of an MCP tool call by the type its schema names.
//!
//! A value of another type is an error that names the field. It never turns
//! into a default.

use serde_json::Value;

use crate::mcp::mcp_tool_error;
use crate::messages::ai as text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    /// A whole number of 0 or more.
    Count,
    Flag,
    Names,
}

/// The whole number in `value`. JSON Schema also counts `30.0` as one.
fn whole_number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let number = value.as_f64()?;
        // A number over the range becomes the highest one.
        (number >= 0.0 && number.fract() == 0.0).then_some(number as u64)
    })
}

impl Kind {
    /// The kind for the `type` of a field in an input schema.
    fn named(name: &str) -> Option<Self> {
        match name {
            "string" => Some(Self::Text),
            "integer" => Some(Self::Count),
            "boolean" => Some(Self::Flag),
            "array" => Some(Self::Names),
            _ => None,
        }
    }

    fn fits(self, value: &Value) -> bool {
        match self {
            Self::Text => value.is_string(),
            Self::Count => whole_number(value).is_some(),
            Self::Flag => value.is_boolean(),
            Self::Names => value
                .as_array()
                .is_some_and(|names| names.iter().all(Value::is_string)),
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Self::Text => text::EXPECTED_TEXT,
            Self::Count => text::EXPECTED_COUNT,
            Self::Flag => text::EXPECTED_FLAG,
            Self::Names => text::EXPECTED_NAMES,
        }
    }
}

/// The value of one field. Null counts as not given. The error is the tool
/// result for the client.
fn field<'a>(args: &'a Value, name: &str, kind: Kind) -> Result<Option<&'a Value>, Value> {
    match args.get(name).filter(|value| !value.is_null()) {
        Some(value) if !kind.fits(value) => {
            let text = text::argument_of_wrong_type(name, kind.expected());
            Err(mcp_tool_error(&text))
        }
        value => Ok(value),
    }
}

pub(crate) fn optional_text<'a>(args: &'a Value, name: &str) -> Result<Option<&'a str>, Value> {
    Ok(field(args, name, Kind::Text)?.and_then(Value::as_str))
}

pub(crate) fn count(args: &Value, name: &str) -> Result<Option<u64>, Value> {
    Ok(field(args, name, Kind::Count)?.and_then(whole_number))
}

pub(crate) fn flag(args: &Value, name: &str) -> Result<Option<bool>, Value> {
    Ok(field(args, name, Kind::Flag)?.and_then(Value::as_bool))
}

/// A text the tool cannot do without. An empty one counts as missing.
pub(crate) fn required_text<'a>(args: &'a Value, name: &str) -> Result<&'a str, Value> {
    optional_text(args, name)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| mcp_tool_error(&text::missing_parameter(name)))
}

/// The command of a call. A blank one counts as missing.
pub(crate) fn command(args: &Value) -> Result<&str, Value> {
    const NAME: &str = "command";
    optional_text(args, NAME)?
        .filter(|command| !command.trim().is_empty())
        .ok_or_else(|| mcp_tool_error(&text::missing_parameter(NAME)))
}

/// Checks every field `input_schema` names. The gate does this before it asks
/// anybody about a call.
pub(crate) fn check_types(args: &Value, input_schema: &Value) -> Result<(), Value> {
    let fields = input_schema["properties"].as_object();
    for (name, schema) in fields.into_iter().flatten() {
        if let Some(kind) = schema["type"].as_str().and_then(Kind::named) {
            field(args, name, kind)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn error_text<T: std::fmt::Debug>(result: Result<T, Value>) -> String {
        let error = result.unwrap_err();
        assert_eq!(error["isError"], true);
        error["content"][0]["text"].as_str().unwrap().to_string()
    }

    #[test]
    fn a_whole_number_can_be_written_with_a_fraction_of_zero() {
        let cases = [
            (json!(0), Some(0)),
            (json!(30.0), Some(30)),
            (json!(u64::MAX), Some(u64::MAX)),
            (json!(1e300), Some(u64::MAX)),
            (json!(1.5), None),
            (json!(-5), None),
            (json!("30"), None),
        ];
        for (value, expected) in cases {
            assert_eq!(whole_number(&value), expected, "{value}");
        }
    }

    #[test]
    fn a_field_is_read_by_its_type_and_null_counts_as_not_given() {
        let args = json!({"alias": "web-1", "limit": 5, "compact": true, "none": null});
        assert_eq!(optional_text(&args, "alias"), Ok(Some("web-1")));
        assert_eq!(count(&args, "limit"), Ok(Some(5)));
        assert_eq!(flag(&args, "compact"), Ok(Some(true)));
        for name in ["none", "missing"] {
            assert_eq!(optional_text(&args, name), Ok(None));
            assert_eq!(count(&args, name), Ok(None));
            assert_eq!(flag(&args, name), Ok(None));
        }
    }

    #[test]
    fn a_wrong_type_names_the_field_and_what_it_takes() {
        let args = json!({"alias": 5, "limit": "5", "compact": "yes", "command": ["ls"]});
        let wrong = text::argument_of_wrong_type;
        let alias = wrong("alias", text::EXPECTED_TEXT);
        assert_eq!(error_text(optional_text(&args, "alias")), alias);
        assert_eq!(error_text(required_text(&args, "alias")), alias);
        let limit = wrong("limit", text::EXPECTED_COUNT);
        assert_eq!(error_text(count(&args, "limit")), limit);
        let compact = wrong("compact", text::EXPECTED_FLAG);
        assert_eq!(error_text(flag(&args, "compact")), compact);
        let expected = wrong("command", text::EXPECTED_TEXT);
        assert_eq!(error_text(command(&args)), expected);
    }

    #[test]
    fn a_missing_text_keeps_its_own_error() {
        for args in [json!({}), json!({"alias": ""}), json!({"alias": null})] {
            let missing = error_text(required_text(&args, "alias"));
            assert_eq!(missing, "Missing required parameter: alias");
        }
        for args in [json!({}), json!({"command": " \t"})] {
            let missing = error_text(command(&args));
            assert_eq!(missing, "Missing required parameter: command");
        }
    }

    #[test]
    fn the_schema_check_covers_a_list_of_names() {
        let schema = json!({"properties": {"aliases": {"type": "array"}}});
        for fits in [json!(["a"]), json!([]), Value::Null] {
            let args = json!({"aliases": fits, "stray": 5});
            assert_eq!(check_types(&args, &schema), Ok(()));
        }
        for wrong in [json!("a"), json!(["a", 1])] {
            let text = error_text(check_types(&json!({"aliases": wrong}), &schema));
            let expected = text::argument_of_wrong_type("aliases", text::EXPECTED_NAMES);
            assert_eq!(text, expected);
        }
    }
}
