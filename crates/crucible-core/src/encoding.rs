//! The declared source encoding (docs/02 §A.3.1 rule 5, docs/04 §1.0.1, D12).
//!
//! The encoding is **declared, never guessed**. A text that does not decode
//! with the declared encoding is captured as `RAW_BYTES` and an
//! `ENCODING_INVALID` defect is recorded; it is never repaired, replaced or
//! sniffed (docs/02 §A.3.1 rule 5).
//!
//! The closed set implemented here is the one that needs no new dependency:
//! `utf-8`, `ascii`, `windows-1252` and `iso-8859-1`. A declared encoding
//! outside the set is **refused** (`INVALID_ARGUMENT`), never approximated;
//! see IMPLEMENTATION_NOTES.md Q-33.
//!
//! This module lives in `core` because every source adapter that reads text
//! (`xpt-v5`, `csv-rfc4180`, `sqlite`, `odm-1.3.2`) must decode with the same
//! rules and the same closed set.

use crate::error::{CrucibleError, ErrorCode, Result};

/// A declared source encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Encoding {
    /// `utf-8`.
    Utf8,
    /// `ascii`: the 7-bit subset; a byte ≥ 0x80 does not decode.
    Ascii,
    /// `windows-1252`.
    Windows1252,
    /// `iso-8859-1`: every byte decodes to `U+0000`–`U+00FF`.
    Iso8859_1,
}

impl Encoding {
    /// Every encoding of the closed set, in canonical order.
    pub const ALL: [Encoding; 4] = [
        Encoding::Utf8,
        Encoding::Ascii,
        Encoding::Windows1252,
        Encoding::Iso8859_1,
    ];

    /// Canonical name, as written in the source declaration and in the
    /// extract manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Ascii => "ascii",
            Encoding::Windows1252 => "windows-1252",
            Encoding::Iso8859_1 => "iso-8859-1",
        }
    }

    /// Parses a declared name. The comparison is case-insensitive and accepts
    /// the usual spellings of the same four encodings; an unknown name is
    /// refused, never guessed.
    pub fn parse(name: &str) -> Result<Encoding> {
        let lower = name.trim().to_ascii_lowercase();
        let encoding = match lower.as_str() {
            "utf-8" | "utf8" => Encoding::Utf8,
            "ascii" | "us-ascii" => Encoding::Ascii,
            "windows-1252" | "cp1252" | "win-1252" => Encoding::Windows1252,
            "iso-8859-1" | "iso8859-1" | "iso_8859-1" | "latin1" | "latin-1" => Encoding::Iso8859_1,
            _ => {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                    "source.encoding: not one of utf-8, ascii, windows-1252, iso-8859-1",
                ))
            }
        };
        Ok(encoding)
    }

    /// Decodes `bytes` with the declared encoding.
    ///
    /// `Err` carries the offset of the first byte that does not decode; it
    /// never carries the bytes themselves (docs/14 §5.1).
    pub fn decode(self, bytes: &[u8]) -> core::result::Result<String, Undecodable> {
        match self {
            Encoding::Utf8 => match std::str::from_utf8(bytes) {
                Ok(text) => Ok(text.to_string()),
                Err(err) => Err(Undecodable {
                    offset: err.valid_up_to(),
                }),
            },
            Encoding::Ascii => match bytes.iter().position(|byte| *byte >= 0x80) {
                None => Ok(String::from_utf8_lossy(bytes).into_owned()),
                Some(offset) => Err(Undecodable { offset }),
            },
            Encoding::Iso8859_1 => Ok(bytes.iter().map(|byte| *byte as char).collect()),
            Encoding::Windows1252 => {
                let mut text = String::with_capacity(bytes.len());
                for (offset, byte) in bytes.iter().enumerate() {
                    match cp1252(*byte) {
                        Some(ch) => text.push(ch),
                        None => return Err(Undecodable { offset }),
                    }
                }
                Ok(text)
            }
        }
    }
}

/// The bytes did not decode with the declared encoding.
///
/// It carries the offset of the first offending byte and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Undecodable {
    /// Offset of the first byte that does not decode.
    pub offset: usize,
}

/// `windows-1252` byte → code point.
///
/// The five bytes that `windows-1252` leaves undefined (`0x81`, `0x8D`,
/// `0x8F`, `0x90`, `0x9D`) return `None`: they do not decode, so the cell is
/// captured as `RAW_BYTES` with `ENCODING_INVALID` instead of being silently
/// mapped to a C1 control character (IMPLEMENTATION_NOTES.md D-23).
fn cp1252(byte: u8) -> Option<char> {
    if !(0x80..0xA0).contains(&byte) {
        // ASCII and the Latin-1 range are identical in windows-1252.
        return Some(byte as char);
    }
    const HIGH: [u16; 32] = [
        0x20AC, 0x0000, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x0000, 0x017D, 0x0000, 0x0000, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
        0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x0000, 0x017E, 0x0178,
    ];
    let code = HIGH[usize::from(byte - 0x80)];
    if code == 0 {
        None
    } else {
        char::from_u32(u32::from(code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closed_set_is_the_documented_one() {
        let names: Vec<&str> = Encoding::ALL.iter().map(|e| e.as_str()).collect();
        assert_eq!(names, vec!["utf-8", "ascii", "windows-1252", "iso-8859-1"]);
    }

    #[test]
    fn declared_names_are_parsed_case_insensitively_and_unknown_ones_refused() {
        assert_eq!(Encoding::parse("UTF-8").unwrap(), Encoding::Utf8);
        assert_eq!(Encoding::parse("utf8").unwrap(), Encoding::Utf8);
        assert_eq!(
            Encoding::parse("Windows-1252").unwrap(),
            Encoding::Windows1252
        );
        assert_eq!(Encoding::parse("cp1252").unwrap(), Encoding::Windows1252);
        assert_eq!(Encoding::parse("latin1").unwrap(), Encoding::Iso8859_1);
        let err = Encoding::parse("auto").unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        assert!(Encoding::parse("shift_jis").is_err());
    }

    #[test]
    fn utf8_keeps_the_text_exactly_as_it_was() {
        // NFD and NFC are different RAW values (docs/02 §A.3.1 rule 1).
        let nfd = "Jose\u{0301}".as_bytes();
        let nfc = "Jos\u{00e9}".as_bytes();
        assert_eq!(Encoding::Utf8.decode(nfd).unwrap(), "Jose\u{0301}");
        assert_eq!(Encoding::Utf8.decode(nfc).unwrap(), "Jos\u{00e9}");
        assert_ne!(
            Encoding::Utf8.decode(nfd).unwrap(),
            Encoding::Utf8.decode(nfc).unwrap()
        );
    }

    #[test]
    fn a_byte_that_does_not_decode_is_reported_with_its_offset() {
        // 0xE9 is `é` in windows-1252 and invalid in UTF-8 (BP-03).
        let bytes = b"Parac\xE9tamol";
        let err = Encoding::Utf8.decode(bytes).unwrap_err();
        assert_eq!(err.offset, 5);
        assert_eq!(
            Encoding::Windows1252.decode(bytes).unwrap(),
            "Parac\u{e9}tamol"
        );
    }

    #[test]
    fn ascii_refuses_every_byte_from_0x80() {
        assert!(Encoding::Ascii.decode(b"plain").is_ok());
        assert_eq!(Encoding::Ascii.decode(b"a\x80").unwrap_err().offset, 1);
    }

    #[test]
    fn windows_1252_maps_the_specials_and_refuses_the_undefined_bytes() {
        assert_eq!(Encoding::Windows1252.decode(b"\x80").unwrap(), "\u{20AC}");
        assert_eq!(Encoding::Windows1252.decode(b"\x93").unwrap(), "\u{201C}");
        assert_eq!(Encoding::Windows1252.decode(b"\xE9").unwrap(), "\u{e9}");
        for undefined in [0x81u8, 0x8D, 0x8F, 0x90, 0x9D] {
            assert!(
                Encoding::Windows1252.decode(&[undefined]).is_err(),
                "0x{undefined:02X} must not decode"
            );
        }
    }

    #[test]
    fn iso_8859_1_decodes_every_byte() {
        assert_eq!(Encoding::Iso8859_1.decode(b"\xE9").unwrap(), "\u{e9}");
        assert_eq!(Encoding::Iso8859_1.decode(b"\x80").unwrap(), "\u{80}");
        assert_eq!(Encoding::Iso8859_1.decode(b"\xFF").unwrap(), "\u{ff}");
    }

    #[test]
    fn the_empty_text_decodes_in_every_encoding() {
        for encoding in Encoding::ALL {
            assert_eq!(encoding.decode(b"").unwrap(), "");
        }
    }
}
