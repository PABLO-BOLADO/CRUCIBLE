//! The GATE 4 report (`crucible.report.v1`, docs/04 §4.7, docs/20 §6).
//!
//! The report is **JSON**, deterministic (JCS, docs/02 Part C), and **that is
//! what is signed** (H-146): a PDF/A is not reproducible byte for byte, so it is
//! a representation whose hash is recorded, never the signed object.
//!
//! The twelve sections of docs/20 §6 are mandatory and in this order; section 8
//! is kept empty so that the numbering does not change (H-210e). The `signature`
//! field is filled at sign-off 2 by a human with re-authentication, not here:
//! GATE 4 produces the JSON and its digest.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::gate4::checks::DesignChecks;
use crate::gate4::readback::Reconciliation;

/// The schema tag.
pub const SCHEMA: &str = "crucible.report.v1";

/// The titles of the twelve mandatory sections, in order (docs/20 §6).
pub const SECTION_TITLES: [&str; 12] = [
    "Identity",
    "Volumes per object and gate",
    "Bidirectional coverage and final row status",
    "Predicted and observed manual_review_count",
    "Policies decided and amendments",
    "Manual interventions",
    "Exceptions, arbitrations and survivors",
    "Removed (H-210e)",
    "Declared risks",
    "Egress attestation",
    "Sign-offs, anchors and segregation",
    "EDC sinks: loss register, audit archive and reconciliation",
];

/// What the report needs besides the checks and the reconciliation.
#[derive(Debug, Clone, Default)]
pub struct ReportInput {
    /// The project.
    pub project_id: String,
    /// The run.
    pub run_id: String,
    /// The version of the engine.
    pub engine_version: String,
    /// The version of `verifier-py`, when it ran.
    pub verifier_py_version: Option<String>,
    /// `simulated`, `vendor_test` or `vendor_production` (H-246).
    pub target_kind: String,
    /// The digest of the extract.
    pub extract_hash: Option<String>,
    /// The digest of the plan.
    pub plan_hash: Option<String>,
    /// The digest of the contract.
    pub contract_hash: Option<String>,
    /// `plan_hash` and `policy_hash` per pair.
    pub pair_hashes: BTreeMap<String, (String, String)>,
    /// The destination, as declared configuration.
    pub destination: String,
    /// The casebook version the run was signed against.
    pub casebook_version: String,
    /// The study.
    pub study: String,
    /// Rows of A read, per pair.
    pub a_rows: BTreeMap<String, u64>,
    /// Rows of B written, per pair.
    pub b_rows: BTreeMap<String, u64>,
    /// Rows held, per pair.
    pub held_rows: BTreeMap<String, u64>,
    /// Cells of A read.
    pub a_cells: u64,
    /// Cells of B written.
    pub b_cells: u64,
    /// The predicted `manual_review_count` (GATE 2).
    pub manual_review_predicted: u64,
    /// The observed `manual_review_count` (GATE 3).
    pub manual_review_observed: u64,
    /// The policies decided, grouped by pattern: pattern → count.
    pub policies: BTreeMap<String, u64>,
    /// The amendments applied.
    pub amendments: Vec<String>,
    /// The manual interventions, by id and hash; **never a value**.
    pub interventions: Vec<(String, String)>,
    /// The exceptions, arbitrations and survivors of the mutation protocol.
    pub exceptions: Vec<String>,
    /// The declared risks, as text.
    pub declared_risks: Vec<String>,
    /// The egress attestation.
    pub egress: BTreeMap<String, Value>,
    /// The sign-offs, anchors, external sign-offs and segregation deviations.
    pub sign_offs: BTreeMap<String, Value>,
    /// The loss register, item by item (section 12).
    pub loss_register: Vec<Value>,
    /// The summary of the legacy audit archive.
    pub audit_archive: BTreeMap<String, Value>,
    /// The counts per hierarchy level and per attribute.
    pub level_counts: BTreeMap<String, u64>,
    /// The `lineage_root_ab` of the closure (docs/04 §4.9).
    pub lineage_root_ab: Option<String>,
    /// `true` when the executables were not signed (`dev_unsigned`).
    pub dev_unsigned: bool,
    /// `true` when the data is synthetic.
    pub synthetic_data: bool,
}

/// The report, ready to be serialised.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// The document.
    pub document: Value,
    /// The canonical bytes (JCS).
    pub bytes: Vec<u8>,
    /// The digest of the canonical bytes; this is what sign-off 2 signs.
    pub digest: String,
}

impl Report {
    /// The canonical JSON bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Builds the report.
///
/// The canonical bytes are part of the result and a canonicalisation failure is
/// **returned**, never swallowed: a report whose bytes are empty would be signed
/// as an empty document.
pub fn build(
    input: &ReportInput,
    checks: &DesignChecks,
    reconciliation: Option<&Reconciliation>,
) -> crucible_core::error::Result<Report> {
    let mut sections: Vec<Value> = Vec::with_capacity(12);

    // 1. Identity.
    let mut identity = Map::new();
    identity.insert("project_id".into(), json!(input.project_id));
    identity.insert("run_id".into(), json!(input.run_id));
    identity.insert("study".into(), json!(input.study));
    identity.insert("casebook_version".into(), json!(input.casebook_version));
    identity.insert("destination".into(), json!(input.destination));
    identity.insert("target_kind".into(), json!(input.target_kind));
    identity.insert("engine_version".into(), json!(input.engine_version));
    identity.insert(
        "verifier_py_version".into(),
        json!(input.verifier_py_version.clone()),
    );
    identity.insert("extract_hash".into(), json!(input.extract_hash.clone()));
    identity.insert("plan_hash".into(), json!(input.plan_hash.clone()));
    identity.insert("contract_hash".into(), json!(input.contract_hash.clone()));
    let pairs: Map<String, Value> = input
        .pair_hashes
        .iter()
        .map(|(pair, (plan, policy))| {
            (
                ascii_key(pair),
                json!({ "plan_hash": plan, "policy_hash": policy }),
            )
        })
        .collect();
    identity.insert("pairs".into(), Value::Object(pairs));
    sections.push(section(1, identity));

    // 2. Volumes per object and gate.
    let mut volumes = Map::new();
    volumes.insert("a_rows".into(), object_of(&input.a_rows));
    volumes.insert("b_rows".into(), object_of(&input.b_rows));
    volumes.insert("held_rows".into(), object_of(&input.held_rows));
    volumes.insert("a_cells".into(), json!(input.a_cells));
    volumes.insert("b_cells".into(), json!(input.b_cells));
    volumes.insert(
        "b_rows_total".into(),
        json!(input.b_rows.values().sum::<u64>()),
    );
    volumes.insert(
        "held_rows_total".into(),
        json!(input.held_rows.values().sum::<u64>()),
    );
    sections.push(section(2, volumes));

    // 3. Coverage and final row status.
    let mut coverage = Map::new();
    let per_pair: Map<String, Value> = checks
        .coverage
        .iter()
        .map(|(pair, value)| {
            (
                ascii_key(pair),
                json!({
                    "a_cells": value.a_cells,
                    "b_cells": value.b_cells,
                    "a_by_disposition": value.a_by_disposition,
                    "b_by_origin": value.b_by_origin,
                    "matrix_digest": value.matrix_digest,
                }),
            )
        })
        .collect();
    coverage.insert("per_pair".into(), Value::Object(per_pair));
    coverage.insert(
        "coverage_failures".into(),
        json!(checks.coverage_failures.clone()),
    );
    coverage.insert("rows_checked".into(), json!(checks.rows));
    coverage.insert("cells_checked".into(), json!(checks.cells));
    coverage.insert("defects_by_check".into(), json!(checks.by_check()));
    sections.push(section(3, coverage));

    // 4. manual_review_count.
    let mut manual = Map::new();
    manual.insert("predicted".into(), json!(input.manual_review_predicted));
    manual.insert("observed".into(), json!(input.manual_review_observed));
    manual.insert(
        "equal".into(),
        json!(input.manual_review_predicted == input.manual_review_observed),
    );
    sections.push(section(4, manual));

    // 5. Policies and amendments.
    let mut policies = Map::new();
    policies.insert("by_pattern".into(), json!(input.policies));
    policies.insert("amendments".into(), json!(input.amendments));
    sections.push(section(5, policies));

    // 6. Manual interventions, one by one, by id and hash.
    let interventions: Vec<Value> = input
        .interventions
        .iter()
        .map(|(id, hash)| json!({ "id": id, "hash": hash }))
        .collect();
    let mut manual_interventions = Map::new();
    manual_interventions.insert("count".into(), json!(interventions.len()));
    manual_interventions.insert("items".into(), Value::Array(interventions));
    sections.push(section(6, manual_interventions));

    // 7. Exceptions, arbitrations and survivors.
    let mut exceptions = Map::new();
    exceptions.insert("items".into(), json!(input.exceptions));
    sections.push(section(7, exceptions));

    // 8. Removed (H-210e); the number is kept.
    sections.push(section(8, Map::new()));

    // 9. Declared risks.
    let mut risks: Vec<String> = input.declared_risks.clone();
    if input.dev_unsigned {
        risks.push(
            "dev_unsigned: the executables are not code-signed (docs/14 section 7)".to_string(),
        );
    }
    if input.synthetic_data {
        risks.push("synthetic: the data is synthetic".to_string());
    }
    if input.target_kind == "simulated" {
        risks.push(
            "simulated target: the destination is CRUCIBLE's test double, not the vendor's"
                .to_string(),
        );
    }
    risks.push(
        "MVP identity limitation: the engine host runs under the account that started it, which can technically read the data root (H-174)".to_string(),
    );
    risks.push("no online revocation check (H-204)".to_string());
    let mut declared = Map::new();
    declared.insert("items".into(), json!(risks));
    sections.push(section(9, declared));

    // 10. Egress attestation.
    sections.push(section(
        10,
        object_of(&input.egress)
            .as_object()
            .cloned()
            .unwrap_or_default(),
    ));

    // 11. Sign-offs.
    let mut sign_offs = input.sign_offs.clone();
    sign_offs.insert(
        "lineage_root_ab".into(),
        json!(input.lineage_root_ab.clone()),
    );
    sections.push(section(
        11,
        object_of(&sign_offs)
            .as_object()
            .cloned()
            .unwrap_or_default(),
    ));

    // 12. EDC sinks.
    let mut edc = Map::new();
    edc.insert(
        "loss_register".into(),
        Value::Array(input.loss_register.clone()),
    );
    edc.insert(
        "loss_register_gaps".into(),
        json!(checks.loss_register_gaps),
    );
    edc.insert("audit_archive".into(), object_of(&input.audit_archive));
    edc.insert("level_counts".into(), json!(input.level_counts));
    if let Some(reconciliation) = reconciliation {
        edc.insert(
            "reconciliation".into(),
            json!({
                "equal": reconciliation.equal,
                "READBACK_MISMATCH": reconciliation.mismatches,
                "RULE_EFFECT": reconciliation.rule_effects,
                "missing_in_v": reconciliation.missing_in_v,
                "unexpected_in_v": reconciliation.unexpected_in_v,
                "only_in_v_casebooks": reconciliation.only_in_v.len(),
                "rows_by_form": reconciliation.rows_by_form,
                "cells_by_form": reconciliation.cells_by_form,
            }),
        );
    } else {
        edc.insert("reconciliation".into(), Value::Null);
    }
    sections.push(section(12, edc));

    let mut document = Map::new();
    document.insert("schema".into(), json!(SCHEMA));
    document.insert("project_id".into(), json!(input.project_id));
    document.insert("run_id".into(), json!(input.run_id));
    document.insert("engine_version".into(), json!(input.engine_version));
    document.insert(
        "verifier_py_version".into(),
        json!(input.verifier_py_version.clone()),
    );
    document.insert("target_kind".into(), json!(input.target_kind));
    document.insert("extract_hash".into(), json!(input.extract_hash.clone()));
    document.insert("plan_hash".into(), json!(input.plan_hash.clone()));
    document.insert("contract_hash".into(), json!(input.contract_hash.clone()));
    let mut cover = Map::new();
    cover.insert(
        "not_valid_for_production".into(),
        json!(input.target_kind != "vendor_production"),
    );
    if input.target_kind == "simulated" {
        cover.insert(
            "banner".into(),
            json!("SIMULATED TARGET: this report was produced against CRUCIBLE's test double"),
        );
    }
    document.insert("cover".into(), Value::Object(cover));
    document.insert("sections".into(), Value::Array(sections));

    let document = Value::Object(document);
    let bytes = crucible_core::jcs::jcs(&document).map_err(|_| {
        crucible_core::error::CrucibleError::new(crucible_core::error::ErrorCode::SchemaViolation)
            .with_address("gate4: the report does not canonicalise")
    })?;
    let digest = crucible_core::hash::Hash::of(&bytes).to_b3();
    Ok(Report {
        document,
        bytes,
        digest,
    })
}

/// The ASCII form of a name used as an **object key**: canonical JSON forbids a
/// non-ASCII key (docs/02 Part C), and a pair is written `<dataset>→<form>` in
/// prose. The arrow becomes the ASCII `->` the template reader already accepts.
fn ascii_key(name: &str) -> String {
    name.replace('\u{2192}', "->")
}

/// A JSON object from a map, with every key in its ASCII form.
fn object_of<V: serde::Serialize>(map: &BTreeMap<String, V>) -> Value {
    let mut out = Map::new();
    for (key, value) in map {
        out.insert(ascii_key(key), json!(value));
    }
    Value::Object(out)
}

fn section(number: u32, content: Map<String, Value>) -> Value {
    json!({
        "number": number,
        "title": SECTION_TITLES[(number - 1) as usize],
        "content": Value::Object(content),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> ReportInput {
        ReportInput {
            project_id: "prj_xp-301".to_string(),
            run_id: "run_1".to_string(),
            engine_version: "0.1.0".to_string(),
            verifier_py_version: None,
            target_kind: "simulated".to_string(),
            extract_hash: Some(crucible_core::hash::Hash::of(b"extract").to_b3()),
            plan_hash: Some(crucible_core::hash::Hash::of(b"plan").to_b3()),
            contract_hash: Some(crucible_core::hash::Hash::of(b"contract").to_b3()),
            pair_hashes: BTreeMap::from([(
                "DM\u{2192}DM".to_string(),
                (
                    crucible_core::hash::Hash::of(b"plan").to_b3(),
                    crucible_core::hash::Hash::of(b"policy").to_b3(),
                ),
            )]),
            destination: "vaultsim".to_string(),
            casebook_version: "4".to_string(),
            study: "XP-301".to_string(),
            a_rows: BTreeMap::from([("DM\u{2192}DM".to_string(), 50)]),
            b_rows: BTreeMap::from([("DM\u{2192}DM".to_string(), 46)]),
            held_rows: BTreeMap::from([("DM\u{2192}DM".to_string(), 4)]),
            a_cells: 1450,
            b_cells: 1200,
            manual_review_predicted: 4,
            manual_review_observed: 4,
            policies: BTreeMap::from([("AMBIGUOUS_FORMAT".to_string(), 1)]),
            amendments: Vec::new(),
            interventions: vec![(
                "int_1".to_string(),
                crucible_core::hash::Hash::of(b"int1").to_b3(),
            )],
            exceptions: Vec::new(),
            declared_risks: vec!["shared blind spot".to_string()],
            egress: BTreeMap::from([("network".to_string(), json!("none"))]),
            sign_offs: BTreeMap::new(),
            loss_register: vec![json!({ "column": "DM.DTHFL", "outcome": "NO_INFORMATION" })],
            audit_archive: BTreeMap::new(),
            level_counts: BTreeMap::from([("subjects".to_string(), 50)]),
            lineage_root_ab: Some(crucible_core::hash::Hash::of(b"lineage").to_b3()),
            dev_unsigned: true,
            synthetic_data: true,
        }
    }

    #[test]
    fn the_report_has_the_twelve_sections_in_order() {
        let report = build(&input(), &DesignChecks::default(), None).expect("the report builds");
        let sections = report.document["sections"].as_array().expect("sections");
        assert_eq!(sections.len(), 12);
        for (index, value) in sections.iter().enumerate() {
            assert_eq!(value["number"], json!(index as u32 + 1));
            assert_eq!(value["title"], json!(SECTION_TITLES[index]));
            assert!(
                value["content"].is_object(),
                "section {} has content",
                index + 1
            );
        }
        // Section 8 is kept empty so that the numbering does not change.
        assert_eq!(
            report.document["sections"][7]["content"],
            json!({}),
            "section 8 is removed but numbered"
        );
    }

    #[test]
    fn the_report_validates_against_its_schema() {
        let report = build(&input(), &DesignChecks::default(), None).expect("the report builds");
        let schema = crucible_core::schema::Schema::from_json(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../schemas/report.v1.json"
            ))
            .expect("the schema exists"),
        )
        .expect("the schema compiles");
        schema
            .validate(&report.document)
            .expect("the report validates");
    }

    #[test]
    fn a_pair_name_becomes_an_ascii_object_key() {
        let report = build(&input(), &DesignChecks::default(), None).expect("the report builds");
        let pairs = report.document["sections"][0]["content"]["pairs"]
            .as_object()
            .expect("the pairs are an object");
        assert!(
            pairs.contains_key("DM->DM"),
            "canonical JSON forbids a non-ASCII key: {pairs:?}"
        );
    }

    #[test]
    fn two_builds_are_byte_identical() {
        let first = build(&input(), &DesignChecks::default(), None).expect("builds");
        let second = build(&input(), &DesignChecks::default(), None).expect("builds");
        assert_eq!(first.bytes, second.bytes);
        assert_eq!(first.digest, second.digest);
    }

    #[test]
    fn a_simulated_target_carries_the_banner_and_the_risk() {
        let report = build(&input(), &DesignChecks::default(), None).expect("the report builds");
        assert_eq!(
            report.document["cover"]["not_valid_for_production"],
            json!(true)
        );
        assert!(report.document["cover"]["banner"].is_string());
        let risks = report.document["sections"][8]["content"]["items"]
            .as_array()
            .expect("risks");
        assert!(risks.iter().any(|risk| risk
            .as_str()
            .is_some_and(|text| text.contains("simulated target"))));
        assert!(risks.iter().any(|risk| risk
            .as_str()
            .is_some_and(|text| text.contains("dev_unsigned"))));
    }

    #[test]
    fn an_intervention_is_listed_by_id_and_hash_only() {
        let report = build(&input(), &DesignChecks::default(), None).expect("the report builds");
        let items = report.document["sections"][5]["content"]["items"]
            .as_array()
            .expect("the interventions are listed");
        assert_eq!(items.len(), 1);
        let mut keys: Vec<&str> = items[0]
            .as_object()
            .expect("an intervention is an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["hash", "id"], "no value field");
        assert!(
            !report.bytes.is_empty(),
            "the canonical bytes are not empty"
        );
    }
}
