//! Arbitrary-precision unsigned integers (docs/21 §0.5.1).
//!
//! The exact binary64 → decimal algorithm needs integer arithmetic beyond
//! `u128`: `m · 2^E · 10^d` with `E` up to 971. No big-integer crate is in the
//! offline inventory of docs/14 §10, so this is the smallest correct
//! implementation: little-endian `u32` limbs, schoolbook multiplication and
//! binary long division. It is used only by the transformer and is covered by
//! the vectors of `tests/vectors/ops.jsonl`.

use std::cmp::Ordering;
use std::fmt;

/// An unsigned integer of arbitrary size.
#[derive(Clone, PartialEq, Eq)]
pub struct BigUint {
    /// Little-endian limbs; no trailing zero limb.
    limbs: Vec<u32>,
}

impl fmt::Debug for BigUint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BigUint({})", self.to_decimal_string())
    }
}

impl BigUint {
    /// Zero.
    pub fn zero() -> BigUint {
        BigUint { limbs: Vec::new() }
    }

    /// One.
    pub fn one() -> BigUint {
        BigUint::from_u64(1)
    }

    /// From a `u64`.
    pub fn from_u64(value: u64) -> BigUint {
        let mut out = BigUint {
            limbs: vec![value as u32, (value >> 32) as u32],
        };
        out.trim();
        out
    }

    /// From a `u128`.
    pub fn from_u128(value: u128) -> BigUint {
        let mut out = BigUint {
            limbs: vec![
                value as u32,
                (value >> 32) as u32,
                (value >> 64) as u32,
                (value >> 96) as u32,
            ],
        };
        out.trim();
        out
    }

    /// `10^exponent`.
    pub fn pow10(exponent: u32) -> BigUint {
        let mut out = BigUint::one();
        for _ in 0..exponent {
            out.mul_small_assign(10);
        }
        out
    }

    /// `true` when the value is zero.
    pub fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    /// `true` when the value is odd.
    pub fn is_odd(&self) -> bool {
        self.limbs.first().is_some_and(|limb| limb & 1 == 1)
    }

    /// Number of significant bits.
    pub fn bits(&self) -> u32 {
        match self.limbs.last() {
            None => 0,
            Some(top) => (self.limbs.len() as u32 - 1) * 32 + (32 - top.leading_zeros()),
        }
    }

    /// Bit `index`, counted from the least significant.
    fn bit(&self, index: u32) -> bool {
        let limb = (index / 32) as usize;
        match self.limbs.get(limb) {
            None => false,
            Some(value) => (value >> (index % 32)) & 1 == 1,
        }
    }

    fn set_bit(&mut self, index: u32) {
        let limb = (index / 32) as usize;
        if self.limbs.len() <= limb {
            self.limbs.resize(limb + 1, 0);
        }
        self.limbs[limb] |= 1 << (index % 32);
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    /// Multiplies in place by a small factor.
    pub fn mul_small_assign(&mut self, factor: u32) {
        if factor == 0 {
            self.limbs.clear();
            return;
        }
        let mut carry: u64 = 0;
        for limb in &mut self.limbs {
            let product = u64::from(*limb) * u64::from(factor) + carry;
            *limb = product as u32;
            carry = product >> 32;
        }
        if carry > 0 {
            self.limbs.push(carry as u32);
        }
        self.trim();
    }

    /// Shifts left by `shift` bits, in place.
    pub fn shl_assign(&mut self, shift: u32) {
        if self.is_zero() || shift == 0 {
            return;
        }
        let whole = (shift / 32) as usize;
        let part = shift % 32;
        let mut out = vec![0u32; whole];
        if part == 0 {
            out.extend_from_slice(&self.limbs);
        } else {
            let mut carry = 0u32;
            for limb in &self.limbs {
                out.push((limb << part) | carry);
                carry = limb >> (32 - part);
            }
            if carry > 0 {
                out.push(carry);
            }
        }
        self.limbs = out;
        self.trim();
    }

    /// Sum of two values.
    pub fn add(&self, other: &BigUint) -> BigUint {
        let mut out = Vec::with_capacity(self.limbs.len().max(other.limbs.len()) + 1);
        let mut carry: u64 = 0;
        for index in 0..self.limbs.len().max(other.limbs.len()) {
            let left = u64::from(self.limbs.get(index).copied().unwrap_or(0));
            let right = u64::from(other.limbs.get(index).copied().unwrap_or(0));
            let sum = left + right + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        let mut value = BigUint { limbs: out };
        value.trim();
        value
    }

    /// Product of two values.
    pub fn mul(&self, other: &BigUint) -> BigUint {
        if self.is_zero() || other.is_zero() {
            return BigUint::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, left) in self.limbs.iter().enumerate() {
            let mut carry: u64 = 0;
            for (j, right) in other.limbs.iter().enumerate() {
                let product = u64::from(*left) * u64::from(*right) + u64::from(out[i + j]) + carry;
                out[i + j] = product as u32;
                carry = product >> 32;
            }
            let mut index = i + other.limbs.len();
            while carry > 0 {
                let sum = u64::from(out[index]) + carry;
                out[index] = sum as u32;
                carry = sum >> 32;
                index += 1;
            }
        }
        let mut value = BigUint { limbs: out };
        value.trim();
        value
    }

    /// Difference, when `self >= other`.
    pub fn sub(&self, other: &BigUint) -> BigUint {
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow: i64 = 0;
        for index in 0..self.limbs.len() {
            let left = i64::from(self.limbs[index]);
            let right = i64::from(other.limbs.get(index).copied().unwrap_or(0));
            let mut difference = left - right - borrow;
            if difference < 0 {
                difference += 1 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(difference as u32);
        }
        let mut value = BigUint { limbs: out };
        value.trim();
        value
    }

    /// Quotient and remainder; the divisor must not be zero.
    ///
    /// Binary long division: correct for every input, and fast enough for the
    /// operands of §0.5.1 (at most about 1 100 bits).
    pub fn divmod(&self, divisor: &BigUint) -> (BigUint, BigUint) {
        assert!(!divisor.is_zero(), "division by zero");
        if self < divisor {
            return (BigUint::zero(), self.clone());
        }
        let mut quotient = BigUint::zero();
        let mut remainder = BigUint::zero();
        for index in (0..self.bits()).rev() {
            remainder.shl_assign(1);
            if self.bit(index) {
                if remainder.limbs.is_empty() {
                    remainder.limbs.push(1);
                } else {
                    remainder.limbs[0] |= 1;
                }
            }
            if &remainder >= divisor {
                remainder = remainder.sub(divisor);
                quotient.set_bit(index);
            }
        }
        quotient.trim();
        remainder.trim();
        (quotient, remainder)
    }

    /// The value as a `u128`, when it fits.
    pub fn to_u128(&self) -> Option<u128> {
        if self.limbs.len() > 4 {
            return None;
        }
        let mut value: u128 = 0;
        for (index, limb) in self.limbs.iter().enumerate() {
            value |= u128::from(*limb) << (32 * index);
        }
        Some(value)
    }

    /// The value in decimal, without leading zeros.
    pub fn to_decimal_string(&self) -> String {
        if self.is_zero() {
            return "0".to_string();
        }
        let ten = BigUint::from_u64(10);
        let mut digits = Vec::new();
        let mut rest = self.clone();
        while !rest.is_zero() {
            let (quotient, remainder) = rest.divmod(&ten);
            digits.push(b'0' + remainder.to_u128().unwrap_or(0) as u8);
            rest = quotient;
        }
        digits.reverse();
        String::from_utf8(digits).unwrap_or_default()
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, other: &BigUint) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BigUint {
    fn cmp(&self, other: &BigUint) -> Ordering {
        match self.limbs.len().cmp(&other.limbs.len()) {
            Ordering::Equal => {
                for index in (0..self.limbs.len()).rev() {
                    match self.limbs[index].cmp(&other.limbs[index]) {
                        Ordering::Equal => {}
                        other => return other,
                    }
                }
                Ordering::Equal
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_values_behave_like_u128() {
        for (left, right) in [
            (0u128, 1u128),
            (1, 1),
            (10, 3),
            (u128::MAX, 7),
            (123_456, 789),
        ] {
            let a = BigUint::from_u128(left);
            let b = BigUint::from_u128(right);
            let (quotient, remainder) = a.divmod(&b);
            assert_eq!(
                quotient.mul(&b).add(&remainder),
                a,
                "{left} / {right}: q*r + r == a"
            );
            if right != 0 {
                assert!(remainder < b, "{left} % {right} < {right}");
                assert_eq!(quotient.to_u128(), Some(left / right));
                assert_eq!(remainder.to_u128(), Some(left % right));
            }
        }
    }

    #[test]
    fn powers_of_ten_and_shifts() {
        assert_eq!(BigUint::pow10(0).to_decimal_string(), "1");
        assert_eq!(
            BigUint::pow10(38).to_decimal_string(),
            "1".to_string() + &"0".repeat(38)
        );
        let mut value = BigUint::one();
        value.shl_assign(100);
        assert_eq!(value.bits(), 101);
        assert_eq!(value.to_decimal_string(), "1267650600228229401496703205376");
    }

    #[test]
    fn multiplication_and_addition_are_exact() {
        let a = BigUint::from_u128(u128::MAX);
        let b = BigUint::from_u128(u128::MAX);
        let product = a.mul(&b);
        // (2^128 - 1)^2 = 2^256 - 2^129 + 1
        let mut expected = BigUint::one();
        expected.shl_assign(256);
        let twice = BigUint::one().shl_clone(129);
        let expected = expected.sub(&twice).add(&BigUint::one());
        assert_eq!(product, expected);
        assert_eq!(product.to_decimal_string().len(), 78);
    }

    #[test]
    fn comparison_and_subtraction() {
        let a = BigUint::from_u64(1000);
        let b = BigUint::from_u64(999);
        assert!(a > b);
        assert_eq!(a.sub(&b).to_u128(), Some(1));
        assert_eq!(b.sub(&b).to_u128(), Some(0));
        let big = BigUint::pow10(40);
        assert!(big > a);
        assert_eq!(big.sub(&BigUint::one()).to_decimal_string(), "9".repeat(40));
    }

    impl BigUint {
        /// A shifted copy, for the tests.
        fn shl_clone(&self, shift: u32) -> BigUint {
            let mut out = self.clone();
            out.shl_assign(shift);
            out
        }
    }
}
