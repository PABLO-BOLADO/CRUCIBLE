//! Source adapters (docs/01 §3.1, docs/03 §14.2, docs/04 §1.8).
//!
//! A **source profile** bundles a source adapter (CDISC ODM 1.3.2, SAS
//! XPT/sas7bdat, CSV), a default rulepack and a mapping template (H-224).
//! Vendor-specific export layouts are configuration, never code.
//!
//! **The method set is the implementer's (IMPLEMENTATION_NOTES.md Q-04).** No
//! document gives the methods of `SourceAdapter`; Phase 2 fixes them to what
//! GATE 1 needs:
//!
//! * an adapter lists its objects with their columns;
//! * an adapter opens one object as a **stream** of rows in delivery order;
//! * every row carries `read_seq` — the order in which the engine delivered
//!   it (docs/04 §1.0.2) — and `__phys`, the physical position (docs/02
//!   §B.11). The `row_ordinal` is **not** assigned here: it belongs to the
//!   extract, after the sort by total key;
//! * a finding about a cell (`ENCODING_INVALID`, …) is reported next to the
//!   row with its reason code and never with a value.
//!
//! The declaration of the source is [`SourceDecl`], the `[source]` section of
//! the configuration (docs/04 §1.0.1, docs/14 §2); it is part of the extract.

use crate::canonical::RawValue;
use crate::error::Result;
use crate::taxonomy::{ReasonCode, SourceProfile};

pub use crate::config::SourceDecl;

/// A source object: one dataset, sheet or file of A (docs/02 §B.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceObject {
    /// Name of the object, e.g. `VS`.
    pub name: String,
    /// Columns in `col_ordinal` order.
    pub columns: Vec<SourceColumn>,
    /// Rows the source declares for this object, when it declares them.
    pub declared_rows: Option<u64>,
}

/// One column of a source object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceColumn {
    /// 0-based `col_ordinal`.
    pub ordinal: u16,
    /// Name as declared by the source; the annotation, never the identity.
    pub name: String,
}

/// One row of a source object, as RAW cells, in delivery order.
///
/// It is `PartialEq` only: a RAW cell may carry a source float, which has no
/// total order (docs/02 §A.3).
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRow {
    /// 0-based position in which the engine delivered the row, within the
    /// object (docs/04 §1.0.2).
    pub read_seq: u64,
    /// Physical position: observation number, line number or element path
    /// (docs/02 §B.11).
    pub phys: String,
    /// Cells in `col_ordinal` order.
    pub cells: Vec<RawValue>,
}

/// A finding about one cell, recorded while reading.
///
/// It carries the delivery position and the column, never the value
/// (docs/14 §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellFinding {
    /// `read_seq` of the row the cell belongs to.
    pub read_seq: u64,
    /// 0-based `col_ordinal`.
    pub col: u16,
    /// Closed reason code of docs/03 §5.
    pub reason: ReasonCode,
}

/// A stream of rows of one source object, in delivery order.
pub trait RowStream {
    /// The next row, or `None` at the end of the object.
    ///
    /// Findings about the cells of the row just returned are appended to
    /// `findings`.
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>>;
}

/// A source adapter.
///
/// It never decides anything about the data: it delivers RAW cells, losslessly
/// (docs/02 §A.3). Interpretation belongs to the plan.
pub trait SourceAdapter {
    /// The profile this adapter implements.
    fn profile(&self) -> SourceProfile;

    /// Lists the source objects with their columns.
    fn objects(&self) -> Result<Vec<SourceObject>>;

    /// Opens one object as a stream of rows in delivery order.
    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>>;
}

/// Reads one object to its end: every row and every finding.
///
/// For tests and for objects known to be small; GATE 1 streams instead.
pub fn read_object(
    adapter: &dyn SourceAdapter,
    object: &str,
) -> Result<(Vec<SourceRow>, Vec<CellFinding>)> {
    let mut stream = adapter.open(object)?;
    let mut rows = Vec::new();
    let mut findings = Vec::new();
    while let Some(row) = stream.next_row(&mut findings)? {
        rows.push(row);
    }
    Ok((rows, findings))
}

#[cfg(test)]
mod tests {
    #[test]
    fn profiles_are_the_documented_four() {
        assert_eq!(
            crate::taxonomy::SourceProfile::ALL
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>(),
            vec!["rave", "inform", "generic_odm", "generic_csv"]
        );
    }

    #[test]
    fn a_cell_finding_carries_a_position_and_a_reason_never_a_value() {
        let finding = crate::source::CellFinding {
            read_seq: 7,
            col: 3,
            reason: crate::taxonomy::ReasonCode::EncodingInvalid,
        };
        // The type has no field that could hold a value: `Debug` shows the
        // position and the closed reason code only.
        let text = format!("{finding:?}");
        assert!(text.contains("read_seq: 7"), "{text}");
        assert!(text.contains("EncodingInvalid"), "{text}");
    }
}
