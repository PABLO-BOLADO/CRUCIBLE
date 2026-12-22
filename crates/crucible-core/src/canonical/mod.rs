//! The two-layer canonical cell encoding (docs/02 Part A, NORMATIVE).
//!
//! | Layer | Question | Depends on the rulepack | Lossy |
//! | --- | --- | --- | --- |
//! | RAW (`raw_encode`) | *What exactly was in A?* | No | No |
//! | INTERP (`interp_encode`) | *What does this value mean in the destination?* | Yes | Declared |
//!
//! Rule D15: no digest of A depends on the rulepack, on the plan or on the
//! Unicode version.
//!
//! **PHI control (docs/14 §5).** Neither [`RawValue`] nor [`Value`] implements
//! `Display` or `Serialize`, and their `Debug` prints only the type and the
//! length of the payload. A cell value can therefore not reach a log line, an
//! error message or a panic message through this crate.

mod cmp;
mod interp;
mod raw;

pub use cmp::{cmp_form, composite_key, lp, CmpFormError};
pub use interp::{interp_encode, nfc, Value};
pub use raw::{raw_decode, raw_encode, RawErrorCode, RawValue, MAX_DECIMAL_SCALE, NAIVE_OFFSET};

use crate::taxonomy::RawKind;

/// Unicode version of the normalization tables embedded by the pinned crate.
///
/// The version is set by the crate, never by the configuration (docs/02
/// §A.5b): `config/crucible.toml` only checks it, and a mismatch stops
/// GATE 0. The literal is asserted against
/// `unicode_normalization::UNICODE_VERSION` by the test
/// `unicode_version_matches_the_pinned_crate`, so changing the pinned crate
/// without updating this constant breaks the build's tests.
pub const UNICODE_VERSION: &str = "18.0.0";

/// Whitespace is exactly the Unicode `White_Space` property of the pinned
/// version: 25 code points (docs/21 §0.3). The list is embedded, never taken
/// from the language's `isspace()`.
pub const WHITE_SPACE: [char; 25] = [
    '\u{0009}', '\u{000A}', '\u{000B}', '\u{000C}', '\u{000D}', '\u{0020}', '\u{0085}', '\u{00A0}',
    '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}',
    '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}',
    '\u{3000}',
];

/// `true` when `text` is non-empty and made only of `White_Space` code points.
pub fn is_whitespace_only(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| WHITE_SPACE.contains(&c))
}

/// Class of a cell in the index, derived **only** from the RAW layer
/// (docs/02 §A.5). `SENTINEL` is not a `raw_kind`: it is an interpretation of
/// the rulepack, computed in GATE 2.
pub fn raw_kind(value: &RawValue) -> RawKind {
    match value {
        RawValue::Null => RawKind::Null,
        RawValue::Text(text) => {
            if text.is_empty() {
                RawKind::Empty
            } else if is_whitespace_only(text) {
                RawKind::Whitespace
            } else {
                RawKind::Text
            }
        }
        RawValue::Int(_) | RawValue::Decimal { .. } | RawValue::BigDec(_) | RawValue::Float(_) => {
            RawKind::Number
        }
        RawValue::Date(_) | RawValue::Timestamp { .. } | RawValue::Time(_) => RawKind::Date,
        RawValue::Bool(_) => RawKind::Boolean,
        RawValue::Bytes(_) => RawKind::Binary,
        RawValue::Error { .. } => RawKind::Error,
    }
}

/// Length of the **value payload** of a RAW cell, as stored in `byte_len` of
/// the cell index (docs/02 §A.3.1 rule 4d): the bytes of the text or of the
/// binary, or the fixed size of the type. It counts neither the prefix nor the
/// length field.
pub fn payload_len(value: &RawValue) -> u64 {
    match value {
        RawValue::Null => 0,
        RawValue::Text(text) => text.len() as u64,
        RawValue::Int(_) => 8,
        RawValue::Decimal { .. } => 1 + 16,
        RawValue::Float(_) => 8,
        RawValue::Date(_) => 4,
        RawValue::Timestamp { .. } => 8 + 4 + 2,
        RawValue::Bool(_) => 1,
        RawValue::Bytes(bytes) => bytes.len() as u64,
        RawValue::Error { bytes, .. } => bytes.len() as u64,
        RawValue::Time(_) => 8,
        RawValue::BigDec(text) => text.len() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_version_matches_the_pinned_crate() {
        let (major, minor, patch) = unicode_normalization::UNICODE_VERSION;
        let expected = format!("{major}.{minor}.{patch}");
        assert_eq!(
            UNICODE_VERSION, expected,
            "UNICODE_VERSION must be the version of the pinned normalization crate"
        );
    }

    #[test]
    fn white_space_has_twenty_five_code_points() {
        assert_eq!(WHITE_SPACE.len(), 25);
        assert!(is_whitespace_only("   "));
        assert!(is_whitespace_only("\u{3000}\u{2003}"));
        assert!(!is_whitespace_only(""));
        assert!(!is_whitespace_only(" a "));
    }

    #[test]
    fn raw_kind_follows_docs02_a5() {
        assert_eq!(raw_kind(&RawValue::Null), RawKind::Null);
        assert_eq!(raw_kind(&RawValue::Text(String::new())), RawKind::Empty);
        assert_eq!(raw_kind(&RawValue::Text("  ".into())), RawKind::Whitespace);
        assert_eq!(raw_kind(&RawValue::Text("999".into())), RawKind::Text);
        assert_eq!(raw_kind(&RawValue::Int(1)), RawKind::Number);
        assert_eq!(
            raw_kind(&RawValue::Decimal {
                scale: 2,
                value: 720
            }),
            RawKind::Number
        );
        assert_eq!(raw_kind(&RawValue::BigDec("-1.5".into())), RawKind::Number);
        assert_eq!(raw_kind(&RawValue::Float(7.2)), RawKind::Number);
        assert_eq!(raw_kind(&RawValue::Date(6281)), RawKind::Date);
        assert_eq!(
            raw_kind(&RawValue::Timestamp {
                secs: 0,
                nanos: 0,
                offset_min: 0
            }),
            RawKind::Date
        );
        assert_eq!(raw_kind(&RawValue::Time(43_200_000_000_000)), RawKind::Date);
        assert_eq!(raw_kind(&RawValue::Bool(true)), RawKind::Boolean);
        assert_eq!(raw_kind(&RawValue::Bytes(vec![1])), RawKind::Binary);
        assert_eq!(
            raw_kind(&RawValue::Error {
                code: 1,
                bytes: vec![]
            }),
            RawKind::Error
        );
    }
}
