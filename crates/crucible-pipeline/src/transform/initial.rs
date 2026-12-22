//! The implicit conversion from RAW to INTERP, the only one (docs/21 §0.2).
//!
//! | RAW | Initial value |
//! | --- | --- |
//! | `RAW_NULL` | `NULL` |
//! | `RAW_TEXT` of length 0 | `EMPTY` |
//! | `RAW_TEXT` with only `White_Space` | `WHITESPACE` |
//! | `RAW_TEXT` other | TEXT (NFC) |
//! | `RAW_INT` | INTEGER |
//! | `RAW_DECIMAL`, `RAW_BIGDEC` | DECIMAL with the source scale |
//! | `RAW_FLOAT` | **no initial value**: the first operation must be `cast` or `parse_date(excel_serial_*)` |
//! | `RAW_DATE` | DATE |
//! | `RAW_TIMESTAMP` | INSTANT |
//! | `RAW_TIME` | TEXT `HH:MM:SS[.fffffffff]` |
//! | `RAW_BOOL` | BOOLEAN |
//! | `RAW_BYTES` | BINARY |
//! | `RAW_ERROR` | `ERROR` |

use crucible_core::canonical::{nfc, RawValue, Value, MAX_DECIMAL_SCALE, NAIVE_OFFSET};
use crucible_core::taxonomy::ReasonCode;

use super::text::is_whitespace_only;

/// What the first operation of a column receives.
#[derive(Debug, Clone, PartialEq)]
pub enum Initial {
    /// The INTERP value.
    Value(Value),
    /// A `RAW_FLOAT` has no initial value: the plan must start with `cast`
    /// (with scale and rounding) or `parse_date`/`parse_timestamp` with an
    /// Excel or SAS serial rule. A plan that does not **does not compile**.
    NeedsConversion,
    /// The value could not be interpreted; the operation is not evaluated.
    Error(ReasonCode),
}

/// The initial INTERP value of a RAW cell (docs/21 §0.2).
pub fn initial_value(raw: &RawValue) -> Initial {
    match raw {
        RawValue::Null => Initial::Value(Value::Null),
        RawValue::Text(text) => {
            if text.is_empty() {
                Initial::Value(Value::Empty)
            } else if is_whitespace_only(text) {
                Initial::Value(Value::Whitespace(text.clone()))
            } else {
                Initial::Value(Value::Text(nfc(text)))
            }
        }
        RawValue::Int(v) => Initial::Value(Value::Integer(*v)),
        RawValue::Decimal { scale, value } => Initial::Value(Value::Decimal {
            scale: *scale,
            value: *value,
        }),
        RawValue::BigDec(text) => match parse_bigdec(text) {
            Some((scale, value)) => Initial::Value(Value::Decimal { scale, value }),
            None => Initial::Error(ReasonCode::TypeMismatch),
        },
        RawValue::Float(_) => Initial::NeedsConversion,
        RawValue::Date(days) => Initial::Value(Value::Date(*days)),
        RawValue::Timestamp {
            secs,
            nanos,
            offset_min,
        } => Initial::Value(Value::Instant {
            secs: *secs,
            nanos: *nanos,
            offset_min: *offset_min,
        }),
        RawValue::Time(nanos) => Initial::Value(Value::Text(time_text(*nanos))),
        RawValue::Bool(v) => Initial::Value(Value::Boolean(*v)),
        RawValue::Bytes(bytes) => Initial::Value(Value::Binary(bytes.clone())),
        RawValue::Error { .. } => Initial::Value(Value::Error),
    }
}

/// `RAW_BIGDEC` is canonical ASCII `-?digits(.digits)?`: it becomes a DECIMAL
/// when it fits in `i128` with a scale of at most 38, and `ERROR`
/// (`TYPE_MISMATCH`) otherwise.
fn parse_bigdec(text: &str) -> Option<(u8, i128)> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (integer, fraction) = match body.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (body, None),
    };
    if integer.is_empty() || !integer.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if let Some(fraction) = fraction {
        if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let scale = fraction.map(|f| f.len()).unwrap_or(0);
    if scale > usize::from(MAX_DECIMAL_SCALE) {
        return None;
    }
    let mut digits = String::from(integer);
    if let Some(fraction) = fraction {
        digits.push_str(fraction);
    }
    let magnitude: i128 = digits.parse().ok()?;
    Some((
        scale as u8,
        if negative && magnitude != 0 {
            -magnitude
        } else {
            magnitude
        },
    ))
}

/// `HH:MM:SS[.fffffffff]` for a `RAW_TIME` (docs/21 §0.2).
pub fn time_text(nanos: u64) -> String {
    let seconds = nanos / 1_000_000_000;
    let fraction = nanos % 1_000_000_000;
    let hour = seconds / 3600;
    let minute = (seconds % 3600) / 60;
    let second = seconds % 60;
    let mut out = format!("{hour:02}:{minute:02}:{second:02}");
    if fraction != 0 {
        let text = format!("{fraction:09}");
        out.push('.');
        out.push_str(text.trim_end_matches('0'));
    }
    out
}

/// `true` when the instant has no zone (docs/02 §A.3).
pub fn is_naive(offset_min: i16) -> bool {
    offset_min == NAIVE_OFFSET
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_initial_values_of_docs_21_0_2() {
        assert_eq!(initial_value(&RawValue::Null), Initial::Value(Value::Null));
        assert_eq!(
            initial_value(&RawValue::Text(String::new())),
            Initial::Value(Value::Empty)
        );
        assert_eq!(
            initial_value(&RawValue::Text("  ".into())),
            Initial::Value(Value::Whitespace("  ".into()))
        );
        // NFC: "José" in NFD becomes the composed form.
        assert_eq!(
            initial_value(&RawValue::Text("Jose\u{0301}".into())),
            Initial::Value(Value::Text("Jos\u{00E9}".into()))
        );
        assert_eq!(
            initial_value(&RawValue::Int(-7)),
            Initial::Value(Value::Integer(-7))
        );
        assert_eq!(
            initial_value(&RawValue::Decimal {
                scale: 2,
                value: 720
            }),
            Initial::Value(Value::Decimal {
                scale: 2,
                value: 720
            })
        );
        assert_eq!(
            initial_value(&RawValue::BigDec("1.5".into())),
            Initial::Value(Value::Decimal {
                scale: 1,
                value: 15
            })
        );
        assert_eq!(
            initial_value(&RawValue::Float(1.5)),
            Initial::NeedsConversion
        );
        assert_eq!(
            initial_value(&RawValue::Date(6281)),
            Initial::Value(Value::Date(6281))
        );
        assert_eq!(
            initial_value(&RawValue::Timestamp {
                secs: 1,
                nanos: 2,
                offset_min: 0
            }),
            Initial::Value(Value::Instant {
                secs: 1,
                nanos: 2,
                offset_min: 0
            })
        );
        assert_eq!(
            initial_value(&RawValue::Time(3_723_000_000_000)),
            Initial::Value(Value::Text("01:02:03".into()))
        );
        assert_eq!(
            initial_value(&RawValue::Time(3_723_500_000_000)),
            Initial::Value(Value::Text("01:02:03.5".into()))
        );
        assert_eq!(
            initial_value(&RawValue::Bool(true)),
            Initial::Value(Value::Boolean(true))
        );
        assert_eq!(
            initial_value(&RawValue::Bytes(vec![1, 2])),
            Initial::Value(Value::Binary(vec![1, 2]))
        );
        assert_eq!(
            initial_value(&RawValue::Error {
                code: 1,
                bytes: Vec::new()
            }),
            Initial::Value(Value::Error)
        );
    }

    #[test]
    fn a_bigdec_that_does_not_fit_is_an_error() {
        assert_eq!(
            initial_value(&RawValue::BigDec("1".repeat(40).as_str().into())),
            Initial::Error(ReasonCode::TypeMismatch)
        );
        assert_eq!(
            initial_value(&RawValue::BigDec("1.2.3".into())),
            Initial::Error(ReasonCode::TypeMismatch)
        );
    }
}
