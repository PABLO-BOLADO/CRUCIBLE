//! Exact decimals (docs/21 §0.5, §0.5.1, §3.1).
//!
//! * Arithmetic is exact, in `i128` unscaled values with a scale of 0-38.
//! * Rounding is `HALF_EVEN` (default) or `HALF_UP`, on the magnitude.
//! * The binary64 → decimal conversion follows the exact algorithm of §0.5.1:
//!   it never goes through text or through another floating-point operation.

use super::biguint::BigUint;
use crucible_core::taxonomy::ReasonCode;
use std::cmp::Ordering;

/// The two rounding modes the operations may declare (docs/21 §0.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Rounding {
    /// Halves to the even digit.
    HalfEven,
    /// Halves away from zero.
    HalfUp,
}

impl Rounding {
    /// The identifier used in the plan and in the rulepack.
    pub const fn as_str(self) -> &'static str {
        match self {
            Rounding::HalfEven => "HALF_EVEN",
            Rounding::HalfUp => "HALF_UP",
        }
    }

    /// Parses the identifier.
    pub fn parse(text: &str) -> Option<Rounding> {
        match text {
            "HALF_EVEN" => Some(Rounding::HalfEven),
            "HALF_UP" => Some(Rounding::HalfUp),
            _ => None,
        }
    }
}

/// The largest scale a decimal may carry (docs/02 §A.3, docs/21 §0.5).
pub const MAX_SCALE: u8 = 38;

/// An exact decimal: `value / 10^scale`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    /// Fractional digits, 0-38.
    pub scale: u8,
    /// Unscaled value.
    pub value: i128,
}

/// The limit of §0.5: a result that does not fit in 38 digits is an error.
fn limit() -> BigUint {
    BigUint::pow10(38)
}

/// Binary64 → decimal, with the exact algorithm of docs/21 §0.5.1.
pub fn float_to_decimal(x: f64, scale: u8, rounding: Rounding) -> Result<Decimal, ReasonCode> {
    if scale > MAX_SCALE {
        return Err(ReasonCode::LengthExceeded);
    }
    if !x.is_finite() {
        return Err(ReasonCode::TypeMismatch);
    }
    let bits = x.to_bits();
    let negative = (bits >> 63) == 1;
    let exponent = ((bits >> 52) & 0x7FF) as i32;
    let fraction = bits & 0x000F_FFFF_FFFF_FFFF;
    let (mantissa, power) = if exponent == 0 {
        (fraction, -1074i32)
    } else {
        ((1u64 << 52) | fraction, exponent - 1075)
    };
    if mantissa == 0 {
        // ±0 → 0 (rule 6).
        return Ok(Decimal { scale, value: 0 });
    }

    let mut numerator = BigUint::from_u64(mantissa).mul(&BigUint::pow10(u32::from(scale)));
    let mut denominator = BigUint::one();
    if power >= 0 {
        numerator.shl_assign(power as u32);
    } else {
        denominator.shl_assign((-power) as u32);
    }
    let (mut quotient, remainder) = numerator.divmod(&denominator);
    let mut twice_remainder = remainder.clone();
    twice_remainder.shl_assign(1);
    match twice_remainder.cmp(&denominator) {
        Ordering::Less => {}
        Ordering::Greater => quotient = quotient.add(&BigUint::one()),
        Ordering::Equal => {
            if rounding == Rounding::HalfUp || quotient.is_odd() {
                quotient = quotient.add(&BigUint::one());
            }
        }
    }
    if quotient >= limit() {
        return Err(ReasonCode::LengthExceeded);
    }
    let magnitude = quotient.to_u128().ok_or(ReasonCode::LengthExceeded)? as i128;
    let value = if negative { -magnitude } else { magnitude };
    Ok(Decimal { scale, value })
}

/// Changes the scale of an unscaled value, rounding when precision is lost.
pub fn rescale(
    value: i128,
    from_scale: u8,
    to_scale: u8,
    rounding: Rounding,
) -> Result<i128, ReasonCode> {
    if to_scale > MAX_SCALE || from_scale > MAX_SCALE {
        return Err(ReasonCode::LengthExceeded);
    }
    if to_scale >= from_scale {
        let factor = 10i128.pow(u32::from(to_scale - from_scale));
        return value.checked_mul(factor).ok_or(ReasonCode::LengthExceeded);
    }
    let divisor = 10u128.pow(u32::from(from_scale - to_scale));
    let magnitude = value.unsigned_abs();
    let quotient = magnitude / divisor;
    let remainder = magnitude % divisor;
    let rounded = if remainder * 2 > divisor {
        quotient + 1
    } else if remainder * 2 == divisor {
        if rounding == Rounding::HalfUp || quotient % 2 == 1 {
            quotient + 1
        } else {
            quotient
        }
    } else {
        quotient
    };
    let rounded = i128::try_from(rounded).map_err(|_| ReasonCode::LengthExceeded)?;
    Ok(if value < 0 { -rounded } else { rounded })
}

/// The canonical text of a decimal (docs/21 §3.1): `.` as decimal point,
/// exactly `scale` decimals, no thousands separator, scale 0 without a point.
pub fn decimal_text(scale: u8, value: i128) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let scale = usize::from(scale);
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if scale == 0 {
        out.push_str(&digits);
        return out;
    }
    if digits.len() > scale {
        out.push_str(&digits[..digits.len() - scale]);
        out.push('.');
        out.push_str(&digits[digits.len() - scale..]);
    } else {
        out.push_str("0.");
        out.push_str(&"0".repeat(scale - digits.len()));
        out.push_str(&digits);
    }
    out
}

/// Parses a text into an unscaled value and its scale, with the grammar of
/// docs/21 §3: `[+-]? digits (group_sep digits{3})* (decimal_sep digits+)?`.
pub fn parse_text(
    text: &str,
    decimal_sep: char,
    group_sep: Option<char>,
) -> Result<(u8, i128), ReasonCode> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if body.is_empty() {
        return Err(ReasonCode::TypeMismatch);
    }
    let (integer_part, fraction_part) = match body.split_once(decimal_sep) {
        Some((integer, fraction)) => {
            if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ReasonCode::TypeMismatch);
            }
            (integer, Some(fraction))
        }
        None => (body, None),
    };
    let integer_digits = grouped_digits(integer_part, group_sep)?;
    if integer_digits.is_empty() {
        return Err(ReasonCode::TypeMismatch);
    }
    let scale = fraction_part.map(|f| f.len()).unwrap_or(0);
    if scale > usize::from(MAX_SCALE) {
        return Err(ReasonCode::LengthExceeded);
    }
    let mut digits = integer_digits;
    if let Some(fraction) = fraction_part {
        digits.push_str(fraction);
    }
    let magnitude: i128 = digits.parse().map_err(|_| ReasonCode::LengthExceeded)?;
    let value = if negative && magnitude != 0 {
        -magnitude
    } else {
        magnitude
    };
    Ok((scale as u8, value))
}

/// The digits of an integer part, checking the grouping of §3.
fn grouped_digits(text: &str, group_sep: Option<char>) -> Result<String, ReasonCode> {
    match group_sep {
        None => {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ReasonCode::TypeMismatch);
            }
            Ok(text.to_string())
        }
        Some(separator) => {
            let groups: Vec<&str> = text.split(separator).collect();
            if groups
                .iter()
                .any(|group| group.is_empty() || !group.bytes().all(|byte| byte.is_ascii_digit()))
            {
                return Err(ReasonCode::TypeMismatch);
            }
            // The first group has 1 to 3 digits; the others have exactly 3.
            if groups[0].len() > 3 || groups[1..].iter().any(|group| group.len() != 3) {
                return Err(ReasonCode::TypeMismatch);
            }
            Ok(groups.concat())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(x: f64, scale: u8, rounding: Rounding) -> String {
        let value = float_to_decimal(x, scale, rounding).expect("a decimal");
        decimal_text(value.scale, value.value)
    }

    #[test]
    fn the_mandatory_float_vectors_of_docs_21_0_5_1() {
        // | Float | d | HALF_EVEN | HALF_UP |
        assert_eq!(decimal(2.675, 2, Rounding::HalfEven), "2.67");
        assert_eq!(decimal(2.675, 2, Rounding::HalfUp), "2.67");
        assert_eq!(decimal(1.005, 2, Rounding::HalfEven), "1.00");
        assert_eq!(decimal(1.005, 2, Rounding::HalfUp), "1.00");
        assert_eq!(decimal(0.125, 2, Rounding::HalfEven), "0.12");
        assert_eq!(decimal(0.125, 2, Rounding::HalfUp), "0.13");
        assert_eq!(decimal(1e-7, 8, Rounding::HalfEven), "0.00000010");
        assert_eq!(decimal(1e-7, 8, Rounding::HalfUp), "0.00000010");
        assert_eq!(decimal(1e-7, 7, Rounding::HalfEven), "0.0000001");
        assert_eq!(decimal(1e-7, 7, Rounding::HalfUp), "0.0000001");
        // 2^53+1 does not exist in binary64: the source already lost the +1.
        assert_eq!(
            decimal(9007199254740993.0, 0, Rounding::HalfEven),
            "9007199254740992"
        );
        assert_eq!(decimal(-0.5, 0, Rounding::HalfEven), "0");
        assert_eq!(decimal(-0.5, 0, Rounding::HalfUp), "-1");
        assert_eq!(
            decimal(5e-324, 38, Rounding::HalfEven),
            format!("0.{}", "0".repeat(38))
        );
    }

    #[test]
    fn non_finite_values_and_the_38_digit_limit() {
        assert_eq!(
            float_to_decimal(f64::NAN, 2, Rounding::HalfEven),
            Err(ReasonCode::TypeMismatch)
        );
        assert_eq!(
            float_to_decimal(f64::INFINITY, 2, Rounding::HalfEven),
            Err(ReasonCode::TypeMismatch)
        );
        // 1e38 as a binary64 is 99999999999999997748809823456034029568, which is
        // below 10^38 and therefore valid; 1e39 is not.
        assert_eq!(
            float_to_decimal(1e38, 0, Rounding::HalfEven)
                .map(|d| decimal_text(d.scale, d.value))
                .ok(),
            Some("99999999999999997748809823456034029568".to_string())
        );
        assert_eq!(
            float_to_decimal(1e39, 0, Rounding::HalfEven),
            Err(ReasonCode::LengthExceeded)
        );
        // Negative zero is zero.
        assert_eq!(decimal(-0.0, 3, Rounding::HalfEven), "0.000");
    }

    #[test]
    fn rescaling_rounds_on_the_magnitude() {
        // 1.005 as an exact decimal, scale 3 → scale 2
        assert_eq!(rescale(1005, 3, 2, Rounding::HalfEven), Ok(100));
        assert_eq!(rescale(1005, 3, 2, Rounding::HalfUp), Ok(101));
        assert_eq!(rescale(-1005, 3, 2, Rounding::HalfUp), Ok(-101));
        assert_eq!(rescale(1015, 3, 2, Rounding::HalfEven), Ok(102));
        assert_eq!(rescale(1025, 3, 2, Rounding::HalfEven), Ok(102));
        assert_eq!(rescale(7, 0, 2, Rounding::HalfEven), Ok(700));
    }

    #[test]
    fn the_canonical_text_of_a_decimal() {
        assert_eq!(decimal_text(2, 720), "7.20");
        assert_eq!(decimal_text(2, -50), "-0.50");
        assert_eq!(decimal_text(0, 5), "5");
        assert_eq!(decimal_text(3, 7), "0.007");
        assert_eq!(decimal_text(0, 0), "0");
    }

    #[test]
    fn the_text_grammar_of_cast_to_number() {
        assert_eq!(parse_text("7.20", '.', None), Ok((2, 720)));
        assert_eq!(parse_text("-0", '.', None), Ok((0, 0)));
        assert_eq!(parse_text("+12", '.', None), Ok((0, 12)));
        assert_eq!(
            parse_text("1,234,567.89", '.', Some(',')),
            Ok((2, 123_456_789))
        );
        // No spaces, no scientific notation, no wrong grouping.
        assert!(parse_text("1 234", '.', None).is_err());
        assert!(parse_text("1e3", '.', None).is_err());
        assert!(parse_text("12,34", '.', Some(',')).is_err());
        assert!(parse_text("1234,567", '.', Some(',')).is_err());
        assert!(parse_text("1.", '.', None).is_err());
        assert!(parse_text("", '.', None).is_err());
        assert!(parse_text("1.2.3", '.', None).is_err());
    }
}
