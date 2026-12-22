//! The go/no-go record of a production cutover (docs/20 §3.7, docs/22 §9,
//! H-189).
//!
//! It carries no cell value. The time and the actor are in the
//! `GO_NO_GO_RECORDED` event, not in the document; `measured_api_hours` is a
//! **decimal string** so that no float enters a hashed artifact (docs/02
//! Part C).
//!
//! [`CutoverRecord::check`] is what the engine runs before it accepts the
//! record: a `GO` with a calendar conflict, with an open checklist item or
//! with a window that cannot load is refused.

use serde::{Deserialize, Serialize};

use crate::error::{CrucibleError, ErrorCode, Result};
use crate::schema::Schema;

/// Schema identifier of the record.
pub const CUTOVER_SCHEMA: &str = "crucible.cutover.v1";

/// The schema file the record is validated against, compiled into the engine so
/// that an installed binary validates against the same file the repository
/// ships (docs/20 preamble).
pub const CUTOVER_SCHEMA_JSON: &str = include_str!("../../../schemas/cutover.v1.json");

/// The decisions of the cutover (docs/22 §9.4).
pub const DECISIONS: [&str; 2] = ["GO", "NO_GO"];

/// The statuses of a checklist item.
pub const CHECKLIST_STATUSES: [&str; 3] = ["OK", "NOT_OK", "NOT_APPLICABLE"];

/// The access control of the destination during the load (docs/22 §9.9).
pub const ACCESS_CONTROLS: [&str; 2] = ["configuration_mode", "study_migration_mode"];

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed).with_address(format!("cutover: {what}"))
}

/// Who declared the freeze of A, and the reference of the declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutoverFreezeRef {
    /// Who declared it.
    pub declared_by: String,
    /// The change ticket, e-mail or record it refers to.
    pub reference: String,
}

/// The load window against the measured throughput (docs/22 §9.5, H-185).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadWindow {
    /// Hours the window lasts.
    pub planned_hours: u64,
    /// Records per hour measured in the rehearsal.
    pub measured_records_per_hour: u64,
    /// Hours the API measured, as a decimal string.
    pub measured_api_hours: String,
}

/// The calendar check of docs/22 §9.8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarCheck {
    /// `true` when the window falls in a Vault General Release week or the
    /// weekend after it.
    pub general_release_conflict: bool,
}

/// One item of the go/no-go checklist (docs/22 §9.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChecklistItem {
    /// What is checked.
    pub item: String,
    /// `OK`, `NOT_OK` or `NOT_APPLICABLE`.
    pub status: String,
}

/// The go/no-go record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutoverRecord {
    /// `crucible.cutover.v1`.
    pub schema: String,
    /// The project.
    pub project_id: String,
    /// The run that loads.
    pub run_id: String,
    /// The sign-off 2 event it follows.
    pub approval_gate4: String,
    /// The declared freeze of A.
    pub source_freeze_ref: CutoverFreezeRef,
    /// The wave of the portfolio, when the study has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portfolio_wave: Option<String>,
    /// The extract that will be loaded.
    pub final_extract_hash: String,
    /// The `SOURCE_FINGERPRINT_CHECKED` event that compared it with A.
    pub source_fingerprint_event: String,
    /// The load window.
    pub load_window: LoadWindow,
    /// The calendar check.
    pub calendar_check: CalendarCheck,
    /// The access control of the destination during the load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_access_control: Option<String>,
    /// The rollback criteria, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_criteria: Option<String>,
    /// The checklist.
    #[serde(default)]
    pub checklist: Vec<ChecklistItem>,
    /// Digests of the communications log.
    #[serde(default)]
    pub communications_log: Vec<String>,
    /// `GO` or `NO_GO`.
    pub decision: String,
    /// The signature of the actor who recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

impl CutoverRecord {
    /// Checks the record before the engine accepts it.
    pub fn check(&self) -> Result<()> {
        if self.schema != CUTOVER_SCHEMA {
            return Err(refused("the record is not a crucible.cutover.v1"));
        }
        if !DECISIONS.contains(&self.decision.as_str()) {
            return Err(refused("the decision is GO or NO_GO"));
        }
        if self.source_freeze_ref.declared_by.trim().is_empty()
            || self.source_freeze_ref.reference.trim().is_empty()
        {
            return Err(refused(
                "the freeze of A names who declared it and its reference",
            ));
        }
        if !is_decimal_text(&self.load_window.measured_api_hours) {
            return Err(refused(
                "measured_api_hours is a decimal string, so that no float enters the record",
            ));
        }
        if let Some(control) = &self.destination_access_control {
            if !ACCESS_CONTROLS.contains(&control.as_str()) {
                return Err(refused(
                    "the access control is configuration_mode or study_migration_mode",
                ));
            }
        }
        for item in &self.checklist {
            if !CHECKLIST_STATUSES.contains(&item.status.as_str()) {
                return Err(refused(
                    "a checklist status is OK, NOT_OK or NOT_APPLICABLE",
                ));
            }
        }
        if self.decision == "NO_GO" {
            // A NO_GO carries the same document, so it is validated too: it is
            // the record of a decision, signed like the GO.
            self.validate_against_schema()?;
            return Ok(());
        }
        // A GO must be loadable and must not fall in a General Release week.
        if self.load_window.planned_hours == 0 || self.load_window.measured_records_per_hour == 0 {
            return Err(refused("a GO needs a window that can load"));
        }
        if self.calendar_check.general_release_conflict {
            return Err(refused(
                "a GO cannot fall in a Vault General Release week or the weekend after it",
            ));
        }
        if self.checklist.is_empty() {
            return Err(refused("a GO needs its checklist"));
        }
        if self.checklist.iter().any(|item| item.status == "NOT_OK") {
            return Err(refused("a GO cannot have an open checklist item"));
        }
        // The document has to conform to its schema before it is signed: a
        // field the schema does not know, or a value outside its closed set,
        // is refused here and never reaches a signature (docs/20 preamble).
        self.validate_against_schema()?;
        Ok(())
    }

    /// `true` when the record lets GATE 5 start.
    pub fn is_go(&self) -> bool {
        self.decision == "GO"
    }

    /// The record as JSON, ready to be validated and signed.
    pub fn to_value(&self) -> Result<serde_json::Value> {
        serde_json::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("cutover: the record does not serialise")
        })
    }

    /// Validates the record against `schemas/cutover.v1.json`.
    ///
    /// An artifact that does not conform to its schema is **never signed**
    /// (docs/20 preamble): the engine runs this before the first signature.
    pub fn validate_against_schema(&self) -> Result<()> {
        let schema = Schema::from_json(CUTOVER_SCHEMA_JSON)?;
        schema.validate(&self.to_value()?).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address("cutover: the record does not conform to schemas/cutover.v1.json")
        })
    }
}

/// `true` when the text is `digits[.digits]`, the shape the schema pins.
fn is_decimal_text(text: &str) -> bool {
    let (integer, fraction) = match text.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (text, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(integer) && fraction.map(digits).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::Hash;

    fn record() -> CutoverRecord {
        CutoverRecord {
            schema: CUTOVER_SCHEMA.to_string(),
            project_id: "prj_xp-301".to_string(),
            run_id: "run_3".to_string(),
            approval_gate4: "evt_project-9".to_string(),
            source_freeze_ref: CutoverFreezeRef {
                declared_by: "DOM\\jbolado".to_string(),
                reference: "CHG-0001".to_string(),
            },
            portfolio_wave: Some("wave-1".to_string()),
            final_extract_hash: Hash::of(b"extract").to_b3(),
            source_fingerprint_event: "evt_project-10".to_string(),
            load_window: LoadWindow {
                planned_hours: 12,
                measured_records_per_hour: 120_000,
                measured_api_hours: "9.5".to_string(),
            },
            calendar_check: CalendarCheck {
                general_release_conflict: false,
            },
            destination_access_control: Some("study_migration_mode".to_string()),
            rollback_criteria: Some("no rollback: deletes are irreversible".to_string()),
            checklist: vec![
                ChecklistItem {
                    item: "sign-off 2 signed".to_string(),
                    status: "OK".to_string(),
                },
                ChecklistItem {
                    item: "sandbox configuration equals production".to_string(),
                    status: "NOT_APPLICABLE".to_string(),
                },
            ],
            communications_log: vec![Hash::of(b"comms").to_b3()],
            decision: "GO".to_string(),
            signature: None,
        }
    }

    #[test]
    fn a_go_that_can_load_is_accepted() {
        record().check().unwrap();
        assert!(record().is_go());
    }

    #[test]
    fn a_go_with_a_calendar_conflict_is_refused() {
        let mut cutover = record();
        cutover.calendar_check.general_release_conflict = true;
        let err = cutover.check().unwrap_err();
        assert_eq!(err.code, ErrorCode::PreconditionFailed);
        assert!(err.address.unwrap().contains("General Release"));
    }

    #[test]
    fn a_go_with_an_open_item_or_no_checklist_is_refused() {
        let mut cutover = record();
        cutover.checklist[0].status = "NOT_OK".to_string();
        assert!(cutover.check().is_err());
        let mut cutover = record();
        cutover.checklist.clear();
        assert!(cutover.check().is_err());
    }

    #[test]
    fn a_go_needs_a_window_that_can_load() {
        let mut cutover = record();
        cutover.load_window.planned_hours = 0;
        assert!(cutover.check().is_err());
        let mut cutover = record();
        cutover.load_window.measured_records_per_hour = 0;
        assert!(cutover.check().is_err());
    }

    #[test]
    fn a_no_go_is_accepted_as_it_is() {
        let mut cutover = record();
        cutover.decision = "NO_GO".to_string();
        cutover.calendar_check.general_release_conflict = true;
        cutover.checklist.clear();
        cutover.check().unwrap();
        assert!(!cutover.is_go());
    }

    #[test]
    fn the_measured_api_hours_are_a_decimal_string() {
        for text in ["9.5", "0", "12"] {
            let mut cutover = record();
            cutover.load_window.measured_api_hours = text.to_string();
            cutover.check().unwrap();
        }
        for text in ["9,5", "", ".5", "9.", "9.5.1", "-1"] {
            let mut cutover = record();
            cutover.load_window.measured_api_hours = text.to_string();
            assert!(cutover.check().is_err(), "{text} must be refused");
        }
    }

    #[test]
    fn the_closed_sets_are_enforced() {
        let mut cutover = record();
        cutover.decision = "MAYBE".to_string();
        assert!(cutover.check().is_err());
        let mut cutover = record();
        cutover.checklist[0].status = "fine".to_string();
        assert!(cutover.check().is_err());
        let mut cutover = record();
        cutover.destination_access_control = Some("open".to_string());
        assert!(cutover.check().is_err());
        let mut cutover = record();
        cutover.schema = "crucible.cutover.v2".to_string();
        assert!(cutover.check().is_err());
    }

    #[test]
    fn the_record_refuses_what_its_schema_pins() {
        // The record the engine signs conforms to schemas/cutover.v1.json ...
        let cutover = record();
        cutover.validate_against_schema().unwrap();
        let schema = Schema::from_json(CUTOVER_SCHEMA_JSON).unwrap();
        // ... and the schema itself, not only `check`, refuses a field it does
        // not declare, a decision outside its closed set, a digest that is not
        // a b3 digest, and a required field that is missing (docs/20 preamble:
        // a document that does not conform is never signed).
        let mut extra = cutover.to_value().unwrap();
        extra["signature_note"] = serde_json::json!("unsigned");
        assert!(schema.validate(&extra).is_err());

        let mut decision = cutover.to_value().unwrap();
        decision["decision"] = serde_json::json!("MAYBE");
        assert!(schema.validate(&decision).is_err());

        let mut digest = cutover.to_value().unwrap();
        digest["final_extract_hash"] = serde_json::json!("not a digest");
        assert!(schema.validate(&digest).is_err());

        let mut missing = cutover.to_value().unwrap();
        missing.as_object_mut().unwrap().remove("approval_gate4");
        assert!(schema.validate(&missing).is_err());
    }

    #[test]
    fn the_record_round_trips_through_its_json() {
        let cutover = record();
        let text = serde_json::to_string(&cutover).unwrap();
        let back: CutoverRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(cutover, back);
        // An undeclared field is refused.
        let bad = text.replace("\"decision\":\"GO\"", "\"decision\":\"GO\",\"extra\":1");
        assert!(serde_json::from_str::<CutoverRecord>(&bad).is_err());
    }
}
