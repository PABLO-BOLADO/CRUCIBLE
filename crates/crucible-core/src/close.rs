//! The project's close act (docs/20 §3.6, docs/22 §6, H-109, H-176).
//!
//! **It is not a gate.** It is the human acceptance of the result of all the
//! runs, signed twice (a Supervisor and a Release). The engine checks the
//! explicit criteria of docs/22 §6.2 **before** it accepts the first
//! signature and says which one is missing; [`check_criteria`] is that check,
//! over the evidence the engine gathers.
//!
//! **The act is immutable once both signatures exist** (H-176): a later
//! problem is handled by reopening and a **new** act with `sequence + 1` and
//! `supersedes` set to the hash of the previous one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{CrucibleError, ErrorCode, Result};
use crate::schema::Schema;

/// Schema identifier of the act.
pub const CLOSE_ACT_SCHEMA: &str = "crucible.close_act.v1";

/// The schema file the act is validated against, compiled into the engine
/// (docs/20 preamble).
pub const CLOSE_ACT_SCHEMA_JSON: &str = include_str!("../../../schemas/close_act.v1.json");

/// The states a run may have in the act (docs/22 §2.2, H-180).
pub const RUN_STATES: [&str; 4] = ["ACTIVE", "ABANDONED", "CLOSED", "SUPERSEDED"];

/// The role whose external sign-off the close act requires by default
/// (docs/22 §6.1, H-247).
pub const DEFAULT_REQUIRED_SIGNOFF: &str = "sponsor_qa";

fn refused(criterion: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_address(format!("close: criterion {criterion} — {what}"))
}

/// One run of the project, as the act records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseRun {
    /// The run.
    pub run_id: String,
    /// `ACTIVE`, `ABANDONED`, `CLOSED` or `SUPERSEDED`.
    pub state: String,
    /// Digest of its run manifest.
    pub run_manifest: String,
}

/// The row outcomes of the project (docs/03 §2.5, H-250).
///
/// The keys are the ones `schemas/close_act.v1.json` pins, in upper case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "UPPERCASE")]
pub struct RowOutcomes {
    /// Rows that reached V.
    pub loaded: u64,
    /// Rows of A that did not reach V, proven to carry no information.
    pub no_information: u64,
    /// Rows the sponsor declined to load, with its external sign-off.
    pub sponsor_declined: u64,
    /// Rows in quarantine: **zero at close** (H-250).
    pub quarantined: u64,
}

/// An external sign-off attached to the act (H-202).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalSignoff {
    /// The reference of the document.
    pub reference: String,
    /// The role that signed it.
    pub role: String,
    /// Digest of the attached document.
    pub document_hash: String,
}

/// The close act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseAct {
    /// `crucible.close_act.v1`.
    pub schema: String,
    /// The project.
    pub project_id: String,
    /// 1 for the first act.
    pub sequence: u32,
    /// Digest of the act this one supersedes; `None` for the first.
    pub supersedes: Option<String>,
    /// The runs of the project.
    pub runs: Vec<CloseRun>,
    /// `final_row_status` counts per pair `table→object` (H-193).
    pub final_row_status: BTreeMap<String, BTreeMap<String, u64>>,
    /// Digests of the ledgers, per identity.
    pub ledger: BTreeMap<String, String>,
    /// Digest of the loss and exclusion register (criterion 10).
    pub loss_register: Option<String>,
    /// Digest of the legacy audit archive (criterion 11).
    pub audit_archive: Option<String>,
    /// Digests of the design changes of the project (criterion 10b).
    pub design_changes: Vec<String>,
    /// The A ↔ B closure signed at sign-off 2.
    pub lineage_root_ab: Option<String>,
    /// The A → B → V closure of docs/04 §5.13 (criterion 12).
    pub lineage_root_abv: String,
    /// The row outcomes.
    pub row_outcomes: RowOutcomes,
    /// Days of the correction window before the purge (H-176).
    pub purge_hold_days: u32,
    /// What is retained.
    pub retained: Vec<String>,
    /// What is purged, and when.
    pub purge_after: Vec<String>,
    /// The external sign-offs attached.
    pub external_signoffs: Vec<ExternalSignoff>,
    /// The root of the project chain, to be written down off the machine.
    pub chain_root: String,
    /// The signatures of the two approvers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

impl CloseAct {
    /// Checks the act against itself: the sequence, what it supersedes, the
    /// closed sets and the invariants the schema pins.
    pub fn check(&self) -> Result<()> {
        if self.schema != CLOSE_ACT_SCHEMA {
            return Err(refused("0", "the act is not a crucible.close_act.v1"));
        }
        if self.sequence == 0 {
            return Err(refused("0", "the sequence starts at 1"));
        }
        if (self.sequence == 1) != self.supersedes.is_none() {
            return Err(refused(
                "0",
                "the first act supersedes nothing and a later one supersedes the previous act",
            ));
        }
        if self.runs.is_empty() {
            return Err(refused("1", "the act names the runs of the project"));
        }
        for run in &self.runs {
            if !RUN_STATES.contains(&run.state.as_str()) {
                return Err(refused("1", "a run state is not of the closed set"));
            }
        }
        if self.row_outcomes.quarantined != 0 {
            return Err(refused("4", "no row is in quarantine at close (H-250)"));
        }
        if self.lineage_root_abv.is_empty() {
            return Err(refused("12", "the act carries lineage_root_abv"));
        }
        // Criterion 10 of docs/22 §6.2: the loss and exclusion register and the
        // certified legacy audit archive are written before the act, and the
        // close is refused while either is missing (docs/23 §7, docs/20 §11.2).
        if self.loss_register.is_none() {
            return Err(refused(
                "10",
                "the act carries the loss and exclusion register",
            ));
        }
        if self.audit_archive.is_none() {
            return Err(refused("11", "the act carries the legacy audit archive"));
        }
        if self.chain_root.is_empty() {
            return Err(refused("0", "the act carries the root of the chain"));
        }
        // The act has to conform to its schema before the first signature
        // (docs/20 preamble): a field the schema does not know, or a value
        // outside its closed set, never reaches a signature.
        self.validate_against_schema()?;
        Ok(())
    }

    /// The act as JSON, ready to be validated and signed.
    pub fn to_value(&self) -> Result<serde_json::Value> {
        serde_json::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("close: the act does not serialise")
        })
    }

    /// Validates the act against `schemas/close_act.v1.json`.
    pub fn validate_against_schema(&self) -> Result<()> {
        let schema = Schema::from_json(CLOSE_ACT_SCHEMA_JSON)?;
        schema.validate(&self.to_value()?).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address("close: the act does not conform to schemas/close_act.v1.json")
        })
    }
}

/// The evidence the engine gathers before it accepts the first signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseEvidence {
    /// The runs of the project, with their state.
    pub runs: Vec<CloseRun>,
    /// Every `CLOSED` run has GATE 5.5 closed on `identity_prod` and its final
    /// report signed.
    pub gate55_closed: bool,
    /// The `prod` ledger matches V at the last GATE 5.5, with no open
    /// `READBACK_MISMATCH`.
    pub ledger_matches_v: bool,
    /// The row outcomes of the project.
    pub row_outcomes: RowOutcomes,
    /// Rows in `DEST_REJECTED` or `HELD` that are not accepted with their own
    /// reason.
    pub unloaded_unaccepted: u64,
    /// "In V, absent from A" removals left undecided.
    pub removals_undecided: u64,
    /// Live records of the `test` ledger that are not declared with a reason.
    pub test_ledger_live_undeclared: u64,
    /// `CLOSED` or `SUPERSEDED` runs without an exported evidence package.
    pub runs_without_evidence: u64,
    /// The extract retention decision was taken.
    pub retention_decided: bool,
    /// The loss register is signed at the sign-off 2 of every delivering run
    /// and no item is left without a decision.
    pub loss_register_signed: bool,
    /// Design changes that are not complete and applied with `EXACT`.
    pub design_changes_open: u64,
    /// The legacy audit archive is written and its join-key index verified
    /// against the `prod` ledger.
    pub audit_archive_verified: bool,
    /// The A → B → V closure is complete on 100 % of cells, computed by the
    /// engine and by `verifier-py` with equal results.
    pub lineage_complete: bool,
    /// Roles whose external sign-off the project requires at the close act.
    pub required_signoff_roles: Vec<String>,
    /// The external sign-offs attached.
    pub external_signoffs: Vec<ExternalSignoff>,
}

/// Checks the explicit criteria of docs/22 §6.2.
///
/// The error names the criterion that is missing.
pub fn check_criteria(evidence: &CloseEvidence) -> Result<()> {
    // 1 — no ACTIVE run.
    if let Some(run) = evidence.runs.iter().find(|run| run.state == "ACTIVE") {
        return Err(refused(
            "1",
            &format!("the run {} is still ACTIVE", run.run_id),
        ));
    }
    // 2 — at least one CLOSED run, each with GATE 5.5 closed.
    if !evidence.runs.iter().any(|run| run.state == "CLOSED") {
        return Err(refused("2", "no run is CLOSED"));
    }
    if !evidence.gate55_closed {
        return Err(refused(
            "2",
            "a CLOSED run has no GATE 5.5 on identity_prod or no signed final report",
        ));
    }
    // 3 — the prod ledger matches V.
    if !evidence.ledger_matches_v {
        return Err(refused(
            "3",
            "the prod ledger does not match V, or a READBACK_MISMATCH is open",
        ));
    }
    // 4 — no row loss.
    if evidence.row_outcomes.quarantined != 0 {
        return Err(refused("4", "a row is in quarantine"));
    }
    // 5 — DEST_REJECTED and HELD are zero, or accepted one by one.
    if evidence.unloaded_unaccepted != 0 {
        return Err(refused(
            "5",
            "a row is DEST_REJECTED or HELD and is not accepted with its own reason",
        ));
    }
    // 6 — no undecided removal.
    if evidence.removals_undecided != 0 {
        return Err(refused(
            "6",
            "an 'in V, absent from A' removal is left undecided",
        ));
    }
    // 7 — the test ledger.
    if evidence.test_ledger_live_undeclared != 0 {
        return Err(refused(
            "7",
            "the test ledger has live records that are not declared",
        ));
    }
    // 8 — evidence exported.
    if evidence.runs_without_evidence != 0 {
        return Err(refused(
            "8",
            "a CLOSED or SUPERSEDED run has no exported evidence package",
        ));
    }
    // 9 — retention decided.
    if !evidence.retention_decided {
        return Err(refused("9", "the extract retention decision is not taken"));
    }
    // 10 — loss register signed.
    if !evidence.loss_register_signed {
        return Err(refused(
            "10",
            "the loss and exclusion register is not signed, or an item has no decision",
        ));
    }
    // 10b — design changes.
    if evidence.design_changes_open != 0 {
        return Err(refused(
            "10b",
            "a design change is not complete and applied with EXACT",
        ));
    }
    // 11 — legacy audit archive.
    if !evidence.audit_archive_verified {
        return Err(refused(
            "11",
            "the legacy audit archive is not written, or its join-key index is not verified",
        ));
    }
    // 12 — the end-to-end lineage.
    if !evidence.lineage_complete {
        return Err(refused(
            "12",
            "the A → B → V closure is not complete on 100 % of cells",
        ));
    }
    // External sign-offs the project requires at this point (H-247).
    for role in &evidence.required_signoff_roles {
        if !evidence
            .external_signoffs
            .iter()
            .any(|signoff| &signoff.role == role)
        {
            return Err(refused(
                "external sign-off",
                &format!("the external sign-off of {role} is not attached"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::Hash;

    fn run(id: &str, state: &str) -> CloseRun {
        CloseRun {
            run_id: id.to_string(),
            state: state.to_string(),
            run_manifest: Hash::of(id.as_bytes()).to_b3(),
        }
    }

    fn evidence() -> CloseEvidence {
        CloseEvidence {
            runs: vec![run("run_1", "CLOSED"), run("run_2", "SUPERSEDED")],
            gate55_closed: true,
            ledger_matches_v: true,
            row_outcomes: RowOutcomes {
                loaded: 100,
                no_information: 2,
                sponsor_declined: 1,
                quarantined: 0,
            },
            unloaded_unaccepted: 0,
            removals_undecided: 0,
            test_ledger_live_undeclared: 0,
            runs_without_evidence: 0,
            retention_decided: true,
            loss_register_signed: true,
            design_changes_open: 0,
            audit_archive_verified: true,
            lineage_complete: true,
            required_signoff_roles: vec![DEFAULT_REQUIRED_SIGNOFF.to_string()],
            external_signoffs: vec![ExternalSignoff {
                reference: "UAT-2026-01".to_string(),
                role: DEFAULT_REQUIRED_SIGNOFF.to_string(),
                document_hash: Hash::of(b"uat").to_b3(),
            }],
        }
    }

    fn act() -> CloseAct {
        CloseAct {
            schema: CLOSE_ACT_SCHEMA.to_string(),
            project_id: "prj_xp-301".to_string(),
            sequence: 1,
            supersedes: None,
            runs: vec![run("run_1", "CLOSED")],
            final_row_status: BTreeMap::from([(
                "VS→VS".to_string(),
                BTreeMap::from([("LOADED_CREATED".to_string(), 100u64)]),
            )]),
            ledger: BTreeMap::from([("prod".to_string(), Hash::of(b"ledger").to_b3())]),
            loss_register: Some(Hash::of(b"loss").to_b3()),
            audit_archive: Some(Hash::of(b"archive").to_b3()),
            design_changes: vec![Hash::of(b"change").to_b3()],
            lineage_root_ab: Some(Hash::of(b"ab").to_b3()),
            lineage_root_abv: Hash::of(b"abv").to_b3(),
            row_outcomes: RowOutcomes {
                loaded: 100,
                no_information: 2,
                sponsor_declined: 1,
                quarantined: 0,
            },
            purge_hold_days: 30,
            retained: vec!["ledger".to_string(), "evidence".to_string()],
            purge_after: vec!["extract after 30 days".to_string()],
            external_signoffs: vec![ExternalSignoff {
                reference: "UAT-2026-01".to_string(),
                role: DEFAULT_REQUIRED_SIGNOFF.to_string(),
                document_hash: Hash::of(b"uat").to_b3(),
            }],
            chain_root: Hash::of(b"chain").to_b3(),
            signature: None,
        }
    }

    #[test]
    fn an_act_that_satisfies_every_criterion_is_accepted() {
        check_criteria(&evidence()).unwrap();
        act().check().unwrap();
    }

    #[test]
    fn every_criterion_names_itself_when_it_is_missing() {
        let mut e = evidence();
        e.runs.push(run("run_3", "ACTIVE"));
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 1"));

        let mut e = evidence();
        e.runs = vec![run("run_1", "ABANDONED")];
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 2"));

        let mut e = evidence();
        e.gate55_closed = false;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 2"));

        let mut e = evidence();
        e.ledger_matches_v = false;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 3"));

        let mut e = evidence();
        e.row_outcomes.quarantined = 1;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 4"));

        let mut e = evidence();
        e.unloaded_unaccepted = 6;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 5"));

        let mut e = evidence();
        e.removals_undecided = 1;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 6"));

        let mut e = evidence();
        e.test_ledger_live_undeclared = 3;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 7"));

        let mut e = evidence();
        e.runs_without_evidence = 1;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 8"));

        let mut e = evidence();
        e.retention_decided = false;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 9"));

        let mut e = evidence();
        e.loss_register_signed = false;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 10"));

        let mut e = evidence();
        e.design_changes_open = 1;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 10b"));

        let mut e = evidence();
        e.audit_archive_verified = false;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 11"));

        let mut e = evidence();
        e.lineage_complete = false;
        assert!(check_criteria(&e)
            .unwrap_err()
            .address
            .unwrap()
            .contains("criterion 12"));

        let mut e = evidence();
        e.external_signoffs.clear();
        let address = check_criteria(&e).unwrap_err().address.unwrap();
        assert!(address.contains("external sign-off"), "{address}");
    }

    #[test]
    fn a_second_act_supersedes_the_first() {
        let mut second = act();
        second.sequence = 2;
        second.supersedes = Some(Hash::of(b"first-act").to_b3());
        second.check().unwrap();

        // The first act supersedes nothing, and a later one must supersede.
        let mut wrong = act();
        wrong.sequence = 2;
        assert!(wrong.check().is_err());
        let mut wrong = act();
        wrong.supersedes = Some(Hash::of(b"something").to_b3());
        assert!(wrong.check().is_err());
    }

    #[test]
    fn the_act_refuses_what_its_schema_pins() {
        let mut wrong = act();
        wrong.row_outcomes.quarantined = 1;
        assert!(wrong.check().is_err());
        let mut wrong = act();
        wrong.runs[0].state = "PAUSED".to_string();
        assert!(wrong.check().is_err());
        let mut wrong = act();
        wrong.lineage_root_abv = String::new();
        assert!(wrong.check().is_err());
        let mut wrong = act();
        wrong.schema = "crucible.close_act.v2".to_string();
        assert!(wrong.check().is_err());
        // A document the schema does not know never reaches a signature.
        let mut wrong = act();
        wrong
            .ledger
            .insert("prod".to_string(), "not a digest".to_string());
        assert!(wrong.check().is_err());
        let mut wrong = act();
        wrong.runs[0].run_manifest = "b3:short".to_string();
        assert!(wrong.check().is_err());
    }

    #[test]
    fn the_act_round_trips_through_its_json() {
        let act = act();
        let text = serde_json::to_string(&act).unwrap();
        let back: CloseAct = serde_json::from_str(&text).unwrap();
        assert_eq!(act, back);
        let bad = text.replace("\"sequence\":1", "\"sequence\":1,\"extra\":true");
        assert!(serde_json::from_str::<CloseAct>(&bad).is_err());
    }
}
