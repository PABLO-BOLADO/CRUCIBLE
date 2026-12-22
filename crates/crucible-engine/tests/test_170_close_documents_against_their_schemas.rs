//! D-170 (block 22): the `crucible.cutover.v1` and the `crucible.close_act.v1`
//! are validated against `schemas/` **before** the first signature (docs/20
//! preamble, docs/22 §6.1 and §9.4).
//!
//! The test reads the schema files from the repository — not the copy the
//! binary carries — so a document that conforms here conforms to what the
//! repository ships, and it asserts the refusal of a document that does not:
//! a field the schema does not declare, a decision outside its closed set, a
//! digest that is not a `b3:` digest and a required field that is missing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crucible_core::close::{
    CloseAct, CloseRun, ExternalSignoff, RowOutcomes, CLOSE_ACT_SCHEMA, CLOSE_ACT_SCHEMA_JSON,
};
use crucible_core::cutover::{
    CalendarCheck, ChecklistItem, CutoverFreezeRef, CutoverRecord, LoadWindow, CUTOVER_SCHEMA,
    CUTOVER_SCHEMA_JSON,
};
use crucible_core::error::ErrorCode;
use crucible_core::hash::Hash;
use crucible_core::schema::Schema;

/// A schema file as the repository holds it.
fn repository_schema(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("schemas")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{} is read from the repository", path.display()))
}

fn digest(text: &str) -> String {
    Hash::of(text.as_bytes()).to_b3()
}

/// The go/no-go of docs/22 §9.4, as the engine builds it for a GO.
fn cutover_record() -> CutoverRecord {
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
        final_extract_hash: digest("extract"),
        source_fingerprint_event: "evt_project-10".to_string(),
        load_window: LoadWindow {
            planned_hours: 24,
            measured_records_per_hour: 1_000_000,
            measured_api_hours: "1.5".to_string(),
        },
        calendar_check: CalendarCheck {
            general_release_conflict: false,
        },
        destination_access_control: Some("study_migration_mode".to_string()),
        rollback_criteria: Some("rollback to A if the readback is not 100 %".to_string()),
        checklist: vec![ChecklistItem {
            item: "sign-off 2 of the run signed".to_string(),
            status: "OK".to_string(),
        }],
        communications_log: vec![digest("the window is agreed with the destination owner")],
        decision: "GO".to_string(),
        signature: None,
    }
}

/// The close act of docs/22 §6, as the engine builds it.
fn close_act() -> CloseAct {
    let mut final_row_status: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut pair: BTreeMap<String, u64> = BTreeMap::new();
    pair.insert("LOADED_CREATED".to_string(), 1189);
    pair.insert("HELD".to_string(), 18);
    pair.insert("NOT_SENT".to_string(), 0);
    final_row_status.insert("DM|DEMOG#DEMOG".to_string(), pair);
    let mut ledger: BTreeMap<String, String> = BTreeMap::new();
    ledger.insert("prod".to_string(), digest("the prod ledger"));
    ledger.insert("test".to_string(), digest("the test ledger"));
    ledger.insert("root".to_string(), digest("both ledgers"));
    CloseAct {
        schema: CLOSE_ACT_SCHEMA.to_string(),
        project_id: "prj_xp-301".to_string(),
        sequence: 1,
        supersedes: None,
        runs: vec![
            CloseRun {
                run_id: "run_2".to_string(),
                state: "SUPERSEDED".to_string(),
                run_manifest: digest("the machine of run_2"),
            },
            CloseRun {
                run_id: "run_3".to_string(),
                state: "CLOSED".to_string(),
                run_manifest: digest("the machine of run_3"),
            },
        ],
        final_row_status,
        ledger,
        loss_register: Some(digest("the loss and exclusion register")),
        audit_archive: Some(digest("the legacy audit archive")),
        design_changes: vec![digest("DC-C-01")],
        lineage_root_ab: None,
        lineage_root_abv: digest("the A -> B -> V closure"),
        row_outcomes: RowOutcomes {
            loaded: 1189,
            no_information: 0,
            sponsor_declined: 18,
            quarantined: 0,
        },
        purge_hold_days: 30,
        retained: vec!["chains and anchors".to_string()],
        purge_after: vec!["B and the packages after the purge hold".to_string()],
        external_signoffs: vec![ExternalSignoff {
            reference: "UAT-SAMPLING-0001".to_string(),
            role: "sponsor_qa".to_string(),
            document_hash: digest("the UAT sampling plan and its result"),
        }],
        chain_root: digest("the root of the project chain"),
        signature: None,
    }
}

/// The schema the binary carries is the file the repository ships (docs/20
/// preamble).
#[test]
fn the_compiled_schemas_are_the_ones_in_the_repository() {
    assert_eq!(CUTOVER_SCHEMA_JSON, repository_schema("cutover.v1.json"));
    assert_eq!(
        CLOSE_ACT_SCHEMA_JSON,
        repository_schema("close_act.v1.json")
    );
}

/// Both documents validate against their schema before the first signature.
#[test]
fn both_documents_conform_to_the_schema_the_repository_ships() {
    let cutover = cutover_record();
    cutover
        .validate_against_schema()
        .expect("the cutover record conforms");
    let schema = Schema::from_json(&repository_schema("cutover.v1.json")).expect("the schema");
    schema
        .validate(&cutover.to_value().expect("the record serialises"))
        .expect("the record conforms to the file on disk");

    let act = close_act();
    act.validate_against_schema().expect("the act conforms");
    let schema = Schema::from_json(&repository_schema("close_act.v1.json")).expect("the schema");
    schema
        .validate(&act.to_value().expect("the act serialises"))
        .expect("the act conforms to the file on disk");
}

/// A cutover record that does not conform is refused by the schema, and the
/// engine reports it as a schema violation before the first signature.
#[test]
fn a_cutover_record_that_does_not_conform_never_reaches_a_signature() {
    let schema = Schema::from_json(CUTOVER_SCHEMA_JSON).expect("the schema");
    let record = cutover_record();

    // A field the schema does not declare (docs/20 preamble).
    let mut extra = record.to_value().expect("the record serialises");
    extra["signed_by"] = serde_json::json!("DOM\\jbolado");
    assert!(schema.validate(&extra).is_err(), "an undeclared field");

    // A decision outside the closed set.
    let mut decision = record.to_value().expect("the record serialises");
    decision["decision"] = serde_json::json!("MAYBE");
    assert!(schema.validate(&decision).is_err(), "an open decision");

    // A digest that is not a `b3:` digest, and a required field that is gone.
    let mut digest = record.to_value().expect("the record serialises");
    digest["final_extract_hash"] = serde_json::json!("d3adb33f");
    assert!(schema.validate(&digest).is_err(), "a digest that is not b3");
    let mut missing = record.to_value().expect("the record serialises");
    missing
        .as_object_mut()
        .expect("an object")
        .remove("load_window");
    assert!(schema.validate(&missing).is_err(), "a missing window");

    // The engine refuses both through `check`, with the schema's own code.
    let mut wrong = record.clone();
    wrong.final_extract_hash = "d3adb33f".to_string();
    let error = wrong.check().expect_err("a record that is not b3");
    assert_eq!(error.code, ErrorCode::SchemaViolation);
    let mut wrong = record;
    wrong.calendar_check.general_release_conflict = false;
    wrong.load_window.measured_api_hours = "1,5".to_string();
    // The decimal string is the engine's own rule; the schema pins the shape.
    assert!(wrong.check().is_err());
}

/// A close act that does not conform is refused before it closes a project.
#[test]
fn a_close_act_that_does_not_conform_never_closes_a_project() {
    let schema = Schema::from_json(CLOSE_ACT_SCHEMA_JSON).expect("the schema");
    let act = close_act();

    let mut extra = act.to_value().expect("the act serialises");
    extra["closed_at"] = serde_json::json!("2026-01-02T00:00:00Z");
    assert!(schema.validate(&extra).is_err(), "an undeclared field");

    let mut state = act.to_value().expect("the act serialises");
    state["runs"][0]["state"] = serde_json::json!("PAUSED");
    assert!(schema.validate(&state).is_err(), "a run state off the set");

    let mut ledger = act.to_value().expect("the act serialises");
    ledger["ledger"]["prod"] = serde_json::json!("not a digest");
    assert!(schema.validate(&ledger).is_err(), "a digest that is not b3");

    let mut missing = act.to_value().expect("the act serialises");
    missing
        .as_object_mut()
        .expect("an object")
        .remove("chain_root");
    assert!(schema.validate(&missing).is_err(), "a missing chain root");

    // The engine refuses all of them through `check`.
    let mut wrong = act.clone();
    wrong
        .ledger
        .insert("prod".to_string(), "not a digest".to_string());
    assert_eq!(
        wrong
            .check()
            .expect_err("a ledger digest that is not b3")
            .code,
        ErrorCode::SchemaViolation
    );
    let mut wrong = act;
    wrong.row_outcomes.quarantined = 1;
    assert_eq!(
        wrong
            .check()
            .expect_err("a row in quarantine at close (H-250)")
            .code,
        ErrorCode::PreconditionFailed
    );
}
