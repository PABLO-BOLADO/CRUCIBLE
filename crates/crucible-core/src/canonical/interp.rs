//! The INTERP layer: what a value means in the destination (docs/02 §A.4).
//!
//! `B cell value → type_prefix (1 byte) ‖ payload`.
//!
//! Rules that the encoder enforces (docs/02 §A.4.1):
//!
//! * The type prefix is mandatory: without it `NULL`, `""` and `0` collide and
//!   D11 cannot be verified.
//! * `NULL` and `EMPTY` have different digests.
//! * A sentinel carries no payload; the exact value lives in the RAW layer and
//!   in the shadow column.
//! * NFC is applied before hashing.
//! * `WHITESPACE` carries its content: `"  "` and `"    "` are different.
//! * `LIST` elements are sorted by bytes and de-duplicated.

use std::fmt;
use unicode_normalization::UnicodeNormalization;

/// A value of the INTERP layer, i.e. of B.
#[derive(Clone, PartialEq)]
pub enum Value {
    /// `0x00` — absence of data.
    Null,
    /// `0x01` — zero-length string.
    Empty,
    /// `0x02` — whitespace only, **with its content**.
    Whitespace(String),
    /// `0x03` — a value of the rulepack's approved sentinel list. Intermediate
    /// type: it never reaches a B file (docs/02 §A.4.1 rule 3b).
    Sentinel,
    /// `0x04` — UTF-8 NFC, no BOM.
    Text(String),
    /// `0x05` — `i64 BE`.
    Integer(i64),
    /// `0x06` — `scale u8 ‖ i128 BE`, scale of the destination field.
    Decimal {
        /// Scale of the contract field, 0-38.
        scale: u8,
        /// Unscaled value.
        value: i128,
    },
    /// `0x07` — days since 1970-01-01, `i32 BE`. No time zone.
    Date(i32),
    /// `0x08` — `secs i64 BE ‖ nanos u32 BE ‖ offset i16 BE`.
    Instant {
        /// Seconds since the Unix epoch.
        secs: i64,
        /// Nanoseconds within the second.
        nanos: u32,
        /// Offset in minutes.
        offset_min: i16,
    },
    /// `0x09` — `0x00` false / `0x01` true.
    Boolean(bool),
    /// `0x0A` — `u32 BE` length ‖ bytes.
    Binary(Vec<u8>),
    /// `0x0B` — the transformation could not produce a value.
    Error,
    /// `0x0C` — multi-value picklist; elements sorted by bytes, no duplicates.
    List(Vec<String>),
    /// `0x0D` — output of `resolve_ref`: parent object ‖ lookup field ‖ the
    /// INTERP encoding of the key. Contains no destination id.
    Reference {
        /// Parent object name.
        parent_object: String,
        /// Lookup field of the parent.
        lookup_field: String,
        /// The key, encoded with `interp_encode`.
        key: Box<Value>,
    },
}

impl fmt::Debug for Value {
    /// Prints the type and the payload length only (docs/14 §5).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Value({}, len={})", self.type_name(), self.payload_len())
    }
}

impl Value {
    /// Name of the INTERP type.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "NULL",
            Value::Empty => "EMPTY",
            Value::Whitespace(_) => "WHITESPACE",
            Value::Sentinel => "SENTINEL",
            Value::Text(_) => "TEXT",
            Value::Integer(_) => "INTEGER",
            Value::Decimal { .. } => "DECIMAL",
            Value::Date(_) => "DATE",
            Value::Instant { .. } => "INSTANT",
            Value::Boolean(_) => "BOOLEAN",
            Value::Binary(_) => "BINARY",
            Value::Error => "ERROR",
            Value::List(_) => "LIST",
            Value::Reference { .. } => "REFERENCE",
        }
    }

    /// Length of the payload, for the redacted `Debug`.
    pub fn payload_len(&self) -> u64 {
        match self {
            Value::Null | Value::Empty | Value::Sentinel | Value::Error => 0,
            Value::Whitespace(text) | Value::Text(text) => text.len() as u64,
            Value::Integer(_) => 8,
            Value::Decimal { .. } => 1 + 16,
            Value::Date(_) => 4,
            Value::Instant { .. } => 8 + 4 + 2,
            Value::Boolean(_) => 1,
            Value::Binary(bytes) => bytes.len() as u64,
            Value::List(items) => items.iter().map(|i| i.len() as u64).sum(),
            Value::Reference {
                parent_object,
                lookup_field,
                ..
            } => (parent_object.len() + lookup_field.len()) as u64,
        }
    }
}

/// Encodes an INTERP value to its canonical bytes (docs/02 §A.4).
pub fn interp_encode(value: &Value) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    match value {
        Value::Null => out.push(0x00),
        Value::Empty => out.push(0x01),
        Value::Whitespace(text) => {
            out.push(0x02);
            out.extend_from_slice(text.as_bytes());
        }
        Value::Sentinel => out.push(0x03),
        Value::Text(text) => {
            out.push(0x04);
            out.extend_from_slice(nfc(text).as_bytes());
        }
        Value::Integer(v) => {
            out.push(0x05);
            out.extend_from_slice(&v.to_be_bytes());
        }
        Value::Decimal { scale, value } => {
            out.push(0x06);
            out.push(*scale);
            out.extend_from_slice(&value.to_be_bytes());
        }
        Value::Date(days) => {
            out.push(0x07);
            out.extend_from_slice(&days.to_be_bytes());
        }
        Value::Instant {
            secs,
            nanos,
            offset_min,
        } => {
            out.push(0x08);
            out.extend_from_slice(&secs.to_be_bytes());
            out.extend_from_slice(&nanos.to_be_bytes());
            out.extend_from_slice(&offset_min.to_be_bytes());
        }
        Value::Boolean(v) => {
            out.push(0x09);
            out.push(u8::from(*v));
        }
        Value::Binary(bytes) => {
            out.push(0x0A);
            push_len(&mut out, bytes.len());
            out.extend_from_slice(bytes);
        }
        Value::Error => out.push(0x0B),
        Value::List(items) => {
            out.push(0x0C);
            let mut normalized: Vec<String> = items.iter().map(|i| nfc(i)).collect();
            normalized.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            normalized.dedup();
            push_len(&mut out, normalized.len());
            for item in normalized {
                push_len(&mut out, item.len());
                out.extend_from_slice(item.as_bytes());
            }
        }
        Value::Reference {
            parent_object,
            lookup_field,
            key,
        } => {
            out.push(0x0D);
            push_len(&mut out, parent_object.len());
            out.extend_from_slice(parent_object.as_bytes());
            push_len(&mut out, lookup_field.len());
            out.extend_from_slice(lookup_field.as_bytes());
            out.extend_from_slice(&interp_encode(key));
        }
    }
    out
}

/// NFC normalization of `text`, with the tables of the pinned crate
/// (docs/02 §A.4.1 rule 4, §A.5b).
pub fn nfc(text: &str) -> String {
    text.nfc().collect()
}

fn push_len(out: &mut Vec<u8>, len: usize) {
    out.extend_from_slice(&(len as u32).to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::b64::hex_lower;

    fn hex(value: &Value) -> String {
        hex_lower(&interp_encode(value))
    }

    #[test]
    fn docs02_a8_interp_vectors() {
        assert_eq!(hex(&Value::Null), "00");
        assert_eq!(hex(&Value::Empty), "01");
        assert_eq!(hex(&Value::Whitespace("   ".into())), "02202020");
        assert_eq!(hex(&Value::Sentinel), "03");
        assert_eq!(
            hex(&Value::Text("14/03/1987".into())),
            "0431342f30332f31393837"
        );
        // NFD input is encoded as NFC.
        assert_eq!(hex(&Value::Text("Jose\u{0301}".into())), "044a6f73c3a9");
        assert_eq!(hex(&Value::Integer(42)), "05000000000000002a");
        assert_eq!(
            hex(&Value::Decimal {
                scale: 1,
                value: 72
            }),
            "060100000000000000000000000000000048"
        );
        assert_eq!(hex(&Value::Date(6281)), "0700001889");
        assert_eq!(hex(&Value::Boolean(true)), "0901");
        assert_eq!(hex(&Value::Error), "0b");
        assert_eq!(
            hex(&Value::List(vec!["b".into(), "a".into()])),
            "0c0000000200000001610000000162"
        );
    }

    #[test]
    fn null_and_empty_have_different_digests() {
        assert_ne!(interp_encode(&Value::Null), interp_encode(&Value::Empty));
    }

    #[test]
    fn whitespace_carries_its_content() {
        assert_ne!(
            interp_encode(&Value::Whitespace("  ".into())),
            interp_encode(&Value::Whitespace("    ".into()))
        );
    }

    #[test]
    fn list_is_sorted_and_deduplicated() {
        let a = interp_encode(&Value::List(vec!["b".into(), "a".into(), "a".into()]));
        let b = interp_encode(&Value::List(vec!["a".into(), "b".into()]));
        assert_eq!(a, b);
    }

    #[test]
    fn debug_prints_type_and_length_only() {
        let value = Value::Text("CANARIO-7f3a".into());
        assert_eq!(format!("{value:?}"), "Value(TEXT, len=12)");
    }

    #[test]
    fn reference_carries_no_destination_id() {
        let value = Value::Reference {
            parent_object: "DM".into(),
            lookup_field: "SUBJID".into(),
            key: Box::new(Value::Text("4471".into())),
        };
        let bytes = interp_encode(&value);
        assert_eq!(bytes[0], 0x0D);
        // parent object ‖ lookup field ‖ interp_encode(key)
        assert!(bytes.ends_with(&interp_encode(&Value::Text("4471".into()))));
    }
}
