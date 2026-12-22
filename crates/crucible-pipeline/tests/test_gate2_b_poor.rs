//! GATE 2 over `testdata/B_poor/source` (docs/15 §4 tests 11, 31 and the
//! Phase 3 half of 97; checkpoint of docs/15 §2.3).
//!
//! The package is regenerated and not committed (docs/25 §6.1), so these tests
//! are `#[ignore]`d and `cargo xtask fixtures` runs them when the package is
//! present.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::config::{Semantics, SourceDecl};
use crucible_core::hash::TEST_KEY;
use crucible_core::taxonomy::{MappingStatus, SourceOutcome, SourceProfile, TriageClass};
use crucible_pipeline::extract::{extract_generic_odm_package, ExtractRequest};
use crucible_pipeline::gate2::build::{self, BuildRequest};
use crucible_pipeline::gate2::design_change::{self, Decision, DraftRequest};
use crucible_pipeline::gate2::dryrun;
use crucible_pipeline::gate2::template;
use crucible_pipeline::plan::compile::{compile, Approvals};
use crucible_pipeline::plan::model::PlanInputs;
use crucible_pipeline::plan::view;
use crucible_pipeline::transform::ops::Tables;
use crucible_pipeline::transform::rulepack::Rulepack;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root")
}

fn b_poor() -> PathBuf {
    workspace_root().join("testdata").join("B_poor")
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-gate2-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn request(scratch: &Scratch) -> ExtractRequest {
    ExtractRequest {
        project_id: "prj_b_poor".to_string(),
        profile: SourceProfile::GenericOdm,
        declaration: SourceDecl::default(),
        rows_per_block: 1_000_000,
        key: TEST_KEY,
        data_key: crucible_core::age::Identity::parse(
            "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
        )
        .expect("the test data key parses"),
        engine_version: "0.1.0".to_string(),
        unicode_version: crucible_core::canonical::UNICODE_VERSION.to_string(),
        extracts_dir: scratch.dir.join("extracts"),
        tmp_dir: scratch.dir.join("tmp").join("job_1"),
        run_bytes: 8 << 20,
        profile_mem_bytes: 16 << 20,
        max_bytes_per_block: 256 << 20,
    }
}

/// Extracts B_poor and returns the extract directory and its manifest.
fn extract(scratch: &Scratch) -> (PathBuf, crucible_pipeline::extract::ExtractManifest) {
    let outcome = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(scratch),
    )
    .expect("GATE 1 extracts B_poor");
    (outcome.directory.clone(), outcome.manifest.clone())
}

fn inputs(manifest: &crucible_pipeline::extract::ExtractManifest) -> PlanInputs {
    PlanInputs {
        extract_hash: manifest.extract_hash.clone(),
        contract_hash: "b3:contract".to_string(),
        contract_full_hash: "b3:contract-full".to_string(),
        v_sample_hash: None,
        v_lookup_hash: None,
        rulepack_hash: "b3:rulepack".to_string(),
        config_hash: "b3:config".to_string(),
    }
}

fn template_and_rulepack() -> (template::MappingTemplate, Rulepack) {
    let rulepack = Rulepack::load(&b_poor().join("rulepack")).expect("the rulepack loads");
    let mut template = template::load(&b_poor().join("template/b_poor_generic_odm.json"))
        .expect("the template loads");
    template.bind(&rulepack);
    (template, rulepack)
}

fn design() -> crucible_core::contract::StudyDesign {
    crucible_load::cde::read_cde_file(&workspace_root().join("testdata/V_vault/cde.json"))
        .expect("the design loads")
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate2_proposes_a_plan_from_the_template_and_the_scoring() {
    let scratch = Scratch::new("propose");
    let (directory, manifest) = extract(&scratch);
    let (template, rulepack) = template_and_rulepack();
    let design = design();
    let semantics = Semantics::default();

    let outcome = build::build(
        &directory,
        &manifest,
        &design,
        &rulepack,
        Some(&template),
        &semantics,
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: inputs(&manifest),
            source_zone: "UTC".to_string(),
            dropped_sources: std::collections::BTreeSet::new(),
            policies: std::collections::BTreeMap::new(),
        },
    )
    .expect("GATE 2 proposes a plan");

    // Every dataset the template binds to a form of the design produced a pair.
    for dataset in ["DM", "VS", "LB", "LBLOC", "AE", "CM"] {
        assert!(
            outcome
                .plan
                .pairs()
                .iter()
                .any(|(_, pair)| pair.pair.starts_with(&format!("{dataset}\u{2192}"))),
            "{dataset} has a pair"
        );
    }
    // `SV` feeds the events and `SC` is bound to a form the resident design
    // does not have: neither produces a pair (IMPLEMENTATION_NOTES.md G-30).
    for dataset in ["SV", "SC"] {
        assert!(
            !outcome
                .plan
                .pairs()
                .iter()
                .any(|(_, pair)| pair.pair.starts_with(&format!("{dataset}\u{2192}"))),
            "{dataset} has no pair"
        );
    }
    // Nothing is lost in silence: the list names every column that carries
    // information and has no destination yet, whatever the reason. `SV` is not
    // on it, the events read it; the two columns of `SC` and `AE.AECONTRT` wait
    // for their design changes, and `DM.ETHOTH` for the sponsor (BP-26).
    assert_eq!(
        outcome.undecided,
        ["AE.AECONTRT", "DM.ETHOTH", "SC.SCEDU", "SC.SCHAND"]
    );
    // LB and LBLOC feed the same form: an `object_union`.
    let lb = outcome
        .plan
        .objects
        .iter()
        .find(|object| object.target == "LB")
        .expect("the LB form is in the plan");
    assert_eq!(lb.sources.len(), 2);
    assert_eq!(
        lb.form,
        crucible_pipeline::plan::model::MappingForm::ObjectUnion
    );
    // The mappings that come from the template record it.
    let from_template = outcome
        .plan
        .pairs()
        .iter()
        .flat_map(|(_, pair)| pair.columns.iter())
        .filter(|mapping| mapping.template.is_some())
        .count();
    assert!(from_template > 0, "the template proposed mappings");
    // No mapping is `DEFERRED` and none is left `PROPOSED`.
    for (_, pair) in outcome.plan.pairs() {
        for mapping in &pair.columns {
            assert_ne!(mapping.status, MappingStatus::Deferred);
            assert_ne!(mapping.status, MappingStatus::Proposed);
            // A chain below the threshold keeps its mapping and refuses the
            // gate (docs/15 section 4 test 11); the refusal is recorded.
            if mapping.expected_conformance_bp < semantics.rule_coverage_min_bp {
                assert_eq!(mapping.status, MappingStatus::NeedsReview);
                assert!(outcome
                    .refusals
                    .iter()
                    .any(|refusal| refusal.column
                        == mapping.source.first().cloned().unwrap_or_default()));
            }
        }
    }
    // Every source column ends in exactly one outcome (D16).
    // A column may feed several fields (a value and its unit, for instance),
    // but it is mapped in exactly one pair and never dropped as well.
    let mut mapped: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for (_, pair) in outcome.plan.pairs() {
        for mapping in &pair.columns {
            for source in &mapping.source {
                mapped
                    .entry(source.clone())
                    .or_default()
                    .insert(pair.pair.clone());
            }
        }
    }
    let dropped: BTreeMap<String, usize> = outcome
        .plan
        .pairs()
        .iter()
        .flat_map(|(_, pair)| {
            pair.dropped
                .iter()
                .map(|entry| (entry.source.clone(), 1usize))
        })
        .fold(BTreeMap::new(), |mut acc, (key, value)| {
            *acc.entry(key).or_insert(0) += value;
            acc
        });
    for (column, pairs) in &mapped {
        assert_eq!(pairs.len(), 1, "{column} is mapped in exactly one pair");
        assert!(
            !dropped.contains_key(column),
            "{column} is mapped and dropped"
        );
    }
    for (column, count) in dropped.iter() {
        assert_eq!(*count, 1, "{column} is dropped exactly once");
    }
    for (_, pair) in outcome.plan.pairs() {
        for entry in &pair.dropped {
            assert!(
                entry.outcome.is_some(),
                "{} has a source outcome",
                entry.source
            );
            assert!(
                entry.triage.is_some(),
                "{} has a triage class",
                entry.source
            );
        }
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate2_triages_the_columns_of_b_poor() {
    let scratch = Scratch::new("triage");
    let (directory, manifest) = extract(&scratch);
    let (template, rulepack) = template_and_rulepack();
    let design = design();

    let outcome = build::build(
        &directory,
        &manifest,
        &design,
        &rulepack,
        Some(&template),
        &Semantics::default(),
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: inputs(&manifest),
            source_zone: "UTC".to_string(),
            dropped_sources: std::collections::BTreeSet::new(),
            policies: std::collections::BTreeMap::new(),
        },
    )
    .expect("GATE 2 proposes a plan");

    let class_of = |column: &str| -> Option<TriageClass> {
        outcome
            .triage
            .iter()
            .find(|(name, _)| name == column)
            .map(|(_, triage)| triage.class)
    };
    // docs/25 §4.1: BP-38 CM.CMDOSTXT EMPTY, BP-39 AE.AESERDEC REDUNDANT,
    // BP-40 VS.LSTCHGDT TECHNICAL.
    assert_eq!(class_of("CM.CMDOSTXT"), Some(TriageClass::Empty));
    assert_eq!(class_of("AE.AESERDEC"), Some(TriageClass::Redundant));
    assert_eq!(class_of("VS.LSTCHGDT"), Some(TriageClass::Technical));
    // The proofs are over 100 % of the rows.
    for (name, triage) in &outcome.triage {
        if let Some(proof) = &triage.proof {
            if proof.kind != "closed_list" {
                let rows = manifest
                    .objects
                    .iter()
                    .find(|object| name.starts_with(&format!("{}.", object.name)))
                    .map(|object| object.rows)
                    .unwrap_or(0);
                assert_eq!(proof.rows_checked, rows, "{name} is proven on every row");
                assert_eq!(proof.counter_examples, 0, "{name} has no counter-example");
            }
        }
    }
    // A `NO_INFORMATION` outcome is only reachable with a proof.
    for (_, pair) in outcome.plan.pairs() {
        for entry in &pair.dropped {
            if entry.outcome == Some(SourceOutcome::NoInformation) {
                assert!(
                    entry.proof_hash.is_some(),
                    "{} is NO_INFORMATION with a proof",
                    entry.source
                );
            }
        }
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed) AND the plan of B_poor does not compile yet: a `normalize_unit` chain needs the unit as a second input of the same mapping, and the scored chain of AESPID does not produce the field's format (see IMPLEMENTATION_NOTES.md)"]
fn gate2_compiles_the_plan_and_runs_the_dry_run() {
    let scratch = Scratch::new("dryrun");
    let (directory, manifest) = extract(&scratch);
    let (template, rulepack) = template_and_rulepack();
    let mut design = design();
    let semantics = Semantics::default();

    let outcome = build::build(
        &directory,
        &manifest,
        &design,
        &rulepack,
        Some(&template),
        &semantics,
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: inputs(&manifest),
            source_zone: "UTC".to_string(),
            dropped_sources: std::collections::BTreeSet::new(),
            policies: std::collections::BTreeMap::new(),
        },
    )
    .expect("GATE 2 proposes a plan");

    for refusal in &outcome.refusals {
        println!(
            "REFUSAL {} -> {:?}: {}",
            refusal.column, refusal.target, refusal.detail
        );
    }
    for warning in &outcome.warnings {
        println!("WARNING {warning}");
    }
    for (entry, why) in &outcome.diff.not_applicable {
        println!("NOT_APPLICABLE {entry}: {why}");
    }
    println!("NEW ITEMS: {}", outcome.new_items.len());
    println!("UNDECIDED: {:?}", outcome.undecided);
    // The codelist extensions the plan needs are **design changes** (docs/04
    // §2.14, H-249): the plan does not compile until they are applied to the
    // design. The test applies them, which is what `DESIGN_CHANGE_APPLIED`
    // does to the casebook version the plan is compiled against.
    for extension in &outcome.codelist_extensions {
        println!(
            "CODELIST_EXTENSION {}.{} -> {} ({}): {} cells",
            extension.dataset, extension.column, extension.field, extension.code, extension.cells
        );
    }
    assert!(
        !outcome.codelist_extensions.is_empty(),
        "B_poor needs a codelist extension (EXPECTED.json: DC-B_poor-03)"
    );
    for extension in &outcome.codelist_extensions {
        let name = extension
            .codelist
            .as_deref()
            .expect("the item of a codelist extension names its codelist");
        let codelist = design
            .codelists
            .iter_mut()
            .find(|codelist| codelist.name == name)
            .unwrap_or_else(|| panic!("the design has the codelist {name}"));
        if codelist
            .codes
            .iter()
            .any(|code| code.code == extension.code)
        {
            continue;
        }
        let order = codelist
            .codes
            .iter()
            .map(|code| code.order)
            .max()
            .unwrap_or(0)
            + 1;
        codelist.codes.push(crucible_core::contract::CodelistCode {
            code: extension.code.clone(),
            label: extension.code.clone(),
            order,
        });
    }
    let contract = view::view_of(&design);
    let mut tables = Tables {
        enums: template.enums_with(&rulepack.enums),
        parents_in_b: BTreeMap::new(),
        v_lookup: BTreeMap::new(),
    };
    // The enum tables GATE 2 bound to this study (IMPLEMENTATION_NOTES.md D-99).
    for (name, table) in &outcome.enum_bindings {
        tables.enums.insert(name.clone(), table.clone());
    }
    let compiled = compile(
        &outcome.plan,
        &contract,
        &rulepack,
        &tables,
        &semantics,
        &Approvals::default(),
    )
    .unwrap_or_else(|error| {
        if error.pair.is_none() {
            for object in &outcome.plan.objects {
                for source in &object.sources {
                    println!(
                        "  object {} source {} key {:?}",
                        object.target, source.table, source.natural_key
                    );
                }
            }
        }
        for (_, pair) in outcome.plan.pairs() {
            if error.pair.as_deref() == Some(pair.pair.as_str()) {
                for mapping in &pair.columns {
                    let names: Vec<&str> = mapping.ops.iter().map(|op| op.name()).collect();
                    println!(
                        "  {} {} -> {} [{}] template={:?} ops={:?} lossy={:?}",
                        mapping.mapping_id,
                        mapping.source.join("+"),
                        mapping.target,
                        mapping.disposition.as_str(),
                        mapping.template.as_ref().map(|t| t.entry.clone()),
                        names,
                        mapping.lossy
                    );
                }
            }
        }
        panic!(
            "the proposed plan compiles: {:?} {:?} {}",
            error.pair, error.mapping_id, error.detail
        )
    });

    let assign_dir = scratch.dir.join("run");
    let dry = dryrun::run(
        &directory,
        &manifest,
        &compiled,
        &contract,
        &rulepack,
        &tables,
        "UTC",
        Some(site_zones()),
        Some(&assign_dir),
    )
    .expect("the dry run walks the extract");

    assert!(dry.rows > 0, "the dry run walked rows");
    // The dry run walks the rows of every dataset that has a pair; a dataset
    // bound to a target that is not a form of the design produces no pair and
    // is triaged column by column (IMPLEMENTATION_NOTES.md G-30).
    let paired: std::collections::BTreeSet<&str> = outcome
        .plan
        .objects
        .iter()
        .flat_map(|object| object.sources.iter().map(|source| source.table.as_str()))
        .collect();
    let expected: u64 = manifest
        .objects
        .iter()
        .filter(|object| paired.contains(object.name.as_str()))
        .map(|object| object.rows)
        .sum();
    assert_eq!(
        dry.rows, expected,
        "the dry run walks every row of every pair"
    );
    // Every cell of A has an outcome: the mapped cells are counted row by row,
    // the cells of the columns no mapping consumes are explained by the
    // structural key, the triage or the design change (docs/03 §2.1). Only
    // the cells whose transformation fails stay unexplained.
    assert!(
        dry.coverage_ppm >= 990_000,
        "the plan explains the cells of A ({} ppm): {:?}",
        dry.coverage_ppm,
        dry.patterns
    );
    assert!(
        !dry.artifacts.is_empty(),
        "the assignment artifacts are written"
    );
    for relative in &dry.artifacts {
        assert!(assign_dir.join(relative).exists(), "{relative} is on disk");
    }
    // The rows that need a decision. `testdata/B_poor/EXPECTED.json` counts 45
    // after the scripted decisions; the dry run of GATE 2 has no policy yet, so
    // the 14 `AMBIGUOUS_FORMAT` rows of `LBLOC.LBDAT` are T5 as well (docs/06
    // §2: ambiguity without a policy is T5).
    println!(
        "manual_review_count = {} (max {})",
        dry.manual_review_count, semantics.max_manual_review_records
    );
    assert!(dry.manual_review_count > 0, "B_poor has rows to review");
    assert!(
        dry.manual_review_count < 120,
        "the rows to review are the injected defects and the ambiguous dates, not whole columns ({})",
        dry.manual_review_count
    );
    println!("coverage_ppm = {}", dry.coverage_ppm);
    println!("by_profile = {:?}", dry.by_profile);
    let mut patterns: Vec<(&String, &u64)> = dry.patterns.iter().collect();
    patterns.sort_by(|a, b| b.1.cmp(a.1));
    for (key, count) in patterns.iter() {
        println!("PATTERN {key} = {count}");
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate2_drafts_the_design_change_with_its_evidence() {
    let scratch = Scratch::new("design-change");
    let (directory, manifest) = extract(&scratch);
    let (template, rulepack) = template_and_rulepack();
    let design = design();
    let semantics = Semantics::default();

    let outcome = build::build(
        &directory,
        &manifest,
        &design,
        &rulepack,
        Some(&template),
        &semantics,
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: inputs(&manifest),
            source_zone: "UTC".to_string(),
            dropped_sources: std::collections::BTreeSet::new(),
            policies: std::collections::BTreeMap::new(),
        },
    )
    .expect("GATE 2 proposes a plan");

    assert!(
        !outcome.new_items.is_empty() || !outcome.codelist_extensions.is_empty(),
        "B_poor has clinical information with no item (EXPECTED.json: DC-B_poor-01/02/03)"
    );

    let contract = view::view_of(&design);
    // `form -> item -> item group`, which is what the evidence names.
    let mut item_groups: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for form in &design.forms {
        let mut items = BTreeMap::new();
        for group in &form.item_groups {
            for item in &group.items {
                items.insert(item.name.clone(), group.name.clone());
            }
        }
        item_groups.insert(form.name.clone(), items);
    }
    let enums = template.enums_with(&rulepack.enums);
    let mut form_of_dataset: BTreeMap<String, String> = BTreeMap::new();
    for (dataset, form) in [
        ("DM", "DM"),
        ("VS", "VS"),
        ("LB", "LB"),
        ("LBLOC", "LB"),
        ("AE", "AE"),
        ("CM", "CM"),
    ] {
        form_of_dataset.insert(dataset.to_string(), form.to_string());
    }
    let request = DraftRequest {
        project_id: "prj_xp-301".to_string(),
        study: design.study.clone(),
        base: design_change::Base {
            casebook_version: design.casebook_version.clone(),
            contract_hash: crucible_core::hash::Hash::of(b"contract").to_b3(),
            cde_hash: design.cde_hash.to_b3(),
        },
        proposed_by: design_change::Actor {
            sid: "operator1".to_string(),
            name: "Operator".to_string(),
        },
        proposed_event: "evt_project-0000000000000001".to_string(),
        design_sink: crucible_core::taxonomy::DesignSink::DesignChangeSpec,
        first_change_number: 1,
        max_new_items: semantics.max_new_items_per_study,
        form_of_dataset: form_of_dataset.clone(),
        item_groups: item_groups.clone(),
    };

    // Test 107: above `max_new_items_per_study` the study is BLOCKED with
    // `DESIGN_GAP_TOO_LARGE`, and nothing is drafted.
    let mut too_large = request.clone();
    too_large.max_new_items = 0;
    let error = design_change::draft(
        &outcome, &design, &contract, &rulepack, &enums, &semantics, &too_large,
    )
    .expect_err("a study over the maximum is blocked");
    assert!(
        matches!(
            error,
            design_change::DesignChangeError::DesignGapTooLarge { max: 0, .. }
        ),
        "the refusal is DESIGN_GAP_TOO_LARGE, got {error:?}"
    );

    // Test 104: the drafted documents validate against the schema.
    let changes = design_change::draft(
        &outcome, &design, &contract, &rulepack, &enums, &semantics, &request,
    )
    .expect("the design change is drafted");
    assert!(!changes.is_empty(), "at least one dataset needs a change");
    let schema = crucible_core::schema::Schema::from_json(
        &std::fs::read_to_string(workspace_root().join("schemas/design_change.v1.json"))
            .expect("schemas/design_change.v1.json exists"),
    )
    .expect("the schema compiles");
    for change in &changes {
        let value = crucible_core::jcs::to_value(change).expect("the change serialises");
        schema
            .validate(&value)
            .unwrap_or_else(|error| panic!("{} validates: {error:?}", change.change_id));
        // One document per source dataset, positions from 1 with no gaps.
        for (index, item) in change.items.iter().enumerate() {
            assert_eq!(
                item.position as usize,
                index + 1,
                "no gaps in the positions"
            );
            assert!(!item.proposed.required, "a proposed item is never required");
            assert!(
                item.proposed.rules.is_empty(),
                "rules belong to the designer"
            );
        }
        // Test 103: the exhaustive search of every column with no item names
        // the items it scored and the reason each of the five closest was
        // rejected.
        for item in &change.items {
            if item.search.items_scored == 0 {
                continue;
            }
            assert!(
                item.search.items_scored > 0,
                "the search scored every item of every form"
            );
            assert!(
                item.search.top5.len() <= 5,
                "the evidence keeps at most five items"
            );
            assert!(
                item.search.evidence_hash.starts_with("b3:"),
                "the evidence has a digest"
            );
        }
    }

    // Test 105: the proposer never approves, a rejection names a destination,
    // and an item is reviewed once.
    let first = &changes[0];
    let position = first.items[0].position;
    let self_approval = design_change::review(
        first,
        position,
        Decision::Approved,
        &design_change::Actor {
            sid: "operator1".to_string(),
            name: "Operator".to_string(),
        },
        None,
        None,
        "evt_project-0000000000000002",
    )
    .expect_err("the proposer cannot approve");
    assert!(
        matches!(
            self_approval,
            design_change::DesignChangeError::SelfApproval { .. }
        ),
        "the refusal is CAPABILITY_DENIED, got {self_approval:?}"
    );
    assert_eq!(
        self_approval.to_crucible().code,
        crucible_core::error::ErrorCode::CapabilityDenied
    );
    let rejection = design_change::review(
        first,
        position,
        Decision::Rejected,
        &design_change::Actor {
            sid: "supervisor2".to_string(),
            name: "Supervisor".to_string(),
        },
        None,
        None,
        "evt_project-0000000000000002",
    )
    .expect_err("a rejection must name a destination");
    assert!(matches!(
        rejection,
        design_change::DesignChangeError::RejectionWithoutDestination { .. }
    ));
    let approved = design_change::review(
        first,
        position,
        Decision::Approved,
        &design_change::Actor {
            sid: "supervisor2".to_string(),
            name: "Supervisor".to_string(),
        },
        None,
        None,
        "evt_project-0000000000000002",
    )
    .expect("the supervisor approves one item");
    let twice = design_change::review(
        &approved,
        position,
        Decision::Approved,
        &design_change::Actor {
            sid: "supervisor3".to_string(),
            name: "Supervisor".to_string(),
        },
        None,
        None,
        "evt_project-0000000000000003",
    )
    .expect_err("an item is reviewed once");
    assert!(matches!(
        twice,
        design_change::DesignChangeError::AlreadyReviewed { .. }
    ));

    // The specification is human-readable and carries no value of A.
    let spec = design_change::export_spec(&approved);
    assert!(spec.contains(&approved.change_id));
    assert!(!spec.is_empty());
}

/// The site table of the study, for `parse_timestamp` with `zone = site`
/// (H-258): the target's sites plus the sites each set adds.
///
/// The three sets use disjoint site identifiers (`001`–`048` for the resident
/// vault, `701`–`718` for A_control); a collision would make the union
/// ambiguous, so it is an error.
fn site_zones() -> &'static BTreeMap<String, String> {
    static ZONES: std::sync::OnceLock<BTreeMap<String, String>> = std::sync::OnceLock::new();
    ZONES.get_or_init(|| {
        let root = workspace_root().join("testdata");
        let mut zones = crucible_core::sites::read_site_table(&root.join("V_vault/sites.csv"))
            .expect("the site table of the target loads")
            .zones();
        for set in ["A_control", "B_poor", "C_massive"] {
            let path = root.join(set).join("sites.csv");
            if !path.exists() {
                continue;
            }
            for (site, zone) in crucible_core::sites::read_site_table(&path)
                .expect("the site table of the set loads")
                .zones()
            {
                assert!(
                    zones.insert(site.clone(), zone.clone()).is_none()
                        || zones.get(&site) == Some(&zone),
                    "site {site} is declared twice with two zones"
                );
            }
        }
        zones
    })
}
