//! RFC 8785 JSON Canonicalization Scheme (JCS) restricted to the value types
//! allowed in Open Tables manifests: objects, arrays, strings, booleans, null,
//! and integers. Floating-point / non-finite numbers are rejected.

use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::error::FeedError;

/// Canonicalizes a JSON value according to RFC 8785 JCS.
///
/// * Object keys are sorted by their UTF-16 code unit sequences.
/// * Strings use JCS minimal escaping: only quote, backslash, and control
///   characters U+0000..U+001F are escaped; non-ASCII text is emitted as UTF-8.
/// * Numbers must be integers; floats and non-finite values are rejected.
pub fn canonicalize_jcs(value: &Value) -> Result<String, FeedError> {
    let mut output = String::new();
    write_jcs(value, &mut output)?;
    Ok(output)
}

fn write_jcs(value: &Value, output: &mut String) -> Result<(), FeedError> {
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(true) => output.push_str("true"),
        Value::Bool(false) => output.push_str("false"),
        Value::Number(number) => {
            if let Some(unsigned) = number.as_u64() {
                let _ = write!(output, "{unsigned}");
            } else if let Some(signed) = number.as_i64() {
                let _ = write!(output, "{signed}");
            } else {
                return Err(FeedError::ManifestInvalid {
                    field: "canonical".to_string(),
                    message: format!(
                        "floating-point or non-finite number `{number}` is not allowed in signed payloads"
                    ),
                });
            }
        }
        Value::String(text) => write_jcs_string(text, output),
        Value::Array(items) => {
            output.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_jcs(item, output)?;
            }
            output.push(']');
        }
        Value::Object(object) => write_jcs_object(object, output)?,
    }
    Ok(())
}

fn write_jcs_object(object: &Map<String, Value>, output: &mut String) -> Result<(), FeedError> {
    let mut keys: Vec<&String> = object.keys().collect();
    keys.sort_by_key(|key| utf16_key(key));
    output.push('{');
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        write_jcs_string(key, output);
        output.push(':');
        write_jcs(&object[*key], output)?;
    }
    output.push('}');
    Ok(())
}

fn utf16_key(key: &str) -> Vec<u16> {
    key.encode_utf16().collect()
}

fn write_jcs_string(text: &str, output: &mut String) {
    output.push('"');
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"),
            '\u{000c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                let _ = write!(output, "\\u{:04x}", character as u32);
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_nested_object_keys_and_emits_no_whitespace() {
        let value = json!({
            "z": 1,
            "a": {"b": true, "a": [3, 2, {"y": "x", "x": null}]},
            "m": "keep / < > & unescaped"
        });
        let canonical = canonicalize_jcs(&value).unwrap();
        assert_eq!(
            canonical,
            r#"{"a":{"a":[3,2,{"x":null,"y":"x"}],"b":true},"m":"keep / < > & unescaped","z":1}"#
        );
    }

    #[test]
    fn escapes_controls_quotes_and_backslashes_per_jcs() {
        let value = json!({
            "text": "quote\" slash\\ backspace\u{0008} formfeed\u{000c} newline\n carriage\r tab\t nul\u{0000} unit\u{001f} del\u{007f} é 😀 \u{2028}"
        });
        let canonical = canonicalize_jcs(&value).unwrap();
        assert_eq!(
            canonical,
            "{\"text\":\"quote\\\" slash\\\\ backspace\\b formfeed\\f newline\\n carriage\\r tab\\t nul\\u0000 unit\\u001f del\u{007f} é 😀 \u{2028}\"}"
        );
        assert!(canonical.contains("\\u0000"));
        assert!(canonical.contains("\\u001f"));
        assert!(!canonical.contains("\\u007f"));
        assert!(!canonical.contains("\\/"));
    }

    #[test]
    fn sorts_keys_by_utf16_code_units() {
        // U+1F600 encodes as D83D DE00 in UTF-16, which sorts before U+FFFD,
        // while UTF-8 / scalar-value order puts U+FFFD first.
        let value = json!({
            "\u{FFFD}": 1,
            "\u{1F600}": 2,
            "é": 3,
            "z": 4,
        });
        let canonical = canonicalize_jcs(&value).unwrap();
        assert_eq!(canonical, "{\"z\":4,\"é\":3,\"😀\":2,\"\u{FFFD}\":1}");
    }

    #[test]
    fn rejects_floating_point_numbers() {
        let value = json!({"schema": 1.5});
        let error = canonicalize_jcs(&value).unwrap_err();
        assert!(matches!(error, FeedError::ManifestInvalid { .. }));
        assert!(error.to_string().contains("floating-point"));
    }

    #[test]
    fn preserves_integer_bounds() {
        let value = json!({
            "max": u64::MAX,
            "min": i64::MIN,
            "zero": 0,
        });
        let canonical = canonicalize_jcs(&value).unwrap();
        assert_eq!(
            canonical,
            format!("{{\"max\":{},\"min\":{},\"zero\":0}}", u64::MAX, i64::MIN)
        );
    }

    #[test]
    fn canonicalizes_empty_containers() {
        assert_eq!(canonicalize_jcs(&json!({})).unwrap(), "{}");
        assert_eq!(canonicalize_jcs(&json!([])).unwrap(), "[]");
        assert_eq!(canonicalize_jcs(&Value::Null).unwrap(), "null");
    }
}
