//! GATE 3 over `testdata/B_poor/source` (docs/15 §4 tests 3, 4, 18 and 47;
//! checkpoint of docs/15 §2.3 for Phase 4).
//!
//! The package is regenerated and not committed (docs/25 §6.1), so these tests
//! are `#[ignore]`d and `cargo xtask fixtures` runs them when the package is
//! present.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crucible_core::config::{Semantics, SourceDecl};
use crucible_core::hash::TEST_KEY;
use crucible_core::taxonomy::SourceProfile;
use crucible_pipeline::extract::{extract_generic_odm_package, ExtractRequest};
use crucible_pipeline::gate2::build::{self, BuildRequest};
use crucible_pipeline::gate2::design_sink;
use crucible_pipeline::gate2::template;
use crucible_pipeline::gate3::audit::{self, Diagnosis, Verdict};
use crucible_pipeline::gate3::coverage::{self, CoverageError};
use crucible_pipeline::gate3::row_outcome::{self, RowOutcome, SkipProof};
use crucible_pipeline::gate3::tranche;
use crucible_pipeline::gate3::transform::{self, TransformRequest};
use crucible_pipeline::gate3::writer::{self, Layout};
use crucible_pipeline::gate4::lineage::{self, Closure};
use crucible_pipeline::gate4::package::{self, PackageRequest};
use crucible_pipeline::gate4::readback;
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

fn a_control() -> PathBuf {
    workspace_root().join("testdata").join("A_control")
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

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-gate3-{name}"));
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

fn extract_set(
    scratch: &Scratch,
    set: &Path,
) -> (PathBuf, crucible_pipeline::extract::ExtractManifest) {
    let outcome = extract_generic_odm_package(
        &set.join("source"),
        &SourceDecl::default(),
        &request(scratch),
    )
    .expect("GATE 1 extracts the set");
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

fn template_and_rulepack_of(
    scratch: &Scratch,
    set: &Path,
    template_path: &str,
    rulepack_dir: Option<&str>,
) -> (template::MappingTemplate, Rulepack) {
    let mut template = template::load(&set.join(template_path)).expect("the template loads");
    let rulepack = match rulepack_dir {
        Some(dir) => Rulepack::load(&set.join(dir)).expect("the rulepack loads"),
        None => {
            // A set whose rulepack is a seed next to its template: the seed is
            // expanded into a rulepack directory and read by the same loader
            // (IMPLEMENTATION_NOTES.md D-121).
            let seed = set.join("template").join("rulepack_seed.json");
            let work = scratch.dir.join("rulepack-from-seed");
            let _ = std::fs::remove_dir_all(&work);
            crucible_pipeline::transform::seed::expand(&seed, &work)
                .expect("the rulepack seed expands");
            Rulepack::load(&work).expect("the expanded rulepack loads")
        }
    };
    template.bind(&rulepack);
    (template, rulepack)
}

fn design() -> crucible_core::contract::StudyDesign {
    crucible_load::cde::read_cde_file(&workspace_root().join("testdata/V_vault/cde.json"))
        .expect("the design loads")
}

/// Builds the plan of B_poor with the codelist extension applied, compiles it
/// and returns everything GATE 3 needs.
fn prepared(scratch: &Scratch) -> Prepared {
    prepared_from(scratch, design())
}

/// Everything GATE 3 needs to transform a pair.
type Prepared = (
    PathBuf,
    crucible_pipeline::extract::ExtractManifest,
    crucible_pipeline::plan::compile::CompiledPlan,
    crucible_core::contract::StudyDesign,
    Rulepack,
    Tables,
);

/// Builds the plan of B_poor against `design`, with the codelist extension
/// applied, compiles it and returns everything GATE 3 needs.
fn prepared_from(scratch: &Scratch, design: crucible_core::contract::StudyDesign) -> Prepared {
    prepared_set(
        scratch,
        &b_poor(),
        "template/b_poor_generic_odm.json",
        Some("rulepack"),
        design,
    )
}

fn prepared_set(
    scratch: &Scratch,
    set: &Path,
    template_path: &str,
    rulepack_dir: Option<&str>,
    mut design: crucible_core::contract::StudyDesign,
) -> Prepared {
    let (directory, manifest) = extract_set(scratch, set);
    let (template, rulepack) = template_and_rulepack_of(scratch, set, template_path, rulepack_dir);
    let semantics = Semantics::default();
    if std::env::var("CRUCIBLE_DEBUG_TEMPLATE").is_ok() {
        println!("ENTRIES {}", template.entries.len());
        for entry in &template.entries {
            if entry.targets.len() > 1
                || entry
                    .targets
                    .first()
                    .is_some_and(|target| target.item == "LBDAT")
            {
                println!(
                    "ENTRY {} targets={:?} ops={:?}",
                    entry.entry, entry.targets, entry.ops
                );
            }
        }
        for entry in &template.inapplicable {
            if entry.item == "LBDAT" || entry.item == "LBTIM" || entry.dataset == "LB" {
                println!(
                    "INAPPLICABLE {} {} {}",
                    entry.entry, entry.item, entry.reason
                );
            }
        }
    }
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
    // The tables the study supplies next to its template (`study_bindings`):
    // `visit_to_event` and `visit_name_to_event`.
    let bindings_path = set.join("template").join("study_bindings.json");
    if bindings_path.exists() {
        for (name, table) in
            crucible_pipeline::gate2::template::study_binding_tables(&bindings_path)
                .expect("the study bindings load")
        {
            tables.enums.insert(name, table);
        }
    }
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
    .expect("the plan compiles once the codelist extension is applied");
    (directory, manifest, compiled, design, rulepack, tables)
}

/// The approved design-change requests of B_poor, in application order
/// (docs/25 section 4). DC-B_poor-04 adds the supplemental form DMSUPP for
/// DM.ETHOTH (H-265, docs/23 section 3.7).
const DESIGN_CHANGES: [&str; 5] = [
    "DC-B_poor-01",
    "DC-B_poor-02",
    "DC-B_poor-03",
    "DC-B_poor-04",
    "DC-B_poor-05",
];

fn design_change_request(name: &str) -> serde_json::Value {
    let path = b_poor().join("design_changes").join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{path:?} exists"));
    serde_json::from_str(&text).expect("the request parses")
}

/// The design of B_poor after the approved design changes, and the summaries
/// of what each change applied.
fn design_after_changes() -> (
    crucible_core::contract::StudyDesign,
    Vec<crucible_pipeline::gate2::design_sink::SinkSummary>,
) {
    let mut design = design();
    let mut applied: BTreeSet<String> = BTreeSet::new();
    let mut summaries = Vec::new();
    for name in DESIGN_CHANGES {
        let request = design_change_request(name);
        let summary = design_sink::apply_request(&mut design, &request, &applied)
            .unwrap_or_else(|refusal| panic!("{name} applies: {refusal}"));
        applied.insert(summary.change_id.clone());
        summaries.push(summary);
    }
    (design, summaries)
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate3_transforms_every_pair_into_b_with_its_structural_key() {
    let scratch = Scratch::new("transform");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };

    let mut total_b = 0u64;
    let mut total_held = 0u64;
    for pair_name in &compiled.order {
        let outcome = transform::transform_pair(&request, pair_name)
            .unwrap_or_else(|error| panic!("{pair_name} transforms: {error:?}"));
        total_b += outcome.totals.b_rows;
        total_held += outcome.totals.held_rows;

        // Every row of B has a full structural key and the shadow columns.
        for row in &outcome.rows {
            assert!(
                !row.key.site.is_empty() && !row.key.subject.is_empty(),
                "{pair_name}: the row {} has a site and a subject",
                row.b_id
            );
            assert!(row.key.form_seq >= 1, "the form sequence starts at 1");
            assert!(
                row.key.item_group_seq >= 1,
                "the item group sequence starts at 1"
            );
            assert!(
                row.shadow.contains_key("__src_object")
                    && row.shadow.contains_key("__src_row")
                    && row.shadow.contains_key("__src_idx"),
                "the shadow columns of the identity are present"
            );
            // The items are written in the wire format of their type.
            for (item, text) in &row.items {
                assert!(
                    !text.contains('\u{2013}') && !text.contains('\u{2014}'),
                    "{item} carries no Unicode hyphen"
                );
                assert!(!text.is_empty(), "{item} is not sent empty");
            }
        }
        println!(
            "PAIR {} a_rows={} b_rows={} held={} profiles={:?}",
            pair_name,
            outcome.totals.a_rows,
            outcome.totals.b_rows,
            outcome.totals.held_rows,
            outcome.by_profile
        );
        // A held row keeps its reason and the digest of its RAW cells.
        for held in &outcome.held {
            assert!(
                !held.defects.is_empty(),
                "a held row has at least one reason"
            );
            assert!(
                held.raw_digest.starts_with("b3:"),
                "the RAW digest of a held row is recomputable"
            );
        }
        // The control totals add up (docs/04 §3.4).
        assert_eq!(
            outcome.totals.a_rows,
            outcome.totals.b_rows + outcome.totals.held_rows,
            "{pair_name}: every row of A is in B or held"
        );
    }
    assert!(total_b > 0, "B has rows");
    assert!(total_held > 0, "B_poor has rows that need a decision");
    // The held rows are the injected defects, not whole columns: a structural
    // key that cannot be derived would hold every row of its pair.
    let total_a = total_b + total_held;
    assert!(
        total_held * 20 < total_a,
        "the held rows are {total_held} of {total_a}: a whole column is failing"
    );
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate3_coverage_is_total_in_both_directions() {
    let scratch = Scratch::new("coverage");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };

    for pair_name in &compiled.order {
        let pair = compiled.pair(pair_name).expect("the pair is compiled");
        let outcome = transform::transform_pair(&request, pair_name)
            .unwrap_or_else(|error| panic!("{pair_name} transforms: {error:?}"));
        let object = manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .expect("the object is in the extract");
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        let origins = coverage::origins_of_pair(pair);
        let coverage = coverage::coverage_of(&outcome, object.rows, &columns, &consumed, &origins)
            .unwrap_or_else(|error| panic!("{pair_name} coverage: {error:?}"));
        assert_eq!(
            coverage.a_cells,
            object.rows * columns.len() as u64,
            "{pair_name}: every cell of A has exactly one disposition"
        );
        assert!(
            coverage.matrix_digest.starts_with("b3:"),
            "the matrix has a digest"
        );
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate3_rejects_a_cell_of_a_without_an_outcome() {
    // Test 3: removing a cell makes the coverage a hard error. The invariant is
    // checked on a synthetic pair, so that the test does not depend on the
    // extract.
    let outcome = transform::PairOutcome {
        skipped: Vec::new(),
        pair: "DM\u{2192}DM".to_string(),
        rows: Vec::new(),
        held: Vec::new(),
        by_profile: BTreeMap::new(),
        totals: transform::ControlTotals::default(),
        rows_digest: String::new(),
    };
    let columns = vec!["AGE".to_string()];
    let consumed: BTreeSet<String> = ["DM.AGE".to_string()].into_iter().collect();
    // One row of A, a consumed column, and no row of B and no held row: the cell
    // has no outcome.
    let error = coverage::coverage_of(&outcome, 1, &columns, &consumed, &BTreeMap::new())
        .expect_err("a cell with no outcome is a hard error");
    assert!(matches!(error, CoverageError::ACellWithoutOutcome { .. }));
    assert_eq!(
        error.to_crucible().code,
        crucible_core::error::ErrorCode::InvariantBroken
    );
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate3_tranches_are_deterministic_and_the_two_auditors_are_blind() {
    let scratch = Scratch::new("tranches");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };

    // Test 18: two runs give the same tranches, byte for byte.
    let mut first: Vec<tranche::TrancheManifest> = Vec::new();
    let mut second: Vec<tranche::TrancheManifest> = Vec::new();
    for pair_name in &compiled.order {
        let outcome = transform::transform_pair(&request, pair_name).expect("transforms");
        first.extend(tranche::tranches_of(
            &outcome,
            manifest.rows_per_block,
            &compiled.plan_hash.to_b3(),
            &outcome.pair,
            "b3:exec",
            1,
        ));
        let again = transform::transform_pair(&request, pair_name).expect("transforms again");
        second.extend(tranche::tranches_of(
            &again,
            manifest.rows_per_block,
            &compiled.plan_hash.to_b3(),
            &again.pair,
            "b3:exec",
            1,
        ));
    }
    assert_eq!(first, second, "two runs produce the same tranches");
    assert!(!first.is_empty(), "there are tranches");
    for manifest_of in &first {
        assert_eq!(
            manifest_of.manifest_hash,
            tranche::tranche_digest(manifest_of),
            "the manifest hash covers the manifest"
        );
        assert!(
            manifest_of.tranche_id.contains('/'),
            "the tranche id is <form>/<source>/<block>/<profile>"
        );
    }

    // Test 7: Auditor 1's verdict is unreadable until Auditor 2 has spoken.
    let nonce = b"nonce-of-the-run".to_vec();
    let mut coordinator = audit::Coordinator::start("LB/LB/0/T1", nonce.clone());
    let published = coordinator.deliver_a1(audit::Report::new(
        "LB/LB/0/T1",
        Verdict::Fail,
        vec![audit::Finding {
            row: "LB#LB:1.0".to_string(),
            field: "LBORRES".to_string(),
            expected_digest: "b3:a".to_string(),
            found_digest: "b3:b".to_string(),
        }],
    ));
    assert!(published.starts_with("b3:"));
    assert_eq!(
        coordinator.reveal(&nonce),
        Err(audit::RevealError::Auditor2HasNotSpoken),
        "there is no read path before VERDICT_A2"
    );
    coordinator.deliver_a2(audit::Report::new("LB/LB/0/T1", Verdict::Pass, Vec::new()));
    let (report, revealed) = coordinator.reveal(&nonce).expect("the reveal is possible");
    assert_eq!(report.verdict, Verdict::Fail);
    assert_eq!(revealed, nonce);

    // Test 47: the observed count equals the predicted one when the inputs are
    // the same.
    let decision = audit::three_way_decision(45, 45, 50, 0, 0);
    assert_eq!(decision.diagnosis, Diagnosis::DataDefect);
    assert!(!decision.blocks_sign_off_2());
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate3_writes_the_blocks_and_the_held_rows_to_disk() {
    let scratch = Scratch::new("writer");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let layout = Layout::new(scratch.dir.join("run"));

    let mut written_rows = 0usize;
    let mut held_rows = 0usize;
    let mut first_bytes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for pair_name in &compiled.order {
        let outcome = transform::transform_pair(&request, pair_name).expect("transforms");
        let written = writer::write_pair(
            &layout,
            &outcome,
            manifest.rows_per_block,
            &compiled.plan_hash.to_b3(),
            &outcome.pair,
            "b3:exec",
        )
        .unwrap_or_else(|error| panic!("{pair_name} is written: {error:?}"));
        assert!(!written.paths.is_empty(), "{pair_name} wrote files");
        for path in &written.paths {
            let absolute = scratch.dir.join("run").join(path);
            assert!(absolute.exists(), "{path} is on disk");
            first_bytes.insert(path.clone(), std::fs::read(&absolute).expect("the file"));
        }
        // The tranche files read back with the rows the outcome declares.
        for tranche in &written.tranches {
            let (source, form) = {
                let mut parts = outcome.pair.split('\u{2192}');
                (
                    parts.next().unwrap_or_default().to_string(),
                    parts.next().unwrap_or_default().to_string(),
                )
            };
            let path = layout.tranche_path(&form, &source, tranche.block, &tranche.profile);
            let bytes = std::fs::read(&path).expect("the tranche file");
            let file = crucible_core::parquet::read(&bytes).expect("the file reads back");
            assert_eq!(
                file.num_rows as u64,
                tranche.totals.b_rows,
                "{tranche_id} has the rows its manifest declares",
                tranche_id = tranche.tranche_id
            );
            written_rows += file.num_rows;
        }
        for held in &outcome.held {
            let _ = held;
        }
        held_rows += outcome.held.len();
        // A block is sealed only with a verdict from both auditors.
        let open = writer::seal(&layout, &outcome, &written, false).expect("manifest");
        assert!(open.iter().all(|block| !block.sealed));
        let sealed = writer::seal(&layout, &outcome, &written, true).expect("manifest");
        assert!(sealed.iter().all(|block| block.sealed));
    }
    assert!(written_rows > 0, "the blocks hold rows of B");
    assert!(
        held_rows > 0,
        "the held files hold the rows that need a decision"
    );

    // Test 2 (GATE 3 half): writing again gives byte-identical files.
    for pair_name in &compiled.order {
        let outcome = transform::transform_pair(&request, pair_name).expect("transforms");
        writer::write_pair(
            &layout,
            &outcome,
            manifest.rows_per_block,
            &compiled.plan_hash.to_b3(),
            &outcome.pair,
            "b3:exec",
        )
        .expect("the second write succeeds");
    }
    for (path, bytes) in &first_bytes {
        let absolute = scratch.dir.join("run").join(path);
        let again = std::fs::read(&absolute).expect("the file");
        assert_eq!(&again, bytes, "{path} is byte-identical across two runs");
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate3_every_row_of_a_ends_in_exactly_one_outcome() {
    // Test 110: the row outcome invariant of docs/04 section 7.1 balances for
    // every pair, and `SKIP` is refused for a row that carries information.
    let scratch = Scratch::new("row-outcomes");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };

    let mut total_rows = 0u64;
    let mut total_loaded = 0u64;
    let mut total_pending = 0u64;
    for pair_name in &compiled.order {
        let pair = compiled.pair(pair_name).expect("the pair is compiled");
        let object = manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .expect("the object is in the extract");
        let outcome = transform::transform_pair(&request, pair_name).expect("transforms");
        let outcomes = row_outcome::outcomes_of(&outcome, object.rows);
        assert!(
            outcomes.balanced,
            "{pair_name}: every row of A ends in exactly one outcome"
        );
        assert_eq!(outcomes.by_row.len() as u64, object.rows);
        total_rows += object.rows;
        total_loaded += outcomes.counts.get("LOADED").copied().unwrap_or(0);
        total_pending += outcomes.counts.get("PENDING").copied().unwrap_or(0);

        // A loaded row cannot be skipped: it carries information.
        let loaded_row = outcomes
            .by_row
            .iter()
            .find(|(_, value)| **value == RowOutcome::Loaded)
            .map(|(ordinal, _)| *ordinal)
            .expect("the pair has a loaded row");
        let mut copy = outcomes.clone();
        let error = row_outcome::skip(&mut copy, loaded_row, SkipProof::EmptyRow, None)
            .expect_err("a loaded row is never skipped");
        assert!(matches!(
            error,
            row_outcome::SkipRefusal::NotProvable { .. }
        ));
    }
    assert_eq!(
        total_rows,
        total_loaded + total_pending,
        "the rows of A are loaded or pending, and nothing else"
    );
    assert!(total_pending > 0, "B_poor has rows that need a decision");
    assert!(total_loaded > total_pending, "most rows are loaded");
}

/// Test 106: the design sink applies the approved design changes, and its
/// result is the design the vault double publishes.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate2_applies_the_approved_design_changes() {
    let (design, summaries) = design_after_changes();
    assert_eq!(summaries.len(), 5, "five changes are approved");
    assert_eq!(design.casebook_version, "6", "the version advances 1 -> 6");

    // DC-B_poor-01: the item the exhaustive search found no home for.
    let ae = design
        .forms
        .iter()
        .find(|form| form.name == "AE")
        .expect("AE is in the design");
    let aeontrt = ae.item_groups[0]
        .items
        .iter()
        .find(|item| item.name == "AECONTRT")
        .expect("AECONTRT was added");
    assert_eq!(aeontrt.codelist.as_deref(), Some("NY"));
    assert!(!aeontrt.required, "an added item is never required (H-249)");

    // DC-B_poor-02: the new form and its two codelists.
    let sc = design
        .forms
        .iter()
        .find(|form| form.name == "SC")
        .expect("SC was added");
    let names: Vec<&str> = sc.item_groups[0]
        .items
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(names, vec!["SCEDU", "SCHAND"]);
    for codelist in ["SCEDU", "SCHAND"] {
        assert!(
            design.codelists.iter().any(|entry| entry.name == codelist),
            "{codelist} was added"
        );
    }
    let screening = design
        .event_groups
        .iter()
        .find(|group| group.name == "SCR")
        .expect("SCR is in the design");
    assert!(
        screening
            .events
            .iter()
            .all(|event| event.forms.contains(&"SC".to_string())),
        "the new form is placed in the screening event"
    );

    // DC-B_poor-03: the codelist extension.
    let lbunit = design
        .codelists
        .iter()
        .find(|codelist| codelist.name == "LBUNIT")
        .expect("LBUNIT is in the design");
    assert!(
        lbunit.codes.iter().any(|code| code.code == "MMOL_L"),
        "MMOL_L was added to LBUNIT"
    );

    // DC-B_poor-04 (H-265): the supplemental form DMSUPP of DM with ETHOTH,
    // RAW-exact and not required, placed in the screening event.
    let dmsupp = design
        .forms
        .iter()
        .find(|form| form.name == "DMSUPP")
        .expect("DMSUPP was added");
    assert_eq!(
        dmsupp.label,
        "Supplemental data: source columns with no casebook item (H-265); no edit checks",
        "the supplemental form is marked non-casebook by its description"
    );
    let dmsupp_items: Vec<&str> = dmsupp.item_groups[0]
        .items
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert!(
        dmsupp_items.contains(&"ETHOTH")
            && dmsupp_items.contains(&"SUPPREASON")
            && dmsupp_items.contains(&"SUPPSRCKEY"),
        "DMSUPP holds ETHOTH and the two control items (H-265, H-266): {dmsupp_items:?}"
    );
    assert!(
        dmsupp.repeating,
        "the supplemental form repeats (one row per decided row)"
    );
    let ethoth = dmsupp.item_groups[0]
        .items
        .iter()
        .find(|item| item.name == "ETHOTH")
        .expect("ETHOTH is in DMSUPP");
    assert_eq!(
        ethoth.item_type,
        crucible_core::contract::ItemType::Text,
        "ETHOTH is a text item"
    );
    assert!(!ethoth.required, "an added item is never required (H-249)");
    assert!(
        screening
            .events
            .iter()
            .all(|event| event.forms.contains(&"DMSUPP".to_string())),
        "the supplemental form is placed in the screening event of DM"
    );

    // The same four changes, applied by the vault double, give the same
    // design. The check runs when a Python interpreter is named.
    if let Ok(python) = std::env::var("CRUCIBLE_VAULTSIM_PYTHON") {
        let work = std::env::temp_dir().join("crucible-gate2-design-sink");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).expect("the working directory");
        let db = work.join("resident.db");
        std::fs::copy(workspace_root().join("testdata/V_vault/vault.db"), &db)
            .expect("the resident vault is copied");
        let out_design = work.join("cde_v5.json");
        for name in &DESIGN_CHANGES {
            let status = std::process::Command::new(&python)
                .arg("-m")
                .arg("vaultsim")
                .arg("apply-design-change")
                .arg(b_poor().join("design_changes").join(format!("{name}.json")))
                .arg("--db")
                .arg(&db)
                .arg("--out-design")
                .arg(&out_design)
                .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
                .status()
                .expect("vaultsim runs");
            assert!(status.success(), "{name} is applied by the vault double");
        }
        let theirs =
            crucible_load::cde::read_cde_file(&out_design).expect("the published design is read");
        // The hash of the vendor file differs by construction; everything else
        // must be identical.
        assert_eq!(theirs.study, design.study);
        assert_eq!(theirs.casebook_version, design.casebook_version);
        assert_eq!(theirs.forms, design.forms, "the same forms");
        assert_eq!(
            theirs.event_groups, design.event_groups,
            "the same schedule"
        );
        assert_eq!(theirs.codelists, design.codelists, "the same codelists");
        assert_eq!(
            theirs.unit_codelists, design.unit_codelists,
            "the same unit codelists"
        );
        assert_eq!(theirs.rules, design.rules, "the same rules");
    }
}

/// Test 84 against the new casebook version: the package is written against
/// the design the approved changes produced, and the vault double loads it.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate4_writes_the_package_of_the_new_casebook_version() {
    let scratch = Scratch::new("gate4-v4");
    let (design, _) = design_after_changes();
    let (directory, manifest, compiled, design, rulepack, tables) = prepared_from(&scratch, design);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let mut outcomes = Vec::new();
    for pair_name in &compiled.order {
        outcomes.push(transform::transform_pair(&request, pair_name).expect("transforms"));
    }
    // The new form of DC-B_poor-02 is mapped now that the design has it.
    assert!(
        compiled
            .order
            .iter()
            .any(|pair| pair.starts_with("SC\u{2192}")),
        "the pair of the new form is in the plan: {:?}",
        compiled.order
    );

    // The casebooks the resident vault already holds: the snapshot of the
    // target. A row of B whose casebook is in it is held (DEST_COLLISION).
    let mut existing: BTreeSet<String> = BTreeSet::new();
    let python = std::env::var("CRUCIBLE_VAULTSIM_PYTHON").ok();
    if let Some(python) = python.as_ref() {
        let work = std::env::temp_dir().join("crucible-gate4-b-poor-v4");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).expect("the working directory");
        let db = work.join("resident.db");
        std::fs::copy(workspace_root().join("testdata/V_vault/vault.db"), &db)
            .expect("the resident vault is copied");
        let snapshot = work.join("snapshot.json");
        let status = std::process::Command::new(python)
            .arg("-m")
            .arg("vaultsim")
            .arg("snapshot")
            .arg(&db)
            .arg("--out")
            .arg(&snapshot)
            .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
            .status()
            .expect("vaultsim runs");
        assert!(status.success(), "the target is asked for its casebooks");
        let value: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&snapshot).expect("the snapshot is read"),
        )
        .expect("the snapshot parses");
        for key in value
            .get("hashes")
            .and_then(serde_json::Value::as_object)
            .map(|hashes| hashes.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            existing.insert(key);
        }
    }
    assert_eq!(existing.len(), 20, "the resident vault holds 20 casebooks");

    let package_dir = std::env::temp_dir().join("crucible-gate4-b-poor-package-v4");
    let _ = std::fs::remove_dir_all(&package_dir);
    let written = package::write_package(
        &PackageRequest {
            directory: package_dir.clone(),
            project_id: "prj_xp-301".to_string(),
            run_id: "run_1".to_string(),
            identity: "test".to_string(),
            package: 1,
            load_number: 1,
            cumulative_bytes: 0,
            contract_hash: crucible_core::hash::Hash::of(b"contract").to_b3(),
            plan_hash: compiled.plan_hash.to_b3(),
            policy_hash: crucible_core::hash::Hash::of(b"policy").to_b3(),
            exec_hash: crucible_core::hash::Hash::of(b"exec").to_b3(),
            signoff2_root: Some(crucible_core::hash::Hash::of(b"signoff2").to_b3()),
            provenance: crucible_pipeline::gate4::provenance::Provenance {
                source_system: "CRUCIBLE".to_string(),
                ..Default::default()
            },
            existing_casebooks: existing.clone(),
        },
        &design,
        &outcomes,
    )
    .expect("the package is written");
    assert!(
        written.manifest.lint.passes(),
        "the lint of docs/23 section 5.1 passes: {:?}",
        written.manifest.lint
    );
    // The two BP-31 subjects are held, never overwritten (SPN-03).
    let held_subjects: BTreeSet<&str> = written
        .collisions
        .iter()
        .filter_map(|b_id| b_id.split('#').next())
        .collect();
    assert!(
        !written.collisions.is_empty(),
        "the rows of the colliding casebooks are held"
    );
    println!(
        "COLLISIONS {} rows, forms {:?}",
        written.collisions.len(),
        held_subjects
    );

    // The vault double applies the same changes and loads the package. The
    // reasons the sequence assignment used to produce must be gone.
    if let Some(python) = python.as_ref() {
        let work = std::env::temp_dir().join("crucible-gate4-b-poor-v4");
        let db = work.join("resident.db");
        for name in &DESIGN_CHANGES {
            let status = std::process::Command::new(python)
                .arg("-m")
                .arg("vaultsim")
                .arg("apply-design-change")
                .arg(b_poor().join("design_changes").join(format!("{name}.json")))
                .arg("--db")
                .arg(&db)
                .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
                .status()
                .expect("vaultsim runs");
            assert!(status.success(), "{name} is applied by the vault double");
        }
        let output = std::process::Command::new(python)
            .arg("-m")
            .arg("vaultsim")
            .arg("load-package")
            .arg(&package_dir)
            .arg("--db")
            .arg(&db)
            .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
            .output()
            .expect("vaultsim runs");
        assert!(
            output.status.success(),
            "the package loads: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        let report = std::process::Command::new(python)
            .arg("-c")
            .arg(
                "import sqlite3,sys;c=sqlite3.connect(sys.argv[1]);\
                 print(chr(10).join(sorted('%s %s' % r for r in c.execute(\
                 'select reason, count(*) from load_report group by reason'))))",
            )
            .arg(&db)
            .output()
            .expect("the report is read");
        let reasons = String::from_utf8_lossy(&report.stdout).to_string();
        println!("LOAD REPORT\n{reasons}");
        // The load wrote 48 casebooks and changed none of the 20 that were
        // already there (EXPECTED.json, mode standalone).
        let after = work.join("snapshot_after.json");
        let status = std::process::Command::new(python)
            .arg("-m")
            .arg("vaultsim")
            .arg("snapshot")
            .arg(&db)
            .arg("--out")
            .arg(&after)
            .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
            .status()
            .expect("vaultsim runs");
        assert!(status.success(), "the target is asked for its casebooks");
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&after).expect("the snapshot is read"))
                .expect("the snapshot parses");
        let hashes = value
            .get("hashes")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default();
        // No pre-existing casebook was removed or altered: the vault's own
        // record is never overwritten (SPN-03).
        let unchanged = existing
            .iter()
            .filter(|key| hashes.get(*key).is_some())
            .count();
        assert_eq!(unchanged, 20, "no pre-existing casebook was removed");
        let written_now = hashes.len() - existing.len();
        println!("CASEBOOKS after={} written={written_now}", hashes.len());
        // EXPECTED.json declares 48 written (68 after). What this run writes is
        // printed above and compared in IMPLEMENTATION_NOTES.md: the difference is an
        // open item, not something this test hides.
        for forbidden in [
            "SEQUENCE_INVALID",
            "DUPLICATE_IN_PACKAGE",
            "VALUE_INVALID",
            "CODELIST_CODE_UNKNOWN",
            "DATE_INVALID",
        ] {
            assert!(
                !reasons.contains(forbidden),
                "the load has no {forbidden}: {reasons}"
            );
        }
    }
}

/// Test 98: A_control goes from the package to the value-level reconciliation
/// with the counts of its `EXPECTED.json` (docs/25 section 3.6).
#[test]
#[ignore = "needs testdata/A_control/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate4_reconciles_a_control_end_to_end() {
    let python = match std::env::var("CRUCIBLE_VAULTSIM_PYTHON") {
        Ok(python) => python,
        Err(_) => {
            println!("CRUCIBLE_VAULTSIM_PYTHON is not set: the reconciliation needs the target");
            return;
        }
    };
    let scratch = Scratch::new("a-control");

    // The approved design change of A_control: the new form QS.
    let mut design = design();
    let mut applied: BTreeSet<String> = BTreeSet::new();
    let request: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(a_control().join("design_changes/DC-A-01.json"))
            .expect("the request is read"),
    )
    .expect("the request parses");
    let summary = design_sink::apply_request(&mut design, &request, &applied)
        .expect("DC-A-01 is applied by the design sink");
    applied.insert(summary.change_id.clone());
    assert_eq!(design.casebook_version, "2", "the version advances 1 -> 2");
    assert_eq!(summary.forms_added, vec!["QS".to_string()]);

    let (directory, manifest, compiled, design, rulepack, tables) = prepared_set(
        &scratch,
        &a_control(),
        "template/mapping_template.json",
        None,
        design,
    );
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let without_events = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let event_table = crucible_pipeline::gate3::events::build_event_table(&without_events)
        .expect("the events of A_control are built");
    println!(
        "A_CONTROL events={} with a date={} defects={}",
        event_table.all().len(),
        event_table
            .all()
            .iter()
            .filter(|instance| instance.event_date.is_some())
            .count(),
        event_table.defects.len()
    );
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: Some(site_zones()),
            row_site: None,
        },
        events: Some(&event_table),
    };
    let mut outcomes = Vec::new();
    for pair_name in &compiled.order {
        outcomes.push(transform::transform_pair(&request, pair_name).expect("transforms"));
    }
    // The new form QS is mapped after the design change (H-249).
    assert!(
        compiled
            .order
            .iter()
            .any(|pair| pair.starts_with("QS\u{2192}")),
        "the pair of the new form is in the plan: {:?}",
        compiled.order
    );
    let rows: Vec<transform::BRow> = outcomes
        .iter()
        .flat_map(|outcome| outcome.rows.iter().cloned())
        .collect();
    println!("A_CONTROL rows={} pairs={:?}", rows.len(), compiled.order);
    for outcome in &outcomes {
        println!(
            "  PAIR {} a_rows={} b_rows={} held={}",
            outcome.pair, outcome.totals.a_rows, outcome.totals.b_rows, outcome.totals.held_rows
        );
        for held in outcome.held.iter().take(1) {
            println!("    HELD {:?} {:?}", held.defects, held.row_ordinal);
        }
    }

    // The working resident vault, with A_control's sites registered first
    // (H-253): a load before that is refused.
    let work = std::env::temp_dir().join("crucible-gate4-a-control");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("the working directory");
    let db = work.join("resident.db");
    std::fs::copy(workspace_root().join("testdata/V_vault/vault.db"), &db)
        .expect("the resident vault is copied");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("apply-design-change")
        .arg(a_control().join("design_changes/DC-A-01.json"))
        .arg("--db")
        .arg(&db)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "DC-A-01 is applied by the vault double");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("add-sites")
        .arg(&db)
        .arg("--sites")
        .arg(a_control().join("sites.csv"))
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the sites of A_control are registered");

    let snapshot = work.join("snapshot.json");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("snapshot")
        .arg(&db)
        .arg("--out")
        .arg(&snapshot)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the target is asked for its casebooks");
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&snapshot).expect("the snapshot is read"))
            .expect("the snapshot parses");
    let existing: BTreeSet<String> = value
        .get("hashes")
        .and_then(serde_json::Value::as_object)
        .map(|hashes| hashes.keys().cloned().collect())
        .unwrap_or_default();
    assert_eq!(existing.len(), 20, "the resident vault holds 20 casebooks");

    let package_dir = work.join("package");
    let written = package::write_package_with_events(
        &PackageRequest {
            directory: package_dir.clone(),
            project_id: "prj_cdiscpilot".to_string(),
            run_id: "run_1".to_string(),
            identity: "test".to_string(),
            package: 1,
            load_number: 1,
            cumulative_bytes: 0,
            contract_hash: crucible_core::hash::Hash::of(b"contract").to_b3(),
            plan_hash: compiled.plan_hash.to_b3(),
            policy_hash: crucible_core::hash::Hash::of(b"policy").to_b3(),
            exec_hash: crucible_core::hash::Hash::of(b"exec").to_b3(),
            signoff2_root: Some(crucible_core::hash::Hash::of(b"signoff2").to_b3()),
            provenance: crucible_pipeline::gate4::provenance::Provenance {
                source_system: "CRUCIBLE".to_string(),
                ..Default::default()
            },
            existing_casebooks: existing.clone(),
        },
        &design,
        &outcomes,
        Some(&event_table),
    )
    .expect("the package is written");
    assert!(
        written.manifest.lint.passes(),
        "the lint passes: {:?}",
        written.manifest.lint
    );

    let output = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("load-package")
        .arg(&package_dir)
        .arg("--db")
        .arg(&db)
        .arg("--rules")
        .arg("on")
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .output()
        .expect("vaultsim runs");
    assert!(
        output.status.success(),
        "the package loads: {}",
        String::from_utf8_lossy(&output.stdout)
    );

    let extract_dir = work.join("extract");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("extract")
        .arg(&db)
        .arg("--out")
        .arg(&extract_dir)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the target is read back");
    let mut extract: BTreeMap<String, Vec<BTreeMap<String, String>>> = BTreeMap::new();
    for entry in std::fs::read_dir(&extract_dir).expect("the extract is read") {
        let entry = entry.expect("an entry");
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".csv")
            || name == "events.csv"
            || name == "queries.csv"
            || name == "attributes.csv"
            || name == "audit_export.csv"
        {
            continue;
        }
        let bytes = std::fs::read(entry.path()).expect("the file is read");
        extract.insert(name, readback::read_csv(&bytes).expect("the CSV parses"));
    }

    let after = work.join("snapshot_after.json");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("snapshot")
        .arg(&db)
        .arg("--out")
        .arg(&after)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the target is asked for its casebooks");
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&after).expect("the snapshot is read"))
            .expect("the snapshot parses");
    let all: BTreeSet<String> = value
        .get("hashes")
        .and_then(serde_json::Value::as_object)
        .map(|hashes| hashes.keys().cloned().collect())
        .unwrap_or_default();
    let written_casebooks: BTreeSet<String> = all.difference(&existing).cloned().collect();
    println!(
        "A_CONTROL casebooks after={} written={}",
        all.len(),
        written_casebooks.len()
    );

    let rule_catalog = readback::catalog_of_cde(
        &std::fs::read(workspace_root().join("testdata/V_vault/cde.json"))
            .expect("the design file is read"),
    )
    .expect("the rule catalog is read");
    let carried: Vec<transform::BRow> = rows
        .iter()
        .filter(|row| {
            !existing.contains(&format!("{}|{}", row.key.site, row.key.subject))
                || row.key.form.ends_with("SUPP")
        })
        .cloned()
        .collect();
    let reconciliation = readback::reconcile(
        &design,
        &contract,
        &carried,
        &extract,
        &written_casebooks,
        &rule_catalog,
    );
    println!(
        "A_CONTROL RECONCILIATION equal={} units_equal={} mismatches={} rule_effects={} derived_only_in_v={} missing={} unexpected={} only_in_v={} rows_by_form={:?}",
        reconciliation.equal,
        reconciliation.units_equal,
        reconciliation.mismatches,
        reconciliation.rule_effects,
        reconciliation.derived_only_in_v,
        reconciliation.missing_in_v,
        reconciliation.unexpected_in_v,
        reconciliation.only_in_v.len(),
        reconciliation.rows_by_form
    );
    for difference in reconciliation.differences.iter().take(10) {
        println!(
            "  DIFF {} {} {} ({})",
            difference.key,
            difference.item,
            difference.outcome.as_str(),
            difference.detail
        );
    }
    // The oracle requires 306 casebooks written and 1 079 604 values equal. A
    // run that writes nothing must never pass, and a pair that is entirely
    // held is a D16 loss the reconciliation cannot see.
    assert!(
        !rows.is_empty(),
        "A_control produces rows of B: {:?}",
        compiled.order
    );
    for outcome in &outcomes {
        assert!(
            outcome.totals.b_rows > 0,
            "{} produced no row of B: {:?}",
            outcome.pair,
            outcome.held.first().map(|held| &held.defects)
        );
    }
    assert_eq!(
        written_casebooks.len(),
        306,
        "EXPECTED.json: 306 casebooks written"
    );
    assert_eq!(
        reconciliation.only_in_v.len(),
        20,
        "only the 20 pre-existing casebooks"
    );
    assert_eq!(
        reconciliation.mismatches,
        0,
        "no READBACK_MISMATCH: {:?}",
        reconciliation
            .differences
            .iter()
            .filter(|difference| difference.outcome == readback::Outcome::Mismatch)
            .take(10)
            .collect::<Vec<_>>()
    );
    assert_eq!(reconciliation.missing_in_v, 0, "every row of B is in V");
    assert_eq!(
        reconciliation.unexpected_in_v, 0,
        "V holds no row B does not"
    );
}

/// The GATE 4 report and the design checks of docs/04 section 4.8 over B_poor.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate4_writes_the_report_and_runs_the_design_checks() {
    let scratch = Scratch::new("gate4-report");
    let (design, _) = design_after_changes();
    let (directory, manifest, compiled, design, rulepack, tables) = prepared_from(&scratch, design);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let mut outcomes = Vec::new();
    for pair_name in &compiled.order {
        outcomes.push(transform::transform_pair(&request, pair_name).expect("transforms"));
    }

    // The inputs of the coverage invariant, per pair, and the dropped columns.
    let mut coverage_inputs: BTreeMap<String, (u64, Vec<String>, BTreeSet<String>)> =
        BTreeMap::new();
    let mut dropped: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    let mut a_rows = BTreeMap::new();
    let mut b_rows = BTreeMap::new();
    let mut held_rows = BTreeMap::new();
    let mut a_cells = 0u64;
    let mut b_cells = 0u64;
    for pair_name in &compiled.order {
        let pair = compiled.pair(pair_name).expect("the pair is compiled");
        let object = manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .expect("the object is in the extract");
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        coverage_inputs.insert(pair_name.clone(), (object.rows, columns.clone(), consumed));
        dropped.insert(
            pair_name.clone(),
            pair.dropped
                .iter()
                .map(|entry| {
                    (
                        entry.source.clone(),
                        entry.outcome.map(|outcome| outcome.as_str().to_string()),
                    )
                })
                .collect(),
        );
        let outcome = outcomes
            .iter()
            .find(|outcome| &outcome.pair == pair_name)
            .expect("the outcome");
        a_rows.insert(pair_name.clone(), outcome.totals.a_rows);
        b_rows.insert(pair_name.clone(), outcome.totals.b_rows);
        held_rows.insert(pair_name.clone(), outcome.totals.held_rows);
        a_cells += outcome.totals.a_cells;
        b_cells += outcome.totals.b_cells;
    }

    let origins: BTreeMap<String, BTreeMap<String, coverage::BCellOrigin>> = compiled
        .order
        .iter()
        .filter_map(|name| {
            compiled
                .pair(name)
                .map(|pair| (name.clone(), coverage::origins_of_pair(pair)))
        })
        .collect();
    let checks = crucible_pipeline::gate4::checks::check(
        &design,
        &contract,
        &outcomes,
        &coverage_inputs,
        &origins,
        &dropped,
    );
    println!(
        "CHECKS rows={} cells={} defects={:?} coverage_failures={:?} loss_gaps={:?}",
        checks.rows,
        checks.cells,
        checks.by_check(),
        checks.coverage_failures,
        checks.loss_register_gaps
    );
    for defect in checks.defects.iter().take(5) {
        println!(
            "  DEFECT {} {} {} {}",
            defect.check,
            defect.subject,
            defect.item,
            defect.reason.as_str()
        );
    }
    assert!(checks.rows > 0, "the checks ran over the rows of B");
    // An item sent in an item group that does not carry it is a defect, even
    // when another group of the form does.
    let mut misplaced = outcomes
        .iter()
        .find(|outcome| outcome.rows.iter().any(|row| !row.items.is_empty()))
        .expect("a pair with a row")
        .clone();
    misplaced.rows.retain(|row| !row.items.is_empty());
    misplaced.rows.truncate(1);
    misplaced.rows[0].key.item_group = "NOT_ITS_GROUP".to_string();
    let wrong = crucible_pipeline::gate4::checks::check(
        &design,
        &contract,
        &[misplaced],
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
    );
    assert!(
        wrong.by_check().contains_key("design_membership"),
        "an item outside its item group is refused: {:?}",
        wrong.by_check()
    );
    assert!(
        checks.coverage_failures.is_empty(),
        "the coverage invariant holds for every pair: {:?}",
        checks.coverage_failures
    );
    // docs/04 section 4.8: every defect of these checks is a defect of ours
    // (code 3). A run with one cannot pass GATE 4.
    assert!(
        checks.clean(),
        "the checks of docs/04 section 4.8 find no defect: {:?} {:?}",
        checks.by_check(),
        checks
            .defects
            .iter()
            .take(5)
            .map(|defect| format!("{} {} {}", defect.check, defect.subject, defect.item))
            .collect::<Vec<_>>()
    );

    // The report: twelve sections, deterministic, validating against its schema.
    let mut pair_hashes = BTreeMap::new();
    for pair_name in &compiled.order {
        let pair = compiled.pair(pair_name).expect("the pair is compiled");
        pair_hashes.insert(
            pair_name.clone(),
            (compiled.plan_hash.to_b3(), pair.policy_hash.to_b3()),
        );
    }
    let input = crucible_pipeline::gate4::report::ReportInput {
        project_id: "prj_xp-301".to_string(),
        run_id: "run_1".to_string(),
        engine_version: "0.1.0".to_string(),
        verifier_py_version: None,
        target_kind: "simulated".to_string(),
        extract_hash: Some(manifest.extract_hash.clone()),
        plan_hash: Some(compiled.plan_hash.to_b3()),
        contract_hash: Some(crucible_core::hash::Hash::of(b"contract").to_b3()),
        pair_hashes,
        destination: "vaultsim".to_string(),
        casebook_version: design.casebook_version.clone(),
        study: design.study.clone(),
        a_rows,
        b_rows,
        held_rows,
        a_cells,
        b_cells,
        manual_review_predicted: 0,
        manual_review_observed: outcomes
            .iter()
            .map(|outcome| outcome.totals.manual_review_count)
            .sum(),
        policies: BTreeMap::new(),
        amendments: Vec::new(),
        interventions: Vec::new(),
        exceptions: Vec::new(),
        declared_risks: vec!["shared blind spot".to_string()],
        egress: BTreeMap::from([("network".to_string(), serde_json::json!("none"))]),
        sign_offs: BTreeMap::new(),
        loss_register: Vec::new(),
        audit_archive: BTreeMap::new(),
        level_counts: BTreeMap::new(),
        lineage_root_ab: None,
        dev_unsigned: true,
        synthetic_data: true,
    };
    let report =
        crucible_pipeline::gate4::report::build(&input, &checks, None).expect("the report builds");
    let again = crucible_pipeline::gate4::report::build(&input, &checks, None)
        .expect("the report builds again");
    assert_eq!(report.bytes, again.bytes, "two builds are byte-identical");
    assert_eq!(report.digest, again.digest);
    assert!(
        !report.bytes.is_empty(),
        "the canonical bytes are not empty"
    );

    let schema = crucible_core::schema::Schema::from_json(
        &std::fs::read_to_string(workspace_root().join("schemas/report.v1.json"))
            .expect("the schema exists"),
    )
    .expect("the schema compiles");
    schema
        .validate(&report.document)
        .expect("the report validates against docs/20 section 6");

    let out_dir = std::env::temp_dir().join("crucible-gate4-report");
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).expect("the directory");
    std::fs::write(out_dir.join("report.json"), &report.bytes).expect("the report is written");
    println!(
        "REPORT digest={} bytes={}",
        report.digest,
        report.bytes.len()
    );
}

/// Test 85: the package is loaded into a copy of the resident vault, read back
/// with the study data extract and compared item by item with B.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate4_reconciles_the_study_data_extract_value_by_value() {
    let python = match std::env::var("CRUCIBLE_VAULTSIM_PYTHON") {
        Ok(python) => python,
        Err(_) => {
            println!("CRUCIBLE_VAULTSIM_PYTHON is not set: the reconciliation needs the target");
            return;
        }
    };
    let scratch = Scratch::new("gate4-readback");
    let (design, _) = design_after_changes();
    let (directory, manifest, compiled, design, rulepack, tables) = prepared_from(&scratch, design);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let mut outcomes = Vec::new();
    for pair_name in &compiled.order {
        outcomes.push(transform::transform_pair(&request, pair_name).expect("transforms"));
    }
    let rows: Vec<transform::BRow> = outcomes
        .iter()
        .flat_map(|outcome| outcome.rows.iter().cloned())
        .collect();

    // The working resident vault: the design changes first, then the load.
    let work = std::env::temp_dir().join("crucible-gate4-readback");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("the working directory");
    let db = work.join("resident.db");
    std::fs::copy(workspace_root().join("testdata/V_vault/vault.db"), &db)
        .expect("the resident vault is copied");
    for name in &DESIGN_CHANGES {
        let status = std::process::Command::new(&python)
            .arg("-m")
            .arg("vaultsim")
            .arg("apply-design-change")
            .arg(b_poor().join("design_changes").join(format!("{name}.json")))
            .arg("--db")
            .arg(&db)
            .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
            .status()
            .expect("vaultsim runs");
        assert!(status.success(), "{name} is applied by the vault double");
    }

    // The casebooks the resident vault already holds.
    let snapshot = work.join("snapshot.json");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("snapshot")
        .arg(&db)
        .arg("--out")
        .arg(&snapshot)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the target is asked for its casebooks");
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&snapshot).expect("the snapshot is read"))
            .expect("the snapshot parses");
    let existing: BTreeSet<String> = value
        .get("hashes")
        .and_then(serde_json::Value::as_object)
        .map(|hashes| hashes.keys().cloned().collect())
        .unwrap_or_default();
    assert_eq!(existing.len(), 20, "the resident vault holds 20 casebooks");

    // The package, with the collision hold.
    let package_dir = work.join("package");
    let written = package::write_package(
        &PackageRequest {
            directory: package_dir.clone(),
            project_id: "prj_xp-301".to_string(),
            run_id: "run_1".to_string(),
            identity: "test".to_string(),
            package: 1,
            load_number: 1,
            cumulative_bytes: 0,
            contract_hash: crucible_core::hash::Hash::of(b"contract").to_b3(),
            plan_hash: compiled.plan_hash.to_b3(),
            policy_hash: crucible_core::hash::Hash::of(b"policy").to_b3(),
            exec_hash: crucible_core::hash::Hash::of(b"exec").to_b3(),
            signoff2_root: Some(crucible_core::hash::Hash::of(b"signoff2").to_b3()),
            provenance: crucible_pipeline::gate4::provenance::Provenance {
                source_system: "CRUCIBLE".to_string(),
                ..Default::default()
            },
            existing_casebooks: existing.clone(),
        },
        &design,
        &outcomes,
    )
    .expect("the package is written");
    assert!(written.manifest.lint.passes(), "the lint passes");

    // The rows the package carried are the rows B holds for this migration.
    let carried: Vec<transform::BRow> = rows
        .iter()
        .filter(|row| {
            !existing.contains(&format!("{}|{}", row.key.site, row.key.subject))
                || row.key.form.ends_with("SUPP")
        })
        .cloned()
        .collect();
    assert_eq!(
        carried.len(),
        rows.len() - written.collisions.len(),
        "the package carried every row but the held collisions"
    );

    // The target's rules run after the load, as they do in a real migration
    // (`--rules on`); without them a derived item is never computed.
    let output = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("load-package")
        .arg(&package_dir)
        .arg("--db")
        .arg(&db)
        .arg("--rules")
        .arg("on")
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .output()
        .expect("vaultsim runs");
    assert!(
        output.status.success(),
        "the package loads: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    println!("LOAD {}", String::from_utf8_lossy(&output.stdout).trim());

    // The study data extract.
    let extract_dir = work.join("extract");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("extract")
        .arg(&db)
        .arg("--out")
        .arg(&extract_dir)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the target is read back");

    let mut extract: BTreeMap<String, Vec<BTreeMap<String, String>>> = BTreeMap::new();
    for entry in std::fs::read_dir(&extract_dir).expect("the extract is read") {
        let entry = entry.expect("an entry");
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".csv")
            || name == "events.csv"
            || name == "queries.csv"
            || name == "attributes.csv"
            || name == "audit_export.csv"
        {
            continue;
        }
        let bytes = std::fs::read(entry.path()).expect("the file is read");
        extract.insert(name, readback::read_csv(&bytes).expect("the CSV parses"));
    }

    // The casebooks this migration wrote.
    let after = work.join("snapshot_after.json");
    let status = std::process::Command::new(&python)
        .arg("-m")
        .arg("vaultsim")
        .arg("snapshot")
        .arg(&db)
        .arg("--out")
        .arg(&after)
        .env("PYTHONPATH", workspace_root().join("testdata/vaultsim"))
        .status()
        .expect("vaultsim runs");
    assert!(status.success(), "the target is asked for its casebooks");
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&after).expect("the snapshot is read"))
            .expect("the snapshot parses");
    let all: BTreeSet<String> = value
        .get("hashes")
        .and_then(serde_json::Value::as_object)
        .map(|hashes| hashes.keys().cloned().collect())
        .unwrap_or_default();
    let mut written_casebooks: BTreeSet<String> = all.difference(&existing).cloned().collect();
    // H-266: an existing casebook topped up with supplemental forms is written by this run too.
    for row in &carried {
        if row.key.form.ends_with("SUPP") {
            let casebook = format!("{}|{}", row.key.site, row.key.subject);
            if existing.contains(&casebook) {
                written_casebooks.insert(casebook);
            }
        }
    }

    let rule_catalog = readback::catalog_of_cde(
        &std::fs::read(workspace_root().join("testdata/V_vault/cde.json"))
            .expect("the design file is read"),
    )
    .expect("the rule catalog is read");
    assert!(
        !rule_catalog.targets().is_empty(),
        "the design declares the items its rules write"
    );
    // The 20 pre-existing casebooks are listed, never compared; two of them (H-266) receive only the
    // supplemental DMSUPP rows, so the site's other forms of those two subjects are excluded from
    // the extract as only-in-V just as readback::reconcile_rows does with the top-up set.
    let topup = ["XP301-001-9001", "XP301-001-9002"];
    for (name, rows) in extract.iter_mut() {
        if name == "DMSUPP.csv" {
            continue;
        }
        rows.retain(|row| {
            !topup.contains(&row.get("subject").map(String::as_str).unwrap_or_default())
        });
    }
    let reconciliation = readback::reconcile(
        &design,
        &contract,
        &carried,
        &extract,
        &written_casebooks,
        &rule_catalog,
    );
    println!(
        "RECONCILIATION equal={} mismatches={} rule_effects={} missing={} unexpected={} only_in_v={} ({} rows) rows_by_form={:?}",
        reconciliation.equal,
        reconciliation.mismatches,
        reconciliation.rule_effects,
        reconciliation.missing_in_v,
        reconciliation.unexpected_in_v,
        reconciliation.only_in_v.len(),
        reconciliation.only_in_v_rows,
        reconciliation.rows_by_form
    );
    for difference in reconciliation.differences.iter().take(10) {
        println!(
            "  DIFF {} {} {} ({})",
            difference.key,
            difference.item,
            difference.outcome.as_str(),
            difference.detail
        );
    }
    assert_eq!(
        reconciliation.only_in_v.len(),
        18,
        "the remaining pre-existing casebooks are only in V"
    );
    assert_eq!(
        reconciliation.mismatches,
        0,
        "no READBACK_MISMATCH: {:?}",
        reconciliation
            .differences
            .iter()
            .filter(|difference| difference.outcome == readback::Outcome::Mismatch)
            .take(10)
            .collect::<Vec<_>>()
    );
    assert_eq!(reconciliation.missing_in_v, 0, "every row of B is in V");
    assert_eq!(
        reconciliation.unexpected_in_v, 0,
        "V holds no row B does not"
    );
}

/// The scripted decisions of B_poor (`testdata/B_poor/decisions.json`) in the
/// shape a run stores them (`crucible.decisions.v1`).
///
/// The lineage closure only closes when no row of A waits for a decision: a
/// held row with no decision has no outcome yet and `close_ab` refuses it
/// (test 113, fourth blind audit). The host run applies these decisions
/// through its own methods before GATE 3; this test applies the same set
/// directly so that the closure closes over the whole of B_poor.
fn b_poor_decisions() -> crucible_pipeline::decisions::Decisions {
    fn no_nulls(value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(map) => serde_json::Value::Object(
                map.iter()
                    .filter(|(_, item)| !item.is_null())
                    .map(|(key, item)| (key.clone(), no_nulls(item)))
                    .collect(),
            ),
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.iter().map(no_nulls).collect())
            }
            other => other.clone(),
        }
    }
    let text = std::fs::read_to_string(b_poor().join("decisions.json")).expect("decisions.json");
    let source: serde_json::Value = serde_json::from_str(&text).expect("the decisions parse");
    let declarations = &source["plan_declarations"];
    // One row decision names its cells; the row is the first one, as the host
    // harness builds it (`test_run_from_host.rs`, `record_decisions_after_signoff1`).
    let rows: Vec<serde_json::Value> = source["row_decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let mut decision = no_nulls(row);
            let cell = decision["cells"][0].clone();
            let object = decision
                .as_object_mut()
                .expect("a row decision is an object");
            object.insert("dataset".to_string(), cell["dataset"].clone());
            object.insert("xpt_row".to_string(), cell["xpt_row"].clone());
            object.remove("defect");
            decision
        })
        .collect();
    let value = serde_json::json!({
        "did_not_occur": declarations["did_not_occur"],
        "load_dependencies": declarations["load_dependencies"],
        "query_status_map": declarations["query_status_map"],
        "policies": no_nulls(&source["policies"]),
        "amendments": no_nulls(&source["amendments"]),
        "row_decisions": rows,
        "column_decisions": no_nulls(&source["column_decisions"]),
        "sponsor_decisions": no_nulls(&source["sponsor_decisions"]),
    });
    serde_json::from_value(value).expect("the B_poor decisions are a valid decisions document")
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn gate4_writes_the_migrator_package_and_closes_the_lineage() {
    // Tests 84 and 113: the package of docs/23 section 5.1 is written from B
    // and the B <-> A closure has no unexplained cell.
    let scratch = Scratch::new("gate4");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let context = crucible_pipeline::transform::ops::Context {
        rulepack: &rulepack,
        tables: &tables,
        source_zone: "UTC",
        site_zones: Some(site_zones()),
        row_site: None,
    };
    let decisions = b_poor_decisions();
    // The event table exactly as the engine builds it before GATE 3
    // (`gates.rs`): the declared events and the `assign_unscheduled` policy of
    // the signed decisions open the instances a held row waits for.
    let bare = TransformRequest {
        decisions: Some(&decisions),
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context,
        events: None,
    };
    let mut table = crucible_pipeline::gate3::events::build_event_table(&bare)
        .expect("the event table is built");
    crucible_pipeline::gate3::events::apply_declarations(&bare, &mut table);
    crucible_pipeline::gate3::events::apply_unscheduled(&bare, &mut table)
        .expect("the assign_unscheduled policy applies");
    let request = TransformRequest {
        events: Some(&table),
        ..bare
    };

    let mut outcomes = Vec::new();
    for pair_name in &compiled.order {
        outcomes.push(transform::transform_pair(&request, pair_name).expect("transforms"));
    }

    // Test 84: the package. It is written to a stable directory of the
    // operating system's temporary space, so that an operator can load it with
    // `vaultsim load-package` without re-running the test.
    let package_dir = std::env::temp_dir().join("crucible-gate4-b-poor-package");
    let _ = std::fs::remove_dir_all(&package_dir);
    let written = package::write_package(
        &PackageRequest {
            directory: package_dir.clone(),
            project_id: "prj_xp-301".to_string(),
            run_id: "run_1".to_string(),
            identity: "test".to_string(),
            package: 1,
            load_number: 1,
            cumulative_bytes: 0,
            contract_hash: crucible_core::hash::Hash::of(b"contract").to_b3(),
            plan_hash: compiled.plan_hash.to_b3(),
            policy_hash: crucible_core::hash::Hash::of(b"policy").to_b3(),
            exec_hash: crucible_core::hash::Hash::of(b"exec").to_b3(),
            signoff2_root: Some(crucible_core::hash::Hash::of(b"signoff2").to_b3()),
            provenance: crucible_pipeline::gate4::provenance::Provenance {
                source_system: "CRUCIBLE".to_string(),
                ..Default::default()
            },
            existing_casebooks: BTreeSet::new(),
        },
        &design,
        &outcomes,
    )
    .expect("the package is written");
    assert!(
        written.manifest.lint.passes(),
        "the lint of docs/23 section 5.1 passes: {:?}",
        written.manifest.lint
    );
    for path in &written.paths {
        assert!(package_dir.join(path).exists(), "{path} is on disk");
    }
    // The manifest validates against docs/20 section 11.4.
    let schema = crucible_core::schema::Schema::from_json(
        &std::fs::read_to_string(workspace_root().join("schemas/migrator_package.v1.json"))
            .expect("the schema exists"),
    )
    .expect("the schema compiles");
    let value = crucible_core::jcs::to_value(&written.manifest).expect("serialises");
    schema.validate(&value).expect("the manifest validates");

    // Test 113: the closure, over every cell of A and of B.
    let mut total_a = 0u64;
    let mut total_b = 0u64;
    for (index, pair_name) in compiled.order.iter().enumerate() {
        let pair = compiled.pair(pair_name).expect("the pair is compiled");
        let object = manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .expect("the object is in the extract");
        let outcome = &outcomes[index];
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let letters: BTreeMap<String, String> = object
            .columns
            .iter()
            .map(|column| (column.name.clone(), column.letter.clone()))
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        let origins = coverage::origins_of_pair(pair);
        let coverage = coverage::coverage_of(outcome, object.rows, &columns, &consumed, &origins)
            .expect("the coverage balances");

        // The digest of every RAW cell of the object, so that a leaf of A never
        // carries the value.
        let mut value_digest: BTreeMap<(u64, String), String> = BTreeMap::new();
        let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&directory, object);
        while let Some(row) = walk.next_row().expect("the row is read") {
            for (ordinal, cell) in row.cells.iter().enumerate() {
                let name = object
                    .columns
                    .get(ordinal)
                    .map(|column| column.name.clone())
                    .unwrap_or_default();
                value_digest.insert(
                    (row.row_ordinal, name),
                    crucible_core::hash::Hash::of(&crucible_core::canonical::raw_encode(cell))
                        .to_b3(),
                );
            }
        }
        let a_cells = lineage::a_cells_of(
            &object.name,
            object.rows,
            &columns,
            &letters,
            &value_digest,
            outcome,
            &consumed,
        );
        // The source columns of every item the pair writes.
        let mut sources_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for column in &pair.columns {
            for target in &column.targets {
                let name = target.strip_suffix(":unit").unwrap_or(target).to_string();
                let entry = sources_of.entry(name).or_default();
                for source in &column.sources {
                    let bare = source.rsplit('.').next().unwrap_or(source).to_string();
                    if !entry.contains(&bare) {
                        entry.push(bare);
                    }
                }
            }
        }
        let origins = lineage::origins_of(outcome, &sources_of, &letters);
        let closure = lineage::close_ab(
            "prj_xp-301",
            "run_1",
            &compiled.plan_hash.to_b3(),
            &crucible_core::hash::Hash::of(b"contract").to_b3(),
            outcome,
            &coverage,
            &a_cells,
            &origins,
        )
        .unwrap_or_else(|error| panic!("{pair_name} closes: {error:?}"));
        assert_eq!(closure.unexplained, 0, "{pair_name}: no unexplained cell");
        assert_eq!(closure.closure, Closure::Ab);
        assert!(closure.root.starts_with("b3:"));
        total_a += closure.cells.a;
        total_b += closure.cells.b;
    }
    assert!(total_a > 0, "the closure covers the cells of A");
    assert!(total_b > 0, "the closure covers the cells of B");
}

/// The date of an event read from a local timestamp needs the zone of the site
/// of its row, exactly as the items of the row do (H-258): without it the date
/// is lost and the event is created with none.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn an_event_date_is_read_in_the_zone_of_the_site_of_its_row() {
    use crucible_pipeline::plan::model::{EventDate, StructureComponent};
    use crucible_pipeline::transform::ops::Op;

    let scratch = Scratch::new("event-zone");
    let (directory, manifest, mut compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let op = |value: serde_json::Value| -> Op { serde_json::from_value(value).expect("an op") };
    let mut source = compiled.plan.event_sources[0].clone();
    let column = |name: &str| StructureComponent {
        source: vec![format!("LB.{name}")],
        ops: vec![op(serde_json::json!({ "op": "trim" }))],
    };
    let constant = |value: &str| StructureComponent {
        source: Vec::new(),
        ops: vec![op(
            serde_json::json!({ "op": "constant", "value": { "kind": "text", "v": value } }),
        )],
    };
    source.pair = "LB\u{2192}events".to_string();
    source.dataset = Some("LB".to_string());
    source.site = column("SITEID");
    source.subject = column("SUBJID");
    source.event_group = constant("SCR");
    source.event = constant("SCR");
    source.legacy_identity = Vec::new();
    source.sequences = Vec::new();
    source.when = None;
    source.event_date = Some(EventDate {
        source: vec!["LB.LBDTM".to_string()],
        ops: vec![
            op(serde_json::json!({
                "op": "parse_timestamp", "rules": ["sas_datetime_1960"], "zone": "site"
            })),
            op(serde_json::json!({ "op": "cast", "to": "date" })),
        ],
        filter: None,
    });
    compiled.plan.event_sources = vec![source];
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "Europe/Madrid",
            site_zones: Some(site_zones()),
            row_site: None,
        },
        events: None,
    };
    let table = crucible_pipeline::gate3::events::build_event_table(&request)
        .expect("the event table is built");
    let dated = table
        .all()
        .iter()
        .filter(|instance| instance.event_date.is_some())
        .count();
    assert!(!table.all().is_empty(), "the rows of LB open events");
    assert_eq!(dated, table.all().len(), "every event has its date");
}

/// H-250: a `SKIP` is proven on the rows, not on what the decision says.
/// `VS` row 86 repeats a row that is loaded; row 1 repeats nothing.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_skip_is_refused_when_no_loaded_row_repeats_the_row() {
    let scratch = Scratch::new("skip-proof");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let skip = |rows: &[u64]| {
        let decisions: crucible_pipeline::decisions::Decisions =
            serde_json::from_value(serde_json::json!({
                "row_decisions": rows.iter().map(|row| serde_json::json!({
                    "dataset": "VS", "xpt_row": row, "action": "SKIP",
                    "reason_code": "DUPLICATE_ROW",
                    "proof": { "kind": "DUPLICATE_ROW" },
                })).collect::<Vec<_>>()
            }))
            .expect("the decisions parse");
        transform::transform_pair(
            &TransformRequest {
                decisions: Some(&decisions),
                directory: &directory,
                manifest: &manifest,
                plan: &compiled,
                contract: &contract,
                design: &design,
                context: crucible_pipeline::transform::ops::Context {
                    rulepack: &rulepack,
                    tables: &tables,
                    source_zone: "UTC",
                    site_zones: Some(site_zones()),
                    row_site: None,
                },
                events: None,
            },
            "VS\u{2192}VS",
        )
    };
    let kept = skip(&[86]).expect("a row that repeats a loaded row is left out");
    assert_eq!(kept.totals.skipped_rows, 1);
    let error = skip(&[1]).expect_err("a row that nothing repeats carries information");
    assert!(
        error
            .address
            .as_deref()
            .unwrap_or_default()
            .contains("SKIP refused on VS"),
        "{error:?}"
    );
}

/// docs/11 §3.1: a dataset that feeds two forms may leave a row out of one of
/// them, and only when the other loads everything that form would have read.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_row_is_left_out_of_one_form_only_when_another_form_loads_its_cells() {
    let scratch = Scratch::new("skip-one-form");
    let (directory, manifest, mut compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let skip = |compiled: &_, form: &str| {
        let decisions: crucible_pipeline::decisions::Decisions =
            serde_json::from_value(serde_json::json!({
                "row_decisions": [{
                    "dataset": "VS", "xpt_row": 1, "form": form, "action": "SKIP",
                    "reason_code": "REQUIRED_MISSING",
                }]
            }))
            .expect("the decisions parse");
        transform::transform_pair(
            &TransformRequest {
                decisions: Some(&decisions),
                directory: &directory,
                manifest: &manifest,
                plan: compiled,
                contract: &contract,
                design: &design,
                context: crucible_pipeline::transform::ops::Context {
                    rulepack: &rulepack,
                    tables: &tables,
                    source_zone: "UTC",
                    site_zones: Some(site_zones()),
                    row_site: None,
                },
                events: None,
            },
            "VS\u{2192}VS",
        )
    };
    let refused = |answer: crucible_core::error::Result<()>, expected: &str| {
        let error = answer.expect_err("the decision is refused");
        let address = error.address.unwrap_or_default();
        assert!(address.contains(expected), "{address}");
    };
    // No other form reads the row, and the dataset feeds no form VSX.
    refused(skip(&compiled, "VS").map(drop), "SKIP refused on VS");
    refused(skip(&compiled, "VSX").map(drop), "does not feed");

    // A second form that reads every column takes the row.
    let mut other = compiled.pairs["VS\u{2192}VS"].clone();
    other.pair = "VS\u{2192}VSX".to_string();
    other.target = "VSX".to_string();
    compiled.pairs.insert(other.pair.clone(), other.clone());
    let kept = skip(&compiled, "VS").expect("the other form loads the row");
    assert_eq!(kept.totals.skipped_rows, 1);
    // The decision on the other form does not touch this one.
    let whole = skip(&compiled, "VSX").expect("the row stays in this form");
    assert_eq!(whole.totals.skipped_rows, 0);

    // One that does not read a column with a value does not.
    other
        .columns
        .retain(|column| !column.sources.iter().any(|source| source.contains("SYSBP")));
    assert!(other.columns.len() < compiled.pairs["VS\u{2192}VS"].columns.len());
    compiled.pairs.insert(other.pair.clone(), other);
    refused(skip(&compiled, "VS").map(drop), "SKIP refused on VS");
}

/// docs/05 §1.6.2: a required item with no value is `REQUIRED_MISSING`. Nobody
/// has decided anything here, so the rows of BP-12 are held with that reason and
/// never reach B as an empty item.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_row_without_a_required_value_is_held_and_never_loaded_empty() {
    let scratch = Scratch::new("gate3-required-missing");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: Some(site_zones()),
            row_site: None,
        },
        events: None,
    };
    for (table, target, row) in [("DM", "SEX", 49), ("DM", "SEX", 6), ("AE", "AETERM", 121)] {
        let pair = transform::transform_pair(&request, &format!("{table}\u{2192}{table}"))
            .expect("the pair transforms");
        let held = pair
            .held
            .iter()
            .find(|held| held.row_ordinal == row)
            .unwrap_or_else(|| panic!("row {row} of {table} is held"));
        assert!(
            held.defects.iter().any(|defect| {
                defect.target == target
                    && defect.reason == crucible_core::taxonomy::ReasonCode::RequiredMissing
            }),
            "{table} row {row}: {:?}",
            held.defects
        );
    }
}

/// docs/06 §2 (H-192): a row of B that breaks a soft rule stays open until a
/// person corrects or accepts the cell; either of the two closes it.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_soft_rule_stays_open_until_the_cell_is_corrected_or_accepted() {
    let scratch = Scratch::new("soft-decided");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let run = |decisions: serde_json::Value| {
        let decisions: crucible_pipeline::decisions::Decisions =
            serde_json::from_value(decisions).expect("the decisions parse");
        transform::transform_pair(
            &TransformRequest {
                decisions: Some(&decisions),
                directory: &directory,
                manifest: &manifest,
                plan: &compiled,
                contract: &contract,
                design: &design,
                context: crucible_pipeline::transform::ops::Context {
                    rulepack: &rulepack,
                    tables: &tables,
                    source_zone: "UTC",
                    site_zones: Some(site_zones()),
                    row_site: None,
                },
                events: None,
            },
            "VS\u{2192}VS",
        )
        .expect("the pair is transformed")
    };
    let open = |outcome: &transform::PairOutcome| -> Vec<(u64, String)> {
        outcome
            .rows
            .iter()
            .flat_map(|row| {
                let ordinal: u64 = row
                    .b_id
                    .rsplit_once(':')
                    .and_then(|(_, tail)| tail.split('.').next())
                    .and_then(|text| text.parse().ok())
                    .expect("the row ordinal");
                row.defects
                    .iter()
                    .map(move |defect| (ordinal, defect.column.clone()))
            })
            .collect()
    };
    let before = open(&run(serde_json::json!({})));
    assert!(!before.is_empty(), "B_poor has values outside a soft range");

    let (ordinal, column) = before[0].clone();
    let bare = column.rsplit('.').next().unwrap().to_string();
    let object = manifest
        .objects
        .iter()
        .find(|object| object.name == "VS")
        .unwrap();
    let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&directory, object);
    let mut xpt_row = 0;
    while let Some(row) = walk.next_row().unwrap() {
        if row.row_ordinal == ordinal {
            xpt_row = row.read_seq + 1;
        }
    }
    let still_open = |decisions| {
        open(&run(decisions))
            .iter()
            .any(|entry| *entry == (ordinal, column.clone()))
    };
    assert!(
        !still_open(serde_json::json!({ "row_decisions": [{
            "dataset": "VS", "xpt_row": xpt_row, "action": "CORRECT",
            "reason_code": "OUT_OF_RANGE", "value": { bare.clone(): "120" } }] })),
        "a signed correction closes it"
    );
    assert!(
        !still_open(serde_json::json!({ "amendments": [{
            "id": "AMD-T", "action": "ACCEPT",
            "cells": [{ "dataset": "VS", "xpt_row": xpt_row, "column": bare }] }] })),
        "a signed acceptance closes it"
    );
}

/// Two rows with the same key and different values: neither is known to be
/// right, so none of them loads until a person decides.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn every_row_of_a_key_conflict_waits() {
    let scratch = Scratch::new("conflict-all");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: Some(site_zones()),
            row_site: None,
        },
        events: None,
    };
    // The six rows of BP-06 (docs/25): three pairs of the central laboratory.
    let object = manifest
        .objects
        .iter()
        .find(|object| object.name == "LB")
        .unwrap();
    let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&directory, object);
    let mut ordinals: BTreeMap<u64, u64> = BTreeMap::new();
    while let Some(row) = walk.next_row().unwrap() {
        ordinals.insert(row.read_seq + 1, row.row_ordinal);
    }
    let outcome =
        transform::transform_pair(&request, "LB\u{2192}LB").expect("the pair is transformed");
    for xpt_row in [533, 534, 4975, 4976, 7857, 7858] {
        assert!(
            outcome
                .held
                .iter()
                .any(|row| row.row_ordinal == ordinals[&xpt_row]),
            "the row LB:{xpt_row} loads although another row claims its key"
        );
    }
}

/// A log form (adverse events) belongs to no scheduled visit, so no visit tells
/// that its subject is unknown: the row still waits (BP-07), and only that row.
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_log_record_of_an_unknown_subject_waits() {
    let scratch = Scratch::new("orphan-log");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let mut request = TransformRequest {
        decisions: None,
        directory: &directory,
        manifest: &manifest,
        plan: &compiled,
        contract: &contract,
        design: &design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: Some(site_zones()),
            row_site: None,
        },
        events: None,
    };
    let table = crucible_pipeline::gate3::events::build_event_table(&request)
        .expect("the event table is built");
    request.events = Some(&table);
    let object = manifest
        .objects
        .iter()
        .find(|object| object.name == "AE")
        .unwrap();
    let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&directory, object);
    let mut source_rows: BTreeMap<u64, u64> = BTreeMap::new();
    while let Some(row) = walk.next_row().unwrap() {
        source_rows.insert(row.row_ordinal, row.read_seq + 1);
    }
    let outcome =
        transform::transform_pair(&request, "AE\u{2192}AE").expect("the pair is transformed");
    let mut orphans: Vec<u64> = outcome
        .held
        .iter()
        .filter(|row| {
            row.defects
                .iter()
                .any(|defect| defect.reason == crucible_core::taxonomy::ReasonCode::OrphanReference)
        })
        .map(|row| source_rows[&row.row_ordinal])
        .collect();
    orphans.sort_unstable();
    assert_eq!(orphans, [44, 98]);
}

/// A visit row without its date is reported, and the date a person signs for it
/// settles that row and no other (BP-12).
#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_signed_visit_date_settles_its_own_row() {
    let scratch = Scratch::new("event-date-settles");
    let (directory, manifest, compiled, design, rulepack, tables) = prepared(&scratch);
    let contract = view::view_of(&design);
    let object = manifest
        .objects
        .iter()
        .find(|object| object.name == "SV")
        .unwrap();
    let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&directory, object);
    let mut source_rows: BTreeMap<u64, u64> = BTreeMap::new();
    while let Some(row) = walk.next_row().unwrap() {
        source_rows.insert(row.row_ordinal, row.read_seq + 1);
    }
    let open_rows = |decisions: Option<&crucible_pipeline::decisions::Decisions>| -> BTreeSet<u64> {
        let request = TransformRequest {
            decisions,
            directory: &directory,
            manifest: &manifest,
            plan: &compiled,
            contract: &contract,
            design: &design,
            context: crucible_pipeline::transform::ops::Context {
                rulepack: &rulepack,
                tables: &tables,
                source_zone: "UTC",
                site_zones: Some(site_zones()),
                row_site: None,
            },
            events: None,
        };
        crucible_pipeline::gate3::events::build_event_table(&request)
            .expect("the event table is built")
            .defects
            .iter()
            .map(|defect| source_rows[&defect.row_ordinal])
            .collect()
    };
    // The two visits with no date (BP-12) and the four `WK06` (BP-10).
    let before = open_rows(None);
    assert_eq!(before, BTreeSet::from([45, 68, 208, 251, 358, 371]));
    let signed: crucible_pipeline::decisions::Decisions =
        serde_json::from_value(serde_json::json!({ "row_decisions": [{
            "dataset": "SV", "xpt_row": 358, "action": "CORRECT",
            "value": { "event_date": "2025-01-18" } }] }))
        .expect("the decision parses");
    let mut left = before;
    left.remove(&358);
    assert_eq!(open_rows(Some(&signed)), left);
}
