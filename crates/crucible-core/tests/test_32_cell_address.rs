//! Test 32 — cell address (docs/15 §4).
//!
//! | Property | Guarantee |
//! | --- | --- |
//! | **Bijective** | `letters_to_col(col_to_letters(n)) == n` |
//! | **Reversible** | `text ↔ CellAddr` are inverse pure functions |
//! | **Collision-free** | Two different cells never give the same string |
//! | **Compact** | ≤ 32 characters for 10⁹ rows × 10⁴ columns (not counting the object name) |
//! | **Stable within the extract** | Same cell → same address as long as the extract does not change |

use crucible_core::ids::{block_id, block_of_row, col_to_letters, letters_to_col, CellAddr};
use std::collections::BTreeSet;

#[test]
fn columns_are_bijective() {
    // Every 16-bit column ordinal, in both directions.
    for col in 0..=u16::MAX {
        let letters = col_to_letters(col);
        assert_eq!(letters_to_col(&letters), Some(col), "col {col}");
        assert!(letters.bytes().all(|b| b.is_ascii_uppercase()));
        assert!(!letters.is_empty());
    }
    // The documented boundary cases (docs/02 §B.4).
    assert_eq!(col_to_letters(0), "A");
    assert_eq!(col_to_letters(25), "Z");
    assert_eq!(col_to_letters(26), "AA");
    assert_eq!(col_to_letters(27), "AB");
    assert_eq!(col_to_letters(701), "ZZ");
    assert_eq!(col_to_letters(702), "AAA");
    // The trap: naive base-26 would give BA for 27.
    assert_ne!(col_to_letters(27), "BA");
}

#[test]
fn addresses_are_reversible() {
    for row in [0u64, 1, 9, 10, 999, 1_000, 40_111, 1_048_576, 999_999_999] {
        for col in [0u16, 1, 25, 26, 27, 51, 52, 701, 702, 9_999] {
            let addr = CellAddr {
                object: 0,
                row,
                col,
            };
            let text = addr.to_text("VS");
            let (object, parsed) = CellAddr::from_text(&text).expect("a valid address");
            assert_eq!(object, "VS");
            assert_eq!(parsed, addr, "{text}");
        }
    }
}

#[test]
fn addresses_are_collision_free() {
    // A deterministic sweep: every address of a grid must be distinct.
    let mut seen = BTreeSet::new();
    for row in 0..200u64 {
        for col in 0..100u16 {
            let addr = CellAddr {
                object: 0,
                row,
                col,
            };
            let text = addr.to_text("LB");
            assert!(seen.insert(text.clone()), "duplicate address {text}");
        }
    }
    assert_eq!(seen.len(), 200 * 100);
}

#[test]
fn addresses_are_compact() {
    // docs/02 §B.6: <= 32 characters for 10^9 rows x 10^4 columns, not
    // counting the object name.
    let addr = CellAddr {
        object: 0,
        row: 999_999_999,
        col: 9_999,
    };
    let text = addr.to_text("");
    let without_object = text.trim_start_matches('!');
    assert!(
        without_object.len() <= 32,
        "{} characters: {without_object}",
        without_object.len()
    );
}

#[test]
fn the_machine_address_is_twelve_bytes_big_endian() {
    // docs/02 §B.1.1: 12 bytes (2 + 8 + 2), big-endian, object, row, col.
    let addr = CellAddr {
        object: 3,
        row: 3105,
        col: 2,
    };
    let bytes = addr.to_be_bytes();
    assert_eq!(bytes.len(), 12);
    assert_eq!(&bytes[..2], &3u16.to_be_bytes());
    assert_eq!(&bytes[2..10], &3105u64.to_be_bytes());
    assert_eq!(&bytes[10..], &2u16.to_be_bytes());
    assert_eq!(CellAddr::from_be_bytes(bytes), addr);
}

#[test]
fn the_address_does_not_carry_the_block() {
    // docs/02 §B.2.3: the block is derived, so changing `rows_per_block` does
    // not break an address already cited in a signed report.
    let addr = CellAddr {
        object: 0,
        row: 1_500_000,
        col: 0,
    };
    let text = addr.to_text("LB");
    assert_eq!(text, "LB!A1500001");
    assert_eq!(block_of_row(addr.row, 1_000_000), 1);
    assert_eq!(block_of_row(addr.row, 500_000), 3);
    // The address text is the same whatever the block size.
    assert_eq!(addr.to_text("LB"), text);
}

#[test]
fn block_identifiers_are_base36_per_object() {
    // docs/02 §B.3: LB/b0, LB/b1, …, LB/bZ, LB/b10, …
    assert_eq!(block_id("LB", 0), "LB/b0");
    assert_eq!(block_id("LB", 1), "LB/b1");
    assert_eq!(block_id("LB", 35), "LB/bZ");
    assert_eq!(block_id("LB", 36), "LB/b10");
    assert_eq!(block_id("LB", 36 * 36), "LB/b100");
}

#[test]
fn malformed_addresses_are_refused() {
    for text in [
        "DM", "DM!", "!A1", "DM!a1", "DM!A0", "DM!1", "DM!A", "DM!A1x",
    ] {
        assert!(CellAddr::from_text(text).is_err(), "{text} must be refused");
    }
}
