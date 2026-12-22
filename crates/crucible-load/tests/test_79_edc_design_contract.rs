//! Test 79, Phase 1 half — the EDC design contract (docs/15 §4.4, H-226).
//!
//! > **EDC design contract:** V_vault `cde.json` is read into the contract and
//! > `contract_hash` is stable across reads; an unknown construct is a reader
//! > error; a plan that maps onto an item, form, codelist code or unit that is
//! > not in the design does **not compile**; a mapping onto a derived item
//! > (`VSORRES_BMI`) does not compile; `value_set_extension` is refused for an
//! > EDC target.
//!
//! The test is split by phase (docs/15 §1.2): **this file is the Phase 1
//! half** — the reader, the canonical form, the hash and the design-level
//! refusals. The Phase 3 half is the plan compiler that calls these refusals
//! when a plan maps onto such a target.
//!
//! The design is the one of the V_vault test set (docs/25 §2); the counts are
//! compared with what the generator recorded in its `EXPECTED.json`, so the
//! test stays true if the set is regenerated with the same generator.

use crucible_core::contract::{
    Identity, IdentityKind, ItemPath, RuleKind, StudyDesign, TargetContract, TargetRefusal,
};
use crucible_core::jcs;
use crucible_core::schema::Schema;
use crucible_core::taxonomy::{Disposition, SinkKind};
use crucible_load::{cde, sds, EdcContract};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn v_vault() -> PathBuf {
    repo_root().join("testdata").join("V_vault")
}

fn cde_bytes() -> Vec<u8> {
    std::fs::read(v_vault().join("cde.json")).expect("testdata/V_vault/cde.json")
}

fn expected() -> Value {
    serde_json::from_slice(&std::fs::read(v_vault().join("EXPECTED.json")).expect("EXPECTED.json"))
        .expect("EXPECTED.json is JSON")
}

fn design() -> StudyDesign {
    cde::read_cde(&cde_bytes()).expect("the design reads")
}

fn design_with_sds() -> StudyDesign {
    let rules = sds::read_sds_dir(&v_vault().join("sds")).expect("the SDS reads");
    cde::read_cde_with_sds(&cde_bytes(), Some(&rules)).expect("the design reads with its SDS")
}

fn count(value: &Value) -> usize {
    value.as_u64().expect("a count") as usize
}

/// The CDE-like document as a value, to be mutated by the negative tests.
fn document() -> Value {
    serde_json::from_slice(&cde_bytes()).expect("cde.json is JSON")
}

/// Reads a mutated document; the reader must refuse it.
fn read_mutated<F: FnOnce(&mut Value)>(mutate: F) -> crucible_core::error::CrucibleError {
    let mut value = document();
    mutate(&mut value);
    let bytes = serde_json::to_vec(&value).expect("the mutated document serialises");
    cde::read_cde(&bytes).expect_err("the mutated design must be refused")
}

#[test]
fn the_v_vault_design_is_read_into_the_contract() {
    let design = design();
    let expected = expected();
    let recorded = &expected["design"];

    assert_eq!(design.study, recorded["study"].as_str().unwrap());
    assert_eq!(
        design.casebook_version,
        recorded["casebook_version"].as_str().unwrap()
    );
    assert_eq!(design.event_groups.len(), count(&recorded["event_groups"]));
    let events: usize = design.event_groups.iter().map(|g| g.events.len()).sum();
    assert_eq!(events, count(&recorded["events"]));
    assert_eq!(design.forms.len(), count(&recorded["forms"]));
    let groups: usize = design.forms.iter().map(|f| f.item_groups.len()).sum();
    assert_eq!(groups, count(&recorded["item_groups"]));
    assert_eq!(design.item_count(), count(&recorded["items"]));

    for (form, items) in recorded["items_by_form"].as_object().unwrap() {
        let found: usize = design
            .forms
            .iter()
            .find(|f| &f.name == form)
            .map(|f| f.item_groups.iter().map(|g| g.items.len()).sum())
            .unwrap_or_else(|| panic!("no form {form}"));
        assert_eq!(found, count(items), "form {form}");
    }

    assert_eq!(design.codelists.len(), count(&recorded["codelists"]));
    let entries: usize = design.codelists.iter().map(|c| c.codes.len()).sum();
    assert_eq!(entries, count(&recorded["codelist_entries"]));
    assert_eq!(
        design.unit_codelists.len(),
        count(&recorded["unit_codelists"])
    );

    // The items the design declares as derived, as `FORM.ITEM`.
    let mut derived: Vec<String> = Vec::new();
    for form in &design.forms {
        for group in &form.item_groups {
            for item in &group.items {
                if item.derived_by.is_some() {
                    derived.push(format!("{}.{}", form.name, item.name));
                }
            }
        }
    }
    let recorded_derived: Vec<String> = recorded["derived_items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(derived, recorded_derived);
}

#[test]
fn the_canonical_form_matches_the_one_the_generator_recorded() {
    // The generator records the SHA-256 of the JCS form of the design file
    // (docs/25 §2.8). Reproducing it here checks CRUCIBLE's JCS against a
    // second implementation.
    let value = document();
    let canonical = jcs::jcs(&value).expect("the design canonicalises");
    let digest = Sha256::digest(&canonical);
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(hex, expected()["design_sha256"].as_str().unwrap());
}

#[test]
fn the_contract_hash_is_stable_across_reads() {
    let first = design_with_sds();
    let second = design_with_sds();
    assert_eq!(first, second);
    assert_eq!(
        first.contract_hash("26.1").unwrap(),
        second.contract_hash("26.1").unwrap()
    );
    // Reading the same bytes from a copy gives the same design.
    let copy = cde_bytes();
    let third = cde::read_cde(&copy).unwrap();
    assert_eq!(third.cde_hash, design().cde_hash);

    // The hash binds the SDS and the API version (docs/05 §1.6.1).
    let without_sds = design();
    assert_ne!(
        first.contract_hash("26.1").unwrap(),
        without_sds.contract_hash("26.1").unwrap()
    );
    assert_ne!(
        first.contract_hash("26.1").unwrap(),
        first.contract_hash("26.2").unwrap()
    );
}

#[test]
fn the_normalised_document_validates_against_the_schema() {
    let text = std::fs::read_to_string(repo_root().join("schemas").join("cde.v1.json"))
        .expect("schemas/cde.v1.json");
    let schema = Schema::from_json(&text).expect("the schema compiles");
    let design = design_with_sds();
    let value = design.cde_value().unwrap();
    schema
        .validate(&value)
        .expect("the normalised design validates");

    // The schema is closed: an item type outside the enum does not validate.
    let mut broken = value.clone();
    broken["forms"][0]["item_groups"][0]["items"][0]["type"] = Value::String("Nonsense".into());
    assert!(schema.validate(&broken).is_err());
    // And a field the normalised shape does not have is refused.
    let mut broken = value.clone();
    broken["forms"][0]["window"] = Value::Object(Default::default());
    assert!(schema.validate(&broken).is_err());
}

#[test]
fn the_written_file_is_the_canonical_cde() {
    let design = design_with_sds();
    let directory = std::env::temp_dir().join(format!("crucible-t79-write-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("cde.json");
    cde::write_cde(&design, &path).expect("the normalised design is written");
    let written = std::fs::read(&path).unwrap();
    assert_eq!(written, design.canonical_cde().unwrap());
    // The file is the canonical CDE, so the hash can be recomputed from it.
    let mut buffer = written.clone();
    if let Some(sds_hash) = &design.sds_hash {
        buffer.extend_from_slice(sds_hash.as_bytes());
    }
    buffer.extend_from_slice(b"26.1");
    assert_eq!(
        crucible_core::hash::Hash::of(&buffer),
        design.contract_hash("26.1").unwrap()
    );
    let _ = std::fs::remove_dir_all(&directory);
}

/// One negative case: what is mutated, and the mutation.
type Mutation = (&'static str, Box<dyn FnOnce(&mut Value)>);

#[test]
fn an_unknown_construct_is_a_reader_error() {
    let cases: Vec<Mutation> = vec![
        (
            "an unknown top-level key",
            Box::new(|v| {
                v["surprise"] = Value::Bool(true);
            }),
        ),
        (
            "an unknown key in an item",
            Box::new(|v| {
                v["forms"][0]["item_groups"][0]["items"][0]["surprise"] = Value::Bool(true);
            }),
        ),
        (
            "an unknown item type",
            Box::new(|v| {
                v["forms"][0]["item_groups"][0]["items"][0]["type"] =
                    Value::String("nonsense".into());
            }),
        ),
        (
            "an unknown rule kind",
            Box::new(|v| {
                v["rules"][0]["kind"] = Value::String("maybe".into());
            }),
        ),
        (
            "an unknown codelist source kind",
            Box::new(|v| {
                v["codelists"][0]["source"]["kind"] = Value::String("guess".into());
            }),
        ),
        (
            "allow_unknown on an item that is not a date",
            Box::new(|v| {
                v["forms"][0]["item_groups"][0]["items"][2]["allow_unknown"] =
                    Value::Array(vec![Value::String("day".into())]);
            }),
        ),
        (
            "a codelist on an item that is not a codelist item",
            Box::new(|v| {
                v["forms"][0]["item_groups"][0]["items"][2]["codelist"] =
                    Value::String("SEX".into());
            }),
        ),
        (
            "an event that names a form which is not in the design",
            Box::new(|v| {
                v["event_groups"][0]["events"][0]["forms"][0] = Value::String("NOPE".into());
            }),
        ),
        (
            "an item whose codelist is not in the design",
            Box::new(|v| {
                v["forms"][0]["item_groups"][0]["items"][3]["codelist"] =
                    Value::String("NOPE".into());
            }),
        ),
        (
            "a rule that targets an item which is not in the design",
            Box::new(|v| {
                v["rules"][0]["target"]["item"] = Value::String("NOPE".into());
            }),
        ),
        (
            "an item derived by a rule that is not in the design",
            Box::new(|v| {
                v["forms"][0]["item_groups"][0]["items"][0]["derived_by"] =
                    Value::String("R99".into());
            }),
        ),
        (
            "two forms with the same name",
            Box::new(|v| {
                let second = v["forms"][1].clone();
                v["forms"][0] = second;
            }),
        ),
        (
            "an unsupported format tag",
            Box::new(|v| {
                v["format"] = Value::String("something-else".into());
            }),
        ),
        (
            "an unsupported format version",
            Box::new(|v| {
                v["format_version"] = Value::from(2);
            }),
        ),
        (
            "an order that is not an integer",
            Box::new(|v| {
                v["event_groups"][0]["order"] = Value::String("first".into());
            }),
        ),
        (
            "an empty study name",
            Box::new(|v| {
                v["study"]["name"] = Value::String(String::new());
            }),
        ),
        (
            "a text item without a length",
            Box::new(|v| {
                let item = &mut v["forms"][0]["item_groups"][0]["items"][2];
                item.as_object_mut().unwrap().remove("length");
            }),
        ),
        (
            "a unit codelist whose default is not one of its units",
            Box::new(|v| {
                v["unit_codelists"][0]["default"] = Value::String("NOPE".into());
            }),
        ),
    ];
    for (what, mutate) in cases {
        let err = read_mutated(mutate);
        assert_eq!(
            err.code,
            crucible_core::error::ErrorCode::SchemaViolation,
            "{what}"
        );
        let address = err.address.as_deref().unwrap_or_default();
        assert!(address.starts_with("cde "), "{what}: {address}");
    }
}

#[test]
fn a_reader_error_never_carries_a_value_of_the_design() {
    // A canary in a label, and an error raised elsewhere in the document.
    let canary = "CANARIO-7f3a";
    let err = read_mutated(|v| {
        v["forms"][0]["label"] = Value::String(canary.into());
        v["forms"][0]["item_groups"][0]["items"][0]["type"] = Value::String("nonsense".into());
    });
    let text = err.to_string();
    assert!(!text.contains(canary), "the canary leaked: {text}");
    let address = err.address.as_deref().unwrap_or_default();
    assert!(!address.contains(canary), "the canary leaked: {address}");
    // The address says where, not what.
    assert!(address.contains("items[0].type"), "{address}");
}

#[test]
fn the_sds_supplies_the_rules_and_their_reads_and_writes() {
    let rules = sds::read_sds_dir(&v_vault().join("sds")).expect("the SDS reads");
    let recorded = expected();
    let mut sheets: Vec<String> = recorded["sds"]["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    sheets.sort();
    assert_eq!(rules.sheets, sheets);

    let design = design_with_sds();
    assert_eq!(design.rules.len(), count(&recorded["design"]["rules"]));
    assert!(design.sds_hash.is_some());
    assert_eq!(design.sds_hash, Some(rules.sds_hash));

    let rule = |name: &str| {
        design
            .rules
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no rule {name}"))
    };

    // A derivation writes its target and reads what its parameters name.
    let r02 = rule("R02");
    assert_eq!(r02.kind, RuleKind::Derivation);
    assert_eq!(
        r02.writes,
        vec![ItemPath::of_item("VS", "VS", "VSORRES_BMI")]
    );
    assert_eq!(
        r02.reads,
        vec![
            ItemPath::of_item("VS", "VS", "VSORRES_HEIGHT"),
            ItemPath::of_item("VS", "VS", "VSORRES_WEIGHT"),
        ]
    );

    // An edit check writes nothing.
    let r03 = rule("R03");
    assert_eq!(r03.kind, RuleKind::EditCheck);
    assert!(r03.writes.is_empty());
    assert_eq!(r03.reads.len(), 2);

    // A cross-form read is resolved to the form that holds the item.
    let r06 = rule("R06");
    assert!(r06
        .reads
        .contains(&ItemPath::of_item("DM", "DM", "RFICDAT")));
    assert!(r06
        .reads
        .contains(&ItemPath::of_item("DS", "DS", "DSSTDAT")));

    // Every rule names items that exist in the design.
    for rule in &design.rules {
        for path in rule.reads.iter().chain(rule.writes.iter()) {
            assert!(
                design
                    .find_item(path.form(), path.item_group(), path.item())
                    .is_some(),
                "{} names {path:?}",
                rule.name
            );
        }
    }
}

#[test]
fn without_an_sds_the_design_has_no_rules_and_nothing_is_accepted_silently() {
    // The variant differs only by the missing SDS (docs/25 §2.6).
    let variant = std::fs::read(v_vault().join("variants").join("no_sds").join("cde.json"))
        .expect("the no_sds variant");
    assert_eq!(
        variant,
        cde_bytes(),
        "the variant's design is identical to the main one"
    );
    assert!(!v_vault()
        .join("variants")
        .join("no_sds")
        .join("sds")
        .exists());

    let design = cde::read_cde(&variant).expect("the variant reads");
    assert!(design.rules.is_empty());
    assert!(design.sds_hash.is_none());
    // The item is still declared as derived: a plan cannot map it.
    assert!(design.is_derived("VS", "VS", "VSORRES_BMI"));
    assert_eq!(
        design.check_item_target("VS", "VS", "VSORRES_BMI"),
        Err(TargetRefusal::DerivedItem)
    );
    // And its hash differs from the design that has an SDS.
    assert_ne!(
        design.contract_hash("26.1").unwrap(),
        design_with_sds().contract_hash("26.1").unwrap()
    );
}

#[test]
fn a_target_that_is_not_in_the_design_is_refused() {
    let design = design_with_sds();
    assert!(design.check_item_target("DM", "DM", "SEX").is_ok());
    assert_eq!(
        design.check_item_target("NOPE", "DM", "SEX"),
        Err(TargetRefusal::UnknownForm)
    );
    assert_eq!(
        design.check_item_target("DM", "NOPE", "SEX"),
        Err(TargetRefusal::UnknownItemGroup)
    );
    assert_eq!(
        design.check_item_target("DM", "DM", "NOPE"),
        Err(TargetRefusal::UnknownItem)
    );
    // A mapping onto a derived item does not compile.
    assert_eq!(
        design.check_item_target("VS", "VS", "VSORRES_BMI"),
        Err(TargetRefusal::DerivedItem)
    );
    // Codes, never labels.
    assert!(design.check_codelist_code("SEX", "M").is_ok());
    assert_eq!(
        design.check_codelist_code("SEX", "Male"),
        Err(TargetRefusal::UnknownCodelistCode)
    );
    assert!(design.check_unit_code("UNIT_WEIGHT", "KG").is_ok());
    assert_eq!(
        design.check_unit_code("UNIT_WEIGHT", "kg"),
        Err(TargetRefusal::UnknownUnitCode)
    );
    // `value_set_extension` is refused for an EDC target.
    assert_eq!(
        design.check_disposition(Disposition::ValueSetExtension),
        Err(TargetRefusal::ValueSetExtensionRefused)
    );
}

#[test]
fn the_package_sink_contract_binds_the_design() {
    let identity = Identity {
        kind: IdentityKind::File,
        dsn: Some("packages/xp-301".to_string()),
        schema: None,
        api_version: None,
        remote_id: None,
        hosts: Vec::new(),
        extra: Default::default(),
    };
    let contract = EdcContract::new(
        design_with_sds(),
        identity,
        None,
        SinkKind::SinkEdcMigratorPackage,
    )
    .expect("the package sink's contract");
    assert!(contract.is_well_formed());
    assert_eq!(
        contract.contract_hash().unwrap(),
        design_with_sds().contract_hash("").unwrap()
    );

    // A new casebook version is a different contract (CONTRACT_DRIFT).
    let mut next = design_with_sds();
    next.casebook_version = "2".to_string();
    let identity = contract.identity_prod().clone();
    let other = EdcContract::new(next, identity, None, SinkKind::SinkEdcMigratorPackage).unwrap();
    assert_ne!(
        contract.contract_hash().unwrap(),
        other.contract_hash().unwrap()
    );
}

/// Only a **derivation** writes a value. An edit check opens a query on its
/// target and changes nothing, so it never explains a value that is read back
/// different (docs/08 §10.3).
#[test]
fn an_edit_check_is_not_a_rule_that_writes_its_target() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("testdata/V_vault/cde.json");
    let bytes = std::fs::read(path).expect("the committed design is read");
    let targets = crucible_load::cde::read_rule_targets(&bytes).expect("the targets are read");
    let written: Vec<String> = targets
        .iter()
        .map(|(form, _, item)| format!("{form}.{item}"))
        .collect();
    assert_eq!(written, ["DM.AGE", "VS.VSORRES_BMI"]);
}
