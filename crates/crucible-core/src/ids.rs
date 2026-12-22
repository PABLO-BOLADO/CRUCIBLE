//! Identifiers and addresses (docs/02 Part B, docs/04 §5.3, docs/20 §0.2).
//!
//! * [`CellAddr`] is the machine address that goes into digests and audit
//!   events: 12 bytes, big-endian, in the order `object, row, col`.
//! * The **readable address** is spreadsheet A1 notation over the *sorted
//!   extract*: `<object>!<Column><Row>` with a **bijective** base-26 column and
//!   `row_ordinal + 1`.
//! * The block is **derived** from the address (`(row − 1) div rows_per_block`)
//!   and never carried by it, so changing `rows_per_block` does not break an
//!   address already cited in a signed report.
//! * Identifiers have a single assigner (docs/20 §0.2): the project id is
//!   chosen by its creator, `run_<n>` is assigned by the engine host, and an
//!   event id is its position in its chain.

use crate::b64;
use crate::canonical::{composite_key, lp, RawValue};
use crate::error::{CrucibleError, ErrorCode, Result};
use crate::hash::{DigestKeys, Hash};
use crate::taxonomy::ReasonCode;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Machine address of a cell of A (docs/02 §B.1.1).
///
/// `object` is the index of the source object in byte order of the name, `row`
/// is the 0-based `row_ordinal` after sorting by total key, and `col` is the
/// 0-based `col_ordinal`. It is never stored: it is derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellAddr {
    /// Index of the source object.
    pub object: u16,
    /// 0-based row ordinal within the object in the extract.
    pub row: u64,
    /// 0-based column ordinal within the object.
    pub col: u16,
}

impl CellAddr {
    /// The 12-byte big-endian encoding used in digests and audit events.
    pub fn to_be_bytes(&self) -> [u8; 12] {
        let mut out = [0u8; 12];
        out[..2].copy_from_slice(&self.object.to_be_bytes());
        out[2..10].copy_from_slice(&self.row.to_be_bytes());
        out[10..12].copy_from_slice(&self.col.to_be_bytes());
        out
    }

    /// Inverse of [`CellAddr::to_be_bytes`].
    pub fn from_be_bytes(bytes: [u8; 12]) -> Self {
        CellAddr {
            object: u16::from_be_bytes([bytes[0], bytes[1]]),
            row: u64::from_be_bytes([
                bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
            ]),
            col: u16::from_be_bytes([bytes[10], bytes[11]]),
        }
    }

    /// Readable form over a named object: `DM!A1`, `VS!F40112`.
    pub fn to_text(&self, object_name: &str) -> String {
        format!(
            "{}!{}{}",
            object_name,
            col_to_letters(self.col),
            self.row + 1
        )
    }

    /// Parses `DM!A3105` into the object name and the address.
    pub fn from_text(text: &str) -> Result<(String, CellAddr)> {
        let (object, rest) = text.split_once('!').ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("address")
        })?;
        if object.is_empty() || rest.is_empty() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("address"));
        }
        let split = rest.find(|c: char| c.is_ascii_digit()).ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("address")
        })?;
        let (letters, digits) = rest.split_at(split);
        if !letters.bytes().all(|b| b.is_ascii_uppercase()) || letters.is_empty() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("address"));
        }
        let row_one_based: u64 = digits
            .parse()
            .map_err(|_| CrucibleError::new(ErrorCode::InvalidArgument).with_address("address"))?;
        if row_one_based == 0 {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("address"));
        }
        let col = letters_to_col(letters).ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("address")
        })?;
        Ok((
            object.to_string(),
            CellAddr {
                object: 0,
                row: row_one_based - 1,
                col,
            },
        ))
    }
}

/// An address qualified with the extract it belongs to: `b3:9f2a…/DM!C3105`
/// (docs/02 §B.7).
///
/// An address is only valid **within one extract**: after a re-extraction
/// `DM!C3105` may point to a different row. Every artifact that carries
/// addresses therefore carries `extract_hash`, and citations use this
/// qualified form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualifiedAddr {
    /// The extract the address belongs to.
    pub extract: Hash,
    /// Name of the source object.
    pub object: String,
    /// The address inside that object.
    pub addr: CellAddr,
}

impl QualifiedAddr {
    /// Parses `b3:<digest>/<object>!<Column><Row>`.
    pub fn parse(text: &str) -> Result<QualifiedAddr> {
        let (extract_text, rest) = text.split_once('/').ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("qualified address")
        })?;
        let extract = Hash::from_b3(extract_text).map_err(|_| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("qualified address")
        })?;
        let (object, addr) = CellAddr::from_text(rest)?;
        Ok(QualifiedAddr {
            extract,
            object,
            addr,
        })
    }

    /// The qualified form, as a report cites it.
    pub fn to_text(&self) -> String {
        format!(
            "{}/{}",
            self.extract.to_b3(),
            self.addr.to_text(&self.object)
        )
    }
}

/// Resolves an address against the extract of the current run (docs/02 §B.7).
///
/// A **bare** address (`DM!C3105`) resolves against `current`. A **qualified**
/// address whose extract is not `current` is refused with the explicit message
/// of docs/02 §B.7; the message carries two digests and no value.
pub fn resolve_in_extract(current: &Hash, text: &str) -> Result<(String, CellAddr)> {
    if text.contains('/') {
        let qualified = QualifiedAddr::parse(text)?;
        if qualified.extract != *current {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_reason(ReasonCode::ExtractMismatch)
                .with_address(format!(
                    "this address belongs to extract {}; the current run uses {}",
                    qualified.extract.to_b3(),
                    current.to_b3()
                )));
        }
        return Ok((qualified.object, qualified.addr));
    }
    CellAddr::from_text(text)
}

/// Bijective base-26 column letters, 1-based: `A…Z, AA, AB, …` (docs/02 §B.4).
/// Naive base-26 would give `BA` for 27; Excel gives `AA`.
pub fn col_to_letters(col_ordinal: u16) -> String {
    let mut n = u64::from(col_ordinal) + 1;
    let mut letters = Vec::new();
    while n > 0 {
        n -= 1;
        letters.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    letters.iter().rev().collect()
}

/// Inverse of [`col_to_letters`]; `None` when the text is not a column name.
pub fn letters_to_col(letters: &str) -> Option<u16> {
    if letters.is_empty() || !letters.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let mut n: u64 = 0;
    for byte in letters.bytes() {
        n = n.checked_mul(26)?.checked_add(u64::from(byte - b'A') + 1)?;
    }
    let ordinal = n.checked_sub(1)?;
    u16::try_from(ordinal).ok()
}

/// Block of a row: `block = (row − 1) div rows_per_block` in readable terms,
/// i.e. `row_ordinal div rows_per_block` in 0-based terms (docs/02 §B.2.3).
pub fn block_of_row(row_ordinal: u64, rows_per_block: u64) -> u64 {
    if rows_per_block == 0 {
        return 0;
    }
    row_ordinal / rows_per_block
}

/// Block identifier for reports: `<object>/b<base-36>` (docs/02 §B.3).
pub fn block_id(object_name: &str, block: u64) -> String {
    format!("{object_name}/b{}", base36(block))
}

/// Base-36 (`0-9`, `A-Z`) used by block identifiers (docs/02 §B.3:
/// `LB/b0, LB/b1, …, LB/bZ, LB/b10, …`).
pub fn base36(mut value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut digits = Vec::new();
    while value > 0 {
        let digit = (value % 36) as u8;
        digits.push(if digit < 10 {
            (b'0' + digit) as char
        } else {
            (b'A' + digit - 10) as char
        });
        value /= 36;
    }
    digits.iter().rev().collect()
}

/// Event identifier: `evt_<chain>-<seq>`; nobody assigns it, it is the
/// position of the event in its chain (docs/20 §0.2).
pub fn event_id(chain: &str, seq: u64) -> String {
    format!("evt_{chain}-{seq}")
}

/// A project identifier: `prj_<name>` with `[a-z0-9-]`, at most 32 characters
/// (docs/20 §0.2).
pub fn validate_project_id(project_id: &str) -> Result<()> {
    let name = project_id
        .strip_prefix("prj_")
        .ok_or_else(|| CrucibleError::new(ErrorCode::InvalidArgument).with_address("project_id"))?;
    if name.is_empty() || name.len() > 32 {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("project_id"));
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("project_id"));
    }
    Ok(())
}

/// A run identifier: `run_<n>` with `n` the project's run counter, decimal
/// without leading zeros (docs/20 §0.2).
pub fn validate_run_id(run_id: &str) -> Result<u64> {
    let number = run_id
        .strip_prefix("run_")
        .ok_or_else(|| CrucibleError::new(ErrorCode::InvalidArgument).with_address("run_id"))?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("run_id"));
    }
    if number.len() > 1 && number.starts_with('0') {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("run_id"));
    }
    number
        .parse::<u64>()
        .map_err(|_| CrucibleError::new(ErrorCode::InvalidArgument).with_address("run_id"))
}

/// Builds `run_<n>`.
pub fn run_id(n: u64) -> String {
    format!("run_{n}")
}

/// The idempotency key of an object sink (docs/04 §5.3).
///
/// ```text
/// idempotency_key = "cr1-" ‖ base32_lower_nopad( first 20 bytes of
///     BLAKE3_keyed( K_idem, lp(target_object) ‖ lp(union_tag)
///                    ‖ composite_key(natural_key_A) ‖ explode_index(u32 BE) ) )
/// ```
///
/// 36 characters, only `[a-z0-9-]`; it does not include `plan_version` or
/// `block_id`, so re-planning and changing `rows_per_block` change no key.
pub fn idempotency_key(
    keys: &DigestKeys,
    target_object: &str,
    union_tag: &str,
    natural_key: &[RawValue],
    explode_index: u32,
) -> Result<String> {
    let composite = composite_key(natural_key)
        .map_err(|_| CrucibleError::new(ErrorCode::InvalidArgument).with_address("natural_key"))?;
    let mut payload = Vec::with_capacity(composite.len() + 32);
    payload.extend_from_slice(&lp(target_object));
    payload.extend_from_slice(&lp(union_tag));
    payload.extend_from_slice(&composite);
    payload.extend_from_slice(&explode_index.to_be_bytes());
    let digest = keys.idempotency_digest(&payload);
    let prefix = &digest.as_bytes()[..20];
    Ok(format!("cr1-{}", b64::base32_lower_nopad(prefix)))
}

/// Structural key of the casebook (docs/02 §B.10), used by the EDC sinks.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct StructuralKey {
    /// Site number in the study.
    pub site: String,
    /// Subject (casebook) identifier.
    pub subject: String,
    /// Event group name of the design.
    pub event_group: String,
    /// Sequence of the event group; 1 when the level does not repeat.
    pub event_group_seq: u32,
    /// Event name of the design.
    pub event: String,
    /// Form name of the design.
    pub form: String,
    /// Sequence of the form; 1 when the level does not repeat.
    pub form_seq: u32,
    /// Item group name of the design.
    pub item_group: String,
    /// Sequence of the item group; 1 when the level does not repeat.
    pub item_group_seq: u32,
}

impl StructuralKey {
    /// Readable form used in reports, the UI and the loss register
    /// (docs/02 §B.10):
    /// `<study>/<site>/<subject>/<event_group>[<seq>]/<event>/<form>[<seq>]/<item_group>[<seq>]/<item>[:unit]`
    pub fn to_readable(&self, study: &str, item: &str, component: Component) -> String {
        let mut out = format!(
            "{study}/{}/{}/{}[{}]/{}/{}[{}]/{}[{}]/{}",
            encode_component(&self.site),
            encode_component(&self.subject),
            encode_component(&self.event_group),
            self.event_group_seq,
            encode_component(&self.event),
            encode_component(&self.form),
            self.form_seq,
            encode_component(&self.item_group),
            self.item_group_seq,
            encode_component(item),
        );
        if component == Component::Unit {
            out.push_str(":unit");
        }
        out
    }

    /// Machine form: `struct_key = composite_key` of the components in the
    /// documented order, sequences as integers (docs/02 §B.10).
    pub fn to_machine(&self) -> Result<Vec<u8>> {
        let components = [
            RawValue::Text(self.site.clone()),
            RawValue::Text(self.subject.clone()),
            RawValue::Text(self.event_group.clone()),
            RawValue::Int(i64::from(self.event_group_seq)),
            RawValue::Text(self.event.clone()),
            RawValue::Text(self.form.clone()),
            RawValue::Int(i64::from(self.form_seq)),
            RawValue::Text(self.item_group.clone()),
            RawValue::Int(i64::from(self.item_group_seq)),
        ];
        composite_key(&components).map_err(|_| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("structural_key")
        })
    }

    /// `BLAKE3_keyed(K_keymap, struct_key)` (docs/02 §B.10).
    pub fn key_hash(&self, keys: &DigestKeys) -> Result<crate::hash::Hash> {
        Ok(keys.key_hash(&self.to_machine()?))
    }
}

/// Component of a `CellKey` (docs/02 §B.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    /// The item's value.
    Value,
    /// The unit code of a `UnitCodelist` item.
    Unit,
}

/// Percent-encodes `/ [ ] : %` and every non-printable code point, so that the
/// readable structural key is reversible (docs/02 §B.10).
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        match byte {
            b'/' | b'[' | b']' | b':' | b'%' => {
                out.push('%');
                out.push_str(&b64::hex_lower(&[*byte]).to_uppercase());
            }
            0x20..=0x7E => out.push(*byte as char),
            _ => {
                out.push('%');
                out.push_str(&b64::hex_lower(&[*byte]).to_uppercase());
            }
        }
    }
    out
}

impl fmt::Display for CellAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "obj{}!{}{}",
            self.object,
            col_to_letters(self.col),
            self.row + 1
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::TEST_KEY;

    #[test]
    fn cell_addr_is_twelve_bytes_big_endian() {
        let addr = CellAddr {
            object: 0x0102,
            row: 0x0304_0506_0708_090a,
            col: 0x0b0c,
        };
        let bytes = addr.to_be_bytes();
        assert_eq!(bytes.len(), 12);
        assert_eq!(&bytes[..2], &[0x01, 0x02]);
        assert_eq!(
            &bytes[2..10],
            &[0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a]
        );
        assert_eq!(&bytes[10..], &[0x0b, 0x0c]);
        assert_eq!(CellAddr::from_be_bytes(bytes), addr);
    }

    #[test]
    fn columns_are_bijective_not_naive_base26() {
        assert_eq!(col_to_letters(0), "A");
        assert_eq!(col_to_letters(25), "Z");
        assert_eq!(col_to_letters(26), "AA");
        assert_eq!(col_to_letters(27), "AB");
        assert_eq!(col_to_letters(51), "AZ");
        assert_eq!(col_to_letters(52), "BA");
        assert_eq!(col_to_letters(701), "ZZ");
        assert_eq!(col_to_letters(702), "AAA");
        // The trap of docs/02 §B.4: naive base-26 would give BA for 27.
        assert_ne!(col_to_letters(27), "BA");
    }

    #[test]
    fn letters_round_trip_for_every_column() {
        for col in 0..=u16::MAX {
            let letters = col_to_letters(col);
            assert_eq!(letters_to_col(&letters), Some(col), "col {col}");
        }
    }

    #[test]
    fn readable_address_matches_the_documented_examples() {
        let addr = CellAddr {
            object: 0,
            row: 0,
            col: 0,
        };
        assert_eq!(addr.to_text("DM"), "DM!A1");
        let addr = CellAddr {
            object: 0,
            row: 40111,
            col: 5,
        };
        assert_eq!(addr.to_text("VS"), "VS!F40112");
        let addr = CellAddr {
            object: 0,
            row: 1048576,
            col: 26,
        };
        assert_eq!(addr.to_text("LB"), "LB!AA1048577");
    }

    #[test]
    fn address_text_is_reversible() {
        for row in [0u64, 1, 999, 40111, 1_048_576, u64::from(u32::MAX)] {
            for col in [0u16, 1, 25, 26, 27, 701, 702] {
                let addr = CellAddr {
                    object: 0,
                    row,
                    col,
                };
                let text = addr.to_text("VS");
                let (object, parsed) = CellAddr::from_text(&text).unwrap();
                assert_eq!(object, "VS");
                assert_eq!(parsed, addr, "{text}");
            }
        }
    }

    #[test]
    fn address_is_at_most_32_characters() {
        // docs/02 §B.6: compact, <= 32 characters for 10^9 rows x 10^4 columns,
        // not counting the object name.
        let addr = CellAddr {
            object: 0,
            row: 999_999_999,
            col: 9_999,
        };
        let text = addr.to_text("");
        assert!(text.len() - 1 <= 32, "{}", text.len());
    }

    #[test]
    fn a_qualified_address_round_trips() {
        let extract = Hash::of(b"extract one");
        let qualified = QualifiedAddr {
            extract,
            object: "DM".to_string(),
            addr: CellAddr {
                object: 0,
                row: 3104,
                col: 2,
            },
        };
        let text = qualified.to_text();
        assert_eq!(text, format!("{}/DM!C3105", extract.to_b3()));
        assert_eq!(QualifiedAddr::parse(&text).unwrap(), qualified);
    }

    #[test]
    fn a_bare_address_resolves_against_the_current_extract() {
        let current = Hash::of(b"extract one");
        let (object, addr) = resolve_in_extract(&current, "DM!C3105").unwrap();
        assert_eq!(object, "DM");
        assert_eq!(addr.row, 3104);
        assert_eq!(addr.col, 2);
    }

    #[test]
    fn an_address_of_another_extract_is_refused_with_the_documented_message() {
        let current = Hash::of(b"extract one");
        let other = Hash::of(b"extract two");
        let text = format!("{}/DM!C3105", other.to_b3());
        let err = resolve_in_extract(&current, &text).unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractMismatch));
        assert_eq!(
            err.address.as_deref(),
            Some(
                format!(
                    "this address belongs to extract {}; the current run uses {}",
                    other.to_b3(),
                    current.to_b3()
                )
                .as_str()
            )
        );
        // The qualified address of the current extract is accepted.
        let mine = format!("{}/DM!C3105", current.to_b3());
        assert!(resolve_in_extract(&current, &mine).is_ok());
    }

    #[test]
    fn a_qualified_address_with_a_malformed_digest_is_refused() {
        let current = Hash::of(b"extract one");
        assert!(resolve_in_extract(&current, "not-a-digest/DM!A1").is_err());
        assert!(resolve_in_extract(&current, "b3:AAAA/DM!A1").is_err());
        assert!(resolve_in_extract(&current, "DM!A0").is_err());
    }

    #[test]
    fn block_is_derived_from_the_row() {
        assert_eq!(block_of_row(0, 1_000_000), 0);
        assert_eq!(block_of_row(999_999, 1_000_000), 0);
        assert_eq!(block_of_row(1_000_000, 1_000_000), 1);
        assert_eq!(block_id("LB", 0), "LB/b0");
        assert_eq!(block_id("LB", 35), "LB/bZ");
        assert_eq!(block_id("LB", 36), "LB/b10");
    }

    #[test]
    fn event_and_run_ids() {
        assert_eq!(event_id("w03", 1842), "evt_w03-1842");
        assert_eq!(run_id(3), "run_3");
        assert_eq!(validate_run_id("run_3").unwrap(), 3);
        assert!(validate_run_id("run_03").is_err());
        assert!(validate_run_id("run_").is_err());
        assert!(validate_run_id("r_3").is_err());
    }

    #[test]
    fn project_ids_are_validated() {
        assert!(validate_project_id("prj_xp-301").is_ok());
        assert!(validate_project_id("prj_").is_err());
        assert!(validate_project_id("xp-301").is_err());
        assert!(validate_project_id("prj_XP301").is_err());
        assert!(validate_project_id(&format!("prj_{}", "a".repeat(33))).is_err());
    }

    #[test]
    fn idempotency_key_shape_and_stability() {
        let keys = DigestKeys::from_project_key(&TEST_KEY);
        let key = idempotency_key(
            &keys,
            "VS",
            "VS",
            &[RawValue::Text("4471".into()), RawValue::Int(1)],
            0,
        )
        .unwrap();
        assert!(key.starts_with("cr1-"));
        assert_eq!(key.len(), 36);
        assert!(key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        // Stable: the same inputs give the same key.
        let again = idempotency_key(
            &keys,
            "VS",
            "VS",
            &[RawValue::Text("4471".into()), RawValue::Int(1)],
            0,
        )
        .unwrap();
        assert_eq!(key, again);
        // The union tag separates the key (docs/04 §5.3).
        let other = idempotency_key(
            &keys,
            "LB",
            "LBLOC",
            &[RawValue::Text("4471".into()), RawValue::Int(1)],
            0,
        )
        .unwrap();
        assert_ne!(key, other);
        // The explode index separates the key.
        let exploded = idempotency_key(
            &keys,
            "VS",
            "VS",
            &[RawValue::Text("4471".into()), RawValue::Int(1)],
            2,
        )
        .unwrap();
        assert_ne!(key, exploded);
    }

    #[test]
    fn structural_key_readable_form_percent_encodes() {
        let key = StructuralKey {
            site: "014".into(),
            subject: "XP301-014-4471".into(),
            event_group: "SCR".into(),
            event_group_seq: 1,
            event: "SCR".into(),
            form: "DM".into(),
            form_seq: 1,
            item_group: "DM".into(),
            item_group_seq: 1,
        };
        assert_eq!(
            key.to_readable("XP-301", "BRTHDAT", Component::Value),
            "XP-301/014/XP301-014-4471/SCR[1]/SCR/DM[1]/DM[1]/BRTHDAT"
        );
        let unit = key.to_readable("XP-301", "VSORRES_WEIGHT", Component::Unit);
        assert!(unit.ends_with(":unit"));
        let weird = StructuralKey {
            site: "a/b".into(),
            ..key
        };
        assert!(weird
            .to_readable("S", "I", Component::Value)
            .contains("a%2Fb"));
    }
}
