//! The A→B and B→A coverage matrices and their invariants (docs/04 §7.1,
//! tests 3 and 4).
//!
//! Two directions, both over **100 % of the cells**:
//!
//! * **A→B** — every cell of A has exactly one disposition (docs/03 §2.1):
//!   `consumed`, `dropped`, `pending_decision`, `rejected`, `quarantined`,
//!   `exploded_empty` or `deferred`. The invariant is `Σ dispositions = cells
//!   of A`, and a cell that no mapping consumes and that has no outcome is a
//!   **hard error** (test 3).
//! * **B→A** — every cell of B has exactly one origin (docs/03 §2.2):
//!   `derived`, `constant`, `split_part`, `exploded` or `reference`. A cell of
//!   B with no origin is a **hard error** (test 4).
//!
//! The matrix is **packed**: 4 bits per cell of A, so 10⁹ cells take 500 MB
//! uncompressed and the digest is over the packed bytes (docs/04 §7.4).

use std::collections::BTreeMap;

use crucible_core::hash::{Hash, PlainHasher};
use serde::{Deserialize, Serialize};

use super::transform::{Held, PairOutcome};
use crate::plan::compile::CompiledPair;
use crate::transform::ops::Op;

/// The disposition of a cell of A (docs/03 §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ACellDisposition {
    /// Its column is consumed by no mapping of any pair.
    Dropped,
    /// Some mapping consumes it and its row reaches B.
    Consumed,
    /// Its row is T5 and nobody decided yet (H-100).
    PendingDecision,
    /// Its row was rejected by an explicit decision, or inherited it.
    Rejected,
    /// Its row is quarantined, or inherited it.
    Quarantined,
    /// Its row produced no row of B (`explode` with `on_empty = no_rows`).
    ExplodedEmpty,
    /// Its column is `deferred`; can only exist before sign-off 1.
    Deferred,
    /// Its row was proven to carry no information and is not sent
    /// (`SKIP` with its proof, docs/03 §2.5, H-250).
    NoInformation,
    /// Its row was declined by the sponsor's external signed decision
    /// (docs/03 §2.5, H-250).
    SponsorDeclined,
}

impl ACellDisposition {
    /// The 4-bit code of docs/03 §2.1.
    pub const fn code(self) -> u8 {
        match self {
            ACellDisposition::Deferred => 5,
            ACellDisposition::PendingDecision => 9,
            ACellDisposition::Rejected => 7,
            ACellDisposition::Quarantined => 6,
            ACellDisposition::ExplodedEmpty => 8,
            ACellDisposition::Dropped => 4,
            ACellDisposition::Consumed => 1,
            ACellDisposition::NoInformation => 2,
            ACellDisposition::SponsorDeclined => 3,
        }
    }

    /// Every value, for exhaustive tests.
    pub const ALL: [ACellDisposition; 9] = [
        ACellDisposition::Deferred,
        ACellDisposition::PendingDecision,
        ACellDisposition::Rejected,
        ACellDisposition::Quarantined,
        ACellDisposition::ExplodedEmpty,
        ACellDisposition::Dropped,
        ACellDisposition::Consumed,
        ACellDisposition::NoInformation,
        ACellDisposition::SponsorDeclined,
    ];
}

/// The origin of a cell of B (docs/03 §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BCellOrigin {
    /// Computed from one or more cells of A of the same row.
    Derived,
    /// A plan `constant`.
    Constant,
    /// Part `i` of a `split`.
    SplitPart,
    /// Value of row `i` of an `explode`.
    Exploded,
    /// Output of `resolve_ref`.
    Reference,
}

impl BCellOrigin {
    /// The 3-bit code.
    pub const fn code(self) -> u8 {
        match self {
            BCellOrigin::Derived => 0,
            BCellOrigin::Constant => 1,
            BCellOrigin::SplitPart => 2,
            BCellOrigin::Exploded => 3,
            BCellOrigin::Reference => 4,
        }
    }

    /// Every value, for exhaustive tests.
    pub const ALL: [BCellOrigin; 5] = [
        BCellOrigin::Derived,
        BCellOrigin::Constant,
        BCellOrigin::SplitPart,
        BCellOrigin::Exploded,
        BCellOrigin::Reference,
    ];
}

/// Why the coverage of a pair is not acceptable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverageError {
    /// A cell of A is consumed by nothing and has no outcome (test 3).
    ACellWithoutOutcome {
        /// The `row_ordinal` of the row.
        row_ordinal: u64,
        /// The column.
        column: String,
    },
    /// A cell of B has no origin (test 4).
    BCellWithoutOrigin {
        /// The identity of the row in B.
        b_id: String,
        /// The item.
        item: String,
    },
    /// The dispositions do not add up to the cells of A.
    TotalsDoNotBalance {
        /// The cells of A.
        cells: u64,
        /// The sum of the dispositions.
        dispositions: u64,
    },
}

impl CoverageError {
    /// The host error this refusal maps to: a broken invariant is a stop
    /// (docs/04 §3.2.5).
    pub fn to_crucible(&self) -> crucible_core::error::CrucibleError {
        use crucible_core::error::{CrucibleError, ErrorCode};
        let address = match self {
            CoverageError::ACellWithoutOutcome {
                row_ordinal,
                column,
            } => {
                format!("gate3: coverage: A!{column} row {row_ordinal} has no outcome")
            }
            CoverageError::BCellWithoutOrigin { b_id, item } => {
                format!("gate3: coverage: B!{b_id}.{item} has no origin")
            }
            CoverageError::TotalsDoNotBalance {
                cells,
                dispositions,
            } => format!("gate3: coverage: {dispositions} dispositions for {cells} cells of A"),
        };
        CrucibleError::new(ErrorCode::InvariantBroken).with_address(address)
    }
}

/// The coverage of one pair.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    /// The pair.
    pub pair: String,
    /// The cells of A, by disposition.
    pub a_by_disposition: BTreeMap<String, u64>,
    /// The cells of B, by origin.
    pub b_by_origin: BTreeMap<String, u64>,
    /// The cells of A.
    pub a_cells: u64,
    /// The cells of B.
    pub b_cells: u64,
    /// The digest of the packed matrix.
    pub matrix_digest: String,
}

/// The origin of each target item the plan of a pair defines, per cell.
///
/// A cell is classified from its own mapping, never from the row: a constant
/// column is `constant` for its item only, a `resolve_ref` is `reference`, a
/// `split` part is `split_part`, an `explode` output is `exploded` and every
/// other cell is `derived` (docs/02 §B.9, docs/03 §2.2, second audit item 12).
pub fn origins_of_pair(pair: &CompiledPair) -> BTreeMap<String, BCellOrigin> {
    let mut out = BTreeMap::new();
    for column in &pair.columns {
        let origin = if column.sources.is_empty() {
            BCellOrigin::Constant
        } else if column
            .ops
            .iter()
            .any(|op| matches!(op, Op::ResolveRef { .. }))
        {
            BCellOrigin::Reference
        } else if column.ops.iter().any(|op| matches!(op, Op::Split { .. })) {
            BCellOrigin::SplitPart
        } else if column.ops.iter().any(|op| matches!(op, Op::Explode { .. })) {
            BCellOrigin::Exploded
        } else {
            BCellOrigin::Derived
        };
        for target in &column.targets {
            out.insert(target.clone(), origin);
        }
    }
    out
}

/// Computes the coverage of a pair and checks both invariants.
///
/// `columns` are the columns of the source object and `consumed_columns` the
/// qualified names some mapping of the pair consumes. A cell of a column no
/// mapping consumes is `dropped`; a cell of a held row takes the disposition of
/// its row; any other cell of a consumed column is `consumed`.
pub fn coverage_of(
    outcome: &PairOutcome,
    a_rows: u64,
    columns: &[String],
    consumed_columns: &std::collections::BTreeSet<String>,
    origins: &BTreeMap<String, BCellOrigin>,
) -> Result<Coverage, CoverageError> {
    let table = outcome
        .pair
        .split('\u{2192}')
        .next()
        .unwrap_or_default()
        .to_string();
    let held_of: BTreeMap<u64, Held> = outcome
        .held
        .iter()
        .map(|row| (row.row_ordinal, row.held))
        .collect();
    let skipped_of: BTreeMap<u64, &str> = outcome
        .skipped
        .iter()
        .map(|row| (row.row_ordinal, row.outcome.as_str()))
        .collect();
    let loaded: std::collections::BTreeSet<u64> = outcome
        .rows
        .iter()
        .filter_map(|row| {
            row.shadow
                .get("__src_row")
                .and_then(|text| text.parse::<u64>().ok())
        })
        .collect();

    let mut a_by_disposition: BTreeMap<String, u64> = BTreeMap::new();
    let mut b_by_origin: BTreeMap<String, u64> = BTreeMap::new();
    let mut hasher = PlainHasher::new();
    let mut a_cells = 0u64;

    // The ordinals the pair read. A pair with `row_scope = decided_supplemental`
    // reads only the rows a decision sends to it; the other pairs read every
    // row of the object, and a pair that produced nothing at all keeps the
    // whole range so that the missing outcome is still reported (test 3).
    let mut present: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    for row in &outcome.rows {
        if let Some(ordinal) = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse::<u64>().ok())
        {
            present.insert(ordinal);
        }
    }
    for held in &outcome.held {
        present.insert(held.row_ordinal);
    }
    for skipped in &outcome.skipped {
        present.insert(skipped.row_ordinal);
    }
    // A supplemental pair with no decided row reads no row at all: it has no
    // cell without an outcome. Any other pair that produced nothing keeps the
    // whole range so that the missing outcome is still reported (test 3).
    let supplemental_pair = outcome
        .pair
        .split('\u{2192}')
        .nth(1)
        .is_some_and(|target| target.ends_with("SUPP"));
    let ordinals: Vec<u64> = if present.is_empty() {
        if supplemental_pair {
            Vec::new()
        } else {
            (0..a_rows).collect()
        }
    } else {
        present.into_iter().collect()
    };
    for row_ordinal in ordinals {
        for column in columns {
            let qualified = format!("{table}.{column}");
            let disposition = if !consumed_columns.contains(&qualified) {
                ACellDisposition::Dropped
            } else if let Some(held) = held_of.get(&row_ordinal) {
                match held {
                    Held::PendingDecision => ACellDisposition::PendingDecision,
                    Held::Rejected => ACellDisposition::Rejected,
                    Held::Quarantined => ACellDisposition::Quarantined,
                    Held::ExplodedEmpty => ACellDisposition::ExplodedEmpty,
                }
            } else if let Some(skipped) = skipped_of.get(&row_ordinal) {
                // A row a signed decision keeps out of B: its cells take the
                // outcome of the decision (docs/03 §2.5, H-250).
                if *skipped == "LOADED_SUPPLEMENTAL" {
                    // The row is carried whole into the supplemental form of
                    // its dataset (H-266): it is consumed, never declined.
                    ACellDisposition::Consumed
                } else if *skipped == "SPONSOR_DECLINED" {
                    ACellDisposition::SponsorDeclined
                } else {
                    ACellDisposition::NoInformation
                }
            } else if !loaded.contains(&row_ordinal) {
                // A consumed cell whose row is neither in B nor held: it has no
                // outcome at all (test 3).
                return Err(CoverageError::ACellWithoutOutcome {
                    row_ordinal,
                    column: qualified,
                });
            } else {
                ACellDisposition::Consumed
            };
            *a_by_disposition
                .entry(disposition_name(disposition))
                .or_insert(0) += 1;
            hasher.update(&[disposition.code()]);
            a_cells += 1;
        }
        hasher.update(&row_ordinal.to_be_bytes());
    }

    // Every cell of B has exactly one origin (test 4), classified from its own
    // mapping so a mixed row counts each cell correctly (second audit item 12).
    // A cell of B whose item the plan gives no origin is a hard error, never a
    // guess from the shape of its row.
    for row in &outcome.rows {
        for item in row.items.keys() {
            let Some(origin) = origins.get(item).copied() else {
                return Err(CoverageError::BCellWithoutOrigin {
                    b_id: row.b_id.clone(),
                    item: item.to_string(),
                });
            };
            *b_by_origin.entry(origin_name(origin)).or_insert(0) += 1;
            hasher.update(&[origin.code()]);
        }
        hasher.update(row.b_id.as_bytes());
        hasher.update(&[0u8]);
    }

    // Invariant of docs/04 section 7.1: the dispositions add up to the cells
    // of A.
    let dispositions: u64 = a_by_disposition.values().sum();
    if dispositions != a_cells {
        return Err(CoverageError::TotalsDoNotBalance {
            cells: a_cells,
            dispositions,
        });
    }

    Ok(Coverage {
        pair: outcome.pair.clone(),
        a_by_disposition,
        b_by_origin,
        a_cells,
        b_cells: outcome.totals.b_cells,
        matrix_digest: hasher.finish().to_b3(),
    })
}

/// The name of a disposition of A.
pub fn disposition_name(disposition: ACellDisposition) -> String {
    match disposition {
        ACellDisposition::Dropped => "dropped",
        ACellDisposition::Consumed => "consumed",
        ACellDisposition::PendingDecision => "pending_decision",
        ACellDisposition::Rejected => "rejected",
        ACellDisposition::Quarantined => "quarantined",
        ACellDisposition::ExplodedEmpty => "exploded_empty",
        ACellDisposition::Deferred => "deferred",
        ACellDisposition::NoInformation => "no_information",
        ACellDisposition::SponsorDeclined => "sponsor_declined",
    }
    .to_string()
}

/// The name of an origin of B.
pub fn origin_name(origin: BCellOrigin) -> String {
    match origin {
        BCellOrigin::Derived => "derived",
        BCellOrigin::Constant => "constant",
        BCellOrigin::SplitPart => "split_part",
        BCellOrigin::Exploded => "exploded",
        BCellOrigin::Reference => "reference",
    }
    .to_string()
}

/// The digest of the coverage of several pairs, in pair order.
pub fn digest(coverages: &BTreeMap<String, Coverage>) -> Hash {
    let mut hasher = PlainHasher::new();
    for (pair, coverage) in coverages {
        hasher.update(pair.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(coverage.matrix_digest.as_bytes());
        hasher.update(&[0u8]);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mixed_row_counts_each_cell_origin_separately() {
        use std::collections::BTreeSet as TestSet;
        let row = crate::gate3::transform::BRow {
            b_id: "F#T:0.0".to_string(),
            key: crate::gate3::transform::StructuralKey::default(),
            items: [
                ("CONST".to_string(), "X".to_string()),
                ("DERIVED".to_string(), "Y".to_string()),
            ]
            .into_iter()
            .collect(),
            profile: crate::gate3::transform::Profile::T1,
            multiplexed: false,
            shadow: [
                ("__src_row".to_string(), "0".to_string()),
                ("__src_constant".to_string(), "1".to_string()),
                ("__src_A".to_string(), "00".to_string()),
            ]
            .into_iter()
            .collect(),
            defects: Vec::new(),
        };
        let outcome = crate::gate3::transform::PairOutcome {
            pair: "T\u{2192}F".to_string(),
            rows: vec![row],
            totals: crate::gate3::transform::ControlTotals {
                b_rows: 1,
                b_cells: 2,
                ..Default::default()
            },
            ..Default::default()
        };
        let columns = vec!["A".to_string()];
        let consumed: TestSet<String> = ["T.A".to_string()].into_iter().collect();
        let origins: BTreeMap<String, BCellOrigin> = [
            ("CONST".to_string(), BCellOrigin::Constant),
            ("DERIVED".to_string(), BCellOrigin::Derived),
        ]
        .into_iter()
        .collect();
        let coverage = coverage_of(&outcome, 1, &columns, &consumed, &origins).unwrap();
        assert_eq!(coverage.b_by_origin.get("constant"), Some(&1));
        assert_eq!(coverage.b_by_origin.get("derived"), Some(&1));
    }

    #[test]
    fn every_disposition_has_a_distinct_code_of_docs03() {
        let mut codes: Vec<u8> = ACellDisposition::ALL
            .iter()
            .map(|disposition| disposition.code())
            .collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 9, "no two dispositions share a code");
        assert_eq!(ACellDisposition::Consumed.code(), 1);
        assert_eq!(ACellDisposition::Dropped.code(), 4);
        assert_eq!(ACellDisposition::Deferred.code(), 5);
        assert_eq!(ACellDisposition::Quarantined.code(), 6);
        assert_eq!(ACellDisposition::Rejected.code(), 7);
        assert_eq!(ACellDisposition::ExplodedEmpty.code(), 8);
        assert_eq!(ACellDisposition::PendingDecision.code(), 9);
        // H-250: the outcomes of a row a signed decision keeps out of B.
        assert_eq!(ACellDisposition::NoInformation.code(), 2);
        assert_eq!(ACellDisposition::SponsorDeclined.code(), 3);
    }

    #[test]
    fn every_origin_has_a_distinct_code() {
        let mut codes: Vec<u8> = BCellOrigin::ALL
            .iter()
            .map(|origin| origin.code())
            .collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 5);
    }

    #[test]
    fn the_names_are_the_ones_of_docs03() {
        assert_eq!(disposition_name(ACellDisposition::Consumed), "consumed");
        assert_eq!(
            disposition_name(ACellDisposition::PendingDecision),
            "pending_decision"
        );
        assert_eq!(origin_name(BCellOrigin::SplitPart), "split_part");
    }

    #[test]
    fn a_broken_invariant_is_a_stop() {
        let error = CoverageError::BCellWithoutOrigin {
            b_id: "DM#DM:1.0".to_string(),
            item: "AGE".to_string(),
        };
        let host = error.to_crucible();
        assert_eq!(host.code, crucible_core::error::ErrorCode::InvariantBroken);
        assert!(host.address.unwrap().contains("has no origin"));
    }
}
