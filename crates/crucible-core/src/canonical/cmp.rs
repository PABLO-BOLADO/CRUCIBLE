//! Comparison form and composite keys (docs/02 §A.9).
//!
//! A literal written by a human (`4471` in `goto --key`, `"999"` in
//! `sentinels.toml`) or an FK from another table has to be comparable with a
//! **typed** RAW value. It is compared through `cmp_form(value)`, an ASCII or
//! UTF-8 text.
//!
//! `key_hash = BLAKE3_keyed(K_keymap, composite_key)` and
//! `composite_key = u32(n) ‖ (u32(len) ‖ cmp_form)` per component, in the
//! declared order; `n = 1` for a single component.

use super::raw::RawValue;
use std::fmt;

/// Why a value has no comparison form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpFormError {
    /// The RAW type is not comparable: it cannot be a key, a sentinel or an FK
    /// (docs/02 §A.9).
    NotComparable,
    /// The decimal is not in canonical ASCII form.
    MalformedDecimal,
}

impl fmt::Display for CmpFormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CmpFormError::NotComparable => f.write_str("value type has no comparison form"),
            CmpFormError::MalformedDecimal => f.write_str("decimal is not canonical"),
        }
    }
}

impl std::error::Error for CmpFormError {}

/// Comparison form of a RAW value (docs/02 §A.9).
///
/// * `RAW_TEXT`: the text as is (no trim; adjustments are explicit `key_ops`).
/// * `RAW_INT`: decimal without a `+` sign or leading zeros.
/// * `RAW_DECIMAL`, `RAW_BIGDEC`: canonical decimal **without trailing zeros**
///   (`7.2`, not `7.20`).
/// * `RAW_DATE`: `YYYY-MM-DD`.
/// * `RAW_BOOL`: `true` / `false`.
/// * `RAW_FLOAT` whose exact binary64 value is integral and fits `RAW_INT`
///   (H-258): as `RAW_INT` (`3`, not `3.0`). SAS XPT stores every number as a
///   float, so legacy repeat keys and numeric ids arrive this way. A
///   non-integral, NaN, infinite or out-of-`i64` value is not comparable: as a
///   key component the row is T5 `TYPE_MISMATCH`.
/// * everything else: not comparable.
pub fn cmp_form(value: &RawValue) -> Result<String, CmpFormError> {
    match value {
        RawValue::Text(text) => Ok(text.clone()),
        RawValue::Int(v) => Ok(v.to_string()),
        RawValue::Float(v) => integral_float_cmp_form(*v),
        RawValue::Decimal { scale, value } => Ok(decimal_cmp_form(*value, *scale)),
        RawValue::BigDec(text) => canonical_decimal_text(text),
        RawValue::Date(days) => {
            let (year, month, day) = crate::timefmt::civil_from_days(i64::from(*days));
            Ok(format!("{year:04}-{month:02}-{day:02}"))
        }
        RawValue::Bool(v) => Ok(if *v { "true".into() } else { "false".into() }),
        _ => Err(CmpFormError::NotComparable),
    }
}

/// Comparison form of an integral binary64 (H-258): the integer it is exactly
/// equal to. `2^63` is the first value `i64` cannot hold, so a float at or
/// above it has no `RAW_INT` form and stays not comparable.
fn integral_float_cmp_form(value: f64) -> Result<String, CmpFormError> {
    const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;
    if value.is_finite() && value.fract() == 0.0 && value.abs() < TWO_POW_63 {
        // `-0.0 as i64` is `0`, which is the form of `RAW_INT` 0.
        Ok((value as i64).to_string())
    } else {
        Err(CmpFormError::NotComparable)
    }
}

/// Comparison form of a scaled decimal: the value with `scale` fractional
/// digits, then without trailing zeros.
fn decimal_cmp_form(value: i128, scale: u8) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let scale = usize::from(scale);
    let mut text = if scale == 0 {
        digits
    } else if digits.len() > scale {
        let split = digits.len() - scale;
        format!("{}.{}", &digits[..split], &digits[split..])
    } else {
        format!("0.{}{}", "0".repeat(scale - digits.len()), digits)
    };
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "0" {
        return text;
    }
    if negative {
        format!("-{text}")
    } else {
        text
    }
}

/// Canonical form of a `RAW_BIGDEC` text: `-?digits(.digits)?` without
/// trailing zeros in the fraction.
fn canonical_decimal_text(text: &str) -> Result<String, CmpFormError> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(CmpFormError::MalformedDecimal);
    }
    let mut parts = body.split('.');
    let int_part = parts.next().unwrap_or("");
    let frac_part = parts.next();
    if parts.next().is_some() || int_part.is_empty() {
        return Err(CmpFormError::MalformedDecimal);
    }
    let int_trimmed = int_part.trim_start_matches('0');
    let int_part = if int_trimmed.is_empty() {
        "0"
    } else {
        int_trimmed
    };
    let mut out = String::from(int_part);
    if let Some(frac) = frac_part {
        let trimmed = frac.trim_end_matches('0');
        if !trimmed.is_empty() {
            out.push('.');
            out.push_str(trimmed);
        }
    }
    if out == "0" {
        return Ok(out);
    }
    Ok(if negative { format!("-{out}") } else { out })
}

/// `composite_key = u32(n) ‖ (u32(len) ‖ cmp_form)` per component, in the
/// declared order (docs/02 §A.9). With one component, `n = 1`.
pub fn composite_key(components: &[RawValue]) -> Result<Vec<u8>, CmpFormError> {
    let mut out = Vec::with_capacity(4 + components.len() * 16);
    out.extend_from_slice(&(components.len() as u32).to_be_bytes());
    for component in components {
        let form = cmp_form(component)?;
        out.extend_from_slice(&(form.len() as u32).to_be_bytes());
        out.extend_from_slice(form.as_bytes());
    }
    Ok(out)
}

/// Length-prefixed encoding `lp(x) = u32 BE(length) ‖ x`, used by the chain
/// binding (docs/20 §1.2.2) and by the idempotency key (docs/04 §5.3).
pub fn lp(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + text.len());
    out.extend_from_slice(&(text.len() as u32).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_not_trimmed() {
        assert_eq!(
            cmp_form(&RawValue::Text(" 4471 ".into())).unwrap(),
            " 4471 "
        );
    }

    #[test]
    fn integers_have_no_plus_or_leading_zeros() {
        assert_eq!(cmp_form(&RawValue::Int(4471)).unwrap(), "4471");
        assert_eq!(cmp_form(&RawValue::Int(-7)).unwrap(), "-7");
        assert_eq!(cmp_form(&RawValue::Int(0)).unwrap(), "0");
    }

    #[test]
    fn decimals_drop_trailing_zeros() {
        assert_eq!(
            cmp_form(&RawValue::Decimal {
                scale: 2,
                value: 720
            })
            .unwrap(),
            "7.2"
        );
        assert_eq!(
            cmp_form(&RawValue::Decimal { scale: 0, value: 7 }).unwrap(),
            "7"
        );
        assert_eq!(
            cmp_form(&RawValue::Decimal {
                scale: 3,
                value: -1500
            })
            .unwrap(),
            "-1.5"
        );
        assert_eq!(
            cmp_form(&RawValue::Decimal { scale: 2, value: 5 }).unwrap(),
            "0.05"
        );
        assert_eq!(cmp_form(&RawValue::BigDec("7.20".into())).unwrap(), "7.2");
        assert_eq!(cmp_form(&RawValue::BigDec("-0.0".into())).unwrap(), "0");
    }

    #[test]
    fn dates_and_booleans() {
        assert_eq!(cmp_form(&RawValue::Date(6281)).unwrap(), "1987-03-14");
        assert_eq!(cmp_form(&RawValue::Bool(true)).unwrap(), "true");
        assert_eq!(cmp_form(&RawValue::Bool(false)).unwrap(), "false");
    }

    #[test]
    fn other_types_are_not_comparable() {
        assert_eq!(cmp_form(&RawValue::Null), Err(CmpFormError::NotComparable));
        assert_eq!(
            cmp_form(&RawValue::Bytes(vec![1])),
            Err(CmpFormError::NotComparable)
        );
        assert_eq!(
            cmp_form(&RawValue::Time(0)),
            Err(CmpFormError::NotComparable)
        );
    }

    #[test]
    fn composite_key_is_length_prefixed() {
        let key = composite_key(&[RawValue::Text("4471".into())]).unwrap();
        assert_eq!(key, vec![0, 0, 0, 1, 0, 0, 0, 4, b'4', b'4', b'7', b'1']);
        let two = composite_key(&[RawValue::Int(1), RawValue::Int(2)]).unwrap();
        assert_eq!(two[..4], [0, 0, 0, 2]);
    }

    #[test]
    fn a_text_key_and_an_integer_key_agree() {
        // docs/02 §A.9: `goto --key DM.A=4471` finds the row whether the column
        // is the text "4471" or the integer 4471.
        let text = composite_key(&[RawValue::Text("4471".into())]).unwrap();
        let int = composite_key(&[RawValue::Int(4471)]).unwrap();
        assert_eq!(text, int);
        // An FK "04471" does not match a parent 4471.
        let padded = composite_key(&[RawValue::Text("04471".into())]).unwrap();
        assert_ne!(padded, int);
    }
}
