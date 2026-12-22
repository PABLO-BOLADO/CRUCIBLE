//! GATE 2 over R_ist (real IST-1 data in the shape of a Medidata Rave ODM
//! snapshot, docs/25 §5D) against its own Vault target design `V_ist`: the
//! template `R_ist/template/r_ist_rave.json` and the rulepack `r_ist@1`
//! propose a plan, the plan compiles against the design, and the dry run walks
//! every row and explains every cell.
//!
//! The package and the design are committed, so these tests run with the suite.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crucible_core::config::{Semantics, SourceDecl};
use crucible_core::hash::TEST_KEY;
use crucible_core::taxonomy::{MappingStatus, SourceProfile};
use crucible_pipeline::extract::{extract_rave_package, ExtractManifest, ExtractRequest};
use crucible_pipeline::gate2::build::{self, BuildOutcome, BuildRequest};
use crucible_pipeline::gate2::dryrun;
use crucible_pipeline::gate2::template;
use crucible_pipeline::plan::compile::{compile, Approvals};
use crucible_pipeline::plan::model::PlanInputs;
use crucible_pipeline::plan::view;
use crucible_pipeline::transform::ops::Tables;
use crucible_pipeline::transform::rulepack::Rulepack;

/// The nine item groups of R_ist, one form of V_ist each.
const FORMS: [&str; 9] = [
    "ALLOC", "DERIV", "DISCH", "DM", "DX14", "EVT14", "FU6", "RAND", "TRT14",
];

fn testdata() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("testdata")
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!(
            "crucible-pipeline-gate2-rist-{name}-{}",
            std::process::id()
        ));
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

fn extract(scratch: &Scratch) -> (PathBuf, ExtractManifest) {
    let declaration = SourceDecl {
        encoding: "utf-8".to_string(),
        ..SourceDecl::default()
    };
    let request = ExtractRequest {
        project_id: "prj_r_ist".to_string(),
        profile: SourceProfile::Rave,
        declaration: declaration.clone(),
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
    };
    let outcome = extract_rave_package(&testdata().join("R_ist/source"), &declaration, &request)
        .expect("GATE 1 extracts R_ist");
    (outcome.directory.clone(), outcome.manifest.clone())
}

fn template_and_rulepack() -> (template::MappingTemplate, Rulepack) {
    let set = testdata().join("R_ist");
    let rulepack = Rulepack::load(&set.join("rulepack")).expect("the rulepack loads");
    let mut template =
        template::load(&set.join("template/r_ist_rave.json")).expect("the template loads");
    template.bind(&rulepack);
    (template, rulepack)
}

fn design() -> crucible_core::contract::StudyDesign {
    crucible_load::cde::read_cde_file(&testdata().join("V_ist/cde.json"))
        .expect("the V_ist design loads")
}

/// The 25 IST hospitals of V_ist and their zones (H-258).
fn site_zones() -> BTreeMap<String, String> {
    crucible_core::sites::read_site_table(&testdata().join("V_ist/sites.csv"))
        .expect("the site table of V_ist loads")
        .zones()
}

fn propose(directory: &Path, manifest: &ExtractManifest) -> BuildOutcome {
    let (template, rulepack) = template_and_rulepack();
    build::build(
        directory,
        manifest,
        &design(),
        &rulepack,
        Some(&template),
        &Semantics::default(),
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: PlanInputs {
                extract_hash: manifest.extract_hash.clone(),
                contract_hash: "b3:contract".to_string(),
                contract_full_hash: "b3:contract-full".to_string(),
                v_sample_hash: None,
                v_lookup_hash: None,
                rulepack_hash: "b3:rulepack".to_string(),
                config_hash: "b3:config".to_string(),
            },
            source_zone: "UTC".to_string(),
            dropped_sources: BTreeSet::new(),
            policies: BTreeMap::new(),
        },
    )
    .expect("GATE 2 proposes a plan")
}

fn report(outcome: &BuildOutcome) {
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
    for extension in &outcome.codelist_extensions {
        println!(
            "CODELIST_EXTENSION {}.{} -> {} ({}): {} cells",
            extension.dataset, extension.column, extension.field, extension.code, extension.cells
        );
    }
    println!("NEW ITEMS: {}", outcome.new_items.len());
    println!("UNDECIDED: {:?}", outcome.undecided);
}

#[test]
fn gate2_maps_every_column_of_r_ist_onto_v_ist() {
    let scratch = Scratch::new("propose");
    let (directory, manifest) = extract(&scratch);
    let outcome = propose(&directory, &manifest);
    report(&outcome);

    // Every item group is a pair onto its own form of V_ist.
    for form in FORMS {
        assert!(
            outcome
                .plan
                .pairs()
                .iter()
                .any(|(_, pair)| pair.pair == format!("{form}\u{2192}{form}")),
            "{form} has a pair onto the form {form}"
        );
    }
    // The design was made for this source: nothing waits for a decision, a
    // design change or a codelist extension, and no mapping is refused.
    assert!(outcome.undecided.is_empty(), "{:?}", outcome.undecided);
    assert!(outcome.new_items.is_empty(), "V_ist needs no new item");
    assert!(
        outcome.codelist_extensions.is_empty(),
        "every code of the data is in a V_ist codelist"
    );
    assert!(outcome.refusals.is_empty(), "no mapping is refused");

    // Every item column of every object is mapped exactly once; only the
    // structural key columns are not mapped.
    let mut mapped: BTreeMap<String, usize> = BTreeMap::new();
    for (_, pair) in outcome.plan.pairs() {
        for mapping in &pair.columns {
            assert_ne!(mapping.status, MappingStatus::Deferred);
            assert_ne!(mapping.status, MappingStatus::Proposed);
            for source in &mapping.source {
                *mapped.entry(source.clone()).or_default() += 1;
            }
        }
    }
    let key: BTreeSet<&str> = crucible_pipeline::source::rave::KEY_COLUMNS
        .iter()
        .copied()
        .collect();
    let mut items = 0usize;
    for object in &manifest.objects {
        for column in &object.columns {
            if key.contains(column.name.as_str()) {
                continue;
            }
            items += 1;
            let qualified = format!("{}.{}", object.name, column.name);
            let count = mapped
                .get(&column.name)
                .or_else(|| mapped.get(&qualified))
                .copied()
                .unwrap_or(0);
            assert_eq!(count, 1, "{} is mapped exactly once", column.name);
        }
    }
    assert_eq!(items, 111, "the 111 item columns of R_ist");
}

#[test]
fn gate2_compiles_and_the_dry_run_explains_every_cell() {
    let scratch = Scratch::new("dryrun");
    let (directory, manifest) = extract(&scratch);
    let outcome = propose(&directory, &manifest);
    report(&outcome);
    let (template, rulepack) = template_and_rulepack();
    let design = design();
    let semantics = Semantics::default();

    let contract = view::view_of(&design);
    let mut tables = Tables {
        enums: template.enums_with(&rulepack.enums),
        parents_in_b: BTreeMap::new(),
        v_lookup: BTreeMap::new(),
    };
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
        panic!(
            "the proposed plan compiles: {:?} {:?} {}",
            error.pair, error.mapping_id, error.detail
        )
    });

    let zones = site_zones();
    assert_eq!(zones.len(), 25, "the 25 IST hospitals of V_ist");
    let assign_dir = scratch.dir.join("run");
    let dry = dryrun::run(
        &directory,
        &manifest,
        &compiled,
        &contract,
        &rulepack,
        &tables,
        "UTC",
        Some(&zones),
        Some(&assign_dir),
    )
    .expect("the dry run walks the extract");

    println!(
        "rows = {} coverage_ppm = {} manual_review_count = {}",
        dry.rows, dry.coverage_ppm, dry.manual_review_count
    );
    let mut patterns: Vec<(&String, &u64)> = dry.patterns.iter().collect();
    patterns.sort_by(|a, b| b.1.cmp(a.1));
    for (key, count) in patterns.iter().take(40) {
        println!("PATTERN {key} = {count}");
    }
    // 759 patients, one row per form each: 6,831 rows.
    assert_eq!(dry.rows, 6_831, "the dry run walks every row of R_ist");
    assert_eq!(
        dry.coverage_ppm, 1_000_000,
        "every cell of R_ist has an outcome"
    );
    assert_eq!(
        dry.manual_review_count, 0,
        "real, monitored data mapped onto its own design needs no row decision"
    );
    for relative in &dry.artifacts {
        assert!(assign_dir.join(relative).exists(), "{relative} is on disk");
    }
}
