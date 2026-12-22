//! The source adapters of GATE 1 (docs/01 §3.3, docs/04 §1.8).
//!
//! `open(declaration) → reader`: the adapters here read one source object as a
//! stream of RAW cells in delivery order. Which adapter reads which file is
//! decided by the source profile ([`profile`]), never guessed.

pub mod csv_export;
pub mod csv_package;
pub mod excel;
pub mod mapping;
pub mod odbc;
pub mod odm;
pub mod parquet;
pub mod profile;
pub mod rave;
pub mod sas;
pub mod sqlite;

pub use mapping::{Connector, Decoded, SourceType, SourceValue};

/// Digits grouped in threes with a space, as the physical positions of
/// docs/02 §B.11 show them (`observation 39 870 of vs.xpt`).
pub(crate) fn group_digits(mut n: u64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let mut groups: Vec<u16> = Vec::new();
    while n > 0 {
        groups.push((n % 1000) as u16);
        n /= 1000;
    }
    let mut out = String::new();
    for (index, group) in groups.iter().rev().enumerate() {
        if index > 0 {
            out.push(' ');
            out.push_str(&format!("{group:03}"));
        } else {
            out.push_str(&group.to_string());
        }
    }
    out
}
