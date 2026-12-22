//! Test 113, second half: `verifier-py` recomputes `lineage_root_ab`
//! **independently** from the evidence, and each of the four tamperings of
//! docs/15 section 4 is detected (H-251).
//!
//! The data is synthetic, so the test does not depend on `testdata`; the
//! closure is computed by the engine and by the verifier over the same
//! evidence, and the two roots must be equal.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crucible_core::canonical::{raw_encode, RawValue};
use crucible_core::hash::Hash;
use crucible_pipeline::gate3::coverage::{ACellDisposition, Coverage};
use crucible_pipeline::gate3::transform::{BRow, PairOutcome, Profile, StructuralKey};
use crucible_pipeline::gate4::lineage;
use crucible_pipeline::gate4::readback::{Outcome as VOutcome, VCell};

/// A row map built from its cells, as the tests write them.
fn rowmap_of<const N: usize>(
    cells: [(String, String); N],
) -> crucible_pipeline::gate3::rowmap::RowMap {
    cells.into_iter().collect()
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root")
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("crucible-verifier-lineage-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        Scratch { dir }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn columns() -> Vec<String> {
    vec!["STUDYID".into(), "USUBJID".into(), "BRTHDTC".into()]
}

fn letters() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("STUDYID".to_string(), "A".to_string()),
        ("USUBJID".to_string(), "B".to_string()),
        ("BRTHDTC".to_string(), "C".to_string()),
    ])
}

fn consumed() -> BTreeSet<String> {
    BTreeSet::from(["DM.STUDYID".to_string(), "DM.USUBJID".to_string()])
}

fn sources_of() -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([
        ("STUDYID".to_string(), vec!["STUDYID".to_string()]),
        ("USUBJID".to_string(), vec!["USUBJID".to_string()]),
    ])
}

/// Two rows of three cells: a text, a text and a date nobody consumes.
fn cells() -> BTreeMap<(u64, String), RawValue> {
    let mut out = BTreeMap::new();
    for ordinal in 0..2u64 {
        out.insert(
            (ordinal, "STUDYID".to_string()),
            RawValue::Text("XP-301".to_string()),
        );
        out.insert(
            (ordinal, "USUBJID".to_string()),
            RawValue::Text(format!("XP301-001-800{ordinal}")),
        );
        out.insert(
            (ordinal, "BRTHDTC".to_string()),
            RawValue::Date(6281 + ordinal as i32),
        );
    }
    out
}

fn b_rows() -> Vec<BRow> {
    (0..2u64)
        .map(|ordinal| BRow {
            b_id: format!("DM/{ordinal}"),
            key: StructuralKey {
                site: "001".into(),
                subject: format!("XP301-001-800{ordinal}"),
                form: "DM".into(),
                form_seq: 1,
                ..StructuralKey::default()
            },
            items: rowmap_of([
                ("STUDYID".to_string(), "XP-301".to_string()),
                ("USUBJID".to_string(), format!("XP301-001-800{ordinal}")),
            ]),
            profile: Profile::T1,
            multiplexed: false,
            shadow: rowmap_of([
                ("__src_object".to_string(), "DM".to_string()),
                ("__src_row".to_string(), ordinal.to_string()),
            ]),
            defects: Vec::new(),
        })
        .collect()
}

fn outcome() -> PairOutcome {
    PairOutcome {
        pair: "DM\u{2192}DM".to_string(),
        rows: b_rows(),
        ..PairOutcome::default()
    }
}

/// The engine's closure of the pair, with the evidence that goes with it.
fn close() -> (
    lineage::LineageManifest,
    BTreeMap<String, (String, ACellDisposition)>,
) {
    let outcome = outcome();
    let mut value_digest: BTreeMap<(u64, String), String> = BTreeMap::new();
    for ((ordinal, column), raw) in cells() {
        value_digest.insert((ordinal, column), Hash::of(&raw_encode(&raw)).to_b3());
    }
    let a_cells = lineage::a_cells_of(
        "DM",
        2,
        &columns(),
        &letters(),
        &value_digest,
        &outcome,
        &consumed(),
    );
    let origins = lineage::origins_of(&outcome, &sources_of(), &letters());
    let manifest = lineage::close_ab(
        "prj_xp-301",
        "run_1",
        &Hash::of(b"plan").to_b3(),
        &Hash::of(b"contract").to_b3(),
        &outcome,
        &Coverage::default(),
        &a_cells,
        &origins,
    )
    .expect("the pair closes");
    (manifest, a_cells)
}

fn write_evidence(scratch: &Scratch, name: &str) -> (PathBuf, PathBuf, lineage::LineageManifest) {
    let (manifest, a_cells) = close();
    let outcome = outcome();
    let evidence = scratch.dir.join(format!("{name}.jsonl"));
    let input = lineage::EvidenceInput {
        project_id: "prj_xp-301",
        run_id: "run_1",
        pair: "DM->DM",
        plan_hash: &manifest.plan_hash,
        contract_hash: &manifest.contract_hash,
        object: "DM",
        columns: &columns(),
        letters: &letters(),
        consumed: &consumed(),
        sources_of: &sources_of(),
        a_cells: &a_cells,
        cells: &cells(),
        b_rows: &outcome.rows,
        v_cells: &[],
    };
    lineage::write_evidence(&evidence, &[input]).expect("the evidence is written");
    let manifest_path = scratch.dir.join(format!("{name}.json"));
    std::fs::write(
        &manifest_path,
        serde_json::to_string(&manifest).expect("the manifest serialises"),
    )
    .expect("the manifest is written");
    (evidence, manifest_path, manifest)
}

/// The cells of V the reconciliation compared: two equal and one the target's
/// rule computed.
fn v_cells() -> Vec<VCell> {
    vec![
        VCell {
            key: "001|XP301-001-8000".into(),
            column: "STUDYID".into(),
            b_id: "DM/0".into(),
            item: "STUDYID".into(),
            outcome: VOutcome::Equal,
            read_text: "XP-301".into(),
        },
        VCell {
            key: "001|XP301-001-8000".into(),
            column: "USUBJID".into(),
            b_id: "DM/0".into(),
            item: "USUBJID".into(),
            outcome: VOutcome::Equal,
            read_text: "XP301-001-8000".into(),
        },
        VCell {
            key: "001|XP301-001-8001".into(),
            column: "STUDYID".into(),
            b_id: "DM/1".into(),
            item: "STUDYID".into(),
            outcome: VOutcome::Equal,
            read_text: "XP-301".into(),
        },
        VCell {
            key: "001|XP301-001-8001".into(),
            column: "USUBJID".into(),
            b_id: "DM/1".into(),
            item: "USUBJID".into(),
            outcome: VOutcome::RuleEffect,
            read_text: "computed by the target".into(),
        },
    ]
}

/// The evidence and the manifest of the A -> B -> V closure.
fn write_evidence_abv(
    scratch: &Scratch,
    name: &str,
) -> (PathBuf, PathBuf, lineage::LineageManifest) {
    let (manifest, a_cells) = close();
    let outcome = outcome();
    let cells_v = v_cells();
    let manifest = lineage::close_abv(
        "prj_xp-301",
        "run_1",
        &manifest.plan_hash,
        &manifest.contract_hash,
        &outcome,
        &a_cells,
        &lineage::origins_of(&outcome, &sources_of(), &letters()),
        &cells_v,
        serde_json::json!({ "extract_hash": "b3:readback" }),
    )
    .expect("the pair closes A -> B -> V");
    let evidence = scratch.dir.join(format!("{name}.jsonl"));
    let input = lineage::EvidenceInput {
        project_id: "prj_xp-301",
        run_id: "run_1",
        pair: "DM->DM",
        plan_hash: &manifest.plan_hash,
        contract_hash: &manifest.contract_hash,
        object: "DM",
        columns: &columns(),
        letters: &letters(),
        consumed: &consumed(),
        sources_of: &sources_of(),
        a_cells: &a_cells,
        cells: &cells(),
        b_rows: &outcome.rows,
        v_cells: &cells_v,
    };
    lineage::write_evidence(&evidence, &[input]).expect("the evidence is written");
    let manifest_path = scratch.dir.join(format!("{name}.json"));
    std::fs::write(
        &manifest_path,
        serde_json::to_string(&manifest).expect("the manifest serialises"),
    )
    .expect("the manifest is written");
    (evidence, manifest_path, manifest)
}

/// Runs `verifier-py`; `None` when no Python is available at all.
///
/// When `CRUCIBLE_VERIFIER_PYTHON` names an interpreter, a failure to start it
/// is an **error**: the operator asked for that interpreter. Only an unset
/// variable and no `python` on the path skips, and it says so.
fn verifier(args: &[&str]) -> Option<(bool, String)> {
    let declared = std::env::var("CRUCIBLE_VERIFIER_PYTHON").ok();
    let python = declared.clone().unwrap_or_else(|| "python".into());
    let root = workspace_root();
    let output = std::process::Command::new(&python)
        .arg("-m")
        .arg("crucible_verifier")
        .args(args)
        .current_dir(&root)
        .env("PYTHONPATH", root.join("verifier-py"))
        .output();
    match output {
        Ok(output) => Some((
            output.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )),
        Err(err) => {
            assert!(
                declared.is_none(),
                "CRUCIBLE_VERIFIER_PYTHON names {python}, which did not run: {err}"
            );
            println!("verifier-py did not run ({python}: {err}); the test is skipped");
            None
        }
    }
}

#[test]
fn verifier_py_recomputes_the_same_lineage_root() {
    let scratch = Scratch::new("equal");
    let (evidence, manifest_path, manifest) = write_evidence(&scratch, "closure");
    let Some((ok, text)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(ok, "the verifier recomputes the same root:\n{text}");
    assert!(
        text.contains(&manifest.root),
        "the verifier prints the engine's root {}:\n{text}",
        manifest.root
    );
    assert_eq!(manifest.unexplained, 0);
}

#[test]
fn an_altered_cell_of_b_is_detected() {
    let scratch = Scratch::new("altered");
    let (evidence, manifest_path, _) = write_evidence(&scratch, "closure");
    let text = std::fs::read_to_string(&evidence).expect("the evidence");
    let altered = text.replace("XP301-001-8001", "XP301-001-9999");
    assert_ne!(
        altered, text,
        "the evidence holds the value that is altered"
    );
    std::fs::write(&evidence, altered).expect("the evidence is rewritten");
    let Some((ok, output)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(!ok, "an altered cell of B changes the root:\n{output}");
    assert!(output.contains("differ"), "{output}");
}

#[test]
fn a_cell_of_b_without_origin_is_detected() {
    let scratch = Scratch::new("origin");
    let (evidence, manifest_path, _) = write_evidence(&scratch, "closure");
    let text = std::fs::read_to_string(&evidence).expect("the evidence");
    // The plan no longer writes `USUBJID`: its cells of B have no origin.
    let altered = text.replace(
        "\"sources_of\":{\"STUDYID\":[\"STUDYID\"],\"USUBJID\":[\"USUBJID\"]}",
        "\"sources_of\":{\"STUDYID\":[\"STUDYID\"]}",
    );
    assert_ne!(altered, text, "the evidence holds the source map");
    std::fs::write(&evidence, altered).expect("the evidence is rewritten");
    let Some((ok, output)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(!ok, "a cell of B without origin is refused:\n{output}");
    assert!(output.contains("has no origin"), "{output}");
}

#[test]
fn a_cell_of_a_without_an_outcome_is_detected() {
    let scratch = Scratch::new("outcome");
    let (evidence, manifest_path, _) = write_evidence(&scratch, "closure");
    let text = std::fs::read_to_string(&evidence).expect("the evidence");
    let altered = text.replacen("\"d\":\"consumed\"", "\"d\":\"pending_decision\"", 1);
    assert_ne!(altered, text, "the evidence holds a consumed cell");
    std::fs::write(&evidence, altered).expect("the evidence is rewritten");
    let Some((ok, output)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(!ok, "a cell of A without an outcome is refused:\n{output}");
    assert!(output.contains("has no outcome"), "{output}");
}

#[test]
fn a_wrong_rule_reference_is_detected() {
    let scratch = Scratch::new("rule");
    let (evidence, manifest_path, _) = write_evidence(&scratch, "closure");
    let text = std::fs::read_to_string(&evidence).expect("the evidence");
    // The plan claims another source for `STUDYID`: the rule of every cell of
    // B that derives from it changes, and so does the root.
    let altered = text.replace(
        "\"sources_of\":{\"STUDYID\":[\"STUDYID\"],\"USUBJID\":[\"USUBJID\"]}",
        "\"sources_of\":{\"STUDYID\":[\"USUBJID\"],\"USUBJID\":[\"USUBJID\"]}",
    );
    assert_ne!(altered, text, "the evidence holds the source map");
    std::fs::write(&evidence, altered).expect("the evidence is rewritten");
    let Some((ok, output)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(!ok, "a wrong rule reference changes the root:\n{output}");
    assert!(output.contains("differ"), "{output}");
}

#[test]
fn verifier_py_recomputes_the_same_abv_root() {
    let scratch = Scratch::new("abv");
    let (evidence, manifest_path, manifest) = write_evidence_abv(&scratch, "closure");
    assert_eq!(manifest.closure, lineage::Closure::Abv);
    assert_eq!(manifest.cells.v, 4, "every compared cell of V is a leaf");
    let classes = manifest.v_classes.expect("the classes of V");
    assert_eq!(classes.equal, 3);
    assert_eq!(classes.rule_effect, 1);
    let Some((ok, text)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(
        ok,
        "the verifier recomputes the same A -> B -> V root:\n{text}"
    );
    assert!(
        text.contains(&manifest.root),
        "the verifier prints the engine's root {}:\n{text}",
        manifest.root
    );
}

#[test]
fn a_value_of_v_that_is_neither_equal_nor_a_rule_effect_blocks_the_closure() {
    let (_, a_cells) = close();
    let outcome = outcome();
    let mut cells_v = v_cells();
    cells_v[0].outcome = VOutcome::Mismatch;
    let error = lineage::close_abv(
        "prj_xp-301",
        "run_1",
        &Hash::of(b"plan").to_b3(),
        &Hash::of(b"contract").to_b3(),
        &outcome,
        &a_cells,
        &lineage::origins_of(&outcome, &sources_of(), &letters()),
        &cells_v,
        serde_json::json!({}),
    )
    .expect_err("a mismatch of V blocks the closure");
    assert!(
        matches!(error, lineage::LineageError::MismatchInV { .. }),
        "{error:?}"
    );
}

#[test]
fn an_altered_value_of_v_is_detected() {
    let scratch = Scratch::new("abv-altered");
    let (evidence, manifest_path, _) = write_evidence_abv(&scratch, "closure");
    let text = std::fs::read_to_string(&evidence).expect("the evidence");
    let altered = text.replace("computed by the target", "computed by someone else");
    assert_ne!(
        altered, text,
        "the evidence holds the value that is altered"
    );
    std::fs::write(&evidence, altered).expect("the evidence is rewritten");
    let Some((ok, output)) = verifier(&[
        "lineage",
        "--evidence",
        evidence.to_str().expect("a path"),
        "--manifest",
        manifest_path.to_str().expect("a path"),
        "--pair",
        "DM->DM",
    ]) else {
        return;
    };
    assert!(!ok, "an altered value of V changes the root:\n{output}");
    assert!(output.contains("differ"), "{output}");
}
