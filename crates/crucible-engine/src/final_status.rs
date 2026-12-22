//! `final_row_status` per pair (docs/22 §6.3, H-193, H-213, H-250).
//!
//! The act and the run's artifacts carry the final state of the rows of A **per
//! pair `table→object`**, never per table: with an `object_split` a row has one
//! status per pair, and a table that feeds no object has no pair.
//!
//! The counts are a **partition of the rows of A the pair read** (docs/22 §6.3):
//!
//! ```text
//! a_rows = LOADED_CREATED + LOADED_UPDATED + LOADED_UNCHANGED
//!        + HELD + DEST_REJECTED + NOT_SENT + ARCHIVED_ONLY
//! ```
//!
//! Nothing here is a subtraction that hides a fact:
//!
//! * `LOADED_*` are the rows the **destination** holds because this run wrote
//!   them, and how: the run's own before/after snapshots say whether the
//!   casebook did not exist (`CREATED`), changed (`UPDATED`) or came back with
//!   the same hash (`UNCHANGED`). A row whose casebook the run did **not** write
//!   is never loaded, however many rows of B the plan made of it.
//! * `ARCHIVED_ONLY` are the rows whose data reaches the legacy archive only:
//!   the rows a signed decision kept out of B (`SPONSOR_DECLINED`) **and** the
//!   rows of a casebook the destination already had (`DEST_COLLISION`: the
//!   legacy record is the record and is never overwritten, docs/04 GATE 4).
//! * `HELD` and `DEST_REJECTED` are the rows of B a load dependency held and the
//!   rows the destination itself rejected; both are known by `b_id`, so they are
//!   attributed exactly.
//! * `NOT_SENT` are the rows of A that did not reach B in that pair (docs/22
//!   §6.3). It is `a_rows − b_rows − SPONSOR_DECLINED`, and **H-250** requires it
//!   to be **exactly** the rows whose absence a decision proves: the rows held at
//!   GATE 3 with no decision plus the rows proven `NO_INFORMATION`. A row that
//!   neither reached B nor is proven is a defect, and [`check_partition`] refuses
//!   it — "it fits in the residual" is not the rule.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::FinalRowStatus;

/// The closed set of the statuses the act counts (docs/03 §6.3).
pub const ACT_STATUSES: [&str; 7] = [
    "LOADED_CREATED",
    "LOADED_UPDATED",
    "LOADED_UNCHANGED",
    "HELD",
    "DEST_REJECTED",
    "NOT_SENT",
    "ARCHIVED_ONLY",
];

/// What the destination says about the casebook a row of B belongs to, from the
/// run's own before/after snapshots and the set of casebooks it wrote
/// (docs/04 GATE 4, GATE 5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CasebookState {
    /// The run wrote it and the destination did not have it: the row is created.
    Created,
    /// The run wrote it over a version that existed and the hash changed.
    Replaced,
    /// The run wrote it over a version that existed and the hash did not change.
    Unchanged,
    /// The destination already had it and the run wrote nothing into it
    /// (`DEST_COLLISION`): the data reaches the legacy archive only.
    Collision,
    /// The destination does not hold it at all: the row did not reach V.
    Absent,
}

/// Classifies the casebook of one row of B (docs/04 GATE 4, H-213).
///
/// `before` and `after` are the per-casebook hashes of the destination before
/// and after the load; `written` is the set of casebooks the run wrote — the
/// ones whose rows it sent, i.e. the destination's own confirmation that the
/// casebook is this run's work and not a legacy record.
pub fn casebook_state(
    key: &str,
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    written: &BTreeSet<String>,
) -> CasebookState {
    let Some(after_hash) = after.get(key) else {
        return CasebookState::Absent;
    };
    if !written.contains(key) {
        // The destination holds it and this run wrote nothing into it: the
        // legacy record. The rows are archived only, never loaded.
        return CasebookState::Collision;
    }
    match before.get(key) {
        None => CasebookState::Created,
        Some(previous) if previous == after_hash => CasebookState::Unchanged,
        Some(_) => CasebookState::Replaced,
    }
}

/// What one pair read and delivered, and what the destination confirmed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairRows {
    /// Rows of A the pair read.
    pub a_rows: u64,
    /// Rows of B the pair wrote.
    pub b_rows: u64,
    /// Rows of B the destination rejected.
    pub dest_rejected: u64,
    /// Rows of B a load dependency held.
    pub held: u64,
    /// Rows of A held at GATE 3 with no decision.
    pub held_in_gate3: u64,
    /// Rows of A a signed decision proved `NO_INFORMATION`.
    pub no_information: u64,
    /// Rows of A the sponsor declined (`SPONSOR_DECLINED`).
    pub sponsor_declined: u64,
    /// Rows the destination created.
    pub created: u64,
    /// Rows the destination updated.
    pub updated: u64,
    /// Rows the destination reported unchanged.
    pub unchanged: u64,
    /// Rows of B whose casebook the destination already had (`DEST_COLLISION`).
    pub collision: u64,
    /// Rows a `LOAD_SUPPLEMENTAL` decision carries in the dataset's
    /// supplemental form (H-266): loaded, never archived only.
    pub supplemental: u64,
}

impl PairRows {
    /// The rows the destination **confirms** it holds because this run wrote
    /// them. It is what the destination answered, never `b_rows − something`.
    pub fn loaded(&self) -> u64 {
        self.created + self.updated + self.unchanged
    }

    /// The rows of A that did not reach B in this pair (docs/22 §6.3).
    pub fn not_sent(&self) -> u64 {
        self.a_rows
            .saturating_sub(self.b_rows)
            .saturating_sub(self.sponsor_declined)
            .saturating_sub(self.supplemental)
    }

    /// The rows whose absence a signed decision proves: the rows proven
    /// `NO_INFORMATION`. A row GATE 3 held with no decision is the opposite of
    /// proven, and the close refuses it (H-250).
    pub fn proven(&self) -> u64 {
        self.no_information
    }

    /// The rows that reach the legacy archive only: the sponsor declined them,
    /// or the destination already had their casebook.
    pub fn archived_only(&self) -> u64 {
        self.sponsor_declined + self.collision
    }

    /// The rows of B the pair sent and the destination accounted for.
    pub fn in_destination(&self) -> u64 {
        self.loaded() + self.held + self.dest_rejected + self.collision
    }

    /// Attributes one row of B to what the destination said about it.
    pub fn attribute(&mut self, state: CasebookState) {
        match state {
            CasebookState::Created => self.created += 1,
            CasebookState::Replaced => self.updated += 1,
            CasebookState::Unchanged => self.unchanged += 1,
            CasebookState::Collision => self.collision += 1,
            // A row whose casebook the destination does not hold never reached
            // V: it is a row of A that did not reach B, and the exact check of
            // [`check_partition`] fails unless a decision proves it.
            CasebookState::Absent => {}
        }
    }
}

/// The counts of one pair, by the statuses of `docs/03` §6.3.
pub fn counts_of(rows: &PairRows) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    out.insert(
        FinalRowStatus::LoadedCreated.as_str().to_string(),
        rows.created + rows.supplemental,
    );
    out.insert(
        FinalRowStatus::LoadedUpdated.as_str().to_string(),
        rows.updated,
    );
    out.insert(
        FinalRowStatus::LoadedUnchanged.as_str().to_string(),
        rows.unchanged,
    );
    out.insert(FinalRowStatus::Held.as_str().to_string(), rows.held);
    out.insert(
        FinalRowStatus::DestRejected.as_str().to_string(),
        rows.dest_rejected,
    );
    out.insert(
        FinalRowStatus::NotSent.as_str().to_string(),
        rows.not_sent(),
    );
    out.insert(
        FinalRowStatus::ArchivedOnly.as_str().to_string(),
        rows.archived_only(),
    );
    out
}

/// Checks that the counts are a partition of the rows of A the pair read, and
/// that nothing is called `NOT_SENT` that a decision does not prove (H-250).
///
/// A pair that fails is a defect of the engine, never a figure to report: the
/// close refuses it.
pub fn check_partition(pair: &str, rows: &PairRows, counts: &BTreeMap<String, u64>) -> Result<()> {
    let total: u64 = counts.values().sum();
    if total != rows.a_rows {
        return Err(
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "close: the final_row_status of {pair} covers {total} rows and the pair read {}",
                rows.a_rows
            )),
        );
    }
    // Every row of B is one of four things and no more: loaded, held,
    // rejected, or in a casebook the destination already had.
    if rows.in_destination() != rows.b_rows {
        return Err(
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "close: {pair} wrote {} rows of B and the destination accounts for {} \
                 (loaded {} + held {} + rejected {} + collision {})",
                rows.b_rows,
                rows.in_destination(),
                rows.loaded(),
                rows.held,
                rows.dest_rejected,
                rows.collision
            )),
        );
    }
    // H-250: `NOT_SENT` is exactly the rows a decision proves absent, never a
    // residual that happens to be big enough.
    let not_sent = counts
        .get(FinalRowStatus::NotSent.as_str())
        .copied()
        .unwrap_or(0);
    if not_sent != rows.proven() {
        return Err(
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "close: {pair} reports {not_sent} rows NOT_SENT and its decisions prove {} \
                 (docs/22 §6.3, H-250)",
                rows.proven()
            )),
        );
    }
    Ok(())
}

/// H-181 for the shape of a corrective child run: the rows its parent left
/// held or rejected, and the child loaded, are **loaded** at close, because the
/// state of a key is that of its last write (docs/22 §6.2, H-181, H-250).
///
/// The rows of B of the parent and of the child are the same rows — the child
/// sends exactly what the parent could not, it never sends them twice — so a
/// child that loads a different number of rows than its parent left pending is
/// refused, not absorbed.
pub fn merge_corrective_child(pair: &str, parent: &PairRows, child: &PairRows) -> Result<PairRows> {
    let pending = parent.held + parent.dest_rejected;
    if child.loaded() != pending {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
            "close: {pair}: the corrective run loaded {} rows and its parent left {pending} pending \
             (docs/22 §6.2, H-250)",
            child.loaded()
        )));
    }
    let mut out = parent.clone();
    // The rows the child loads are the rows the destination did **not** hold
    // before the project wrote them: they are creations of the project,
    // whatever the child's own snapshot says about the casebook. A casebook is
    // a subject, and the subject's casebook may already exist because another
    // form of the same subject loaded in the parent while this form was
    // rejected — the row itself is new (docs/22 §6.3, H-181).
    out.created += child.loaded();
    out.held = 0;
    out.dest_rejected = 0;
    out.b_rows = parent.b_rows;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(a: u64, b: u64) -> PairRows {
        PairRows {
            a_rows: a,
            b_rows: b,
            ..PairRows::default()
        }
    }

    fn hashes(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, hash)| ((*key).to_string(), (*hash).to_string()))
            .collect()
    }

    fn written(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|key| (*key).to_string()).collect()
    }

    #[test]
    fn a_first_load_of_a_pair_is_created() {
        let before = hashes(&[]);
        let after = hashes(&[("S|1", "b3:a")]);
        let written = written(&["S|1"]);
        let mut pair_rows = rows(306, 306);
        pair_rows.created = 305;
        pair_rows.attribute(casebook_state("S|1", &before, &after, &written));
        let counts = counts_of(&pair_rows);
        check_partition("DM→DM", &pair_rows, &counts).unwrap();
        assert_eq!(counts["LOADED_CREATED"], 306);
        assert_eq!(counts["NOT_SENT"], 0);
        assert_eq!(counts["ARCHIVED_ONLY"], 0);
    }

    #[test]
    fn a_casebook_the_destination_already_had_is_archived_only() {
        // The measured shape of B_poor's DM pair: 50 rows of A and of B, of
        // which 2 fall in a casebook V_vault already holds (BP-31). The
        // destination confirms 48 created; the 2 are ARCHIVED_ONLY, and the
        // act no longer calls them loaded.
        let before = hashes(&[("S|9001", "b3:legacy")]);
        let after = hashes(&[("S|9001", "b3:legacy")]);
        let written = written(&[]);
        let mut pair_rows = rows(50, 50);
        pair_rows.created = 48;
        // The two rows of A that fall in that legacy casebook.
        pair_rows.attribute(casebook_state("S|9001", &before, &after, &written));
        pair_rows.attribute(casebook_state("S|9001", &before, &after, &written));
        let counts = counts_of(&pair_rows);
        check_partition("DM→DM", &pair_rows, &counts).unwrap();
        assert_eq!(counts["LOADED_CREATED"], 48);
        assert_eq!(counts["ARCHIVED_ONLY"], 2);
        assert_eq!(counts["NOT_SENT"], 0);
        assert_eq!(counts.values().sum::<u64>(), 50);
    }

    #[test]
    fn an_updated_and_an_unchanged_casebook_are_not_created() {
        let before = hashes(&[("S|1", "b3:old"), ("S|2", "b3:same")]);
        let after = hashes(&[("S|1", "b3:new"), ("S|2", "b3:same")]);
        let written = written(&["S|1", "S|2"]);
        assert_eq!(
            casebook_state("S|1", &before, &after, &written),
            CasebookState::Replaced
        );
        assert_eq!(
            casebook_state("S|2", &before, &after, &written),
            CasebookState::Unchanged
        );
        let mut pair_rows = rows(2, 2);
        pair_rows.attribute(casebook_state("S|1", &before, &after, &written));
        pair_rows.attribute(casebook_state("S|2", &before, &after, &written));
        let counts = counts_of(&pair_rows);
        check_partition("VS→VS", &pair_rows, &counts).unwrap();
        assert_eq!(counts["LOADED_UPDATED"], 1);
        assert_eq!(counts["LOADED_UNCHANGED"], 1);
        assert_eq!(counts["LOADED_CREATED"], 0);
    }

    #[test]
    fn a_casebook_the_destination_does_not_hold_is_not_loaded() {
        let before = hashes(&[]);
        let after = hashes(&[]);
        let written = written(&["S|1"]);
        assert_eq!(
            casebook_state("S|1", &before, &after, &written),
            CasebookState::Absent
        );
        // Two rows of A, one of B, none proven absent: refused.
        let mut pair_rows = rows(2, 1);
        pair_rows.attribute(casebook_state("S|1", &before, &after, &written));
        pair_rows.created = 1;
        let counts = counts_of(&pair_rows);
        assert!(check_partition("LB→LB", &pair_rows, &counts).is_err());
    }

    #[test]
    fn not_sent_must_equal_the_proven_rows_exactly() {
        // VS: 536 rows of A, 534 of B (2 proven NO_INFORMATION), 22 collision.
        let mut pair_rows = rows(536, 534);
        pair_rows.created = 512;
        pair_rows.no_information = 2;
        pair_rows.collision = 22;
        let counts = counts_of(&pair_rows);
        check_partition("VS→VS", &pair_rows, &counts).unwrap();
        assert_eq!(counts["NOT_SENT"], 2);
        assert_eq!(counts["ARCHIVED_ONLY"], 22);
        assert_eq!(counts.values().sum::<u64>(), 536);

        // One row fewer proven than NOT_SENT: refused (H-250).
        let mut loose = pair_rows.clone();
        loose.no_information = 1;
        let counts = counts_of(&loose);
        assert!(check_partition("VS→VS", &loose, &counts).is_err());
        // One row more: refused too — "it fits" is not the rule.
        let mut tight = pair_rows.clone();
        tight.no_information = 3;
        let counts = counts_of(&tight);
        assert!(check_partition("VS→VS", &tight, &counts).is_err());
    }

    #[test]
    fn a_row_held_in_gate_3_with_no_decision_is_never_proven() {
        let mut pair_rows = rows(10, 9);
        pair_rows.created = 9;
        pair_rows.held_in_gate3 = 1;
        let counts = counts_of(&pair_rows);
        assert!(check_partition("DM→DM", &pair_rows, &counts).is_err());
    }

    #[test]
    fn a_held_row_and_a_rejected_row_are_attributed_and_do_not_count_as_loaded() {
        let mut pair_rows = rows(100, 100);
        pair_rows.created = 90;
        pair_rows.held = 6;
        pair_rows.dest_rejected = 4;
        let counts = counts_of(&pair_rows);
        check_partition("LB→LB", &pair_rows, &counts).unwrap();
        assert_eq!(counts["HELD"], 6);
        assert_eq!(counts["DEST_REJECTED"], 4);
        assert_eq!(counts["LOADED_CREATED"], 90);
    }

    #[test]
    fn the_rows_of_b_that_are_not_accounted_for_are_refused() {
        let mut pair_rows = rows(100, 100);
        pair_rows.created = 90;
        let counts = counts_of(&pair_rows);
        assert!(check_partition("LB→LB", &pair_rows, &counts).is_err());
    }

    #[test]
    fn the_counts_must_add_up_to_the_rows_of_a() {
        let mut pair_rows = rows(100, 100);
        pair_rows.created = 90;
        pair_rows.held = 6;
        pair_rows.dest_rejected = 4;
        let mut counts = counts_of(&pair_rows);
        assert!(check_partition("LB→LB", &pair_rows, &counts).is_ok());
        counts.insert("NOT_SENT".to_string(), 5);
        counts.insert("LOADED_CREATED".to_string(), 95);
        assert!(check_partition("LB→LB", &pair_rows, &counts).is_err());
    }

    #[test]
    fn a_corrective_child_moves_the_rows_its_parent_held_into_loaded() {
        // The shape of a project with a corrective child (docs/22 §6.2, H-181):
        // the parent leaves 23 LB rows held and the destination rejects 6 VS
        // rows; the child loads exactly those, pair by pair. The rows are
        // **created** by the project: the destination did not hold them, and a
        // casebook that already exists (another form of the same subject) does
        // not make a new row an update.
        let mut lb = rows(1101816, 1101816);
        lb.created = 1101793;
        lb.held = 23;
        let mut vs = rows(61212, 61212);
        vs.created = 61206;
        vs.dest_rejected = 6;
        let mut child_lb = rows(0, 23);
        child_lb.updated = 23;
        let mut child_vs = rows(0, 6);
        child_vs.updated = 6;
        let merged_lb = merge_corrective_child("LB→LB", &lb, &child_lb).unwrap();
        let merged_vs = merge_corrective_child("VS→VS", &vs, &child_vs).unwrap();
        let counts = counts_of(&merged_lb);
        check_partition("LB→LB", &merged_lb, &counts).unwrap();
        assert_eq!(counts["HELD"], 0);
        assert_eq!(counts["LOADED_CREATED"], 1101816);
        assert_eq!(counts["LOADED_UPDATED"], 0);
        assert_eq!(counts.values().sum::<u64>(), 1101816);
        let counts = counts_of(&merged_vs);
        check_partition("VS→VS", &merged_vs, &counts).unwrap();
        assert_eq!(counts["DEST_REJECTED"], 0);
        assert_eq!(counts["LOADED_CREATED"], 61212);
        // A child that loads more than its parent left pending is refused.
        let mut too_many = rows(0, 24);
        too_many.updated = 24;
        assert!(merge_corrective_child("LB→LB", &lb, &too_many).is_err());
    }
}
