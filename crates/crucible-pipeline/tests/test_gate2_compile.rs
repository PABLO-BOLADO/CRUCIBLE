//! GATE 2: the plan compiles or it does not (docs/15 §4 tests 12 and 79).
//!
//! Every case builds a small contract and a small plan and checks the refusal
//! of docs/04 §2.8. The plans are written as JSON, so each one is also
//! validated against `schemas/plan.v1.json`.

use crucible_core::config::Semantics;
use crucible_core::schema::Schema;
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::plan::{
    compile, Approvals, ContractField, ContractObject, ContractView, FieldType, LoadMode, Plan,
};
use crucible_pipeline::transform::ops::Tables;
use crucible_pipeline::transform::rulepack::Rulepack;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn schema() -> Schema {
    let text = std::fs::read_to_string(repo_root().join("schemas/plan.v1.json"))
        .expect("schemas/plan.v1.json exists");
    Schema::from_json(&text).expect("the plan schema compiles")
}

fn digest() -> String {
    "b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string()
}

fn field(name: &str, data_type: FieldType) -> ContractField {
    ContractField {
        name: name.to_string(),
        data_type,
        length: None,
        precision: None,
        required: false,
        required_in_initial_state: false,
        read_only: false,
        derived: false,
        allowed_values: None,
        unit_codelist: None,
        unit_field: None,
        reference: None,
        unique: false,
        tz_semantics: None,
        unknown_parts: false,
        case_sensitive: true,
        distinguishes_empty: true,
        depends_on: Vec::new(),
    }
}

/// A contract with one form `VS` and one form `DM`.
fn contract() -> ContractView {
    let mut view = ContractView {
        edc: true,
        casebook_version: Some("1".to_string()),
        ..ContractView::default()
    };
    let mut vs = ContractObject {
        name: "VS".to_string(),
        repeating: false,
        ..ContractObject::default()
    };
    vs.fields.insert(
        "VSORRES_WEIGHT".to_string(),
        field("VSORRES_WEIGHT", FieldType::Decimal),
    );
    vs.fields.insert("VSORRES_BMI".to_string(), {
        let mut derived = field("VSORRES_BMI", FieldType::Decimal);
        derived.derived = true;
        derived.read_only = true;
        derived
    });
    vs.fields
        .insert("VSDTC".to_string(), field("VSDTC", FieldType::Date));
    vs.fields.insert("SEX".to_string(), {
        let mut codelist = field("SEX", FieldType::Codelist);
        codelist.allowed_values = Some(vec![
            crucible_pipeline::plan::AllowedValue {
                name: "M".to_string(),
                label: Some("Male".to_string()),
                active: true,
            },
            crucible_pipeline::plan::AllowedValue {
                name: "F".to_string(),
                label: Some("Female".to_string()),
                active: true,
            },
            crucible_pipeline::plan::AllowedValue {
                name: "U".to_string(),
                label: Some("Unknown".to_string()),
                active: false,
            },
        ]);
        codelist
    });
    vs.fields.insert("SITE".to_string(), {
        let mut site = field("SITE", FieldType::Text);
        site.unique = true;
        site.required = true;
        site
    });
    vs.fields.insert("LOCKED".to_string(), {
        let mut read_only = field("LOCKED", FieldType::Text);
        read_only.read_only = true;
        read_only
    });
    view.objects.insert("VS".to_string(), vs);
    view.objects.insert(
        "STUDY".to_string(),
        ContractObject {
            name: "STUDY".to_string(),
            ..ContractObject::default()
        },
    );
    view.load_modes.insert("VS".to_string(), LoadMode::Insert);
    view.load_modes
        .insert("STUDY".to_string(), LoadMode::Insert);
    view
}

fn rulepack() -> Rulepack {
    use crucible_pipeline::transform::regex_dialect::Pattern;
    use crucible_pipeline::transform::rulepack::{DateOrder, Detect, Parse, Rule, RuleClass};
    Rulepack {
        name: "test".to_string(),
        version: 1,
        rules: vec![Rule {
            id: "date-dmy".to_string(),
            version: 1,
            class: RuleClass::Date,
            priority: 200,
            detect: Detect::Regex(
                Pattern::compile_detect("^(0[1-9]|[12][0-9]|3[01])/(0[1-9]|1[0-2])/(\\d{4})$")
                    .expect("the pattern compiles"),
            ),
            parse: Some(Parse::Date {
                order: DateOrder::Dmy,
                month_names: None,
                unknown_tokens: Vec::new(),
                unknown_parts: Vec::new(),
            }),
            conflicts_with: Vec::new(),
            replace: None,
            locale: None,
            shape_total: false,
        }],
        ..Rulepack::default()
    }
}

fn tables() -> Tables {
    let mut tables = Tables::default();
    tables.enums.insert(
        "sex".to_string(),
        [
            ("Male".to_string(), "M".to_string()),
            ("Female".to_string(), "F".to_string()),
        ]
        .into_iter()
        .collect(),
    );
    tables.enums.insert(
        "sex_bad".to_string(),
        [("Male".to_string(), "Male".to_string())]
            .into_iter()
            .collect(),
    );
    tables.enums.insert(
        "sex_inactive".to_string(),
        [("Unknown".to_string(), "U".to_string())]
            .into_iter()
            .collect(),
    );
    tables
}

/// The structure every EDC pair of the tests declares.
fn structure() -> Value {
    json!({
        "site": { "source": ["VS.SITEID"], "ops": [{ "op": "trim" }] },
        "subject": { "source": ["VS.SUBJID"], "ops": [{ "op": "trim" }] },
        "event_group": { "source": ["VS.EVENTOID"], "ops": [{ "op": "trim" }] },
        "event": { "source": ["VS.EVENTOID"], "ops": [{ "op": "trim" }] },
        "item_group": { "ops": [{ "op": "constant", "value": { "kind": "text", "v": "VS" } }] }
    })
}

fn mapping(id: &str, source: Vec<&str>, target: &str, ops: Value, lossy: Value) -> Value {
    json!({
        "mapping_id": id,
        "source": source,
        "target": target,
        "disposition": "mapped",
        "status": "PROPOSED",
        "score_bp": 9000,
        "margin_bp": 1000,
        "ops": ops,
        "lossy": lossy,
        "expected_conformance_bp": 10000,
        "evidence_hash": digest()
    })
}

fn site_mapping() -> Value {
    mapping(
        "m_001",
        vec!["VS.SITEID"],
        "SITE",
        json!([{ "op": "trim" }]),
        json!([{ "op": "trim", "loses": "edge whitespace" }]),
    )
}

/// A plan with the given columns in its single pair `VS→VS`.
fn plan_with(columns: Vec<Value>, dropped: Value) -> Plan {
    let mut columns = columns;
    columns.insert(0, site_mapping());
    let document = json!({
        "schema": "crucible.plan.v1",
        "plan_id": "plan_1",
        "plan_version": 1,
        "inputs": {
            "extract_hash": digest(),
            "contract_hash": digest(),
            "contract_full_hash": digest(),
            "v_sample_hash": null,
            "v_lookup_hash": null,
            "rulepack_hash": digest(),
            "config_hash": digest()
        },
        "objects": [{
            "target": "VS",
            "form": "table_to_object",
            "sources": [{ "table": "VS", "union_tag": "VS", "natural_key": ["VS.SITEID"] }],
            "idempotency": { "field": null, "mode": "structural" },
            "pairs": [{
                "pair": "VS\u{2192}VS",
                "structure": structure(),
                "columns": columns,
                "dropped": dropped,
                "policies": [],
                "policy_hash": digest()
            }]
        }],
        "load_order": ["VS"],
        "predicted": { "manual_review_count": 0, "coverage_ppm": 1000000 }
    });
    schema()
        .validate(&document)
        .expect("the plan of the test conforms to the schema");
    Plan::from_json(&document.to_string()).expect("the plan parses")
}

fn compile_plan(plan: &Plan) -> Result<crucible_pipeline::plan::CompiledPlan, String> {
    compile(
        plan,
        &contract(),
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .map_err(|error| format!("{:?}: {}", error.reason, error.detail))
}

fn refusal(plan: &Plan) -> (ReasonCode, String) {
    match compile_plan(plan) {
        Ok(_) => panic!("the plan compiles and it must not"),
        Err(text) => {
            let reason = [
                ReasonCode::PlanInadequate,
                ReasonCode::TypeMismatch,
                ReasonCode::ReadOnlyField,
                ReasonCode::RequiredMissing,
                ReasonCode::PicklistValueAbsent,
                ReasonCode::IntentionalDrop,
                ReasonCode::CodelistCodeUnknown,
            ]
            .into_iter()
            .find(|candidate| text.starts_with(&format!("{candidate:?}")))
            .unwrap_or_else(|| panic!("an unexpected reason in {text}"));
            (reason, text)
        }
    }
}

#[test]
fn a_plan_that_declares_its_losses_compiles() {
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.WEIGHT"],
            "VSORRES_WEIGHT",
            json!([{ "op": "trim" }, { "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN", "decimal_sep": ".", "group_sep": "none" }]),
            json!([{ "op": "trim", "loses": "edge whitespace" }, { "op": "cast", "loses": "precision" }]),
        )],
        json!([]),
    );
    let compiled = compile_plan(&plan).expect("the plan compiles");
    assert!(compiled.sign_off_blocked.is_empty());
    assert_eq!(compiled.order, vec!["VS\u{2192}VS".to_string()]);
    assert_eq!(compiled.pairs.len(), 1);
}

#[test]
fn a_lossy_operation_without_a_declaration_does_not_compile() {
    // docs/15 §4 test 12: "lossy op without declaration → rejected at compile
    // time" (docs/04 §8.4 P1).
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.WEIGHT"],
            "VSORRES_WEIGHT",
            json!([{ "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN", "decimal_sep": ".", "group_sep": "none" }]),
            json!([]),
        )],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("does not declare it"), "{text}");
}

#[test]
fn a_mapping_onto_an_item_that_is_not_in_the_design_does_not_compile() {
    // docs/15 §4 test 79.
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.WEIGHT"],
            "NO_SUCH_ITEM",
            json!([{ "op": "identity" }]),
            json!([]),
        )],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("not in the contract"), "{text}");
}

#[test]
fn a_mapping_onto_a_derived_item_does_not_compile() {
    // docs/15 §4 test 79: `VSORRES_BMI` is computed by the destination.
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.WEIGHT"],
            "VSORRES_BMI",
            json!([{ "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN", "decimal_sep": ".", "group_sep": "none" }]),
            json!([{ "op": "cast", "loses": "precision" }]),
        )],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("derived"), "{text}");
}

#[test]
fn a_read_only_field_with_a_mapping_does_not_compile() {
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.LOCKED"],
            "LOCKED",
            json!([{ "op": "identity" }]),
            json!([]),
        )],
        json!([]),
    );
    let (reason, _) = refusal(&plan);
    assert_eq!(reason, ReasonCode::ReadOnlyField);
}

#[test]
fn value_set_extension_is_refused_for_an_edc_target() {
    // docs/15 §4 test 79 and docs/23 §3.3.
    let mut column = mapping(
        "m_002",
        vec!["VS.SEX"],
        "SEX",
        json!([{ "op": "map_enum", "table": "sex" }]),
        json!([{ "op": "map_enum", "loses": "collapsed synonyms" }]),
    );
    column["disposition"] = json!("value_set_extension");
    let plan = plan_with(vec![column], json!([]));
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("EDC"), "{text}");
}

#[test]
fn a_codelist_value_that_is_a_label_or_inactive_does_not_compile() {
    // A table that maps to a label instead of a code.
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.SEX"],
            "SEX",
            json!([{ "op": "map_enum", "table": "sex_bad" }]),
            json!([{ "op": "map_enum", "loses": "collapsed synonyms" }]),
        )],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PicklistValueAbsent);
    assert!(text.contains("a label"), "{text}");

    // A table that maps to an inactive code.
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.SEX"],
            "SEX",
            json!([{ "op": "map_enum", "table": "sex_inactive" }]),
            json!([{ "op": "map_enum", "loses": "collapsed synonyms" }]),
        )],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PicklistValueAbsent);
    assert!(text.contains("not an active value"), "{text}");
}

#[test]
fn two_columns_to_the_same_field_without_concat_do_not_compile() {
    let plan = plan_with(
        vec![
            mapping(
                "m_002",
                vec!["VS.WEIGHT"],
                "VSORRES_WEIGHT",
                json!([{ "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN", "decimal_sep": ".", "group_sep": "none" }]),
                json!([{ "op": "cast", "loses": "precision" }]),
            ),
            mapping(
                "m_003",
                vec!["VS.WEIGHT2"],
                "VSORRES_WEIGHT",
                json!([{ "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN", "decimal_sep": ".", "group_sep": "none" }]),
                json!([{ "op": "cast", "loses": "precision" }]),
            ),
        ],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("is also targeted by"), "{text}");
}

#[test]
fn a_split_declares_exactly_its_parts_and_no_part_is_mapped_elsewhere() {
    let mut split = mapping(
        "m_002",
        vec!["VS.BP"],
        "SYSBP",
        json!([{ "op": "split", "separator": "/", "parts": 2 }]),
        json!([]),
    );
    split["part_targets"] = json!(["SYSBP", "DIABP"]);
    split["disposition"] = json!("split");
    let plan = plan_with(vec![split.clone()], json!([]));
    // The parts are not fields of the contract: refused for that reason first.
    let (_, text) = refusal(&plan);
    assert!(text.contains("not in the contract"), "{text}");

    // With the fields present, a part that another mapping also targets is an
    // error.
    let mut contract = contract();
    contract
        .objects
        .get_mut("VS")
        .expect("VS")
        .fields
        .insert("SYSBP".to_string(), field("SYSBP", FieldType::Text));
    contract
        .objects
        .get_mut("VS")
        .expect("VS")
        .fields
        .insert("DIABP".to_string(), field("DIABP", FieldType::Text));
    let other = mapping(
        "m_003",
        vec!["VS.DIABP"],
        "DIABP",
        json!([{ "op": "identity" }]),
        json!([]),
    );
    let plan = plan_with(vec![split, other], json!([]));
    let error = compile(
        &plan,
        &contract,
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("a part mapped elsewhere does not compile");
    assert!(
        error.detail.contains("is also targeted by"),
        "{}",
        error.detail
    );
}

#[test]
fn a_required_field_without_a_mapping_does_not_compile() {
    let mut contract = contract();
    contract
        .objects
        .get_mut("VS")
        .expect("VS")
        .fields
        .get_mut("SITE")
        .expect("SITE")
        .required = true;
    // The plan of `plan_with` maps SITE; drop that mapping by building the
    // document without it.
    let document = json!({
        "schema": "crucible.plan.v1",
        "plan_id": "plan_1",
        "plan_version": 1,
        "inputs": {
            "extract_hash": digest(), "contract_hash": digest(), "contract_full_hash": digest(),
            "v_sample_hash": null, "v_lookup_hash": null, "rulepack_hash": digest(), "config_hash": digest()
        },
        "objects": [{
            "target": "VS",
            "form": "table_to_object",
            "sources": [{ "table": "VS", "union_tag": "VS", "natural_key": ["VS.SITEID"] }],
            "idempotency": { "field": null, "mode": "structural" },
            "pairs": [{
                "pair": "VS\u{2192}VS",
                "structure": structure(),
                "columns": [],
                "dropped": [],
                "policies": [],
                "policy_hash": digest()
            }]
        }],
        "load_order": ["VS"],
        "predicted": { "manual_review_count": 0, "coverage_ppm": 1000000 }
    });
    let plan = Plan::from_json(&document.to_string()).expect("the plan parses");
    let error = compile(
        &plan,
        &contract,
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("a required field without a mapping does not compile");
    assert_eq!(error.reason, ReasonCode::RequiredMissing);
}

/// A contract of **objects** (not an EDC casebook): `resolve_ref` is in scope
/// (docs/21 §16).
fn contract_objects() -> ContractView {
    let mut view = ContractView::default();
    let mut site = ContractObject {
        name: "site".to_string(),
        ..ContractObject::default()
    };
    site.fields.insert("name__v".to_string(), {
        let mut name = field("name__v", FieldType::Text);
        name.unique = true;
        name
    });
    site.fields.insert("study__v".to_string(), {
        let mut reference = field("study__v", FieldType::Reference);
        reference.reference = Some("study".to_string());
        reference
    });
    view.objects.insert("site".to_string(), site);
    let mut study = ContractObject {
        name: "study".to_string(),
        ..ContractObject::default()
    };
    study
        .fields
        .insert("name__v".to_string(), field("name__v", FieldType::Text));
    view.objects.insert("study".to_string(), study);
    view.load_modes.insert("site".to_string(), LoadMode::Upsert);
    view.load_modes
        .insert("study".to_string(), LoadMode::Upsert);
    view
}

/// A plan of objects: one pair `site→site`, no structure.
fn plan_objects(columns: Vec<Value>) -> Plan {
    let document = json!({
        "schema": "crucible.plan.v1",
        "plan_id": "plan_1",
        "plan_version": 1,
        "inputs": {
            "extract_hash": digest(), "contract_hash": digest(), "contract_full_hash": digest(),
            "v_sample_hash": null, "v_lookup_hash": null, "rulepack_hash": digest(), "config_hash": digest()
        },
        "objects": [{
            "target": "site",
            "form": "table_to_object",
            "sources": [{ "table": "site", "union_tag": "site", "natural_key": ["site.NAME"] }],
            "idempotency": { "field": "name__v", "mode": "natural" },
            "pairs": [{
                "pair": "site\u{2192}site",
                "columns": columns,
                "dropped": [],
                "policies": [],
                "policy_hash": digest()
            }]
        }],
        "load_order": ["site"],
        "predicted": { "manual_review_count": 0, "coverage_ppm": 1000000 }
    });
    schema()
        .validate(&document)
        .expect("the plan of the test conforms to the schema");
    Plan::from_json(&document.to_string()).expect("the plan parses")
}

#[test]
fn a_resolve_ref_needs_a_parent_in_the_contract_and_a_unique_match_field() {
    // A parent that is not in the contract.
    let plan = plan_objects(vec![serde_json::from_value(json!({
        "mapping_id": "m_001",
        "source": ["site.NAME"],
        "target": "name__v",
        "disposition": "mapped",
        "status": "PROPOSED",
        "score_bp": 9000,
        "margin_bp": 1000,
        "ops": [{ "op": "identity" }],
        "lossy": [],
        "expected_conformance_bp": 10000,
        "evidence_hash": digest()
    }))
    .expect("a mapping")]);
    let compiled = compile(
        &plan,
        &contract_objects(),
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect("the plan of objects compiles");
    assert_eq!(compiled.pairs.len(), 1);

    let mut reference = mapping(
        "m_002",
        vec!["site.STUDYID"],
        "study__v",
        json!([{ "op": "resolve_ref", "parent_object": "no_such_parent", "match": "in_b" }]),
        json!([]),
    );
    reference["disposition"] = json!("reference");
    let plan = plan_objects(vec![reference.clone()]);
    let error = compile(
        &plan,
        &contract_objects(),
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("an unknown parent does not compile");
    assert!(error.detail.contains("parent object"), "{}", error.detail);

    // `in_v` without a unique match field.
    reference["ops"] = json!([{ "op": "resolve_ref", "parent_object": "study", "match": "in_v", "match_field": "name__v" }]);
    let plan = plan_objects(vec![reference]);
    let error = compile(
        &plan,
        &contract_objects(),
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("a non-unique match field does not compile");
    assert!(error.detail.contains("is not unique"), "{}", error.detail);
}

#[test]
fn resolve_ref_does_not_compile_for_an_edc_target() {
    // docs/21 §16: with an EDC target a child is placed by the structural key.
    let mut contract = contract();
    contract
        .objects
        .get_mut("VS")
        .expect("VS")
        .fields
        .insert("STUDY_REF".to_string(), {
            let mut reference = field("STUDY_REF", FieldType::Reference);
            reference.reference = Some("STUDY".to_string());
            reference
        });
    let mut mapping = mapping(
        "m_002",
        vec!["VS.STUDYID"],
        "STUDY_REF",
        json!([{ "op": "resolve_ref", "parent_object": "STUDY", "match": "in_b" }]),
        json!([]),
    );
    mapping["disposition"] = json!("reference");
    let plan = plan_with(vec![mapping], json!([]));
    let error = compile(
        &plan,
        &contract,
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("resolve_ref does not compile for an EDC target");
    assert!(error.detail.contains("EDC"), "{}", error.detail);
}

#[test]
fn a_sentinel_cannot_reach_the_end_of_the_plan() {
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.SEX"],
            "SEX",
            json!([{ "op": "null_map", "sentinels": "global", "to": "sentinel" }, { "op": "map_enum", "table": "sex" }]),
            json!([{ "op": "null_map", "loses": "which sentinel it was" }, { "op": "map_enum", "loses": "collapsed synonyms" }]),
        )],
        json!([]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("SENTINEL"), "{text}");
}

#[test]
fn an_empty_string_cannot_reach_a_field_that_does_not_distinguish_it() {
    let mut contract = contract();
    contract
        .objects
        .get_mut("VS")
        .expect("VS")
        .fields
        .get_mut("SITE")
        .expect("SITE")
        .distinguishes_empty = false;
    let plan = plan_with(vec![], json!([]));
    let error = compile(
        &plan,
        &contract,
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("an EMPTY that reaches a field that does not distinguish it");
    assert!(error.detail.contains("EMPTY"), "{}", error.detail);
}

#[test]
fn a_date_field_that_allows_unknown_parts_requires_partial_un() {
    let mut contract = contract();
    contract
        .objects
        .get_mut("VS")
        .expect("VS")
        .fields
        .get_mut("VSDTC")
        .expect("VSDTC")
        .unknown_parts = true;
    let plan = plan_with(
        vec![mapping(
            "m_002",
            vec!["VS.VSDTC"],
            "VSDTC",
            json!([{ "op": "parse_date", "rules": ["date-dmy"] }]),
            json!([]),
        )],
        json!([]),
    );
    let error = compile(
        &plan,
        &contract,
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("a date field with unknown parts needs partial = un");
    assert_eq!(error.reason, ReasonCode::TypeMismatch);
}

#[test]
fn a_reference_cycle_between_objects_that_are_not_upsert_does_not_compile() {
    // `site.study__v` → study and `study.site__v` → site, both `insert`.
    let mut contract = contract_objects();
    contract
        .objects
        .get_mut("study")
        .expect("study")
        .fields
        .insert("site__v".to_string(), {
            let mut reference = field("site__v", FieldType::Reference);
            reference.reference = Some("site".to_string());
            reference
        });
    contract
        .load_modes
        .insert("site".to_string(), LoadMode::Insert);
    contract
        .load_modes
        .insert("study".to_string(), LoadMode::Insert);

    let mut plan = plan_objects(vec![serde_json::from_value(json!({
        "mapping_id": "m_001",
        "source": ["site.NAME"],
        "target": "name__v",
        "disposition": "mapped",
        "status": "PROPOSED",
        "score_bp": 9000,
        "margin_bp": 1000,
        "ops": [{ "op": "identity" }],
        "lossy": [],
        "expected_conformance_bp": 10000,
        "evidence_hash": digest()
    }))
    .expect("a mapping")]);
    // The site's reference to the study.
    plan.objects[0].pairs[0].columns.push(
        serde_json::from_value(json!({
            "mapping_id": "m_002",
            "source": ["site.STUDYID"],
            "target": "study__v",
            "disposition": "reference",
            "status": "PROPOSED",
            "score_bp": 9000,
            "margin_bp": 1000,
            "ops": [{ "op": "resolve_ref", "parent_object": "study", "match": "in_b" }],
            "lossy": [],
            "expected_conformance_bp": 10000,
            "evidence_hash": digest()
        }))
        .expect("a mapping"),
    );
    // The study's reference back to the site.
    let mut study = plan.objects[0].clone();
    study.target = "study".to_string();
    study.sources[0].table = "study".to_string();
    study.sources[0].natural_key = vec!["study.NAME".to_string()];
    study.pairs[0].pair = "study\u{2192}study".to_string();
    study.pairs[0].columns = vec![serde_json::from_value(json!({
        "mapping_id": "m_010",
        "source": ["study.NAME"],
        "target": "name__v",
        "disposition": "mapped",
        "status": "PROPOSED",
        "score_bp": 9000,
        "margin_bp": 1000,
        "ops": [{ "op": "identity" }],
        "lossy": [],
        "expected_conformance_bp": 10000,
        "evidence_hash": digest()
    }))
    .expect("a mapping")];
    study.pairs[0].columns.push(
        serde_json::from_value(json!({
            "mapping_id": "m_011",
            "source": ["study.SITEID"],
            "target": "site__v",
            "disposition": "reference",
            "status": "PROPOSED",
            "score_bp": 9000,
            "margin_bp": 1000,
            "ops": [{ "op": "resolve_ref", "parent_object": "site", "match": "in_b" }],
            "lossy": [],
            "expected_conformance_bp": 10000,
            "evidence_hash": digest()
        }))
        .expect("a mapping"),
    );
    plan.objects.push(study);
    plan.load_order.push("study".to_string());

    let error = compile(
        &plan,
        &contract,
        &rulepack(),
        &tables(),
        &Semantics::default(),
        &Approvals::default(),
    )
    .expect_err("a reference cycle does not compile");
    assert!(error.detail.contains("cycle"), "{}", error.detail);
}

#[test]
fn a_deferred_mapping_compiles_and_blocks_sign_off() {
    let mut column = mapping(
        "m_002",
        vec!["VS.WEIGHT"],
        "VSORRES_WEIGHT",
        json!([{ "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN", "decimal_sep": ".", "group_sep": "none" }]),
        json!([{ "op": "cast", "loses": "precision" }]),
    );
    column["disposition"] = json!("deferred");
    column["status"] = json!("DEFERRED");
    let plan = plan_with(vec![column], json!([]));
    let compiled = compile_plan(&plan).expect("a deferred mapping compiles");
    assert_eq!(compiled.sign_off_blocked.len(), 1);
    assert!(compiled.sign_off_blocked[0].contains("deferred"));
}

#[test]
fn a_dropped_clinical_column_does_not_compile() {
    let plan = plan_with(
        vec![],
        json!([{
            "source": "VS.ETHNIC_OTHER_TEXT",
            "reason_code": "INTENTIONAL_DROP",
            "content_digest": digest(),
            "outcome": "NO_INFORMATION",
            "triage": "CLINICAL",
            "proof_hash": digest()
        }]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::IntentionalDrop);
    assert!(text.contains("CLINICAL"), "{text}");
}

#[test]
fn a_dropped_column_without_its_proof_does_not_compile() {
    let plan = plan_with(
        vec![],
        json!([{
            "source": "VS.LBSPID",
            "reason_code": "INTENTIONAL_DROP",
            "content_digest": digest(),
            "outcome": "NO_INFORMATION",
            "triage": "EMPTY"
        }]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::IntentionalDrop);
    assert!(text.contains("proof hash"), "{text}");
}

#[test]
fn an_edc_pair_without_a_structure_does_not_compile() {
    let mut plan = plan_with(vec![], json!([]));
    plan.objects[0].pairs[0].structure = None;
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("structural key"), "{text}");
}

#[test]
fn the_plan_hash_ignores_the_policies() {
    let mut plan = plan_with(vec![], json!([]));
    let before = plan.plan_hash().expect("a hash");
    plan.objects[0].pairs[0].policies = vec!["ovr_1".to_string()];
    plan.objects[0].pairs[0].policy_hash = digest();
    let after = plan.plan_hash().expect("a hash");
    assert_eq!(before, after, "the policies are not part of plan_hash");
    // The policy hash of the pair does change.
    let policy = Plan::policy_hash_of(&plan.objects[0].pairs[0]).expect("a hash");
    let mut again = plan.clone();
    again.objects[0].pairs[0].policies = vec!["ovr_2".to_string()];
    let other = Plan::policy_hash_of(&again.objects[0].pairs[0]).expect("a hash");
    assert_ne!(policy, other);
}

#[test]
fn the_natural_key_of_a_table_is_never_dropped() {
    let plan = plan_with(
        vec![],
        json!([{
            "source": "VS.SITEID",
            "reason_code": "INTENTIONAL_DROP",
            "content_digest": digest(),
            "outcome": "NO_INFORMATION",
            "triage": "EMPTY",
            "proof_hash": digest()
        }]),
    );
    let (reason, text) = refusal(&plan);
    assert_eq!(reason, ReasonCode::PlanInadequate);
    assert!(text.contains("natural-key"), "{text}");
}

#[test]
fn the_compiled_pairs_are_in_load_order() {
    let plan = plan_with(vec![], json!([]));
    let compiled = compile_plan(&plan).expect("the plan compiles");
    let names: Vec<&str> = compiled.order.iter().map(String::as_str).collect();
    assert_eq!(names, vec!["VS\u{2192}VS"]);
    let pair = compiled.pair("VS\u{2192}VS").expect("the pair");
    assert_eq!(pair.table, "VS");
    assert_eq!(pair.union_tag, "VS");
    assert_eq!(pair.columns.len(), 1);
    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    expected.insert("SITE".to_string(), "site".to_string());
    assert_eq!(pair.columns[0].targets, vec!["SITE".to_string()]);
}
