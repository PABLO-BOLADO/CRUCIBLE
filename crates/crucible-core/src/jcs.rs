//! Canonical JSON for manifests: RFC 8785 (JCS), implemented in house
//! (docs/02 Part C, docs/14 §10).
//!
//! Rules, all normative:
//!
//! * **No floats.** Decimals travel as strings. A float is rejected.
//! * **Integers only in `[−(2^53−1), 2^53−1]`** (H-145): JCS serializes numbers
//!   as ECMAScript binary64, so a larger integer loses precision when read in
//!   Python or JavaScript. The serializer rejects it; the schema writes such a
//!   value as a decimal string instead.
//! * **Object keys are ASCII only**: JCS sorts by UTF-16 code units and a
//!   `BTreeMap` by UTF-8 bytes; they only always agree within ASCII. A
//!   non-ASCII key is rejected.
//! * **Key order is the JCS order** (ascending by UTF-16 code unit), never the
//!   insertion order.
//! * **The clock is never serialized here**: time lives only in audit events
//!   (docs/02 Part C, H-22).

use serde::Serialize;
use serde_json::Value;
use std::fmt;

/// Largest integer JCS may carry (2^53 − 1).
pub const MAX_JCS_INTEGER: i64 = (1_i64 << 53) - 1;
/// Smallest integer JCS may carry (−(2^53 − 1)).
pub const MIN_JCS_INTEGER: i64 = -MAX_JCS_INTEGER;

/// Why a document cannot be serialized canonically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JcsError {
    /// A floating-point number was found; manifests carry no floats.
    Float,
    /// An integer outside `[−(2^53−1), 2^53−1]` was found.
    IntegerOutOfRange,
    /// An object key is not ASCII.
    NonAsciiKey,
    /// A value could not be converted to JSON.
    Serialize,
}

impl fmt::Display for JcsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JcsError::Float => f.write_str("floats are forbidden in canonical JSON"),
            JcsError::IntegerOutOfRange => {
                f.write_str("integer outside [-(2^53-1), 2^53-1]: write it as a string")
            }
            JcsError::NonAsciiKey => f.write_str("object keys must be ASCII"),
            JcsError::Serialize => f.write_str("value could not be serialized"),
        }
    }
}

impl std::error::Error for JcsError {}

/// Serializes `value` to canonical JSON bytes.
pub fn jcs(value: &Value) -> Result<Vec<u8>, JcsError> {
    let mut out = Vec::with_capacity(256);
    write_value(value, &mut out)?;
    Ok(out)
}

/// Serializes `value` to a canonical JSON string.
pub fn jcs_string(value: &Value) -> Result<String, JcsError> {
    let bytes = jcs(value)?;
    String::from_utf8(bytes).map_err(|_| JcsError::Serialize)
}

/// Converts a serializable document to a [`Value`] that JCS accepts.
pub fn to_value<T: Serialize>(document: &T) -> Result<Value, JcsError> {
    serde_json::to_value(document).map_err(|_| JcsError::Serialize)
}

/// Canonical JSON of a serializable document.
pub fn jcs_of<T: Serialize>(document: &T) -> Result<Vec<u8>, JcsError> {
    jcs(&to_value(document)?)
}

fn write_value(value: &Value, out: &mut Vec<u8>) -> Result<(), JcsError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(number) => {
            if let Some(v) = number.as_i64() {
                if !(MIN_JCS_INTEGER..=MAX_JCS_INTEGER).contains(&v) {
                    return Err(JcsError::IntegerOutOfRange);
                }
                out.extend_from_slice(v.to_string().as_bytes());
            } else if let Some(v) = number.as_u64() {
                if v > MAX_JCS_INTEGER as u64 {
                    return Err(JcsError::IntegerOutOfRange);
                }
                out.extend_from_slice(v.to_string().as_bytes());
            } else {
                // f64 (or a number no integer accessor accepts): forbidden.
                return Err(JcsError::Float);
            }
        }
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            // JCS sorts by UTF-16 code units. Keys are ASCII-only, so the byte
            // order of the UTF-8 form is the same order.
            let mut keys: Vec<&String> = Vec::with_capacity(map.len());
            for key in map.keys() {
                if !key.is_ascii() {
                    return Err(JcsError::NonAsciiKey);
                }
                keys.push(key);
            }
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push(b'{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                // The key exists: it came from the map.
                let item = map.get(*key).ok_or(JcsError::Serialize)?;
                write_value(item, out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

/// Writes a JSON string with the escaping of RFC 8785 (ECMAScript
/// `JSON.stringify`): `"` and `\` escaped, control characters as `\b \t \n \f
/// \r` or `\u00xx` in lowercase hex, everything else as UTF-8.
fn write_string(text: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    for ch in text.chars() {
        match ch {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\u{0008}' => out.extend_from_slice(b"\\b"),
            '\u{0009}' => out.extend_from_slice(b"\\t"),
            '\u{000A}' => out.extend_from_slice(b"\\n"),
            '\u{000C}' => out.extend_from_slice(b"\\f"),
            '\u{000D}' => out.extend_from_slice(b"\\r"),
            c if (c as u32) < 0x20 => {
                let code = c as u32;
                let hex = crate::b64::hex_lower(&[(code >> 8) as u8, (code & 0xFF) as u8]);
                out.extend_from_slice(b"\\u");
                out.extend_from_slice(hex.as_bytes());
            }
            c => {
                let mut buffer = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
            }
        }
    }
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_are_sorted_not_inserted() {
        let value = json!({ "b": 1, "a": 2, "C": 3 });
        assert_eq!(jcs_string(&value).unwrap(), r#"{"C":3,"a":2,"b":1}"#);
    }

    #[test]
    fn no_whitespace_between_tokens() {
        let value = json!({ "a": [1, 2, { "b": null }] });
        assert_eq!(jcs_string(&value).unwrap(), r#"{"a":[1,2,{"b":null}]}"#);
    }

    #[test]
    fn floats_are_rejected() {
        let value = json!({ "a": 1.5 });
        assert_eq!(jcs(&value), Err(JcsError::Float));
    }

    #[test]
    fn integers_beyond_2_53_are_rejected() {
        let value = json!({ "a": 9007199254740992_i64 });
        assert_eq!(jcs(&value), Err(JcsError::IntegerOutOfRange));
        let ok = json!({ "a": 9007199254740991_i64 });
        assert_eq!(jcs_string(&ok).unwrap(), r#"{"a":9007199254740991}"#);
        let low = json!({ "a": -9007199254740991_i64 });
        assert_eq!(jcs_string(&low).unwrap(), r#"{"a":-9007199254740991}"#);
    }

    #[test]
    fn non_ascii_keys_are_rejected() {
        let value = json!({ "á": 1 });
        assert_eq!(jcs(&value), Err(JcsError::NonAsciiKey));
    }

    #[test]
    fn strings_use_ecmascript_escaping() {
        let value = json!({ "s": "a\"b\\c\n\u{1f}" });
        assert_eq!(
            jcs_string(&value).unwrap(),
            "{\"s\":\"a\\\"b\\\\c\\n\\u001f\"}"
        );
    }

    #[test]
    fn non_ascii_values_are_utf8() {
        let value = json!({ "s": "José" });
        assert_eq!(jcs_string(&value).unwrap(), "{\"s\":\"José\"}");
    }

    #[test]
    fn serialization_is_stable_across_map_order() {
        let a = json!({ "x": 1, "y": [true, false], "z": "s" });
        let b = json!({ "z": "s", "y": [true, false], "x": 1 });
        assert_eq!(jcs(&a).unwrap(), jcs(&b).unwrap());
    }
}
