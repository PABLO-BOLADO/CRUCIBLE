//! R_ist from the host to the close act: real IST-1 data in a Medidata Rave
//! ODM snapshot (`rave` profile), migrated onto its own Vault EDC design V_ist
//! (docs/25 §2B, §5D).
//!
//! ```text
//! project.create → extract.start (rave) → run.create → site.register
//!   → gate.plan → gate.signoff1 → gate.transform → gate.check → gate.rehearse
//!   → gate.signoff2 → gate.cutover → gate.load → gate.verify → gate.report
//!   → gate.close → project.close (two signatures)
//! ```
//!
//! The destination is a fresh copy of `testdata/V_ist/vault.db`, which is
//! regenerated and not committed (`python -m crucible_testdata V_ist`), so the
//! run is `#[ignore]`d.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use crucible_engine::host::Host;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};

/// The project of the run.
const PROJECT: &str = "prj_r-ist";

fn call(host: &Host, method: &str, params: Value) -> Value {
    let response: Response = host.dispatch(&actor(), &Request::new(1, method, params));
    match (response.error, response.result) {
        (None, Some(result)) => result,
        (error, _) => panic!("{method} refused: {error:?}"),
    }
}

/// The text of a refused call, for the negative checks.
fn refused_text(host: &Host, method: &str, params: Value) -> String {
    let response = host.dispatch(&actor(), &Request::new(1, method, params));
    let error = response
        .error
        .unwrap_or_else(|| panic!("{method} was not refused"));
    serde_json::to_value(error)
        .expect("the error serialises")
        .to_string()
}

/// Signs off 1 after refusing the signature while an acknowledgement is
/// missing (docs/04 §2.16), then acknowledging every required evidence item
/// through the host — the same order the other sets use.
fn signoff1_after_acking(host: &Host, project_id: &str, run_id: &str, plan_hash: &str) {
    let base = json!({ "project_id": project_id, "run_id": run_id });
    let required = call(host, "evidence.required", base);
    let items = required["items"].as_array().cloned().unwrap_or_default();
    let params = json!({
        "project_id": project_id,
        "run_id": run_id,
        "plan_hash": plan_hash,
    });
    if !items.is_empty() {
        let error = refused_text(host, "gate.signoff1", params.clone());
        assert!(
            error.contains("not acknowledged") || error.contains("evidence item"),
            "sign-off 1 without its acknowledgements is refused: {error}"
        );
    }
    for entry in items {
        call(
            host,
            "evidence.ack",
            json!({
                "project_id": project_id,
                "run_id": run_id,
                "item": entry["item"],
                "evidence_hash": entry["evidence_hash"],
            }),
        );
    }
    call(host, "gate.signoff1", params);
}

fn toml_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

/// The python of the pinned environment and the module path of the double.
fn double() -> (String, PathBuf) {
    let python = std::env::var("CRUCIBLE_VAULTSIM_PYTHON").unwrap_or_else(|_| {
        repo_root()
            .join("testdata/.venv/Scripts/python.exe")
            .to_string_lossy()
            .to_string()
    });
    (python, repo_root().join("testdata/vaultsim"))
}

/// The configuration of the R_ist project: the `rave` profile, the R_ist
/// template and rulepack, and the V_ist design, sites and destination.
fn write_config(root: &Path, target_db: &Path) -> PathBuf {
    let set = repo_root().join("testdata/R_ist");
    let design = repo_root().join("testdata/V_ist/cde.json");
    let sites = repo_root().join("testdata/V_ist/sites.csv");
    let (python, pythonpath) = double();
    let path = root.join(format!("{PROJECT}.toml"));
    let text = format!(
        r#"schema = "crucible.config.v1"

[semantics]
rows_per_block = 4096
max_manual_review_records = 50
max_decisions_per_run = 120
tau_auto_bp = 3500
s_min_assign_bp = 4000
max_null_rate_required_bp = 500
v_sample_rows = 100000
unicode_version = "{unicode}"
tzdb_version = "2025b"

[source]
encoding = "utf-8"
timezone = "Europe/London"
path = "{source}"

[runtime]
project = "{PROJECT}"
data_root = "{root}"
n_workers = 0
batch_rows = 65536
worker_mem_bytes = 2147483648
coordinator_mem_bytes = 1073741824
profile_mem_bytes = 1073741824
oom_max_halvings = 4
max_bytes_per_block = 268435456
min_free_disk_bytes = 21474836480
availability_mode = "hold"
inactivity_lock_minutes = 10

[runtime.security]
require_bitlocker = true
require_firewall_block = true
disallow_synced_data_root = true
allow_dev_unsigned = true

[project]
idempotency_domain = "{PROJECT} x vault-test"
target_application = "vault-edc"
sink = "sink_edc_migrator_package"
source_profile = "rave"
source_profile_version = 1
mapping_template = "rave/r_ist_rave@1"

[project.identity_prod]
kind = "File"
dsn = "{target_db}"
api_version = "26.1"
hosts = []

[project.identity_prod.extra]
study = "IST-1"
cde_file = "{design}"

[project.identity_test]
kind = "File"
dsn = "{target_db}"
api_version = "26.1"
hosts = []

[project.identity_test.extra]
study = "IST-1"
environment = "test"
cde_file = "{design}"

[study]
template = "{template}"
rulepack = "{rulepack}"
design = "{design}"
sites = "{sites}"
source_system = "CRUCIBLE"
target_kind = "simulated"
target_python = "{python}"
target_module = "vaultsim"
target_pythonpath = "{pythonpath}"
target_db = "{target_db}"
"#,
        unicode = crucible_core::UNICODE_VERSION,
        source = toml_path(&set.join("source")),
        root = toml_path(root),
        target_db = toml_path(target_db),
        design = toml_path(&design),
        template = toml_path(&set.join("template/r_ist_rave.json")),
        rulepack = toml_path(&set.join("rulepack")),
        sites = toml_path(&sites),
        python = python.replace('\\', "\\\\"),
        pythonpath = toml_path(&pythonpath),
    );
    std::fs::write(&path, text).expect("the configuration is written");
    path
}

/// The go/no-go the scripted human declares at the cutover (docs/22 §9).
fn cutover(project_id: &str, run_id: &str) -> Value {
    json!({
        "project_id": project_id,
        "run_id": run_id,
        "freeze_declared_by": "DOM\\migration.lead",
        "freeze_reference": "CHG-IST-0001",
        "window_from": "2026-01-01T00:00:00Z",
        "window_to": "2026-01-02T00:00:00Z",
        "measured_records_per_hour": 1_000_000,
        "measured_api_hours": "1.5",
        "general_release_conflict": false,
        "access_control": "study_migration_mode",
        "rollback_criteria": "rollback to A if the readback of GATE 5.5 is not 100 %",
        "communications_log": ["the window is agreed with the destination owner"],
        "go": true,
    })
}

/// The sponsor's QA sign-off document (read, hashed and archived by the host),
/// then the act signed twice over the same hash (docs/22 §6.1), validated
/// against the schema the repository ships.
fn close_project(host: &Host, project_id: &str) -> Value {
    let evidence = host
        .data_root
        .join(format!("evidence-{project_id}-uat-sampling.txt"));
    let bytes = b"the UAT sampling plan and its result of IST-1";
    std::fs::write(&evidence, bytes).expect("the evidence document is written");
    call(
        host,
        "signoff.attach",
        json!({
            "project_id": project_id,
            "role": "sponsor_qa",
            "reference": "UAT-IST-0001",
            "document_path": evidence.to_string_lossy(),
            "document_hash": crucible_core::hash::Hash::of(bytes).to_b3(),
        }),
    );
    // The first signature builds and signs the act; the project stays OPEN.
    let first = call(
        host,
        "project.close",
        json!({
            "project_id": project_id,
            "retain_extract": false,
            "test_records_reason": "the records of the rehearsal stay in the simulated test vault",
        }),
    );
    assert_eq!(first["signatures"], 1, "the first signature leaves it open");
    assert_eq!(first["state"], "OPEN");
    let closed = call(host, "project.close", json!({ "project_id": project_id }));
    assert_eq!(
        closed["signatures"], 2,
        "the second call is the second signature"
    );
    assert_eq!(
        closed["act_hash"], first["act_hash"],
        "the same act is signed twice"
    );
    let schema = crucible_core::schema::Schema::from_json(
        &std::fs::read_to_string(repo_root().join("schemas/close_act.v1.json"))
            .expect("schemas/close_act.v1.json is read"),
    )
    .expect("the schema compiles");
    schema
        .validate(&closed["act"])
        .expect("the close act conforms to schemas/close_act.v1.json");
    closed
}

#[test]
#[ignore = "needs testdata/V_ist/vault.db (python -m crucible_testdata V_ist) and the pinned Python"]
fn r_ist_runs_from_the_host_to_the_close_act() {
    let vault = repo_root().join("testdata/V_ist/vault.db");
    assert!(
        vault.is_file(),
        "testdata/V_ist/vault.db is missing: run `python -m crucible_testdata V_ist`"
    );
    let root = scratch("host-run-r-ist");
    let host = host(&root, TestProbes::default());
    let target_db = root.join("target").join("vault.db");
    std::fs::create_dir_all(target_db.parent().expect("a parent")).expect("the target directory");
    std::fs::copy(&vault, &target_db).expect("the target is copied");
    let config = write_config(&root, &target_db);

    call(
        &host,
        "project.create",
        json!({ "project_id": PROJECT, "config_path": config.to_string_lossy() }),
    );
    let extracted = call(
        &host,
        "extract.start",
        json!({ "project_id": PROJECT, "config_path": config.to_string_lossy() }),
    );
    println!(
        "R_ist: extract objects={} rows={}",
        extracted["totals"]["objects"], extracted["totals"]["rows"]
    );
    assert_eq!(extracted["totals"]["objects"], 9, "the nine IST forms");
    assert_eq!(
        extracted["totals"]["rows"], 6831,
        "759 patients over nine forms"
    );
    let extract_hash = extracted["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();

    let run = call(
        &host,
        "run.create",
        json!({ "project_id": PROJECT, "extract": extract_hash }),
    );
    let run_id = run["run_id"].as_str().expect("a run id").to_string();
    let params = json!({ "project_id": PROJECT, "run_id": run_id });

    call(&host, "contract.snapshot", params.clone());
    let sites = call(&host, "site.register", params.clone());
    println!("R_ist: site.register -> {sites}");
    let planned = call(&host, "gate.plan", params.clone());
    println!("R_ist: gate.plan -> {}", planned["stage"]);
    let state = call(&host, "run.state", params.clone());
    let plan_hash = state["artifacts"]["PLANNED"]["digests"]["plan_hash"]
        .as_str()
        .expect("a plan hash")
        .to_string();
    println!(
        "R_ist: PLANNED counts {}",
        state["artifacts"]["PLANNED"]["counts"]
    );
    signoff1_after_acking(&host, PROJECT, &run_id, &plan_hash);
    for method in [
        "gate.transform",
        "gate.check",
        "gate.rehearse",
        "gate.signoff2",
    ] {
        let answer = call(&host, method, params.clone());
        println!("R_ist: {method} -> {}", answer["stage"]);
    }
    call(&host, "gate.cutover", cutover(PROJECT, &run_id));
    for method in ["gate.load", "gate.verify", "gate.report", "gate.close"] {
        let answer = call(&host, method, params.clone());
        println!("R_ist: {method} -> {}", answer["stage"]);
    }

    let closed = close_project(&host, PROJECT);
    assert_eq!(closed["state"], "CLOSED", "the project is closed");
    let machine = call(&host, "run.state", params);
    for stage in ["TRANSFORMED", "CHECKED", "LOADED", "VERIFIED", "REPORTED"] {
        println!(
            "R_ist: {stage} counts {}",
            machine["artifacts"][stage]["counts"]
        );
    }
    println!(
        "R_ist: final_row_status {}",
        serde_json::to_string(&closed["act"]["final_row_status"]).unwrap_or_default()
    );
    assert_eq!(
        machine["artifacts"]["TRANSFORMED"]["digests"]["auditor2_independent"], "true",
        "GATE 3.2 was decided by the independent Auditor 2"
    );
}
