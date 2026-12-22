//! Test 68, Phase 2 half — GATE 0 at project and run scope (docs/15 §4,
//! docs/04 GATE 0, H-178).
//!
//! > **Project-level GATE 0:** `extract` refuses while a project-level check
//! > is not green, before reading any byte of A; the run-level checks run at
//! > `run start`; a second active coordinator job on the same project is
//! > refused (`run.lock`).
//!
//! The Phase 7 half adds the firewall/egress check (#3) to the project scope.
//! The extracts are written by the pipeline from a source held in memory, so
//! the test needs no test set; the contract snapshot reads the committed
//! `testdata/V_vault/cde.json`.

mod common;

use common::*;
use crucible_engine::rpc::{Request, Response};
use crucible_engine::run::RunLock;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn call(host: &crucible_engine::host::Host, id: u64, method: &str, params: Value) -> Response {
    host.dispatch(&actor(), &Request::new(id, method, params))
}

fn create_project(host: &crucible_engine::host::Host, project_id: &str, config: &Path) -> Value {
    let response = call(
        host,
        1,
        "project.create",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    assert!(
        response.error.is_none(),
        "project.create: {:?}",
        response.error
    );
    response.result.expect("a result")
}

fn extract(host: &crucible_engine::host::Host, project_id: &str, config: &Path) -> Response {
    call(
        host,
        2,
        "extract.start",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    )
}

fn preflight(host: &crucible_engine::host::Host, project_id: &str, run: Option<&str>) -> Value {
    let response = call(
        host,
        3,
        "preflight.run",
        json!({ "project_id": project_id, "run_id": run }),
    );
    assert!(response.error.is_none(), "preflight: {:?}", response.error);
    response.result.expect("a result")
}

fn assertion(manifest: &Value, number: u64) -> &Value {
    manifest["assertions"]
        .as_array()
        .expect("the assertions")
        .iter()
        .find(|assertion| assertion["number"] == json!(number))
        .expect("the assertion exists")
}

fn kinds(root: &Path, project_id: &str) -> Vec<String> {
    events(root, project_id)
        .iter()
        .map(|event| event.kind.as_str().to_string())
        .collect()
}

/// A project whose source directory exists but holds no package.
fn red_gate_fixture(
    name: &str,
    allow_dev_unsigned: bool,
) -> (PathBuf, crucible_engine::host::Host, PathBuf) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_t68", &source, &cde, allow_dev_unsigned, 1000);
    create_project(&host, "prj_t68", &config);
    (root, host, config)
}

#[test]
fn extract_refuses_before_reading_a_while_a_project_level_check_is_red() {
    // `allow_dev_unsigned = false`: assertion #4 fails, so the gate is red.
    let (root, host, config) = red_gate_fixture("t68-red", false);

    let refused = extract(&host, "prj_t68", &config);
    let (exit, reason, _address) = refusal(&refused);
    assert_eq!(exit, 8, "GATE 0 precondition not met");
    assert_eq!(reason, "PRECONDITION_FAILED");

    // The gate was recorded, and GATE 1 never started: no extract exists and
    // no abort was recorded, because A was never opened.
    let recorded = kinds(&root, "prj_t68");
    assert!(recorded.contains(&"PRECONDITION_CHECKED".to_string()));
    assert!(!recorded.contains(&"EXTRACT_WRITTEN".to_string()));
    assert!(!recorded.contains(&"EXTRACT_ABORTED".to_string()));
    assert!(!root
        .join("projects")
        .join("prj_t68")
        .join("extracts")
        .exists());
    assert!(!root.join("tmp").exists(), "no run of GATE 1 was spilled");

    // The manifest says which assertion stopped it.
    let manifest = preflight(&host, "prj_t68", None);
    assert_eq!(manifest["result"], json!("FAIL"));
    assert_eq!(manifest["exit_code"], json!(8));
    assert_eq!(assertion(&manifest["manifest"], 4)["status"], json!("FAIL"));
    assert_eq!(
        assertion(&manifest["manifest"], 14)["status"],
        json!("PASS")
    );
}

#[test]
fn a_green_project_level_gate0_lets_the_extract_reach_the_source() {
    let (root, host, config) = red_gate_fixture("t68-green", true);

    // The source directory holds no package: GATE 1 starts and aborts, which
    // is a different failure from the gate's.
    let failed = extract(&host, "prj_t68", &config);
    let (exit, _reason, _address) = refusal(&failed);
    assert_ne!(exit, 8, "the gate was green");
    let recorded = kinds(&root, "prj_t68");
    assert!(recorded.contains(&"EXTRACT_ABORTED".to_string()));
    assert!(!recorded.contains(&"EXTRACT_WRITTEN".to_string()));
    assert!(!root
        .join("projects")
        .join("prj_t68")
        .join("extracts")
        .exists());
}

#[test]
fn free_space_is_four_times_the_source_plus_the_margin() {
    let root = scratch("t68-space");
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    std::fs::write(source.join("dm.xpt"), vec![0u8; 1 << 20]).expect("a 1 MiB file");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_t68", &source, &cde, true, 1000);

    // 4 MiB free: less than 4 x 1 MiB plus the 20 GiB margin.
    let poor = host(
        &root,
        TestProbes {
            free: Some(4 << 20),
            ..TestProbes::default()
        },
    );
    create_project(&poor, "prj_t68", &config);
    let manifest = preflight(&poor, "prj_t68", None);
    assert_eq!(manifest["result"], json!("FAIL"));
    let space = assertion(&manifest["manifest"], 14);
    assert_eq!(space["status"], json!("FAIL"));
    assert_eq!(space["detail"]["estimate_bytes"], json!(1 << 20));
    assert_eq!(space["detail"]["factor"], json!(4));
    assert_eq!(
        space["detail"]["required_bytes"],
        json!((4 * (1 << 20)) + 21_474_836_480u64)
    );
    let refused = extract(&poor, "prj_t68", &config);
    assert_eq!(refusal(&refused).0, 8);

    // A probe that cannot answer fails rather than guessing (D10).
    let blind = host(
        &root,
        TestProbes {
            free: None,
            ..TestProbes::default()
        },
    );
    let manifest = preflight(&blind, "prj_t68", None);
    assert_eq!(
        assertion(&manifest["manifest"], 14)["status"],
        json!("FAIL")
    );
}

#[test]
fn a_declared_source_that_cannot_be_listed_fails_the_gate() {
    let root = scratch("t68-missing");
    let host = host(&root, TestProbes::default());
    let source = root.join("does-not-exist");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_t68", &source, &cde, true, 1000);
    create_project(&host, "prj_t68", &config);
    let manifest = preflight(&host, "prj_t68", None);
    assert_eq!(
        assertion(&manifest["manifest"], 14)["status"],
        json!("FAIL")
    );
    assert_eq!(refusal(&extract(&host, "prj_t68", &config)).0, 8);
}

/// A project with a real extract and one run on it.
fn run_fixture(name: &str) -> (PathBuf, crucible_engine::host::Host, PathBuf) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_t68", &source, &cde, true, 1000);
    create_project(&host, "prj_t68", &config);
    let key = project_key(&root, "prj_t68");
    let hash = build_extract(&root, "prj_t68", key, 1000);
    let created = call(
        &host,
        2,
        "run.create",
        json!({ "project_id": "prj_t68", "extract": hash.to_b3() }),
    );
    assert!(created.error.is_none(), "{:?}", created.error);
    (root, host, config)
}

#[test]
fn the_run_level_checks_need_the_contract_of_each_identity() {
    let (_root, host, _config) = run_fixture("t68-contract");
    // No contract snapshot yet: #6 fails at run scope.
    let manifest = preflight(&host, "prj_t68", Some("run_1"));
    assert_eq!(manifest["manifest"]["scope"], json!("run"));
    assert_eq!(manifest["result"], json!("FAIL"));
    assert_eq!(assertion(&manifest["manifest"], 6)["status"], json!("FAIL"));
    assert_eq!(assertion(&manifest["manifest"], 9)["status"], json!("PASS"));
    assert_eq!(
        assertion(&manifest["manifest"], 10)["status"],
        json!("PASS")
    );
    assert_eq!(
        assertion(&manifest["manifest"], 16)["status"],
        json!("NOT_APPLICABLE")
    );

    // After `contract.snapshot`, #6 passes for both identities.
    let snapshot = call(
        &host,
        3,
        "contract.snapshot",
        json!({ "project_id": "prj_t68", "run_id": "run_1" }),
    );
    assert!(snapshot.error.is_none(), "{:?}", snapshot.error);
    let contracts = snapshot.result.expect("a result")["contracts"]
        .as_array()
        .expect("an array")
        .clone();
    assert_eq!(contracts.len(), 2, "prod and test");
    let manifest = preflight(&host, "prj_t68", Some("run_1"));
    assert_eq!(manifest["result"], json!("PASS"));
    assert_eq!(assertion(&manifest["manifest"], 6)["status"], json!("PASS"));
    // The accepted contracts are recorded in project.json.
    let project = call(&host, 4, "project.get", json!({ "project_id": "prj_t68" }));
    let project = project.result.expect("a result");
    assert_eq!(
        project["project"]["contracts"]["prod"]
            .as_array()
            .expect("an array")
            .len(),
        1
    );
    assert_eq!(
        project["project"]["contracts"]["prod"][0]["run_id"],
        json!("run_1")
    );
}

#[test]
fn a_second_active_coordinator_job_on_the_same_project_is_refused() {
    let (root, host, _config) = run_fixture("t68-lock");
    let snapshot = call(
        &host,
        3,
        "contract.snapshot",
        json!({ "project_id": "prj_t68", "run_id": "run_1" }),
    );
    assert!(snapshot.error.is_none(), "{:?}", snapshot.error);

    // The coordinator job of run_1 takes the lock.
    let lock = RunLock::acquire(&root, "prj_t68", "run_1").expect("the lock is free");
    let manifest = preflight(&host, "prj_t68", Some("run_1"));
    assert_eq!(assertion(&manifest["manifest"], 9)["status"], json!("PASS"));

    // A second run of the same project cannot have the coordinator job.
    let second = call(
        &host,
        4,
        "run.create",
        json!({
            "project_id": "prj_t68",
            "extract": run_extract(&root, "prj_t68"),
        }),
    );
    assert!(second.error.is_none(), "{:?}", second.error);
    assert_eq!(second.result.expect("a result")["run_id"], json!("run_2"));
    let manifest = preflight(&host, "prj_t68", Some("run_2"));
    assert_eq!(manifest["result"], json!("FAIL"));
    assert_eq!(manifest["exit_code"], json!(8));
    let held = assertion(&manifest["manifest"], 9);
    assert_eq!(held["status"], json!("FAIL"));
    assert_eq!(held["detail"]["holder"], json!("run_1"));

    // Releasing the lock lets the second run have it.
    lock.release().expect("the lock is released");
    let manifest = preflight(&host, "prj_t68", Some("run_2"));
    assert_eq!(assertion(&manifest["manifest"], 9)["status"], json!("PASS"));
}

#[test]
fn the_run_level_assertions_are_not_evaluated_at_project_scope() {
    let (_root, host, _config) = run_fixture("t68-scope");
    let manifest = preflight(&host, "prj_t68", None);
    assert_eq!(manifest["manifest"]["scope"], json!("project"));
    for number in [6u64, 9, 10, 15, 16] {
        assert_eq!(
            assertion(&manifest["manifest"], number)["status"],
            json!("DEFERRED"),
            "#{number}"
        );
    }
}

/// The `extract_hash` of the only extract of a project.
fn run_extract(root: &Path, project_id: &str) -> String {
    let directory = root.join("projects").join(project_id).join("extracts");
    let mut names: Vec<String> = std::fs::read_dir(&directory)
        .expect("the extracts directory")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names.len(), 1, "one extract: {names:?}");
    let manifest = crucible_pipeline::extract::read_manifest(&directory.join(&names[0]))
        .expect("the manifest reads");
    manifest.extract_hash
}
