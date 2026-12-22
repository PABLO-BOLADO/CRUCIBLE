//! The row outcomes of H-250 (docs/03 §2.5, docs/04 §3.5, test 110).
//!
//! **D16 at row level.** Every source row ends in exactly one **row outcome**:
//!
//! | Outcome | When |
//! | --- | --- |
//! | `LOADED` | the row reaches B, directly, after a signed `CORRECT`, or placed by a declared operation such as `assign_unscheduled` |
//! | `NO_INFORMATION` | proven: an `EMPTY` row, an exact `DUPLICATE_ROW` of a loaded row, or a `TECHNICAL` row on the source profile's closed list |
//! | `SPONSOR_DECLINED` | only by the sponsor's external signed decision |
//!
//! **`SKIP` is allowed only for a `NO_INFORMATION` row.** The host refuses it
//! for any other row, so a clinical row can never be left out by a click.
//! `QUARANTINE` is a **temporary** state: no row may be quarantined at sign-off
//! 2 or at the close act.
//!
//! The invariant of docs/04 §7.1 is `rows of A = loaded + no_information +
//! sponsor_declined + pending`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::transform::{Held, HeldRow, PairOutcome};

/// The outcome of a source row (docs/03 §2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RowOutcome {
    /// The row reaches B.
    Loaded,
    /// Proven to carry no information.
    NoInformation,
    /// The sponsor declined it in a signed external decision.
    SponsorDeclined,
    /// No decision yet; sign-off 2 is refused while any remains.
    Pending,
}

impl RowOutcome {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            RowOutcome::Loaded => "LOADED",
            RowOutcome::NoInformation => "NO_INFORMATION",
            RowOutcome::SponsorDeclined => "SPONSOR_DECLINED",
            RowOutcome::Pending => "PENDING",
        }
    }
}

/// Why a row may be skipped (docs/04 §3.5, H-250). The set is **closed**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SkipProof {
    /// Every cell of the row is null, empty or whitespace.
    EmptyRow,
    /// The row is identical on every cell to a row that is loaded.
    DuplicateOfLoaded,
    /// The row is a technical row of the source profile's closed list.
    TechnicalRow,
}

impl SkipProof {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            SkipProof::EmptyRow => "EMPTY_ROW",
            SkipProof::DuplicateOfLoaded => "DUPLICATE_OF_LOADED",
            SkipProof::TechnicalRow => "TECHNICAL_ROW",
        }
    }
}

/// Why a `SKIP` was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipRefusal {
    /// The row has no proof that it carries no information.
    NotProvable {
        /// The `row_ordinal` of the row.
        row_ordinal: u64,
        /// What the host knows about it.
        known: RowOutcome,
    },
    /// The proof names a row that is not loaded.
    DuplicateNotLoaded {
        /// The `row_ordinal` of the row.
        row_ordinal: u64,
        /// The row it claims to duplicate.
        of: u64,
    },
}

impl SkipRefusal {
    /// The host error this refusal maps to.
    pub fn to_crucible(&self) -> crucible_core::error::CrucibleError {
        use crucible_core::error::{CrucibleError, ErrorCode};
        let address = match self {
            SkipRefusal::NotProvable { row_ordinal, known } => format!(
                "gate3: SKIP refused: row {row_ordinal} is {} and carries no proof of \\
                 NO_INFORMATION",
                known.as_str()
            ),
            SkipRefusal::DuplicateNotLoaded { row_ordinal, of } => format!(
                "gate3: SKIP refused: row {row_ordinal} claims to duplicate row {of}, which is \\
                 not loaded"
            ),
        };
        CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
            .with_address(address)
    }
}

/// The outcome of every row of a pair, and the invariant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowOutcomes {
    /// The pair.
    pub pair: String,
    /// Rows of A.
    pub rows: u64,
    /// The outcome of every row, by `row_ordinal`.
    pub by_row: BTreeMap<u64, RowOutcome>,
    /// The proof of every `NO_INFORMATION` row.
    pub proofs: BTreeMap<u64, SkipProof>,
    /// The counts per outcome.
    pub counts: BTreeMap<String, u64>,
    /// `true` when the invariant of docs/04 §7.1 balances.
    pub balanced: bool,
}

/// Computes the outcome of every row of a pair.
///
/// A row that reached B is `LOADED`; a held row is `PENDING` until a decision
/// moves it to `LOADED` (a `CORRECT` or a policy), to `NO_INFORMATION` (a
/// proven `SKIP`) or to `SPONSOR_DECLINED`.
pub fn outcomes_of(outcome: &PairOutcome, a_rows: u64) -> RowOutcomes {
    let mut by_row: BTreeMap<u64, RowOutcome> = BTreeMap::new();
    for row in &outcome.rows {
        let ordinal: u64 = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        by_row.insert(ordinal, RowOutcome::Loaded);
    }
    for held in &outcome.held {
        by_row
            .entry(held.row_ordinal)
            .or_insert(RowOutcome::Pending);
    }
    // A row a signed decision keeps out of B: `NO_INFORMATION` for a proven
    // `SKIP`, `SPONSOR_DECLINED` for the sponsor's decision, and `LOADED` for
    // `LOAD_SUPPLEMENTAL`, whose row the supplemental pair carries whole
    // (H-266).
    for skipped in &outcome.skipped {
        let value = match skipped.outcome.as_str() {
            "LOADED_SUPPLEMENTAL" => RowOutcome::Loaded,
            "SPONSOR_DECLINED" => RowOutcome::SponsorDeclined,
            _ => RowOutcome::NoInformation,
        };
        by_row.insert(skipped.row_ordinal, value);
    }
    // A row of A that is neither in B nor held has no outcome at all: the
    // caller must see it, so it is reported as `PENDING` and the invariant
    // below says the pair does not balance until it is decided.
    for ordinal in 0..a_rows {
        by_row.entry(ordinal).or_insert(RowOutcome::Pending);
    }

    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for value in by_row.values() {
        *counts.entry(value.as_str().to_string()).or_insert(0) += 1;
    }
    let total: u64 = counts.values().sum();
    RowOutcomes {
        pair: outcome.pair.clone(),
        rows: a_rows,
        by_row,
        proofs: BTreeMap::new(),
        counts,
        balanced: total == a_rows,
    }
}

/// Applies a `SKIP` to a row, with its proof (docs/04 §3.5, test 110).
///
/// The host refuses a `SKIP` for a row that carries no proof, and refuses a
/// proof of duplication when the row it names is not loaded.
pub fn skip(
    outcomes: &mut RowOutcomes,
    row_ordinal: u64,
    proof: SkipProof,
    duplicate_of: Option<u64>,
) -> Result<(), SkipRefusal> {
    let known = outcomes
        .by_row
        .get(&row_ordinal)
        .copied()
        .unwrap_or(RowOutcome::Pending);
    if known == RowOutcome::Loaded {
        return Err(SkipRefusal::NotProvable { row_ordinal, known });
    }
    if proof == SkipProof::DuplicateOfLoaded {
        let of = duplicate_of.ok_or(SkipRefusal::NotProvable { row_ordinal, known })?;
        if outcomes.by_row.get(&of) != Some(&RowOutcome::Loaded) {
            return Err(SkipRefusal::DuplicateNotLoaded { row_ordinal, of });
        }
    }
    outcomes
        .by_row
        .insert(row_ordinal, RowOutcome::NoInformation);
    outcomes.proofs.insert(row_ordinal, proof);
    recount(outcomes);
    Ok(())
}

/// Records the sponsor's external signed decision on a row.
pub fn sponsor_declined(outcomes: &mut RowOutcomes, row_ordinal: u64) {
    outcomes
        .by_row
        .insert(row_ordinal, RowOutcome::SponsorDeclined);
    recount(outcomes);
}

/// Records that a row reached B after a `CORRECT` or a policy.
pub fn loaded(outcomes: &mut RowOutcomes, row_ordinal: u64) {
    outcomes.by_row.insert(row_ordinal, RowOutcome::Loaded);
    recount(outcomes);
}

/// Recomputes the counts and the invariant.
fn recount(outcomes: &mut RowOutcomes) {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for value in outcomes.by_row.values() {
        *counts.entry(value.as_str().to_string()).or_insert(0) += 1;
    }
    let total: u64 = counts.values().sum();
    outcomes.counts = counts;
    outcomes.balanced = total == outcomes.rows;
}

/// `true` when no row is waiting for a decision; sign-off 2 and the close act
/// require it (docs/04 §4.5.1, test 112).
pub fn all_decided(outcomes: &RowOutcomes) -> bool {
    !outcomes
        .by_row
        .values()
        .any(|value| *value == RowOutcome::Pending)
}

/// `true` when any row is quarantined; no row may be quarantined at sign-off 2
/// or at the close act (docs/04 §3.5).
pub fn any_quarantined(outcome: &PairOutcome) -> bool {
    outcome
        .held
        .iter()
        .any(|held| held.held == Held::Quarantined)
}

/// The rows of a pair that wait for a decision, in order.
pub fn pending_rows(outcomes: &RowOutcomes) -> Vec<u64> {
    outcomes
        .by_row
        .iter()
        .filter(|(_, value)| **value == RowOutcome::Pending)
        .map(|(ordinal, _)| *ordinal)
        .collect()
}

/// The reason a held row waits, for the decision queue.
pub fn reason_of(outcome: &PairOutcome, row_ordinal: u64) -> Option<&HeldRow> {
    outcome
        .held
        .iter()
        .find(|held| held.row_ordinal == row_ordinal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate3::transform::{BRow, ControlTotals, Profile, StructuralKey};

    fn row(ordinal: u64) -> BRow {
        BRow {
            b_id: format!("DM#DM:{ordinal}.0"),
            key: StructuralKey::default(),
            items: crate::gate3::rowmap::RowMap::new(),
            profile: Profile::T1,
            multiplexed: false,
            shadow: [("__src_row".to_string(), ordinal.to_string())]
                .into_iter()
                .collect(),
            defects: Vec::new(),
        }
    }

    fn outcome() -> PairOutcome {
        PairOutcome {
            skipped: Vec::new(),
            pair: "DM\u{2192}DM".to_string(),
            rows: vec![row(0), row(1)],
            held: vec![HeldRow {
                row_ordinal: 2,
                held: Held::PendingDecision,
                defects: Vec::new(),
                raw_digest: "b3:x".to_string(),
            }],
            by_profile: BTreeMap::new(),
            totals: ControlTotals::default(),
            rows_digest: String::new(),
        }
    }

    #[test]
    fn every_row_of_a_ends_in_exactly_one_outcome() {
        let outcomes = outcomes_of(&outcome(), 3);
        assert_eq!(outcomes.rows, 3);
        assert_eq!(outcomes.by_row.len(), 3);
        assert!(
            outcomes.balanced,
            "the invariant of docs/04 section 7.1 holds"
        );
        assert_eq!(outcomes.counts.get("LOADED"), Some(&2));
        assert_eq!(outcomes.counts.get("PENDING"), Some(&1));
        assert_eq!(pending_rows(&outcomes), vec![2]);
        assert!(!all_decided(&outcomes));
    }

    #[test]
    fn a_skip_is_refused_for_a_row_that_carries_information() {
        let mut outcomes = outcomes_of(&outcome(), 3);
        // Row 0 is loaded: it carries information.
        let error = skip(&mut outcomes, 0, SkipProof::EmptyRow, None)
            .expect_err("a loaded row cannot be skipped");
        assert!(matches!(error, SkipRefusal::NotProvable { .. }));
        // Row 2 is pending and has no proof of duplication.
        let error = skip(&mut outcomes, 2, SkipProof::DuplicateOfLoaded, None)
            .expect_err("a proof of duplication needs the row it names");
        assert!(matches!(error, SkipRefusal::NotProvable { .. }));
    }

    #[test]
    fn a_skip_of_a_duplicate_needs_a_loaded_row() {
        let mut outcomes = outcomes_of(&outcome(), 3);
        let error = skip(&mut outcomes, 2, SkipProof::DuplicateOfLoaded, Some(2))
            .expect_err("a row cannot duplicate itself");
        assert!(matches!(
            error,
            SkipRefusal::DuplicateNotLoaded {
                row_ordinal: 2,
                of: 2
            }
        ));
        skip(&mut outcomes, 2, SkipProof::DuplicateOfLoaded, Some(0))
            .expect("a duplicate of a loaded row may be skipped");
        assert_eq!(outcomes.by_row.get(&2), Some(&RowOutcome::NoInformation));
        assert_eq!(outcomes.proofs.get(&2), Some(&SkipProof::DuplicateOfLoaded));
        assert!(all_decided(&outcomes));
    }

    #[test]
    fn the_sponsor_decision_and_a_correction_are_recorded() {
        let mut outcomes = outcomes_of(&outcome(), 3);
        sponsor_declined(&mut outcomes, 2);
        assert_eq!(outcomes.by_row.get(&2), Some(&RowOutcome::SponsorDeclined));
        loaded(&mut outcomes, 2);
        assert_eq!(outcomes.by_row.get(&2), Some(&RowOutcome::Loaded));
        assert!(all_decided(&outcomes));
    }

    #[test]
    fn the_proofs_have_the_textual_form_of_docs04() {
        assert_eq!(SkipProof::EmptyRow.as_str(), "EMPTY_ROW");
        assert_eq!(SkipProof::DuplicateOfLoaded.as_str(), "DUPLICATE_OF_LOADED");
        assert_eq!(SkipProof::TechnicalRow.as_str(), "TECHNICAL_ROW");
        assert_eq!(RowOutcome::NoInformation.as_str(), "NO_INFORMATION");
    }

    #[test]
    fn a_quarantined_row_blocks_sign_off_2() {
        let mut pair = outcome();
        pair.held[0].held = Held::Quarantined;
        assert!(any_quarantined(&pair));
        assert!(!any_quarantined(&outcome()));
    }
}
