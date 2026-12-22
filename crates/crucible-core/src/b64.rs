//! Base64url, base32 and hex, implemented in house.
//!
//! The canonical encodings of CRUCIBLE are small enough to review in one
//! sitting and sit on the auditable path (docs/14 §10: JCS and Merkle are
//! in-house for the same reason).
//!
//! * `b3:` digests are **base64url without padding** (docs/20 §0).
//! * idempotency keys are **lowercase base32 without padding** (docs/04 §5.3,
//!   H-214).

use std::fmt;

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const B32_LOWER: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Error of a decoding operation. It never carries the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError {
    /// Position (in input bytes) of the first invalid character.
    pub position: usize,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid encoding at byte {}", self.position)
    }
}

impl std::error::Error for DecodeError {}

/// Encodes `bytes` as base64url without padding (RFC 4648 §5).
pub fn base64url_nopad(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (chunks, rest) = bytes.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(B64URL[(n >> 18) as usize & 63] as char);
        out.push(B64URL[(n >> 12) as usize & 63] as char);
        out.push(B64URL[(n >> 6) as usize & 63] as char);
        out.push(B64URL[n as usize & 63] as char);
    }
    match rest.len() {
        1 => {
            let n = u32::from(rest[0]) << 16;
            out.push(B64URL[(n >> 18) as usize & 63] as char);
            out.push(B64URL[(n >> 12) as usize & 63] as char);
        }
        2 => {
            let n = (u32::from(rest[0]) << 16) | (u32::from(rest[1]) << 8);
            out.push(B64URL[(n >> 18) as usize & 63] as char);
            out.push(B64URL[(n >> 12) as usize & 63] as char);
            out.push(B64URL[(n >> 6) as usize & 63] as char);
        }
        _ => {}
    }
    out
}

/// Decodes base64url without padding.
pub fn base64url_nopad_decode(text: &str) -> Result<Vec<u8>, DecodeError> {
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for (i, ch) in text.bytes().enumerate() {
        let value = match ch {
            b'A'..=b'Z' => u32::from(ch - b'A'),
            b'a'..=b'z' => u32::from(ch - b'a') + 26,
            b'0'..=b'9' => u32::from(ch - b'0') + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return Err(DecodeError { position: i }),
        };
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    if bits >= 6 || (acc & ((1 << bits) - 1)) != 0 {
        return Err(DecodeError {
            position: text.len(),
        });
    }
    Ok(out)
}

/// Encodes `bytes` as lowercase base32 without padding (RFC 4648).
pub fn base32_lower_nopad(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut acc: u64 = 0;
    let mut bits: u32 = 0;
    for byte in bytes {
        acc = (acc << 8) | u64::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32_LOWER[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32_LOWER[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// Encodes `bytes` as lowercase hexadecimal.
pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX_LOWER[(byte >> 4) as usize] as char);
        out.push(HEX_LOWER[(byte & 0x0F) as usize] as char);
    }
    out
}

/// Decodes lowercase or uppercase hexadecimal.
pub fn hex_decode(text: &str) -> Result<Vec<u8>, DecodeError> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(DecodeError {
            position: bytes.len(),
        });
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for (i, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_value(pair[0]).ok_or(DecodeError { position: i * 2 })?;
        let lo = hex_value(pair[1]).ok_or(DecodeError {
            position: i * 2 + 1,
        })?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_matches_rfc4648_vectors() {
        // RFC 4648 §10 test vectors, base64url alphabet, padding removed.
        assert_eq!(base64url_nopad(b""), "");
        assert_eq!(base64url_nopad(b"f"), "Zg");
        assert_eq!(base64url_nopad(b"fo"), "Zm8");
        assert_eq!(base64url_nopad(b"foo"), "Zm9v");
        assert_eq!(base64url_nopad(b"foob"), "Zm9vYg");
        assert_eq!(base64url_nopad(b"fooba"), "Zm9vYmE");
        assert_eq!(base64url_nopad(b"foobar"), "Zm9vYmFy");
        // The URL alphabet differs from standard base64 in the last two.
        assert_eq!(base64url_nopad(&[0xFB, 0xFF]), "-_8");
    }

    #[test]
    fn base64url_round_trips() {
        for len in 0..40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
            let text = base64url_nopad(&bytes);
            assert_eq!(base64url_nopad_decode(&text).unwrap(), bytes, "len {len}");
        }
    }

    #[test]
    fn base32_matches_rfc4648_vectors() {
        assert_eq!(base32_lower_nopad(b""), "");
        assert_eq!(base32_lower_nopad(b"f"), "my");
        assert_eq!(base32_lower_nopad(b"fo"), "mzxq");
        assert_eq!(base32_lower_nopad(b"foo"), "mzxw6");
        assert_eq!(base32_lower_nopad(b"foob"), "mzxw6yq");
        assert_eq!(base32_lower_nopad(b"fooba"), "mzxw6ytb");
        assert_eq!(base32_lower_nopad(b"foobar"), "mzxw6ytboi");
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(hex_lower(&[0x00, 0x0f, 0xff]), "000fff");
        assert_eq!(hex_decode("000FFF").unwrap(), vec![0x00, 0x0f, 0xff]);
        assert!(hex_decode("abc").is_err());
        assert!(hex_decode("zz").is_err());
    }
}
