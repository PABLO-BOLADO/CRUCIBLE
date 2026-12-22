//! The RAW layer: lossless capture of what was in A (docs/02 §A.3).
//!
//! `RAW value → prefix (1 byte) ‖ payload`. No normalization of any kind: no
//! NFC, no trim, no case folding. `"José"` in NFD and in NFC are different RAW
//! values because in A they **were** different.

use std::fmt;

/// A value exactly as the source engine delivered it.
///
/// The variants and their prefixes are normative (docs/02 §A.3).
#[derive(Clone, PartialEq)]
pub enum RawValue {
    /// `0x10` — the source engine returned NULL.
    Null,
    /// `0x11` — UTF-8 as is, with a `u32 BE` length. `""`, `"   "` and `"999"`
    /// are different texts.
    Text(String),
    /// `0x12` — `i64 BE`.
    Int(i64),
    /// `0x13` — `scale u8 ‖ i128 BE`; the scale is the one **declared by the
    /// source** (`7.20` ≠ `7.2`).
    Decimal {
        /// Scale as declared by the source, 0-38.
        scale: u8,
        /// Unscaled value.
        value: i128,
    },
    /// `0x14` — IEEE-754 binary64 BE. Only to capture a source float without
    /// loss; never a business value (D13).
    Float(f64),
    /// `0x15` — days since 1970-01-01, `i32 BE`.
    Date(i32),
    /// `0x16` — `secs i64 BE ‖ nanos u32 BE ‖ offset i16 BE`; offset `0x7FFF`
    /// means no zone (naive).
    Timestamp {
        /// Seconds since the Unix epoch.
        secs: i64,
        /// Nanoseconds within the second.
        nanos: u32,
        /// Offset in minutes; `0x7FFF` = no zone.
        offset_min: i16,
    },
    /// `0x17` — `0x00` false / `0x01` true.
    Bool(bool),
    /// `0x18` — `u32 BE` length ‖ bytes: binary, native UUID, or text that
    /// does not decode with the declared encoding.
    Bytes(Vec<u8>),
    /// `0x19` — `code u16 BE ‖ u32 BE length ‖ bytes read`. The cell exists
    /// with its address and is not omitted from the index.
    Error {
        /// One of [`RawErrorCode`].
        code: u16,
        /// Whatever could be read.
        bytes: Vec<u8>,
    },
    /// `0x1A` — nanoseconds since midnight, `u64 BE`.
    Time(u64),
    /// `0x1B` — `u32 BE` length ‖ canonical ASCII (`-?digits(.digits)?`):
    /// decimals with more than 38 digits or with negative scale.
    BigDec(String),
}

/// Codes of `RAW_ERROR` (docs/02 §A.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawErrorCode {
    /// `1` — truncated.
    Truncated,
    /// `2` — driver conversion failed.
    DriverConversion,
    /// `3` — value out of the type's range.
    OutOfRange,
    /// `4` — I/O.
    Io,
    /// `65535` — other, with the driver's message in the bytes.
    Other,
}

impl RawErrorCode {
    /// Numeric code of the variant.
    pub const fn code(self) -> u16 {
        match self {
            RawErrorCode::Truncated => 1,
            RawErrorCode::DriverConversion => 2,
            RawErrorCode::OutOfRange => 3,
            RawErrorCode::Io => 4,
            RawErrorCode::Other => 65_535,
        }
    }
}

/// Offset value that means "no zone" in `RAW_TIMESTAMP` (docs/02 §A.3).
pub const NAIVE_OFFSET: i16 = 0x7FFF;

/// Maximum scale of `RAW_DECIMAL` (docs/02 §A.3).
pub const MAX_DECIMAL_SCALE: u8 = 38;

impl fmt::Debug for RawValue {
    /// Prints the type and the payload length only (docs/14 §5): a cell value
    /// must never reach a log through `{:?}`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RawValue({}, len={})",
            self.type_name(),
            self.payload_len()
        )
    }
}

impl RawValue {
    /// Name of the RAW type, as used in the extract manifest and in defects.
    pub const fn type_name(&self) -> &'static str {
        match self {
            RawValue::Null => "RAW_NULL",
            RawValue::Text(_) => "RAW_TEXT",
            RawValue::Int(_) => "RAW_INT",
            RawValue::Decimal { .. } => "RAW_DECIMAL",
            RawValue::Float(_) => "RAW_FLOAT",
            RawValue::Date(_) => "RAW_DATE",
            RawValue::Timestamp { .. } => "RAW_TIMESTAMP",
            RawValue::Bool(_) => "RAW_BOOL",
            RawValue::Bytes(_) => "RAW_BYTES",
            RawValue::Error { .. } => "RAW_ERROR",
            RawValue::Time(_) => "RAW_TIME",
            RawValue::BigDec(_) => "RAW_BIGDEC",
        }
    }

    /// Length of the value payload (docs/02 §A.3.1 rule 4d).
    pub fn payload_len(&self) -> u64 {
        super::payload_len(self)
    }
}

/// Encodes a RAW value to its canonical bytes (docs/02 §A.3).
///
/// The output is the exact byte sequence that the digest of A is computed
/// over; it never depends on the rulepack.
pub fn raw_encode(value: &RawValue) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    match value {
        RawValue::Null => out.push(0x10),
        RawValue::Text(text) => {
            out.push(0x11);
            push_len(&mut out, text.len());
            out.extend_from_slice(text.as_bytes());
        }
        RawValue::Int(v) => {
            out.push(0x12);
            out.extend_from_slice(&v.to_be_bytes());
        }
        RawValue::Decimal { scale, value } => {
            out.push(0x13);
            out.push(*scale);
            out.extend_from_slice(&value.to_be_bytes());
        }
        RawValue::Float(v) => {
            out.push(0x14);
            out.extend_from_slice(&v.to_bits().to_be_bytes());
        }
        RawValue::Date(days) => {
            out.push(0x15);
            out.extend_from_slice(&days.to_be_bytes());
        }
        RawValue::Timestamp {
            secs,
            nanos,
            offset_min,
        } => {
            out.push(0x16);
            out.extend_from_slice(&secs.to_be_bytes());
            out.extend_from_slice(&nanos.to_be_bytes());
            out.extend_from_slice(&offset_min.to_be_bytes());
        }
        RawValue::Bool(v) => {
            out.push(0x17);
            out.push(u8::from(*v));
        }
        RawValue::Bytes(bytes) => {
            out.push(0x18);
            push_len(&mut out, bytes.len());
            out.extend_from_slice(bytes);
        }
        RawValue::Error { code, bytes } => {
            out.push(0x19);
            out.extend_from_slice(&code.to_be_bytes());
            push_len(&mut out, bytes.len());
            out.extend_from_slice(bytes);
        }
        RawValue::Time(nanos) => {
            out.push(0x1A);
            out.extend_from_slice(&nanos.to_be_bytes());
        }
        RawValue::BigDec(text) => {
            out.push(0x1B);
            push_len(&mut out, text.len());
            out.extend_from_slice(text.as_bytes());
        }
    }
    out
}

fn push_len(out: &mut Vec<u8>, len: usize) {
    out.extend_from_slice(&(len as u32).to_be_bytes());
}

/// Decodes the canonical bytes of a RAW value (docs/02 §A.3): the exact
/// inverse of [`raw_encode`]. A byte sequence that is not a canonical encoding
/// is refused (`None`), never guessed: the reader of an extract must not
/// invent a value.
pub fn raw_decode(bytes: &[u8]) -> Option<RawValue> {
    let prefix = *bytes.first()?;
    let rest = &bytes[1..];
    match prefix {
        0x10 if rest.is_empty() => Some(RawValue::Null),
        0x11 => {
            let (text, tail) = take_len(rest)?;
            if !tail.is_empty() {
                return None;
            }
            Some(RawValue::Text(String::from_utf8(text.to_vec()).ok()?))
        }
        0x12 if rest.len() == 8 => Some(RawValue::Int(i64::from_be_bytes(rest.try_into().ok()?))),
        0x13 if rest.len() == 17 => {
            let scale = rest[0];
            if scale > MAX_DECIMAL_SCALE {
                return None;
            }
            Some(RawValue::Decimal {
                scale,
                value: i128::from_be_bytes(rest[1..17].try_into().ok()?),
            })
        }
        0x14 if rest.len() == 8 => Some(RawValue::Float(f64::from_bits(u64::from_be_bytes(
            rest.try_into().ok()?,
        )))),
        0x15 if rest.len() == 4 => Some(RawValue::Date(i32::from_be_bytes(rest.try_into().ok()?))),
        0x16 if rest.len() == 14 => Some(RawValue::Timestamp {
            secs: i64::from_be_bytes(rest[0..8].try_into().ok()?),
            nanos: u32::from_be_bytes(rest[8..12].try_into().ok()?),
            offset_min: i16::from_be_bytes(rest[12..14].try_into().ok()?),
        }),
        0x17 => match rest {
            [0] => Some(RawValue::Bool(false)),
            [1] => Some(RawValue::Bool(true)),
            _ => None,
        },
        0x18 => {
            let (bytes, tail) = take_len(rest)?;
            if !tail.is_empty() {
                return None;
            }
            Some(RawValue::Bytes(bytes.to_vec()))
        }
        0x19 => {
            if rest.len() < 6 {
                return None;
            }
            let code = u16::from_be_bytes([rest[0], rest[1]]);
            let (bytes, tail) = take_len(&rest[2..])?;
            if !tail.is_empty() {
                return None;
            }
            Some(RawValue::Error {
                code,
                bytes: bytes.to_vec(),
            })
        }
        0x1A if rest.len() == 8 => Some(RawValue::Time(u64::from_be_bytes(rest.try_into().ok()?))),
        0x1B => {
            let (text, tail) = take_len(rest)?;
            if !tail.is_empty() {
                return None;
            }
            Some(RawValue::BigDec(String::from_utf8(text.to_vec()).ok()?))
        }
        _ => None,
    }
}

/// The body of a `u32 BE` length prefix and what follows it.
fn take_len(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    if bytes.len() < 4 {
        return None;
    }
    let len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let body = bytes.get(4..4 + len)?;
    Some((body, &bytes[4 + len..]))
}

#[cfg(test)]
mod decode_tests {
    use super::*;

    fn samples() -> Vec<RawValue> {
        vec![
            RawValue::Null,
            RawValue::Text(String::new()),
            RawValue::Text("Jos\u{00e9}  ".into()),
            RawValue::Int(-42),
            RawValue::Decimal {
                scale: 3,
                value: -1_234_567,
            },
            RawValue::Float(2.675),
            RawValue::Float(f64::NAN),
            RawValue::Date(-3653),
            RawValue::Timestamp {
                secs: 542_705_400,
                nanos: 500_000_000,
                offset_min: NAIVE_OFFSET,
            },
            RawValue::Bool(true),
            RawValue::Bool(false),
            RawValue::Bytes(vec![0, 1, 2, 255]),
            RawValue::Error {
                code: RawErrorCode::Truncated.code(),
                bytes: b"ab".to_vec(),
            },
            RawValue::Time(86_399_999_999_999),
            RawValue::BigDec("-1.5".into()),
        ]
    }

    #[test]
    fn every_raw_value_round_trips() {
        for value in samples() {
            let bytes = raw_encode(&value);
            let decoded = raw_decode(&bytes).expect("a canonical encoding decodes");
            // NaN is not equal to itself: compare the bytes.
            assert_eq!(raw_encode(&decoded), bytes, "{}", value.type_name());
        }
    }

    #[test]
    fn a_foreign_encoding_is_refused() {
        assert!(raw_decode(&[]).is_none());
        assert!(raw_decode(&[0x99]).is_none());
        assert!(raw_decode(&[0x10, 0x00]).is_none());
        assert!(raw_decode(&[0x12, 0, 0, 0]).is_none());
        // A length that does not match the body.
        assert!(raw_decode(&[0x11, 0, 0, 0, 9, b'a']).is_none());
        // Trailing bytes after a text.
        assert!(raw_decode(&[0x11, 0, 0, 0, 1, b'a', b'b']).is_none());
        // A scale above the maximum.
        assert!(raw_decode(&[0x13, 39, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
        // Invalid UTF-8 in a text.
        assert!(raw_decode(&[0x11, 0, 0, 0, 1, 0xFF]).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::b64::hex_lower;

    fn hex(value: &RawValue) -> String {
        hex_lower(&raw_encode(value))
    }

    #[test]
    fn docs02_a8_raw_vectors() {
        assert_eq!(hex(&RawValue::Null), "10");
        assert_eq!(hex(&RawValue::Text(String::new())), "1100000000");
        assert_eq!(hex(&RawValue::Text("   ".into())), "1100000003202020");
        assert_eq!(hex(&RawValue::Text("999".into())), "1100000003393939");
        assert_eq!(
            hex(&RawValue::Text("14/03/1987".into())),
            "110000000a31342f30332f31393837"
        );
        // NFD: J o s U+0301
        assert_eq!(
            hex(&RawValue::Text("Jose\u{0301}".into())),
            "11000000064a6f7365cc81"
        );
        // NFC: J o s U+00E9
        assert_eq!(
            hex(&RawValue::Text("Jos\u{00e9}".into())),
            "11000000054a6f73c3a9"
        );
        assert_eq!(hex(&RawValue::Int(42)), "12000000000000002a");
        assert_eq!(hex(&RawValue::Float(7.2)), "14401ccccccccccccd");
        assert_eq!(hex(&RawValue::Date(6281)), "1500001889");
        assert_eq!(
            hex(&RawValue::Time(43_200_000_000_000)),
            "1a0000274a48a78000"
        );
        assert_eq!(hex(&RawValue::BigDec("-1.5".into())), "1b000000042d312e35");
    }

    #[test]
    fn nfd_and_nfc_are_different_raw_values() {
        let nfd = RawValue::Text("Jose\u{0301}".into());
        let nfc = RawValue::Text("Jos\u{00e9}".into());
        assert_ne!(raw_encode(&nfd), raw_encode(&nfc));
    }

    #[test]
    fn debug_prints_type_and_length_only() {
        let value = RawValue::Text("CANARIO-7f3a".into());
        let text = format!("{value:?}");
        assert_eq!(text, "RawValue(RAW_TEXT, len=12)");
        assert!(!text.contains("CANARIO"));
    }

    #[test]
    fn decimal_scale_is_part_of_the_encoding() {
        let a = RawValue::Decimal {
            scale: 2,
            value: 720,
        };
        let b = RawValue::Decimal {
            scale: 1,
            value: 72,
        };
        assert_ne!(raw_encode(&a), raw_encode(&b));
    }
}
