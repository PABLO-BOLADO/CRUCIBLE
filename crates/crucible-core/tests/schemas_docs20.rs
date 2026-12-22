//! The schemas of docs/20 as JSON Schema (docs/15 §2 Phase 0, docs/20 preamble).
//!
//! > In code, each schema lives as **JSON Schema** in `schemas/<name>.v<N>.json`,
//! > and both Rust and `verifier-py` validate against the same file.
//!
//! This test makes the set of schemas part of the build: a schema that is
//! missing, that does not compile with the validator's supported keywords, or
//! whose `schema` tag does not match its file name fails the test suite.

use crucible_core::schema::Schema;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Every schema of docs/20, plus the Phase 0 artifacts of
/// IMPLEMENTATION_NOTES.md Q-01, the Phase 2 ones of Q-31 and Q-49 and the
/// operation catalogue of docs/21 §1.
const EXPECTED: [&str; 29] = [
    "event.v1.json",
    "plan.v1.json",
    "tranche_manifest.v1.json",
    "block_manifest.v1.json",
    "run_manifest.v1.json",
    "rebaseline.v1.json",
    "amendment.v1.json",
    "close_act.v1.json",
    "cutover.v1.json",
    "override.v1.json",
    "intervention.v1.json",
    "report.v1.json",
    "dest_batch.v1.json",
    "dest_response.v1.json",
    "parquet_layout.v1.json",
    "loss_register.v1.json",
    "audit_archive.v1.json",
    "mapping_template.v1.json",
    "migrator_package.v1.json",
    "portfolio.v1.json",
    "cde.v1.json",
    "design_change.v1.json",
    "lineage.v1.json",
    "preflight.v1.json",
    "audit_verification.v1.json",
    "project.v1.json",
    "contract_snapshot.v1.json",
    "ops.v1.json",
    "backup.v1.json",
];

fn schemas_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("schemas")
}

fn read(name: &str) -> Value {
    let path = schemas_dir().join(name);
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|_| panic!("{} must be JSON", path.display()))
}

#[test]
fn every_expected_schema_exists_and_compiles() {
    for name in EXPECTED {
        let document = read(name);
        Schema::compile(&document).unwrap_or_else(|err| panic!("{name} does not compile: {err}"));
    }
}

#[test]
fn no_schema_is_missing_and_none_is_unexpected() {
    let mut found: Vec<String> = std::fs::read_dir(schemas_dir())
        .expect("schemas/ must exist")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".json"))
        .collect();
    found.sort();
    let mut expected: Vec<String> = EXPECTED.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(
        found, expected,
        "the set of schemas must match docs/20 + Q-01 + Q-31 + Q-49 + docs/21 §1"
    );
}

#[test]
fn every_schema_declares_its_own_tag() {
    for name in EXPECTED {
        let document = read(name);
        let title = document["title"].as_str().expect("a title");
        let stem = name.trim_end_matches(".json");
        // `<type>.v<N>.json` -> `crucible.<type>.v<N>`
        let expected_tag = format!("crucible.{stem}");
        let tag = document
            .get("properties")
            .and_then(|p| p.get("schema"))
            .and_then(|s| s.get("const"))
            .and_then(Value::as_str);
        match tag {
            Some(tag) => assert_eq!(tag, expected_tag, "{name}"),
            // Two shapes do not carry a `schema` property with a const: the
            // Parquet layout index carries `layout` instead, and an operation
            // object is embedded in a plan step and is discriminated by `op`
            // (docs/21 §1).
            None => assert!(
                name == "parquet_layout.v1.json" || name == "ops.v1.json",
                "{name} must declare its schema tag"
            ),
        }
        assert!(title.starts_with("crucible."), "{name}: {title}");
        assert!(
            document.get("$id").and_then(Value::as_str).is_some(),
            "{name}"
        );
    }
}

#[test]
fn a_real_event_validates_against_event_v1() {
    let schema = Schema::compile(&read("event.v1.json")).expect("event.v1.json compiles");
    let event = json!({
        "schema": "crucible.event.v1",
        "event_id": "evt_project-1",
        "chain": "project",
        "seq": 1,
        "prev": "b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "caused_by": [],
        "ts_unix_ms": 1765010040123_i64,
        "project_id": "prj_xp-301",
        "run_id": null,
        "gate": "GATE_0_PRECONDITIONS",
        "kind": "PRECONDITION_CHECKED",
        "actor": { "sid": "S-1-5-21-1-1001", "name": "DOM\\operator" },
        "subject": { "project": "prj_xp-301" },
        "data": { "assertions": 16, "manifest": "b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" },
        "reason_code": null,
        "signature": null
    });
    schema.validate(&event).expect("a real event must validate");

    // An unknown kind is refused: the enum is closed.
    let mut bad = event.clone();
    bad["kind"] = json!("NOT_A_KIND");
    assert!(schema.validate(&bad).is_err());

    // A missing field is refused.
    let mut bad = event.clone();
    bad.as_object_mut().unwrap().remove("prev");
    assert!(schema.validate(&bad).is_err());

    // A value where a digest belongs is refused.
    let mut bad = event.clone();
    bad["prev"] = json!("CANARIO-7f3a");
    assert!(schema.validate(&bad).is_err());
}

#[test]
fn the_preflight_and_audit_verification_schemas_are_the_phase0_pair() {
    for name in ["preflight.v1.json", "audit_verification.v1.json"] {
        let schema = Schema::compile(&read(name)).expect("compiles");
        assert!(schema.schema_tag().is_some(), "{name}");
    }
}
