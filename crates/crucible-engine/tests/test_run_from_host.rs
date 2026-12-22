//! A complete run **from the host**, set by set, compared with `EXPECTED.json`
//! (docs/22 §8, docs/25 §8; the owner's order, item 1).
//!
//! Every step is a host method over the named pipe's `dispatch`: the harness
//! plays the scripted human of the set's `decisions.json` and never calls a
//! library of `crucible-pipeline` directly.
//!
//! ```text
//! project.create → extract.start → run.create
//!   → gate.plan → design_change.apply (each approved change) → gate.plan
//!   → gate.signoff1 → gate.transform → gate.check → gate.rehearse
//!   → gate.signoff2 → gate.cutover → gate.load → gate.verify
//!   → gate.report → gate.close
//! ```
//!
//! The sets are regenerated and not committed (docs/25 §6.1), so the tests are
//! `#[ignore]`d; `cargo xtask fixtures` runs them.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::*;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};

/// One comparison with `EXPECTED.json`.
struct Check {
    name: String,
    actual: Value,
    expected: Value,
    /// `false` when the figure is known not to be produced yet: it is printed
    /// and listed, never silently passed.
    must: bool,
}

fn call(host: &crucible_engine::host::Host, method: &str, params: Value) -> Value {
    let response: Response = host.dispatch(&actor(), &Request::new(1, method, params));
    match (response.error, response.result) {
        (None, Some(result)) => result,
        (error, _) => panic!("{method} refused: {error:?}"),
    }
}

/// The text of a refused call, for the negative checks.
fn refused_text(host: &crucible_engine::host::Host, method: &str, params: Value) -> String {
    let response = host.dispatch(&actor(), &Request::new(1, method, params));
    let error = response
        .error
        .unwrap_or_else(|| panic!("{method} was not refused"));
    serde_json::to_value(error)
        .expect("the error serialises")
        .to_string()
}

/// Signs off 1 after refusing the signature while an acknowledgement is
/// missing (docs/04 §2.16, second audit item 6), then acknowledging every
/// required evidence item through the host.
fn signoff1_after_acking(
    host: &crucible_engine::host::Host,
    project_id: &str,
    run_id: &str,
    plan_hash: &str,
) {
    let base = json!({ "project_id": project_id, "run_id": run_id });
    let required = call(host, "evidence.required", base.clone());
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

/// The go/no-go the scripted human declares at the cutover (docs/22 §9).
///
/// The freeze of A, the window, the throughput the rehearsal measured, the
/// access control the destination owner granted, the rollback criteria and the
/// communications log are **declarations**: the engine reads none of them from
/// the run's evidence and refuses a `GO` that cannot load.
fn declare_cutover(host: &crucible_engine::host::Host, project_id: &str, run_id: &str) -> Value {
    call(host, "gate.cutover", cutover_params(project_id, run_id))
}

fn cutover_params(project_id: &str, run_id: &str) -> Value {
    json!({
            "project_id": project_id,
            "run_id": run_id,
            "freeze_declared_by": "DOM\\jbolado",
            "freeze_reference": "CHG-0001",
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

/// Closes the project: the sponsor's QA attaches its sign-off and the act is
/// signed **twice** — a Supervisor's signature and a Release's — over the same
/// act (docs/22 §6.1, H-247). The act names every run of the project.
///
/// The act the host returns is validated here against the schema file **the
/// repository ships**, so that every run of every set asserts that its act
/// conforms before it is signed (docs/20 preamble).
fn close_project(host: &crucible_engine::host::Host, project_id: &str) -> Value {
    let evidence = host
        .data_root
        .join(format!("evidence-{project_id}-uat-sampling.txt"));
    let bytes = b"the UAT sampling plan and its result";
    std::fs::write(&evidence, bytes).expect("the evidence document is written");
    call(
        host,
        "signoff.attach",
        json!({
            "project_id": project_id,
            "role": "sponsor_qa",
            "reference": "UAT-SAMPLING-0001",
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
    assert_eq!(
        first["signatures"], 1,
        "the first call signs the act and waits for the second signature"
    );
    assert_eq!(
        first["state"], "OPEN",
        "the project is not closed by one signature (docs/22 §6.1)"
    );
    // The second signature reviews **the same act** — the same hash — and
    // closes the project.
    let closed = call(host, "project.close", json!({ "project_id": project_id }));
    assert_eq!(
        closed["signatures"], 2,
        "the second call is the second signature"
    );
    assert_eq!(
        closed["act_hash"], first["act_hash"],
        "the second signature reviews the same act, byte for byte"
    );
    let schema = crucible_core::schema::Schema::from_json(
        &std::fs::read_to_string(repo_root().join("schemas/close_act.v1.json"))
            .expect("schemas/close_act.v1.json is read"),
    )
    .expect("the schema compiles");
    schema
        .validate(&closed["act"])
        .expect("the close act of the project conforms to schemas/close_act.v1.json");
    closed
}

/// The queries of `queries.csv` raised on a whole form: the target has no query
/// without an item (docs/23 §6.4).
fn form_level_queries(set: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(set.join("source/queries.csv")).expect("queries.csv");
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
    let at = |name: &str| header.iter().position(|column| *column == name);
    let (id, level) = (at("QUERYID").expect("QUERYID"), at("LEVEL").expect("LEVEL"));
    // Both columns come before the free text, so a comma in it does not matter.
    lines
        .map(|line| line.split(',').collect::<Vec<_>>())
        .filter(|cells| cells.get(level) == Some(&"FORM"))
        .filter_map(|cells| cells.get(id).map(|id| Value::from(*id).to_string()))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// What the close leaves on disk: the register lists exactly the queries and
/// the attributes the set expects, one by one; every act is signed and every
/// gate is in the chain; and an act that is changed, or loses its signature,
/// fails the verification.
fn assert_close_documents(
    name: &str,
    host: &crucible_engine::host::Host,
    project_id: &str,
    set: &Path,
) {
    // A variant with no figures of its own is held to what its set states.
    let expected = if set.join("EXPECTED.json").is_file() {
        &expected_of(set)
    } else {
        &expected_of(&set.join("../.."))
    };
    let project = host.data_root.join("projects").join(project_id);
    let read = |path: &Path| -> Value {
        serde_json::from_slice(&std::fs::read(path).expect("the document is read"))
            .expect("the document is JSON")
    };
    let register = read(&project.join("archive").join("loss_register.json"));
    let of = |document: &Value, category: &str, key: &str| -> Vec<String> {
        let mut out: Vec<String> = document
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| entry["category"] == category)
            .map(|entry| entry["source"][key].to_string())
            .collect();
        out.sort();
        out
    };
    let queries = of(&register["entries"], "query", "query_id");
    // A set with no oracle load (docs/25 §5A.5) states no engine outcome: its
    // queries that do not travel are the ones the source asks of a whole form.
    let no_oracle = expected["pairs"].as_array().is_some_and(Vec::is_empty);
    if no_oracle {
        assert_eq!(queries, form_level_queries(set), "{name}");
    } else {
        assert_eq!(
            queries.len() as u64,
            expected["queries"]["not_transferable"]
                .as_u64()
                .unwrap_or(0)
                + expected["queries"]["orphaned"].as_u64().unwrap_or(0),
            "{name}: the register lists the queries that do not travel and no other"
        );
    }
    // Every column the register lists is addressed: its dataset, its name and
    // how many rows it has, once.
    let mut columns = std::collections::BTreeSet::new();
    for entry in register["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["category"] == "data_item")
    {
        let source = &entry["source"];
        assert!(
            source["object"]
                .as_str()
                .is_some_and(|object| !object.is_empty()),
            "{name}: the register names no dataset: {entry}"
        );
        assert!(
            entry["count"].as_u64().is_some_and(|rows| rows > 0),
            "{name}: the register counts no row: {entry}"
        );
        assert!(
            columns.insert(format!("{}.{}", source["object"], source["column"])),
            "{name}: the register lists a column twice: {entry}"
        );
    }
    let listed = &expected["exclusion_register"]["list"];
    if listed.is_array() {
        assert_eq!(queries, of(listed, "query", "query_id"), "{name}");
        assert_eq!(
            of(&register["entries"], "attribute", "attributes_row"),
            of(listed, "attribute", "attributes_row"),
            "{name}: the attributes that do not travel"
        );
    }

    let verify =
        || call(host, "audit.verify", json!({ "project_id": project_id }))["report"].clone();
    let report = verify();
    assert_eq!(report["result"], "OK", "{name}: {report}");
    let run = project.join("runs").join("run_1");
    for act in [
        "signoff1.json",
        "signoff2.json",
        "cutover.json",
        "report.json",
    ] {
        assert!(
            read(&run.join(act))["signature"].is_string(),
            "{name}: {act} is signed"
        );
    }
    let chain = std::fs::read_to_string(project.join("audit").join("chains").join("project.jsonl"))
        .expect("the chain of the project");
    for stage in [
        "PLANNED",
        "SIGNED_OFF_1",
        "TRANSFORMED",
        "CHECKED",
        "REHEARSED",
        "CUTOVER",
        "LOADED",
        "VERIFIED",
        "REPORTED",
    ] {
        assert!(
            chain.contains(&format!("\"stage\":\"{stage}\"")),
            "{name}: {stage} is in the chain"
        );
    }
    let act = run.join("signoff2.json");
    let signed = std::fs::read(&act).expect("the act is read");
    let mut changed = read(&act);
    changed["actor"] = json!("S-1-5-21-9-9999");
    let mut unsigned = read(&act);
    unsigned
        .as_object_mut()
        .expect("an object")
        .remove("signature");
    for document in [changed, unsigned] {
        std::fs::write(&act, document.to_string()).expect("the act is changed");
        let answer = host.dispatch(
            &actor(),
            &crucible_engine::rpc::Request::new(
                1,
                "audit.verify",
                json!({ "project_id": project_id }),
            ),
        );
        assert!(
            answer
                .result
                .is_none_or(|result| result["report"]["result"] != "OK"),
            "{name}: an act that changed does not verify"
        );
    }
    std::fs::write(&act, signed).expect("the act goes back");
}

fn toml_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

/// Writes the configuration of a set: the project's own sections plus the
/// `[study]` section the gates read (IMPLEMENTATION_NOTES.md D-171).
#[allow(clippy::too_many_arguments)]
fn write_study_config(
    root: &Path,
    project_id: &str,
    set: &Path,
    template: &str,
    rulepack: Option<&str>,
    seed: Option<&str>,
    bindings: Option<&str>,
    sites: Option<&Path>,
    design: &Path,
    design_changes: Option<&Path>,
    target_db: &Path,
    python: &str,
    pythonpath: &Path,
    rows_per_block: u64,
) -> PathBuf {
    let path = root.join(format!("{project_id}.toml"));
    // An absent key is **omitted**: an empty value is not TOML.
    let optional = |key: &str, value: Option<&str>| match value {
        Some(value) => format!("{key} = \"{}\"\n", value.replace('\\', "\\\\")),
        None => String::new(),
    };
    let text = format!(
        r#"schema = "crucible.config.v1"

[semantics]
rows_per_block = {rows_per_block}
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
timezone = "Europe/Madrid"
path = "{source}"

[runtime]
project = "{project_id}"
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
idempotency_domain = "{project_id} x vault-test"
target_application = "vault-edc"
sink = "sink_edc_migrator_package"
source_profile = "generic_odm"
source_profile_version = 1
mapping_template = "generic_odm/cdash-core@3"

[project.identity_prod]
kind = "File"
dsn = "{target_db}"
api_version = "26.1"
hosts = []

[project.identity_prod.extra]
study = "{project_id}"
cde_file = "{design}"

[project.identity_test]
kind = "File"
dsn = "{target_db}"
api_version = "26.1"
hosts = []

[project.identity_test.extra]
study = "{project_id}"
environment = "test"
cde_file = "{design}"

[study]
template = "{template}"
{rulepack}{seed}{bindings}design = "{design}"
{sites}{design_changes}source_system = "CRUCIBLE"
target_kind = "simulated"
target_python = "{python}"
target_module = "vaultsim"
target_pythonpath = "{pythonpath}"
target_db = "{target_db}"
"#,
        unicode = crucible_core::UNICODE_VERSION,
        source = toml_path(&set.join("source")),
        root = toml_path(root),
        template = toml_path(&set.join(template)),
        rulepack = optional(
            "rulepack",
            rulepack.map(|path| toml_path(&set.join(path))).as_deref(),
        ),
        seed = optional(
            "rulepack_seed",
            seed.map(|path| toml_path(&set.join(path))).as_deref()
        ),
        bindings = optional(
            "bindings",
            bindings.map(|path| toml_path(&set.join(path))).as_deref(),
        ),
        sites = optional("sites", sites.map(toml_path).as_deref()),
        design = toml_path(design),
        design_changes = optional("design_changes", design_changes.map(toml_path).as_deref()),
        target_db = toml_path(target_db),
        python = python.replace('\\', "\\\\"),
        pythonpath = toml_path(pythonpath),
    );
    std::fs::write(&path, text).expect("the configuration is written");
    path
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

/// Removes the keys whose value is `null`, so that an absent decision field is
/// absent and not a null the typed decision would refuse.
fn without_nulls(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, item)| !item.is_null())
                .map(|(key, item)| (key.clone(), without_nulls(item)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_nulls).collect()),
        other => other.clone(),
    }
}

/// The typed declarations a set adds to the plan beyond its `decisions.json`:
/// the load plan of docs/10 §0.3.5 and the typed `LoadDependency` of
/// docs/23 §2.3. A_control and B_poor declare neither (one load).
#[derive(Default)]
struct PlanExtras {
    /// The load plan (`{ "loads": [ … ] }`), recorded with `plan.declare`.
    load_plan: Option<Value>,
    /// The typed load dependency, recorded with `plan.declare`.
    dependency: Option<Value>,
}

impl PlanExtras {
    /// The `plan.declare` calls an extras set adds, after the scripted
    /// decisions of the plan.
    fn declarations(&self) -> Option<Value> {
        if self.load_plan.is_none() && self.dependency.is_none() {
            return None;
        }
        let mut params = serde_json::Map::new();
        if let Some(plan) = &self.load_plan {
            params.insert("load_plan".to_string(), plan.clone());
        }
        if let Some(dependency) = &self.dependency {
            params.insert(
                "load_dependencies".to_string(),
                Value::Array(vec![dependency.clone()]),
            );
        }
        Some(Value::Object(params))
    }
}

/// Records the scripted decisions of a set through the host methods, as the
/// named identities of its `decisions.json` (docs/25 §4.3).
///
/// The declarations and the policies belong to the plan and are recorded
/// before GATE 2; the amendments, the row decisions, the column decisions and
/// the external sign-offs are recorded after sign-off 1 and before GATE 3.
fn record_decisions(
    host: &crucible_engine::host::Host,
    project_id: &str,
    run_id: &str,
    set: &Path,
    extras: &PlanExtras,
) {
    let text = std::fs::read_to_string(set.join("decisions.json")).expect("decisions.json");
    let decisions: Value = serde_json::from_str(&text).expect("the decisions parse");
    if decisions.get("decisions").is_some() {
        record_all(
            host,
            project_id,
            run_id,
            c_decisions_before_plan(&decisions),
        );
        if let Some(mut params) = extras.declarations() {
            if let Some(object) = params.as_object_mut() {
                object.insert("project_id".to_string(), json!(project_id));
                object.insert("run_id".to_string(), json!(run_id));
            }
            call(host, "plan.declare", params);
        }
        return;
    }
    let declarations = &decisions["plan_declarations"];
    let mut declared = serde_json::Map::new();
    declared.insert("project_id".to_string(), json!(project_id));
    declared.insert("run_id".to_string(), json!(run_id));
    declared.insert(
        "did_not_occur".to_string(),
        declarations["did_not_occur"].clone(),
    );
    declared.insert(
        "load_dependencies".to_string(),
        declarations["load_dependencies"].clone(),
    );
    declared.insert(
        "query_status_map".to_string(),
        declarations["query_status_map"].clone(),
    );
    // The rule of the events that did not occur (C_massive's DNO_EVENTS,
    // docs/04 §2.17.3): a set that declares it declares every scheduled event
    // with no instance, not a list of subjects.
    if !declarations["did_not_occur_rule"].is_null() {
        declared.insert(
            "did_not_occur_rule".to_string(),
            declarations["did_not_occur_rule"].clone(),
        );
    }
    call(host, "plan.declare", Value::Object(declared));
    if let Some(mut params) = extras.declarations() {
        if let Some(object) = params.as_object_mut() {
            object.insert("project_id".to_string(), json!(project_id));
            object.insert("run_id".to_string(), json!(run_id));
        }
        call(host, "plan.declare", params);
    }
    for policy in decisions["policies"].as_array().into_iter().flatten() {
        call(
            host,
            "policy.decide",
            json!({ "project_id": project_id, "run_id": run_id, "policy": without_nulls(policy) }),
        );
    }
    println!(
        "decisions: {} policies, {} amendments, {} rows, {} columns, {} sponsor",
        decisions["policies"].as_array().map(Vec::len).unwrap_or(0),
        decisions["amendments"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
        decisions["row_decisions"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
        decisions["column_decisions"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
        decisions["sponsor_decisions"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
    );
}

/// The scripted decisions of C_massive, whose `decisions.json` is one array
/// of decisions, each with its own `kind` (docs/25 §4.3, §6.1).
///
/// The functions below build the **host method and its parameters**; they read
/// no run, so a test can check them against the typed decisions the host
/// records without running the set.
fn c_decisions_before_plan(decisions: &Value) -> Vec<(&'static str, Value)> {
    let mut out = Vec::new();
    for decision in decisions["decisions"].as_array().into_iter().flatten() {
        let kind = decision["kind"].as_str().unwrap_or_default();
        match kind {
            // The rule of the events that did not occur (docs/04 §2.17.3).
            "plan" if decision["decision"] == json!("did_not_occur") => out.push((
                "plan.declare",
                json!({
                    "did_not_occur_rule": {
                        "scope": decision["scope"],
                        "reason": decision["reason"],
                    },
                }),
            )),
            // A date policy: `CHANGE_OPS` + `date-dmy` for the sites it names.
            "policy" => out.push((
                "policy.decide",
                json!({
                    "policy": {
                        "id": decision["id"],
                        "kind": "date_policy",
                        "scope": decision["scope"],
                        "rule": decision["op"],
                        "role": decision["role"],
                    },
                }),
            )),
            _ => {}
        }
    }
    out
}

/// The decisions of C_massive that follow sign-off 1: the amendments (one of
/// them is the `assign_unscheduled` policy in force), the two corrected rows
/// and the column that is not carried.
fn c_decisions_after_signoff1(decisions: &Value) -> Vec<(&'static str, Value)> {
    let mut out = Vec::new();
    for decision in decisions["decisions"].as_array().into_iter().flatten() {
        let kind = decision["kind"].as_str().unwrap_or_default();
        match kind {
            "amendment" if decision["op"] == json!("assign_unscheduled") => {
                // The amendment of the pattern is the policy in force
                // (docs/21 §0.7, H-250). Its parameters are the operation; the
                // operation names itself (`op`), which the set's `params` does
                // not repeat.
                let mut operation = decision["params"].as_object().cloned().unwrap_or_default();
                operation.insert("op".to_string(), json!("assign_unscheduled"));
                out.push((
                    "policy.decide",
                    json!({
                        "policy": {
                            "id": decision["id"],
                            "kind": "CHANGE_OPS",
                            "pattern": decision["scope"]["reason_code"],
                            "scope": { "dataset": decision["scope"]["dataset"] },
                            "operation": Value::Object(operation),
                            "role": decision["role"],
                        },
                    }),
                ));
            }
            "amendment" => {
                let profile = decision["profile"].as_str().unwrap_or_default();
                let (before, after) = profile.split_once(" -> ").unwrap_or((profile, profile));
                out.push((
                    "amendment.apply",
                    json!({
                        "amendment": {
                            "id": decision["id"],
                            "action": decision["decision"],
                            "kind": decision["op"],
                            "scope": decision["scope"],
                            "profile_before": before,
                            "profile_after": after,
                            "role": decision["role"],
                        },
                    }),
                ));
            }
            "review-rows" => {
                // The rows the review corrected; the rows it placed are placed
                // by the policy P-026, not row by row.
                for row in decision["rows"].as_array().into_iter().flatten() {
                    if row["decision"] != json!("CORRECT") {
                        continue;
                    }
                    out.push((
                        "row.decide",
                        json!({
                            "decision": {
                                "dataset": row["dataset"],
                                "xpt_row": row["xpt_row"],
                                "action": "CORRECT",
                                "value": { "event": row["corrected"]["event"] },
                                "record_id": row["record_id"],
                                "subject": row["subject"],
                                "reason_code": decision["reason_code"],
                            },
                        }),
                    ));
                }
            }
            "column" => out.push((
                "column.decide",
                json!({
                    "decision": {
                        "dataset": "DM",
                        "column": "AGE",
                        "reason_code": decision["decision"],
                        "triage": decision["triage"],
                        "action": decision["decision"],
                    },
                }),
            )),
            _ => {}
        }
    }
    // The columns a set triaged by a rule across datasets, which the engine
    // cannot evaluate: a person declares them, and sign-off 2 asks for that
    // declaration (A_control's `DM.DTHFL` and `QS.QSDAT`, docs/25 §3.6).
    for triage in decisions["triage"].as_array().into_iter().flatten() {
        out.push((
            "column.decide",
            json!({
                "decision": {
                    "dataset": triage["dataset"],
                    "column": triage["column"],
                    "reason_code": "NO_TARGET_ITEM",
                    "triage": triage["triage_class"],
                    "source_outcome": "NO_INFORMATION",
                    "action": "INTENTIONAL_DROP",
                },
            }),
        ));
    }
    out
}

/// Records what the builders return, under the run of the decisions.
fn record_all(
    host: &crucible_engine::host::Host,
    project_id: &str,
    run_id: &str,
    methods: Vec<(&'static str, Value)>,
) {
    for (method, mut params) in methods {
        if let Some(object) = params.as_object_mut() {
            object.insert("project_id".to_string(), json!(project_id));
            object.insert("run_id".to_string(), json!(run_id));
        }
        call(host, method, params);
    }
}

/// Records the decisions that follow sign-off 1.
fn record_decisions_after_signoff1(
    host: &crucible_engine::host::Host,
    project_id: &str,
    run_id: &str,
    set: &Path,
) {
    let text = std::fs::read_to_string(set.join("decisions.json")).expect("decisions.json");
    let decisions: Value = serde_json::from_str(&text).expect("the decisions parse");
    if decisions.get("decisions").is_some() {
        record_all(
            host,
            project_id,
            run_id,
            c_decisions_after_signoff1(&decisions),
        );
        return;
    }
    for amendment in decisions["amendments"].as_array().into_iter().flatten() {
        call(
            host,
            "amendment.apply",
            json!({
                "project_id": project_id,
                "run_id": run_id,
                "amendment": without_nulls(amendment),
            }),
        );
    }
    for row in decisions["row_decisions"].as_array().into_iter().flatten() {
        let cell = &row["cells"][0];
        let mut decision = without_nulls(row).as_object().cloned().unwrap_or_default();
        decision.insert("dataset".to_string(), cell["dataset"].clone());
        decision.insert("xpt_row".to_string(), cell["xpt_row"].clone());
        decision.remove("defect");
        call(
            host,
            "row.decide",
            json!({
                "project_id": project_id,
                "run_id": run_id,
                "decision": Value::Object(decision),
            }),
        );
    }
    for column in decisions["column_decisions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        call(
            host,
            "column.decide",
            json!({
                "project_id": project_id,
                "run_id": run_id,
                "decision": without_nulls(column),
            }),
        );
    }
    for sponsor in decisions["sponsor_decisions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        call(
            host,
            "sponsor.signoff",
            json!({
                "project_id": project_id,
                "run_id": run_id,
                "decision": without_nulls(sponsor),
            }),
        );
    }
}

/// What a run produced, read from the machine.
struct RunResult {
    machine: Value,
    /// The project's close act, when the step signed it.
    act: Value,
}

impl RunResult {
    /// A result that did not sign an act (a run driven on its own).
    fn without_act(machine: Value) -> RunResult {
        RunResult {
            machine,
            act: Value::Null,
        }
    }
    fn count(&self, stage: &str, name: &str) -> u64 {
        self.machine["artifacts"][stage]["counts"][name]
            .as_u64()
            .unwrap_or(0)
    }
    fn digest(&self, stage: &str, name: &str) -> String {
        self.machine["artifacts"][stage]["digests"][name]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// Asserts what the order of block 21 asks the artifacts to say: GATE 3.2 was
/// decided by an **independent** Auditor 2, and the artifact says which
/// implementation it was (docs/04 §3.2.1).
fn assert_auditor2_is_independent(name: &str, result: &RunResult) {
    assert_eq!(
        result.digest("TRANSFORMED", "auditor2_independent"),
        "true",
        "{name}: the artifacts must say auditor2_independent = true"
    );
    assert_eq!(
        result.digest("TRANSFORMED", "auditor2_implementation"),
        "verifier-py",
        "{name}: Auditor 2 is the independent implementation in Python"
    );
}

/// Where a set runs: its own project root and host, and the destination it
/// loads into.
///
/// A standalone run gets a fresh copy of `V_vault/vault.db`; the resident run
/// (H-253) hands every step the **same** copy and the migration its loads
/// count against.
struct SetTarget<'a> {
    root: &'a Path,
    host: &'a crucible_engine::host::Host,
    target_db: &'a Path,
    /// The study migration the loads of the step count against (S11 budget per
    /// migration, docs/25 §8.4).
    migration: Option<&'a str>,
    /// Where the `target.snapshot` of the step is written (`before.json`,
    /// `after.json`): the per-casebook non-regression of a resident run.
    snapshots: Option<&'a Path>,
}

/// Runs one set from the host and returns what the machine recorded.
#[allow(clippy::too_many_arguments)]
fn run_set(
    name: &str,
    project_id: &str,
    set: &Path,
    template: &str,
    rulepack: Option<&str>,
    seed: Option<&str>,
    bindings: Option<&str>,
    sites: Option<&Path>,
    design_changes: Option<&Path>,
    changes: &[&str],
    rows_per_block: u64,
    extras: &PlanExtras,
) -> (PathBuf, crucible_engine::host::Host, RunResult) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());

    // A fresh copy of the target for this run (docs/25 §8.2).
    let target_db = root.join("target").join("vault.db");
    std::fs::create_dir_all(target_db.parent().expect("a parent")).expect("the target directory");
    std::fs::copy(repo_root().join("testdata/V_vault/vault.db"), &target_db)
        .expect("the target is copied");
    let target = SetTarget {
        root: &root,
        host: &host,
        target_db: &target_db,
        migration: None,
        snapshots: None,
    };
    let result = run_set_at(
        &target,
        name,
        project_id,
        set,
        template,
        rulepack,
        seed,
        bindings,
        sites,
        design_changes,
        changes,
        rows_per_block,
        extras,
    );
    (root, host, result)
}

/// Runs one set from the host against the destination a [`SetTarget`] names.
#[allow(clippy::too_many_arguments)]
fn run_set_at(
    target: &SetTarget,
    name: &str,
    project_id: &str,
    set: &Path,
    template: &str,
    rulepack: Option<&str>,
    seed: Option<&str>,
    bindings: Option<&str>,
    sites: Option<&Path>,
    design_changes: Option<&Path>,
    changes: &[&str],
    rows_per_block: u64,
    extras: &PlanExtras,
) -> RunResult {
    let root = target.root;
    let host = target.host;
    let (python, pythonpath) = double();

    let config = write_study_config(
        root,
        project_id,
        set,
        template,
        rulepack,
        seed,
        bindings,
        sites,
        &repo_root().join("testdata/V_vault/cde.json"),
        design_changes,
        target.target_db,
        &python,
        &pythonpath,
        rows_per_block,
    );
    call(
        host,
        "project.create",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    let extracted = call(
        host,
        "extract.start",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    let extract_hash = extracted["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();
    println!(
        "{name}: extract {extract_hash} objects={} rows={}",
        extracted["totals"]["objects"], extracted["totals"]["rows"]
    );
    let run = call(
        host,
        "run.create",
        json!({ "project_id": project_id, "extract": extract_hash }),
    );
    let run_id = run["run_id"].as_str().expect("a run id").to_string();
    println!("{name}: {run_id}");
    let params = json!({ "project_id": project_id, "run_id": run_id });
    call(
        host,
        "contract.snapshot",
        json!({ "project_id": project_id, "run_id": run_id }),
    );
    // The migration the loads of this step count against (H-253), and the state
    // of the resident before the step touches it.
    if let Some(migration) = target.migration {
        let answer = call(host, "migration.set", {
            let mut params = params.clone();
            params["migration_id"] = json!(migration);
            params
        });
        println!("{name}: migration {}", answer["migration"]);
    }
    if let Some(directory) = target.snapshots {
        std::fs::create_dir_all(directory).expect("the snapshot directory");
        let snap = call(host, "target.snapshot", params.clone());
        println!(
            "{name}: snapshot before {} casebooks, version {}",
            snap["casebooks"], snap["casebook_version"]
        );
        std::fs::write(
            directory.join("before.json"),
            serde_json::to_vec(&snap).expect("the snapshot serialises"),
        )
        .expect("the snapshot is written");
    }

    // The sites of the set, then GATE 2 on the base design.
    call(host, "site.register", params.clone());
    if set.join("decisions.json").exists() {
        record_decisions(host, project_id, &run_id, set, extras);
    }
    call(host, "gate.plan", params.clone());
    // The approved design changes, then GATE 2 again on the new design.
    for change in changes {
        let apply = json!({ "project_id": project_id, "run_id": run_id, "change_id": change });
        let error = refused_text(host, "design_change.apply", apply);
        assert!(
            error.contains("DESIGN_CHANGE_APPROVED") || error.contains("approved"),
            "a design change is not applied without its approval event: {error}"
        );
        call(
            host,
            "design_change.approve",
            json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
        );
        let applied = call(
            host,
            "design_change.apply",
            json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
        );
        println!(
            "{name}: design change {change} -> casebook version {} ({})",
            applied["casebook_version"], applied["verification"]
        );
    }
    if !changes.is_empty() {
        call(host, "gate.plan", params.clone());
    }

    let plan_hash = call(host, "run.state", params.clone())["artifacts"]["PLANNED"]["digests"]
        ["plan_hash"]
        .as_str()
        .expect("a plan hash")
        .to_string();
    signoff1_after_acking(host, project_id, &run_id, &plan_hash);
    if set.join("decisions.json").exists() {
        record_decisions_after_signoff1(host, project_id, &run_id, set);
    }
    for method in [
        "gate.transform",
        "gate.check",
        "gate.rehearse",
        "gate.signoff2",
    ] {
        let answer = call(host, method, params.clone());
        println!("{name}: {method} -> {}", answer["stage"]);
    }
    declare_cutover(host, project_id, &run_id);
    for method in ["gate.load", "gate.verify", "gate.report", "gate.close"] {
        let answer = call(host, method, params.clone());
        println!("{name}: {method} -> {}", answer["stage"]);
    }
    assert_packages_and_readback_are_sealed(name, root, project_id, &run_id);
    if let Some(directory) = target.snapshots {
        let snap = call(host, "target.snapshot", params.clone());
        println!(
            "{name}: snapshot after {} casebooks, version {}",
            snap["casebooks"], snap["casebook_version"]
        );
        std::fs::write(
            directory.join("after.json"),
            serde_json::to_vec(&snap).expect("the snapshot serialises"),
        )
        .expect("the snapshot is written");
    }
    // The project's act, signed once over every run of the project
    // (docs/22 §6.1): it is refused while a required sign-off is missing. It is
    // the last thing the step does — nothing follows a closed project.
    let closed = close_project(host, project_id);
    println!(
        "{name}: project.close -> {} runs={} sign-offs={}",
        closed["state"],
        closed["act"]["runs"].as_array().map(Vec::len).unwrap_or(0),
        closed["act"]["external_signoffs"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0)
    );
    assert_close_documents(name, host, project_id, set);
    let machine = call(host, "run.state", params);
    let result = RunResult {
        machine,
        act: closed["act"].clone(),
    };
    assert_auditor2_is_independent(name, &result);
    result
}

/// Every file the target double read or wrote for the run is encrypted at rest:
/// the data files of the packages (the manifests stay readable) and the
/// readback extracts. No plaintext copy staged for the double is left behind
/// (docs/14 §4.1, §4.2).
fn assert_packages_and_readback_are_sealed(
    name: &str,
    root: &Path,
    project_id: &str,
    run_id: &str,
) {
    fn walk(directory: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path);
                }
            }
        }
    }
    let run_dir = root
        .join("projects")
        .join(project_id)
        .join("runs")
        .join(run_id);
    let mut files = Vec::new();
    for part in [
        run_dir.join("package"),
        run_dir.join("rehearsal").join("extract"),
        run_dir.join("readback").join("extract"),
    ] {
        walk(&part, &mut files);
    }
    let data_files: Vec<&PathBuf> = files
        .iter()
        .filter(|path| !path.ends_with("crucible_manifest.json"))
        .collect();
    assert!(
        data_files
            .iter()
            .any(|path| path.extension().is_some_and(|ext| ext == "csv")),
        "{name}: the run wrote no package or extract CSV"
    );
    for path in &data_files {
        let bytes = std::fs::read(path).expect("a file of the run is readable");
        assert!(
            bytes.starts_with(b"age-encryption.org/v1\n"),
            "{name}: {} is in clear",
            path.display()
        );
    }
    let staged: Vec<String> = std::fs::read_dir(root.join("tmp"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .filter(|entry| entry.starts_with("package-"))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        staged.is_empty(),
        "{name}: staged packages are left: {staged:?}"
    );
    println!(
        "{name}: {} package and readback files are encrypted at rest",
        data_files.len()
    );
}

/// Compares the project's **close act** against `EXPECTED.json`, pair by pair
/// (docs/22 §6.3, block 22b).
///
/// The act's `final_row_status` is the state of the rows the **destination**
/// confirmed, per pair. `EXPECTED.json` states the same for the set, so the two
/// must agree — including `ARCHIVED_ONLY`, which is where the rows of a casebook
/// V already holds end up (BP-31), and `NOT_SENT`, which is exactly the rows a
/// decision proves absent (H-250).
///
/// A project with a corrective child (`project_runs > 1`) closes with the rows
/// its child settled **loaded** (H-181): `EXPECTED.json` states the parent's
/// state, where those rows are still `HELD` / `DEST_REJECTED`, so the expected
/// `LOADED_*` of the act adds them.
fn compare_act(name: &str, act: &Value, expected: &Value, project_runs: usize) -> Vec<Check> {
    let mut checks = Vec::new();
    if act.is_null() {
        return checks;
    }
    let mut check = |label: String, actual: Value, expected: Value| {
        checks.push(Check {
            name: label,
            actual,
            expected,
            must: true,
        });
    };
    let pairs = match expected["pairs"].as_array() {
        Some(pairs) => pairs,
        None => return checks,
    };
    let mut total_loaded = 0u64;
    let mut total_rows = 0u64;
    for pair in pairs {
        // The rows of A the set declares for this pair, whether the act names
        // the pair or not: the account of docs/22 §6.3 covers every row of A.
        total_rows += pair["rows"].as_u64().unwrap_or(0);
        // A table that feeds no object has no pair of its own and the engine
        // writes it as the pair of its events (`SV->events`): the act names it
        // and its rows are accounted for. A set that declares no form (`SV` of
        // A_control and B_poor) states no figure for it, so its counts are
        // added to the totals and its values are not compared; C_massive
        // declares the pair with a form and every figure of it is compared.
        let source = pair["source"].as_str().unwrap_or_default();
        let act_key = match pair["form"].as_str() {
            Some(form) => format!("{source}->{form}"),
            None => format!("{source}->events"),
        };
        let act_pair = act["final_row_status"].get(&act_key);
        if let Some(act_pair) = act_pair {
            total_loaded += act_pair
                .get("LOADED_CREATED")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                + act_pair
                    .get("LOADED_UPDATED")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                + act_pair
                    .get("LOADED_UNCHANGED")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
        }
        let Some(form) = pair["form"].as_str() else {
            continue;
        };
        let key = format!("{source}->{form}");
        let status = &pair["final_row_status"];
        let Some(act_pair) = act["final_row_status"].get(&key) else {
            check(
                format!("act · {key} is in the act"),
                json!(false),
                json!(true),
            );
            continue;
        };
        let figure = |name: &str| act_pair.get(name).and_then(Value::as_u64).unwrap_or(0);
        let want = |name: &str| status.get(name).and_then(Value::as_u64).unwrap_or(0);
        // H-181: the rows the corrective child loaded are loaded at close.
        let corrective = if project_runs > 1 {
            want("HELD") + want("DEST_REJECTED")
        } else {
            0
        };
        let created_expected = want("LOADED_CREATED") + corrective;
        let held_expected = if project_runs > 1 { 0 } else { want("HELD") };
        let rejected_expected = if project_runs > 1 {
            0
        } else {
            want("DEST_REJECTED")
        };
        check(
            format!("act · {key} · LOADED_CREATED"),
            json!(figure("LOADED_CREATED")),
            json!(created_expected),
        );
        check(
            format!("act · {key} · HELD"),
            json!(figure("HELD")),
            json!(held_expected),
        );
        check(
            format!("act · {key} · DEST_REJECTED"),
            json!(figure("DEST_REJECTED")),
            json!(rejected_expected),
        );
        check(
            format!("act · {key} · NOT_SENT"),
            json!(figure("NOT_SENT")),
            json!(want("NOT_SENT")),
        );
        check(
            format!("act · {key} · ARCHIVED_ONLY"),
            json!(figure("ARCHIVED_ONLY")),
            json!(want("ARCHIVED_ONLY")),
        );
    }
    // The rows the act accounts for are the rows of A the set declares: the
    // partition of docs/22 §6.3 holds over the whole project.
    let accounted: u64 = act["final_row_status"]
        .as_object()
        .map(|pairs| {
            pairs
                .values()
                .map(|counts| {
                    counts
                        .as_object()
                        .map_or(0, |c| c.values().filter_map(Value::as_u64).sum())
                })
                .sum()
        })
        .unwrap_or(0);
    check(
        "act · rows accounted for".to_string(),
        json!(accounted),
        json!(total_rows),
    );
    check(
        "act · rows the destination confirmed".to_string(),
        json!(total_loaded),
        json!(act["row_outcomes"]["LOADED"].as_u64().unwrap_or(0)),
    );
    println!("\n=== {name} · the close act against EXPECTED.json ===");
    for check in &checks {
        let mark = if check.actual == check.expected {
            "ok  "
        } else {
            "FAIL"
        };
        println!(
            "  {mark} {:<44} actual={} expected={}",
            check.name, check.actual, check.expected
        );
    }
    checks
}

/// Compares what the run produced with the set's `EXPECTED.json`.
fn compare(name: &str, result: &RunResult, expected: &Value) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut check = |label: &str, actual: Value, expected: Value, must: bool| {
        checks.push(Check {
            name: label.to_string(),
            actual,
            expected,
            must,
        });
    };
    let package = &expected["package"];
    let readback = &expected["readback"];
    let lineage = &expected["lineage"];

    // The figures of the **package**: the item groups and the events it
    // writes. A row whose casebook the destination already holds is held with
    // `DEST_COLLISION` and is not part of them (B_poor, SPN-03).
    check(
        "GATE 4 · item groups of the package",
        json!(result.count("CHECKED", "package_item_groups")),
        package["per_level"]["item_groups"].clone(),
        true,
    );
    check(
        "GATE 3 · rows held",
        json!(result.count("TRANSFORMED", "held_rows")),
        json!(0),
        true,
    );
    // The occurred events of the package. A set may declare the figure split
    // into its components — the scheduled events, the log forms' group and the
    // unscheduled instances `assign_unscheduled` opens (C_massive) — or as one
    // total (A_control, B_poor). The engine publishes all three counters, so
    // the comparison is exact either way and nothing is relaxed
    // (IMPLEMENTATION_NOTES.md D-220).
    let component = |name: &str| package["per_level"].get(name).and_then(Value::as_u64);
    let occurred_expected = component("events_occurred").unwrap_or(0)
        + component("events_logs").unwrap_or(0)
        + component("events_unscheduled").unwrap_or(0);
    check(
        "GATE 4 · events occurred",
        json!(result.count("CHECKED", "package_events_occurred")),
        json!(occurred_expected),
        true,
    );
    if let Some(logs) = component("events_logs") {
        check(
            "GATE 4 · events of the log forms",
            json!(result.count("CHECKED", "package_events_logs")),
            json!(logs),
            true,
        );
    }
    if let Some(unscheduled) = component("events_unscheduled") {
        check(
            "GATE 4 · events of the unscheduled instances",
            json!(result.count("CHECKED", "package_events_unscheduled")),
            json!(unscheduled),
            true,
        );
    }
    check(
        "GATE 4 · events did not occur",
        json!(result.count("CHECKED", "package_events_dno")),
        package["per_level"]["events_dno"].clone(),
        true,
    );
    // A set declares the event dates of B in its lineage or in the package.
    let event_dates = if lineage["b_event_dates"].is_null() {
        package["per_level"]["event_dates"].clone()
    } else {
        lineage["b_event_dates"].clone()
    };
    check(
        "GATE 4 · event dates",
        json!(result.count("CHECKED", "package_event_dates")),
        event_dates,
        true,
    );
    check(
        "GATE 4.5 · values read back equal",
        json!(result.count("REHEARSED", "equal")),
        readback["equal"].clone(),
        true,
    );
    check(
        "GATE 4.5 · READBACK_MISMATCH",
        json!(result.count("REHEARSED", "readback_mismatch")),
        readback["READBACK_MISMATCH"].clone(),
        true,
    );
    // The two sets define `only_in_v` differently (IMPLEMENTATION_NOTES.md
    // D-193): A_control counts the values the target derived inside the
    // casebooks the run wrote; B_poor counts every value of the vault the
    // run's loads did not write. The figure is chosen by the set.
    // C_massive declares `only_in_v` as the count of the casebooks that were
    // never compared (`casebooks_before`), not as a value count.
    if readback["only_in_v"].is_number() {
        let only_in_v = if expected["set"] == json!("B_poor") {
            result.count("REHEARSED", "only_in_v_values")
        } else {
            result.count("REHEARSED", "derived_only_in_v")
        };
        check(
            "GATE 4.5 · values only in V",
            json!(only_in_v),
            readback["only_in_v"].clone(),
            true,
        );
    }
    check(
        "GATE 5.5 · values read back equal",
        json!(result.count("VERIFIED", "equal")),
        readback["equal"].clone(),
        true,
    );
    check(
        "GATE 5.5 · READBACK_MISMATCH",
        json!(result.count("VERIFIED", "readback_mismatch")),
        readback["READBACK_MISMATCH"].clone(),
        true,
    );
    check(
        "GATE 5.5 · unexplained A→B→V",
        json!(result.count("VERIFIED", "unexplained_abv")),
        lineage["unexplained_abv"].clone(),
        true,
    );
    // `RULE_EFFECT` is a cell outcome, and the two sets classify the same
    // cell differently (IMPLEMENTATION_NOTES.md D-202): A_control counts a
    // value the target computed that B did not send as `only_in_v` (254, with
    // `RULE_EFFECT = 0`), B_poor counts it as a `RULE_EFFECT` (515 = 3 values
    // of B a rule changed + 512 values the target computed). The engine
    // reports the two counters separately and the harness composes them the
    // way each set's oracle does.
    //
    // `DEST_REJECTED` and `HELD` (the forms the target rejected at load time
    // and the rows the plan held because their parent was not loaded) are
    // **not** compared: the engine has no load-time rejection counter yet
    // (D-199), and a check that compared an artifact the machine does not
    // write would pass against nothing.
    if readback["RULE_EFFECT"].is_number() {
        let changed = result.count("VERIFIED", "rule_effect");
        let computed = result.count("VERIFIED", "derived_only_in_v");
        // A_control counts only the values of B a rule changed; B_poor and
        // C_massive add the values the target computed that B did not send.
        let rule_effect = if expected["set"] == json!("A_control") {
            changed
        } else {
            changed + computed
        };
        check(
            "GATE 5.5 · RULE_EFFECT",
            json!(rule_effect),
            readback["RULE_EFFECT"].clone(),
            true,
        );
    }
    // The forms the destination rejected at load time and the rows a load
    // dependency held with `PARENT_NOT_LOADED` (docs/22 §6.2 criterion 5). A
    // set that loads in one pass with no inject declares 0 and 0.
    check(
        "GATE 5.5 · DEST_REJECTED",
        json!(result.count("VERIFIED", "dest_rejected")),
        readback["DEST_REJECTED"].clone(),
        true,
    );
    check(
        "GATE 5.5 · HELD",
        json!(result.count("VERIFIED", "held")),
        readback["HELD"].clone(),
        true,
    );
    let modes = &expected["modes"]["standalone"];
    check(
        "casebooks written",
        json!(result.count("VERIFIED", "casebooks_written")),
        modes["casebooks_written"].clone(),
        true,
    );
    let casebooks_before = if modes["casebooks_before"].is_null() {
        modes["casebooks_preexisting_unchanged"].clone()
    } else {
        modes["casebooks_before"].clone()
    };
    check(
        "casebooks before",
        json!(result.count("VERIFIED", "casebooks_before")),
        casebooks_before,
        true,
    );
    if !modes["casebooks_after"].is_null() {
        check(
            "casebooks after",
            json!(result.count("VERIFIED", "casebooks_after")),
            modes["casebooks_after"].clone(),
            true,
        );
    }
    check(
        "casebook version after",
        json!(result.digest("VERIFIED", "casebook_version_after")),
        modes["final_casebook_version"].clone(),
        true,
    );
    // The roots are compared when the set declares them.
    if !modes["snapshot_root_before"].is_null() {
        check(
            "snapshot root before",
            json!(result.digest("VERIFIED", "snapshot_root_before")),
            modes["snapshot_root_before"].clone(),
            true,
        );
        check(
            "snapshot root after",
            json!(result.digest("VERIFIED", "snapshot_root_after")),
            modes["snapshot_root_after"].clone(),
            true,
        );
    }
    // The side streams (docs/23 §6.2–§6.3): the threads the destination loaded,
    // the threads the target's rules cannot hold, and the attribute rows.
    check(
        "queries carried",
        json!(result.count("VERIFIED", "queries_carried")),
        expected["queries"]["carried"].clone(),
        true,
    );
    check(
        "queries not transferable",
        json!(result.count("CHECKED", "queries_not_transferable")),
        expected["queries"]["not_transferable"].clone(),
        true,
    );
    // A_control declares the attribute rows of the package; B_poor declares
    // the attributes the source carries.
    let attribute_rows = if package["attribute_rows"].is_null() {
        expected["attributes"]["carried"].clone()
    } else {
        package["attribute_rows"].clone()
    };
    // C_massive declares no attribute figure at all (D-200): the check is not
    // made rather than made against nothing.
    if !attribute_rows.is_null() {
        check(
            "attribute rows",
            json!(result.count("VERIFIED", "attribute_rows")),
            attribute_rows,
            true,
        );
    }
    println!("\n=== {name} against EXPECTED.json ===");
    for check in &checks {
        let same = check.actual == check.expected;
        let mark = if same {
            "ok  "
        } else if check.must {
            "FAIL"
        } else {
            "diff"
        };
        println!(
            "  {mark} {:<44} actual={} expected={}",
            check.name, check.actual, check.expected
        );
    }
    checks
}

/// Compares only the value-level figures of a run with a `readback` object of
/// `EXPECTED.json`: the figures a corrective child run (`run_3`) reports
/// (`readback_after_run_3`), not the package figures of its parent.
fn compare_readback(name: &str, result: &RunResult, readback: &Value) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut check = |label: &str, actual: Value, expected: Value| {
        checks.push(Check {
            name: label.to_string(),
            actual,
            expected,
            must: true,
        });
    };
    check(
        "GATE 4.5 · values read back equal",
        json!(result.count("REHEARSED", "equal")),
        readback["equal"].clone(),
    );
    check(
        "GATE 4.5 · READBACK_MISMATCH",
        json!(result.count("REHEARSED", "readback_mismatch")),
        readback["READBACK_MISMATCH"].clone(),
    );
    check(
        "GATE 5.5 · values read back equal",
        json!(result.count("VERIFIED", "equal")),
        readback["equal"].clone(),
    );
    check(
        "GATE 5.5 · READBACK_MISMATCH",
        json!(result.count("VERIFIED", "readback_mismatch")),
        readback["READBACK_MISMATCH"].clone(),
    );
    // `RULE_EFFECT` is composed the way the set's oracle counts it: the values
    // of B a rule changed plus the values the target computed (D-202).
    let changed = result.count("VERIFIED", "rule_effect");
    let computed = result.count("VERIFIED", "derived_only_in_v");
    check(
        "GATE 5.5 · RULE_EFFECT",
        json!(changed + computed),
        readback["RULE_EFFECT"].clone(),
    );
    check(
        "GATE 5.5 · DEST_REJECTED",
        json!(result.count("VERIFIED", "dest_rejected")),
        readback["DEST_REJECTED"].clone(),
    );
    check(
        "GATE 5.5 · HELD",
        json!(result.count("VERIFIED", "held")),
        readback["HELD"].clone(),
    );
    println!("\n=== {name} against readback ===");
    for check in &checks {
        let mark = if check.actual == check.expected {
            "ok  "
        } else {
            "FAIL"
        };
        println!(
            "  {mark} {:<44} actual={} expected={}",
            check.name, check.actual, check.expected
        );
    }
    checks
}

fn expected_of(set: &Path) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(set.join("EXPECTED.json")).expect("EXPECTED.json is read"),
    )
    .expect("EXPECTED.json parses")
}

fn assert_checks(name: &str, checks: &[Check]) {
    let failures: Vec<&Check> = checks
        .iter()
        .filter(|check| check.must && check.actual != check.expected)
        .collect();
    assert!(
        failures.is_empty(),
        "{name}: {} figures differ from EXPECTED.json: {}",
        failures.len(),
        failures
            .iter()
            .map(|check| format!("{} ({} != {})", check.name, check.actual, check.expected))
            .collect::<Vec<_>>()
            .join("; ")
    );
}

#[test]
#[ignore = "needs testdata/A_control/source; run with `cargo xtask fixtures`"]
fn a_control_runs_from_the_host_and_matches_its_expected() {
    let set = repo_root().join("testdata/A_control");
    let (root, _host, result) = run_set(
        "host-run-a-control",
        "prj_a-control",
        &set,
        "template/mapping_template.json",
        None,
        Some("template/rulepack_seed.json"),
        Some("template/study_bindings.json"),
        Some(&set.join("sites.csv")),
        Some(&set.join("design_changes")),
        &["DC-A-01"],
        1_000_000,
        &PlanExtras::default(),
    );
    let checks = compare("A_control", &result, &expected_of(&set));
    let act_checks = compare_act("A_control", &result.act, &expected_of(&set), 1);
    assert_checks("A_control", &checks);
    assert_checks("A_control act", &act_checks);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "needs testdata/B_poor/source; run with `cargo xtask fixtures`"]
fn b_poor_runs_from_the_host_and_matches_its_expected() {
    let set = repo_root().join("testdata/B_poor");
    let (root, _host, result) = run_set(
        "host-run-b-poor",
        "prj_b-poor",
        &set,
        "template/b_poor_generic_odm.json",
        Some("rulepack"),
        None,
        None,
        Some(&repo_root().join("testdata/V_vault/sites.csv")),
        Some(&set.join("design_changes")),
        &[
            "DC-B_poor-01",
            "DC-B_poor-02",
            "DC-B_poor-03",
            "DC-B_poor-04",
            "DC-B_poor-05",
        ],
        1_000_000,
        &PlanExtras::default(),
    );
    let checks = compare("B_poor", &result, &expected_of(&set));
    let act_checks = compare_act("B_poor", &result.act, &expected_of(&set), 1);
    assert_checks("B_poor", &checks);
    assert_checks("B_poor act", &act_checks);
    if std::env::var_os("CRUCIBLE_KEEP_SCRATCH").is_none() {
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The load plan of `run_2` of C_massive (docs/10 §0.3.5): L1 events + DM + VS
/// with the inject, L2 LB + AE + CM, L3 queries + attributes.
fn c_load_plan_run2(inject: &Path) -> Value {
    json!({ "loads": [
        { "name": "L1", "forms": ["DM", "VS"], "events": true, "inject": inject.to_string_lossy() },
        { "name": "L2", "forms": ["LB", "AE", "CM"] },
        { "name": "L3", "queries": true, "attributes": true },
    ] })
}

/// The corrective load plan of `run_3`: L4 sends only the rows the parent could
/// not load. The inject names them; it is never passed to the destination.
fn c_load_plan_corrective(inject: &Path) -> Value {
    json!({ "loads": [
        { "name": "L4", "forms": ["VS", "LB"], "corrective": true, "inject": inject.to_string_lossy() },
    ] })
}

/// The typed `LoadDependency` of C_massive: the post-Baseline `CREAT` central
/// lab item group of a subject depends on the subject's BL VS form.
fn c_load_dependency() -> Value {
    json!({
        "id": "LOAD_DEPENDENCY",
        "dependent": {
            "source": "LB",
            "form": "LB",
            "item": "LBTESTCD",
            "value": "CREAT",
            "exclude_event_group": "BL"
        },
        "depends_on": { "form": "VS", "same_subject": true, "same_event": false },
        "effect": "post-Baseline LB item groups with LBTESTCD = CREAT depend on the subject's BL VS form (docs/23 §2.3)"
    })
}

/// Drives one run of C_massive through every gate, from the host, recording its
/// typed decisions (the load plan and the dependency included).
#[allow(clippy::too_many_arguments)]
fn drive_c_run(
    host: &crucible_engine::host::Host,
    project_id: &str,
    run_id: &str,
    set: &Path,
    extras: &PlanExtras,
    changes: &[&str],
    apply_changes: bool,
    close: bool,
) {
    let params = json!({ "project_id": project_id, "run_id": run_id });
    call(
        host,
        "contract.snapshot",
        json!({ "project_id": project_id, "run_id": run_id }),
    );
    call(host, "site.register", params.clone());
    record_decisions(host, project_id, run_id, set, extras);
    call(host, "gate.plan", params.clone());
    if apply_changes {
        for change in changes {
            let apply = json!({ "project_id": project_id, "run_id": run_id, "change_id": change });
            let error = refused_text(host, "design_change.apply", apply);
            assert!(
                error.contains("DESIGN_CHANGE_APPROVED") || error.contains("approved"),
                "a design change is not applied without its approval event: {error}"
            );
            call(
                host,
                "design_change.approve",
                json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
            );
            let applied = call(
                host,
                "design_change.apply",
                json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
            );
            println!(
                "{run_id}: design change {change} -> casebook version {} ({})",
                applied["casebook_version"], applied["verification"]
            );
        }
        if !changes.is_empty() {
            call(host, "gate.plan", params.clone());
        }
    }
    let plan_hash = call(host, "run.state", params.clone())["artifacts"]["PLANNED"]["digests"]
        ["plan_hash"]
        .as_str()
        .expect("a plan hash")
        .to_string();
    signoff1_after_acking(host, project_id, run_id, &plan_hash);
    record_decisions_after_signoff1(host, project_id, run_id, set);
    for method in [
        "gate.transform",
        "gate.check",
        "gate.rehearse",
        "gate.signoff2",
    ] {
        let answer = call(host, method, params.clone());
        println!("{run_id}: {method} -> {}", answer["stage"]);
    }
    declare_cutover(host, project_id, run_id);
    for method in ["gate.load", "gate.verify", "gate.report"] {
        let answer = call(host, method, params.clone());
        println!("{run_id}: {method} -> {}", answer["stage"]);
    }
    // The parent of a corrective child is not closed: a run at `CLOSED` cannot be
    // superseded (docs/22 §2.2). It stays active at `REPORT_SIGNED` and ends
    // `SUPERSEDED` when the child covers its discrepancies (`run.supersede`).
    if close {
        let answer = call(host, "gate.close", params.clone());
        println!("{run_id}: gate.close -> {}", answer["stage"]);
    }
}

#[test]
#[ignore = "slow (10.8 M values, two runs, four loads); run in --release"]
fn c_massive_runs_from_the_host_and_matches_its_expected() {
    let set = repo_root().join("testdata/C_massive");
    let expected = expected_of(&set);
    let inject = set.join("inject").join("reject.json");
    let root = scratch("host-run-c-massive");
    let host = host(&root, TestProbes::default());
    let (python, pythonpath) = double();

    // A fresh copy of the target for the whole set (docs/25 §8.2): `run_2`
    // and its corrective child `run_3` share it.
    let target_db = root.join("target").join("vault.db");
    std::fs::create_dir_all(target_db.parent().expect("a parent")).expect("the target directory");
    std::fs::copy(repo_root().join("testdata/V_vault/vault.db"), &target_db)
        .expect("the target is copied");
    let design = repo_root().join("testdata/V_vault/cde.json");
    let config = write_study_config(
        &root,
        "prj_c-massive",
        &set,
        "template/mapping_template.json",
        Some("rulepack"),
        None,
        None,
        Some(&repo_root().join("testdata/V_vault/sites.csv")),
        &design,
        Some(&set.join("design_changes")),
        &target_db,
        &python,
        &pythonpath,
        1_000_000,
    );
    call(
        &host,
        "project.create",
        json!({ "project_id": "prj_c-massive", "config_path": config.to_string_lossy() }),
    );
    let extracted = call(
        &host,
        "extract.start",
        json!({ "project_id": "prj_c-massive", "config_path": config.to_string_lossy() }),
    );
    let extract_hash = extracted["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();
    println!(
        "c_massive: extract {extract_hash} objects={} rows={}",
        extracted["totals"]["objects"], extracted["totals"]["rows"]
    );

    // `run_2`: the three loads L1–L3.
    let run2 = call(
        &host,
        "run.create",
        json!({ "project_id": "prj_c-massive", "extract": extract_hash }),
    );
    let run2_id = run2["run_id"].as_str().expect("a run id").to_string();
    println!("c_massive: {run2_id}");
    let extras2 = PlanExtras {
        load_plan: Some(c_load_plan_run2(&inject)),
        dependency: Some(c_load_dependency()),
    };
    drive_c_run(
        &host,
        "prj_c-massive",
        &run2_id,
        &set,
        &extras2,
        &["DC-C-01"],
        true,
        false,
    );
    let result2 = RunResult {
        machine: call(
            &host,
            "run.state",
            json!({ "project_id": "prj_c-massive", "run_id": run2_id }),
        ),
        act: Value::Null,
    };
    assert_auditor2_is_independent("C_massive run_2", &result2);
    let checks2 = compare("C_massive run_2", &result2, &expected);

    // `run_3`: the corrective child, the single corrective load L4.
    let run3 = call(
        &host,
        "run.create",
        json!({ "project_id": "prj_c-massive", "extract": extract_hash, "parent_run": run2_id }),
    );
    let run3_id = run3["run_id"].as_str().expect("a run id").to_string();
    println!("c_massive: {run3_id} (child of {run2_id})");
    let extras3 = PlanExtras {
        load_plan: Some(c_load_plan_corrective(&inject)),
        dependency: Some(c_load_dependency()),
    };
    drive_c_run(
        &host,
        "prj_c-massive",
        &run3_id,
        &set,
        &extras3,
        &[],
        false,
        true,
    );
    let result3 = RunResult {
        machine: call(
            &host,
            "run.state",
            json!({ "project_id": "prj_c-massive", "run_id": run3_id }),
        ),
        act: Value::Null,
    };
    assert_auditor2_is_independent("C_massive run_3", &result3);
    let checks3 = compare_readback(
        "C_massive run_3",
        &result3,
        &expected["readback_after_run_3"],
    );

    // `run_3` covers every discrepancy of `run_2`: the parent is SUPERSEDED
    // (docs/22 §2.2, H-180).
    call(
        &host,
        "run.supersede",
        json!({ "project_id": "prj_c-massive", "run_id": run2_id, "child_run": run3_id }),
    );

    // The project's act names both runs: the superseded parent and the closed
    // child (docs/22 §6.2 criteria 1 and 2, H-181).
    let closed = close_project(&host, "prj_c-massive");
    println!(
        "c_massive: project.close -> {} runs={}",
        closed["state"],
        closed["act"]["runs"].as_array().map(Vec::len).unwrap_or(0)
    );
    let act_checks = compare_act("C_massive", &closed["act"], &expected, 2);

    assert_checks("C_massive run_2", &checks2);
    assert_checks("C_massive run_3", &checks3);
    assert_checks("C_massive act", &act_checks);
    if std::env::var_os("CRUCIBLE_KEEP_SCRATCH").is_none() {
        let _ = std::fs::remove_dir_all(&root);
    }
}

// ---------------------------------------------------------------------------
// The resident vault (docs/25 §1 rule 2, §8.4; H-253)
// ---------------------------------------------------------------------------

/// The load plan of B_poor when it is migrated into a resident vault: the
/// three loads of its oracle (docs/25 §4.4).
///
/// - `L1`: subjects, events, `DM`, `SC`, `VS`, `AE`, `CM`, queries and
///   attributes, with the destination inject whose `reject` list names the
///   `BP-32` `VS` form;
/// - `L2`: `LB` and `LBLOC`, held by the typed `DEP-LB-VS` of its
///   `decisions.json` (the 18 `LB` item groups of the rejected form's event);
/// - `L3`: the corrective load, which sends exactly those rows without the
///   inject.
fn b_poor_resident_load_plan(inject: &Path) -> Value {
    json!({ "loads": [
        { "name": "L1", "forms": ["DM", "DMSUPP", "SC", "SCSUPP", "VS", "VSSUPP", "AE", "AESUPP",
                                   "CM", "CMSUPP", "SVSUPP", "LBSUPP"], "events": true,
          "queries": true, "attributes": true, "inject": inject.to_string_lossy() },
        { "name": "L2", "forms": ["LB"] },
        { "name": "L3", "forms": ["VS", "LB"], "corrective": true,
          "inject": inject.to_string_lossy() },
    ] })
}

/// The hexadecimal digest of the bytes (the aggregate `vaultsim snapshot`
/// states over the casebooks a migration did not write).
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The `unchanged_hashes` of `RESIDENT_EXPECTED.json`: the sorted lines
/// `<casebook> <hash>` of every casebook the step did not write.
fn aggregate_hashes(hashes: &Value, keys: &[String]) -> String {
    let mut text = String::new();
    for key in keys {
        text.push_str(key);
        text.push(' ');
        text.push_str(hashes[key].as_str().unwrap_or_default());
        text.push('\n');
    }
    sha256_hex(text.as_bytes())
}

/// The casebooks a step wrote, as `<site>|<subject>`: every subject the rows of
/// its loads touch (docs/25 §8.4).
fn written_by_loads(db: &Path, low: u64, high: u64) -> std::collections::BTreeSet<String> {
    let connection =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("the resident vault opens");
    let mut out = std::collections::BTreeSet::new();
    for table in [
        "subject",
        "event_group",
        "event",
        "form",
        "item_group",
        "item",
        "attribute",
        "query",
    ] {
        let sql = format!(
            "SELECT DISTINCT site, subject FROM {table} WHERE load_no > ?1 AND load_no <= ?2 AND subject IS NOT NULL"
        );
        let mut statement = connection.prepare(&sql).expect("the query prepares");
        let rows = statement
            .query_map([low as i64, high as i64], |row| {
                Ok(format!(
                    "{}|{}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?
                ))
            })
            .expect("the query runs");
        for row in rows {
            out.insert(row.expect("a row"));
        }
    }
    out
}

/// The state of the resident vault, as `RESIDENT_EXPECTED.json` states it
/// (the same queries the generator runs, docs/25 §8.4).
fn vault_state(db: &Path, origin_of_load: &BTreeMap<u64, String>) -> Value {
    let connection =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("the resident vault opens");
    let count = |sql: &str| -> u64 {
        connection
            .query_row(sql, [], |row| row.get::<_, i64>(0))
            .map(|value| value as u64)
            .unwrap_or(0)
    };
    let by = |sql: &str| -> Value {
        let mut statement = connection.prepare(sql).expect("the query prepares");
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .expect("the query runs");
        let mut map = serde_json::Map::new();
        for row in rows {
            let (key, value) = row.expect("a row");
            map.insert(key, json!(value));
        }
        Value::Object(map)
    };
    // The origin of a casebook and of a value: the migration whose loads wrote
    // it, `V_vault` for the rows the resident holds before any migration.
    let mut casebooks_by_origin: BTreeMap<String, u64> = BTreeMap::new();
    let mut item_values_by_origin: BTreeMap<String, u64> = BTreeMap::new();
    let origin = |load_no: Option<u64>| -> String {
        match load_no {
            None => "V_vault".to_string(),
            Some(number) => origin_of_load
                .get(&number)
                .cloned()
                .unwrap_or_else(|| format!("load {number}")),
        }
    };
    {
        let mut statement = connection
            .prepare("SELECT load_no, COUNT(*) FROM subject GROUP BY load_no ORDER BY load_no")
            .expect("the query prepares");
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, i64>(1)?))
            })
            .expect("the query runs");
        for row in rows {
            let (load_no, value) = row.expect("a row");
            *casebooks_by_origin
                .entry(origin(load_no.map(|n| n as u64)))
                .or_default() += value as u64;
        }
    }
    {
        let mut statement = connection
            .prepare("SELECT load_no, COUNT(*) FROM item GROUP BY load_no ORDER BY load_no")
            .expect("the query prepares");
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, i64>(1)?))
            })
            .expect("the query runs");
        for row in rows {
            let (load_no, value) = row.expect("a row");
            *item_values_by_origin
                .entry(origin(load_no.map(|n| n as u64)))
                .or_default() += value as u64;
        }
    }
    let mut design_changes = Vec::new();
    if connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE name = 'design_changes'",
            [],
            |_| Ok(()),
        )
        .is_ok()
    {
        let mut statement = connection
            .prepare("SELECT change_id FROM design_changes ORDER BY seq")
            .expect("the query prepares");
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .expect("the query runs");
        for row in rows {
            design_changes.push(json!(row.expect("a row")));
        }
    }
    // The loads counted per study migration: the S11 budget is per migration,
    // never per vault file (docs/23 §10, H-253).
    let loads_by_migration = {
        let has_column = connection
            .prepare("PRAGMA table_info(load_log)")
            .expect("the pragma prepares")
            .query_map([], |row| row.get::<_, String>(1))
            .expect("the pragma runs")
            .any(|name| name.map(|name| name == "migration").unwrap_or(false));
        if !has_column {
            json!({})
        } else {
            by("SELECT COALESCE(migration, '(none)'), COUNT(*) FROM load_log GROUP BY migration ORDER BY migration")
        }
    };
    let casebooks: u64 = casebooks_by_origin.values().sum();
    let item_values: u64 = item_values_by_origin.values().sum();
    json!({
        "casebook_version": connection
            .query_row("SELECT value FROM meta WHERE key = 'casebook_version'", [], |row| row.get::<_, String>(0))
            .unwrap_or_default(),
        "sites": count("SELECT COUNT(*) FROM site"),
        "casebooks": casebooks,
        "casebooks_by_origin": casebooks_by_origin
            .iter()
            .map(|(key, value)| (key.clone(), json!(value)))
            .collect::<serde_json::Map<String, Value>>(),
        "item_values": item_values,
        "item_values_by_origin": item_values_by_origin
            .iter()
            .map(|(key, value)| (key.clone(), json!(value)))
            .collect::<serde_json::Map<String, Value>>(),
        "item_values_by_written_by": by("SELECT written_by, COUNT(*) FROM item GROUP BY written_by ORDER BY written_by"),
        "forms_by_name": by("SELECT form, COUNT(*) FROM form GROUP BY form ORDER BY form"),
        "queries_by_origin": by("SELECT origin, COUNT(*) FROM query GROUP BY origin ORDER BY origin"),
        "loads": count("SELECT COALESCE(MAX(load_no), 0) FROM load_log"),
        "loads_by_migration": loads_by_migration,
        "design_changes": design_changes,
    })
}

/// Compares one migration of the resident run with `RESIDENT_EXPECTED.json`.
///
/// The figures the order names are `must`: the design versions of the step, the
/// casebooks it wrote and left alone, the per-casebook non-regression, and the
/// loads counted per migration. The value-level figures of the state are
/// printed and reported when they differ — the non-regression root already
/// proves the values, casebook by casebook.
fn compare_resident(
    name: &str,
    step: &Value,
    before: &Value,
    after: &Value,
    db: &Path,
    origin_of_load: &BTreeMap<u64, String>,
) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut push = |label: &str, actual: Value, expected: Value, must: bool| {
        checks.push(Check {
            name: label.to_string(),
            actual,
            expected,
            must,
        });
    };
    let design = &step["design"];
    push(
        "design · version before",
        before["casebook_version"].clone(),
        design["casebook_version_before"].clone(),
        true,
    );
    push(
        "design · version after",
        after["casebook_version"].clone(),
        design["casebook_version_after"].clone(),
        true,
    );

    // The casebooks of the step: the ones it wrote (the subjects its loads
    // touch) and the ones it must have left byte for byte (H-253).
    let low = step["loads"][0].as_u64().unwrap_or(1) - 1;
    let high = step["loads"]
        .as_array()
        .and_then(|loads| loads.last())
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let written = written_by_loads(db, low, high);
    let before_hashes = &before["hashes"];
    let after_hashes = &after["hashes"];
    let unchanged: Vec<String> = before_hashes
        .as_object()
        .map(|map| {
            map.keys()
                .filter(|key| !written.contains(*key))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let mut unchanged_sorted = unchanged.clone();
    unchanged_sorted.sort();
    let written_new = written
        .iter()
        .filter(|key| before_hashes.get(*key).is_none())
        .count();
    let written_existing = written
        .iter()
        .filter(|key| {
            before_hashes.get(*key).is_some() && after_hashes.get(*key) != before_hashes.get(*key)
        })
        .count();
    let touched_unchanged = written
        .iter()
        .filter(|key| {
            before_hashes.get(*key).is_some() && after_hashes.get(*key) == before_hashes.get(*key)
        })
        .count();
    let regressed: Vec<&String> = unchanged
        .iter()
        .filter(|key| after_hashes.get(*key) != before_hashes.get(*key))
        .collect();
    let casebooks = &step["casebooks"];
    push(
        "casebooks · before",
        before["casebooks"].clone(),
        casebooks["before"].clone(),
        true,
    );
    push(
        "casebooks · written",
        json!(written.len()),
        casebooks["written"].clone(),
        true,
    );
    push(
        "casebooks · written new",
        json!(written_new),
        casebooks["written_new"].clone(),
        true,
    );
    push(
        "casebooks · written existing",
        json!(written_existing),
        casebooks["written_existing"].clone(),
        true,
    );
    push(
        "casebooks · touched unchanged",
        json!(touched_unchanged),
        casebooks["touched_unchanged"].clone(),
        true,
    );
    push(
        "casebooks · unchanged",
        json!(unchanged.len()),
        casebooks["unchanged"].clone(),
        true,
    );
    push(
        "casebooks · total after",
        after["casebooks"].clone(),
        casebooks["total_after"].clone(),
        true,
    );
    push(
        "non regression",
        json!(if regressed.is_empty() { "PASS" } else { "FAIL" }),
        step["non_regression"].clone(),
        true,
    );
    if !regressed.is_empty() {
        println!("  {name}: casebooks not written by the step changed: {regressed:?}");
    }
    // The two figures below are fingerprints of the **content** of the vault:
    // the aggregate over the casebooks the step did not write, and the root over
    // all of them. They are exact, not merely informative (H-263 closed D-226):
    // the three sets state the migration provenance with **one** rule, so the
    // casebooks a step writes carry the five fields its oracle computes too. The
    // invariant H-253 states — *a casebook the step did not write is unchanged*
    // — stays the `non regression` figure above, computed from the two snapshots
    // the step itself took.
    push(
        "non regression · unchanged hashes",
        json!(aggregate_hashes(before_hashes, &unchanged_sorted)),
        step["unchanged_hashes"].clone(),
        true,
    );
    push(
        "snapshot root before",
        before["root"].clone(),
        step["snapshot_root_before"].clone(),
        true,
    );
    push(
        "snapshot root after",
        after["root"].clone(),
        step["snapshot_root_after"].clone(),
        true,
    );

    // The loads: the numbers of this step, the count of its migration, and its
    // 7-load budget (docs/23 §10).
    let state = vault_state(db, origin_of_load);
    push(
        "loads · this migration",
        json!(high - low),
        step["loads_this_migration"].clone(),
        true,
    );
    push(
        "loads · budget used",
        json!(high - low),
        step["load_budget"]["used"].clone(),
        true,
    );
    push(
        "loads · by migration",
        state["loads_by_migration"].clone(),
        step["state_after"]["loads_by_migration"].clone(),
        true,
    );
    push(
        "state · sites",
        state["sites"].clone(),
        step["state_after"]["sites"].clone(),
        true,
    );
    push(
        "state · casebooks by origin",
        state["casebooks_by_origin"].clone(),
        step["state_after"]["casebooks_by_origin"].clone(),
        true,
    );
    push(
        "state · design changes",
        state["design_changes"].clone(),
        step["state_after"]["design_changes"].clone(),
        true,
    );
    // The value-level figures, reported and never fatal: the roots above are
    // the statement that the values are the ones the resident holds.
    for key in [
        "casebook_version",
        "casebooks",
        "item_values",
        "item_values_by_origin",
        "item_values_by_written_by",
        "forms_by_name",
        "queries_by_origin",
    ] {
        push(
            &format!("state · {key}"),
            state[key].clone(),
            step["state_after"][key].clone(),
            false,
        );
    }
    checks
}

/// Migrates A_control, then B_poor, then C_massive into **one** resident vault
/// and checks every step against `testdata/RESIDENT_EXPECTED.json` (H-253).
///
/// The order's four checks are the test: the casebook versions (1 → 2 → 5 → 6),
/// the casebooks each migration wrote and the ones it left alone, the
/// per-casebook non-regression (no casebook a step did not write changed), and
/// the load budget counted per migration. The vault-wide fingerprints
/// (`unchanged_hashes`, `snapshot_root_after`) are exact as well (H-263 closed
/// D-226): the three sets state the migration provenance with one rule.
/// `CRUCIBLE_RESIDENT_STEPS=A_control,B_poor` limits the run to the first steps
/// while the machinery is being developed; without it every step runs.
#[test]
#[ignore = "slow (three migrations into one vault, ~3.5 h); run in --release"]
fn the_three_sets_migrate_into_one_resident_vault() {
    let testdata = repo_root().join("testdata");
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(testdata.join("RESIDENT_EXPECTED.json"))
            .expect("RESIDENT_EXPECTED.json is read"),
    )
    .expect("RESIDENT_EXPECTED.json parses");
    let vault = testdata.join("V_vault");

    // **One** copy of the resident vault, shared by the three migrations
    // (docs/25 §1 rule 2): the committed `vault.db` is never written.
    let resident = scratch("host-run-resident");
    let target_db = resident.join("target").join("resident.db");
    std::fs::create_dir_all(target_db.parent().expect("a parent")).expect("the target directory");
    std::fs::copy(vault.join("vault.db"), &target_db).expect("the resident is copied once");
    println!("resident: {}", target_db.display());

    let mut origin_of_load: BTreeMap<u64, String> = BTreeMap::new();
    let only: Vec<String> = std::env::var("CRUCIBLE_RESIDENT_STEPS")
        .map(|text| {
            text.split(',')
                .map(|name| name.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut checks: Vec<Check> = Vec::new();
    let mut previous_root = expected["resident_base"]["snapshot_root"].clone();

    for step in expected["steps"]
        .as_array()
        .expect("the steps of the resident")
    {
        let name = step["set"].as_str().expect("a set").to_string();
        if !only.is_empty() && !only.contains(&name) {
            println!("resident: {name} skipped (CRUCIBLE_RESIDENT_STEPS)");
            continue;
        }
        let number = step["step"].as_u64().expect("a step number");
        let set = testdata.join(&name);
        let root = scratch(&format!("resident-{name}"));
        let snapshots = root.join("snapshots");
        let host = host(&root, TestProbes::default());
        let migration = step["migration_id"]
            .as_str()
            .expect("a migration id")
            .to_string();
        let target = SetTarget {
            root: &root,
            host: &host,
            target_db: &target_db,
            migration: Some(&migration),
            snapshots: Some(&snapshots),
        };
        println!("\n=== resident step {number} · {name} · {migration} ===");

        if name == "C_massive" {
            // C_massive loads twice: the three loads of `run_2` and the
            // corrective child `run_3`, as in its standalone test.
            let inject = set.join("inject").join("reject.json");
            let (python, pythonpath) = double();
            let config = write_study_config(
                &root,
                "prj_c-massive",
                &set,
                "template/mapping_template.json",
                Some("rulepack"),
                None,
                None,
                Some(&vault.join("sites.csv")),
                &vault.join("cde.json"),
                Some(&set.join("design_changes")),
                &target_db,
                &python,
                &pythonpath,
                1_000_000,
            );
            call(
                &host,
                "project.create",
                json!({ "project_id": "prj_c-massive", "config_path": config.to_string_lossy() }),
            );
            let extracted = call(
                &host,
                "extract.start",
                json!({ "project_id": "prj_c-massive", "config_path": config.to_string_lossy() }),
            );
            let extract_hash = extracted["extract_hash"]
                .as_str()
                .expect("a digest")
                .to_string();
            println!(
                "c_massive: extract {extract_hash} objects={} rows={}",
                extracted["totals"]["objects"], extracted["totals"]["rows"]
            );
            let run2 = call(
                &host,
                "run.create",
                json!({ "project_id": "prj_c-massive", "extract": extract_hash }),
            );
            let run2_id = run2["run_id"].as_str().expect("a run id").to_string();
            let params = json!({ "project_id": "prj_c-massive", "run_id": run2_id });
            call(
                &host,
                "migration.set",
                json!({ "project_id": "prj_c-massive", "run_id": run2_id, "migration_id": migration }),
            );
            std::fs::create_dir_all(&snapshots).expect("the snapshot directory");
            let before = call(&host, "target.snapshot", params.clone());
            println!(
                "c_massive: snapshot before {} casebooks, version {}",
                before["casebooks"], before["casebook_version"]
            );
            std::fs::write(
                snapshots.join("before.json"),
                serde_json::to_vec(&before).expect("the snapshot serialises"),
            )
            .expect("the snapshot is written");
            let extras2 = PlanExtras {
                load_plan: Some(c_load_plan_run2(&inject)),
                dependency: Some(c_load_dependency()),
            };
            drive_c_run(
                &host,
                "prj_c-massive",
                &run2_id,
                &set,
                &extras2,
                &["DC-C-01"],
                true,
                false,
            );
            let run3 = call(
                &host,
                "run.create",
                json!({ "project_id": "prj_c-massive", "extract": extract_hash, "parent_run": run2_id }),
            );
            let run3_id = run3["run_id"].as_str().expect("a run id").to_string();
            println!("c_massive: {run3_id} (child of {run2_id})");
            let extras3 = PlanExtras {
                load_plan: Some(c_load_plan_corrective(&inject)),
                dependency: Some(c_load_dependency()),
            };
            drive_c_run(
                &host,
                "prj_c-massive",
                &run3_id,
                &set,
                &extras3,
                &[],
                false,
                true,
            );
            call(
                &host,
                "run.supersede",
                json!({ "project_id": "prj_c-massive", "run_id": run2_id, "child_run": run3_id }),
            );
            // The act of the project, once the child is closed and the parent
            // is superseded (docs/22 §6.2 criteria 1 and 2).
            close_project(&host, "prj_c-massive");
            let after = call(&host, "target.snapshot", params);
            println!(
                "c_massive: snapshot after {} casebooks, version {}",
                after["casebooks"], after["casebook_version"]
            );
            std::fs::write(
                snapshots.join("after.json"),
                serde_json::to_vec(&after).expect("the snapshot serialises"),
            )
            .expect("the snapshot is written");
        } else if name == "A_control" {
            run_set_at(
                &target,
                "A_control",
                "prj_a-control",
                &set,
                "template/mapping_template.json",
                None,
                Some("template/rulepack_seed.json"),
                Some("template/study_bindings.json"),
                Some(&set.join("sites.csv")),
                Some(&set.join("design_changes")),
                &["DC-A-01"],
                1_000_000,
                &PlanExtras::default(),
            );
        } else if name == "B_poor" {
            let extras = PlanExtras {
                load_plan: Some(b_poor_resident_load_plan(
                    &set.join("inject").join("reject.json"),
                )),
                dependency: None,
            };
            run_set_at(
                &target,
                "B_poor",
                "prj_b-poor",
                &set,
                "template/b_poor_generic_odm.json",
                Some("rulepack"),
                None,
                None,
                Some(&vault.join("sites.csv")),
                Some(&set.join("design_changes")),
                &[
                    "DC-B_poor-01",
                    "DC-B_poor-02",
                    "DC-B_poor-03",
                    "DC-B_poor-04",
                    "DC-B_poor-05",
                ],
                1_000_000,
                &extras,
            );
        } else {
            panic!("the resident names a set the harness does not drive: {name}");
        }

        let before: Value = serde_json::from_slice(
            &std::fs::read(snapshots.join("before.json")).expect("the before snapshot"),
        )
        .expect("the before snapshot parses");
        let after: Value = serde_json::from_slice(
            &std::fs::read(snapshots.join("after.json")).expect("the after snapshot"),
        )
        .expect("the after snapshot parses");
        // The chain: the state each migration found is the one the previous
        // one left (docs/25 §8.4).
        let mut chain = Check {
            name: format!("step {number} · snapshot root before is the previous after"),
            actual: before["root"].clone(),
            expected: previous_root.clone(),
            must: true,
        };
        if number == 1 {
            chain.expected = expected["resident_base"]["snapshot_root"].clone();
        }
        previous_root = after["root"].clone();
        checks.push(chain);
        if number == 1 {
            checks.push(Check {
                name: "step 1 · casebooks of the resident base".to_string(),
                actual: before["casebooks"].clone(),
                expected: expected["resident_base"]["casebooks"].clone(),
                must: true,
            });
            checks.push(Check {
                name: "step 1 · version of the resident base".to_string(),
                actual: before["casebook_version"].clone(),
                expected: expected["resident_base"]["casebook_version"].clone(),
                must: true,
            });
        }
        for load in step["loads"].as_array().into_iter().flatten() {
            if let Some(number) = load.as_u64() {
                origin_of_load.insert(number, name.clone());
            }
        }
        let step_checks =
            compare_resident(&name, step, &before, &after, &target_db, &origin_of_load);
        println!("\n=== resident step {number} · {name} against RESIDENT_EXPECTED.json ===");
        for check in &step_checks {
            let mark = if check.actual == check.expected {
                "ok  "
            } else if check.must {
                "FAIL"
            } else {
                "diff"
            };
            println!(
                "  {mark} {:<44} actual={} expected={}",
                check.name, check.actual, check.expected
            );
        }
        checks.extend(step_checks);
        let _ = std::fs::remove_dir_all(&root);
    }

    let failures: Vec<&Check> = checks
        .iter()
        .filter(|check| check.must && check.actual != check.expected)
        .collect();
    assert!(
        failures.is_empty(),
        "the resident vault: {} figures differ from RESIDENT_EXPECTED.json: {}",
        failures.len(),
        failures
            .iter()
            .map(|check| format!("{} ({} != {})", check.name, check.actual, check.expected))
            .collect::<Vec<_>>()
            .join("; ")
    );
}

/// Every parameter the harness sends for C_massive's scripted decisions is a
/// typed decision the host records (the mapping of a set whose `decisions.json`
/// is an array of decisions with their own `kind`).
///
/// This reads only the committed `decisions.json` (no `source/`), so it runs in
/// the ordinary suite; it is the part of C_massive's harness that does not need
/// the 10.8 M-value run (IMPLEMENTATION_NOTES.md D-199).
#[test]
fn the_decisions_of_c_massive_are_the_typed_decisions_of_the_host() {
    use crucible_pipeline::decisions::{
        Amendment, ColumnDecision, DidNotOccurRule, Policy, RowDecision,
    };
    let path = repo_root().join("testdata/C_massive/decisions.json");
    let decisions: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("decisions.json")).unwrap();
    let before = c_decisions_before_plan(&decisions);
    let after = c_decisions_after_signoff1(&decisions);
    for (method, params) in before.iter().chain(after.iter()) {
        let typed = match *method {
            "plan.declare" => {
                serde_json::from_value::<DidNotOccurRule>(params["did_not_occur_rule"].clone())
                    .map(|rule| format!("{:?}", rule.reason))
            }
            "policy.decide" => {
                serde_json::from_value::<Policy>(params["policy"].clone()).map(|policy| {
                    format!(
                        "{} {} {:?}",
                        policy.id,
                        policy.kind,
                        policy.operation.map(|operation| operation.op)
                    )
                })
            }
            "amendment.apply" => serde_json::from_value::<Amendment>(params["amendment"].clone())
                .map(|amendment| format!("{} {:?}", amendment.id, amendment.action)),
            "row.decide" => serde_json::from_value::<RowDecision>(params["decision"].clone())
                .map(|decision| format!("{}:{}", decision.dataset, decision.xpt_row)),
            "column.decide" => serde_json::from_value::<ColumnDecision>(params["decision"].clone())
                .map(|decision| format!("{}.{:?}", decision.dataset, decision.column)),
            other => panic!("the harness sends no method {other}"),
        };
        assert!(
            typed.is_ok(),
            "{method}: the parameter is not a typed decision: {:?} ({})",
            params,
            typed.unwrap_err()
        );
    }
    let count = |methods: &[(&'static str, Value)], method: &str| {
        methods.iter().filter(|(name, _)| *name == method).count()
    };
    // The plan: the 9-site date policy and the rule of the events that did not
    // occur (4 788 of them).
    assert_eq!(count(&before, "plan.declare"), 1);
    assert_eq!(count(&before, "policy.decide"), 1);
    // After sign-off 1: the `assign_unscheduled` policy P-026, the two
    // amendments P-024 and P-025, the two corrected rows and DM.AGE.
    assert_eq!(count(&after, "policy.decide"), 1);
    assert_eq!(count(&after, "amendment.apply"), 2);
    assert_eq!(count(&after, "row.decide"), 2);
    assert_eq!(count(&after, "column.decide"), 1);
    // The policy P-026 places 35 rows and the review corrected 2: no row of the
    // 37 orphans is skipped and none is left to the scoring.
    let orphans = decisions["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|decision| decision["id"] == json!("ORPHANS"))
        .unwrap();
    assert_eq!(orphans["rows"].as_array().map(Vec::len), Some(37));
    assert_eq!(orphans["assign_unscheduled"], json!(35));
    assert_eq!(orphans["correct"], json!(2));
    assert_eq!(orphans["skip"], json!(0));
}

/// The machine refuses a gate out of order and a re-plan without a
/// re-baseline (docs/22 §2.3).
#[test]
fn the_host_refuses_a_gate_out_of_order() {
    let root = scratch("host-run-order");
    let host = host(&root, TestProbes::default());
    let response = host.dispatch(
        &actor(),
        &Request::new(
            1,
            "gate.transform",
            json!({ "project_id": "prj_missing", "run_id": "run_1" }),
        ),
    );
    assert!(
        response.error.is_some(),
        "a gate of an unknown project is refused"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The artifacts of the machine are the evidence of the run.
#[test]
fn the_machine_records_every_stage() {
    let mut machine = crucible_engine::machine::RunMachine::new("prj_x", "run_1", "b3:extract");
    let mut artifacts = crucible_engine::machine::Artifacts::default();
    artifacts.count("pairs", 9);
    machine
        .advance(
            crucible_engine::machine::Stage::Planned,
            "GATE 2",
            "op",
            artifacts,
            "",
        )
        .expect("GATE 2");
    let value = serde_json::to_value(&machine).expect("serialises");
    assert_eq!(value["stage"], json!("PLANNED"));
    assert_eq!(value["artifacts"]["PLANNED"]["counts"]["pairs"], json!(9));
    let mut artifacts = crucible_engine::machine::Artifacts::default();
    artifacts.count("pairs", 10);
    machine
        .replan("GATE 2 (re-plan)", "op", artifacts, "")
        .expect("the re-plan");
    assert_eq!(machine.history.len(), 2);
    assert_eq!(machine.history[1].from, machine.history[1].to);
}

/// The comparison helper is exercised on a synthetic result, so that a broken
/// comparison cannot make a run pass.
#[test]
fn a_difference_with_expected_fails_the_check() {
    let set = repo_root().join("testdata/A_control");
    let expected = expected_of(&set);
    let mut machine = crucible_engine::machine::RunMachine::new("prj_a", "run_1", "b3:x");
    let mut artifacts = crucible_engine::machine::Artifacts::default();
    artifacts.count("b_rows", 1);
    artifacts.count("held_rows", 0);
    artifacts.count("events", 1);
    artifacts.count("event_dates", 1);
    artifacts.count("equal", 1);
    artifacts.count("readback_mismatch", 0);
    artifacts.count("derived_only_in_v", 0);
    artifacts.count("unexplained_abv", 0);
    artifacts.count("casebooks_written", 1);
    artifacts.count("casebooks_before", 20);
    artifacts.count("casebooks_after", 21);
    artifacts.digest("casebook_version_after", "2");
    artifacts.digest("snapshot_root_before", "x");
    artifacts.digest("snapshot_root_after", "y");
    machine
        .advance(
            crucible_engine::machine::Stage::Planned,
            "GATE 2",
            "op",
            artifacts.clone(),
            "",
        )
        .expect("GATE 2");
    machine
        .advance(
            crucible_engine::machine::Stage::SignedOff1,
            "SIGNOFF_1",
            "op",
            artifacts.clone(),
            "",
        )
        .expect("sign-off 1");
    machine
        .advance(
            crucible_engine::machine::Stage::Transformed,
            "GATE 3",
            "op",
            artifacts.clone(),
            "",
        )
        .expect("GATE 3");
    machine
        .advance(
            crucible_engine::machine::Stage::Checked,
            "GATE 4",
            "op",
            artifacts.clone(),
            "",
        )
        .expect("GATE 4");
    machine
        .advance(
            crucible_engine::machine::Stage::Rehearsed,
            "GATE 4.5",
            "op",
            artifacts.clone(),
            "",
        )
        .expect("GATE 4.5");
    for (stage, act) in [
        (crucible_engine::machine::Stage::SignedOff2, "SIGNOFF_2"),
        (crucible_engine::machine::Stage::Cutover, "CUTOVER"),
        (crucible_engine::machine::Stage::Loaded, "GATE 5"),
        (crucible_engine::machine::Stage::Verified, "GATE 5.5"),
    ] {
        machine
            .advance(stage, act, "op", artifacts.clone(), "")
            .expect("the stage");
    }
    let result = RunResult::without_act(serde_json::to_value(&machine).expect("serialises"));
    let checks = compare("synthetic", &result, &expected);
    let failures = checks
        .iter()
        .filter(|check| check.must && check.actual != check.expected)
        .count();
    assert!(failures > 0, "a wrong result must fail the comparison");
}

/// The `[study]` configuration of a set is read by the gates.
#[test]
fn the_study_section_is_required_by_the_gates() {
    let root = scratch("host-run-study");
    let set = repo_root().join("testdata/A_control");
    let (python, pythonpath) = double();
    let config = write_study_config(
        &root,
        "prj_study",
        &set,
        "template/mapping_template.json",
        None,
        Some("template/rulepack_seed.json"),
        Some("template/study_bindings.json"),
        Some(&set.join("sites.csv")),
        &repo_root().join("testdata/V_vault/cde.json"),
        Some(&set.join("design_changes")),
        &root.join("target.db"),
        &python,
        &pythonpath,
        1_000_000,
    );
    let text = std::fs::read_to_string(&config).expect("the configuration");
    assert!(text.contains("[study]"), "the section is written");
    assert!(text.contains("target_kind = \"simulated\""));
    let parsed: crucible_core::config::Config =
        crucible_core::config::Config::from_toml(&text).expect("the configuration parses");
    let study = parsed.study.expect("the section is read");
    assert_eq!(study.target_module.as_deref(), Some("vaultsim"));
    assert_eq!(study.source_system, "CRUCIBLE");
    let _ = std::fs::remove_dir_all(&root);
}

/// An empty map of the artifacts of the machine is not an evidence package.
#[test]
fn the_artifacts_of_a_stage_are_named() {
    let mut artifacts = crucible_engine::machine::Artifacts::default();
    artifacts.file("plan.json", "b3:plan");
    artifacts.digest("plan_hash", "b3:plan");
    artifacts.count("pairs", 9);
    let value = serde_json::to_value(&artifacts).expect("serialises");
    assert_eq!(value["files"]["plan.json"], json!("b3:plan"));
    assert_eq!(value["digests"]["plan_hash"], json!("b3:plan"));
    assert_eq!(value["counts"]["pairs"], json!(9));
    let _: BTreeMap<String, String> = BTreeMap::new();
}

// ---------------------------------------------------------------------------
// Block 21 (D-169): Auditor 2 of GATE 3.2 is `verifier-py`
// ---------------------------------------------------------------------------

/// Drives a set from the host up to sign-off 1 and returns the study of its
/// run, so that GATE 3.2 can be called with the inputs the auditor reads.
#[allow(clippy::too_many_arguments)]
fn study_until_plan(
    name: &str,
    project_id: &str,
    set: &Path,
    template: &str,
    rulepack: Option<&str>,
    seed: Option<&str>,
    bindings: Option<&str>,
    sites: Option<&Path>,
    design_changes: Option<&Path>,
    changes: &[&str],
    rows_per_block: u64,
) -> PlannedStudy {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let target_db = root.join("target").join("vault.db");
    std::fs::create_dir_all(target_db.parent().expect("a parent")).expect("the target directory");
    std::fs::copy(repo_root().join("testdata/V_vault/vault.db"), &target_db)
        .expect("the target is copied");
    let (python, pythonpath) = double();
    let config = write_study_config(
        &root,
        project_id,
        set,
        template,
        rulepack,
        seed,
        bindings,
        sites,
        &repo_root().join("testdata/V_vault/cde.json"),
        design_changes,
        &target_db,
        &python,
        &pythonpath,
        rows_per_block,
    );
    call(
        &host,
        "project.create",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    let extracted = call(
        &host,
        "extract.start",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    let extract_hash = extracted["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();
    let run = call(
        &host,
        "run.create",
        json!({ "project_id": project_id, "extract": extract_hash }),
    );
    let run_id = run["run_id"].as_str().expect("a run id").to_string();
    let params = json!({ "project_id": project_id, "run_id": run_id });
    call(
        &host,
        "contract.snapshot",
        json!({ "project_id": project_id, "run_id": run_id }),
    );
    call(&host, "site.register", params.clone());
    if set.join("decisions.json").exists() {
        record_decisions(&host, project_id, &run_id, set, &PlanExtras::default());
    }
    call(&host, "gate.plan", params.clone());
    for change in changes {
        let apply = json!({ "project_id": project_id, "run_id": run_id, "change_id": change });
        let error = refused_text(&host, "design_change.apply", apply);
        assert!(
            error.contains("DESIGN_CHANGE_APPROVED") || error.contains("approved"),
            "a design change is not applied without its approval event: {error}"
        );
        call(
            &host,
            "design_change.approve",
            json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
        );
        call(
            &host,
            "design_change.apply",
            json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
        );
    }
    if !changes.is_empty() {
        call(&host, "gate.plan", params.clone());
    }
    PlannedStudy {
        root,
        host,
        config,
        run_id,
        extract_hash,
    }
}

/// A study of a test planned by GATE 2 and not signed yet.
struct PlannedStudy {
    root: PathBuf,
    host: crucible_engine::host::Host,
    config: PathBuf,
    run_id: String,
    extract_hash: String,
}

/// [`study_until_plan`], then sign-off 1 with every evidence item acknowledged.
#[allow(clippy::too_many_arguments)]
fn study_until_signoff1(
    name: &str,
    project_id: &str,
    set: &Path,
    template: &str,
    rulepack: Option<&str>,
    seed: Option<&str>,
    bindings: Option<&str>,
    sites: Option<&Path>,
    design_changes: Option<&Path>,
    changes: &[&str],
    rows_per_block: u64,
) -> (PathBuf, crucible_engine::gates::Study) {
    let PlannedStudy {
        root,
        host,
        config,
        run_id,
        extract_hash,
    } = study_until_plan(
        name,
        project_id,
        set,
        template,
        rulepack,
        seed,
        bindings,
        sites,
        design_changes,
        changes,
        rows_per_block,
    );
    let params = json!({ "project_id": project_id, "run_id": run_id });
    let plan_hash = call(&host, "run.state", params.clone())["artifacts"]["PLANNED"]["digests"]
        ["plan_hash"]
        .as_str()
        .expect("a plan hash")
        .to_string();
    signoff1_after_acking(&host, project_id, &run_id, &plan_hash);
    if set.join("decisions.json").exists() {
        record_decisions_after_signoff1(&host, project_id, &run_id, set);
    }
    let run_dir = root
        .join("projects")
        .join(project_id)
        .join("runs")
        .join(&run_id);
    let extract_dir = crucible_engine::goto::extract_dir(
        &root,
        project_id,
        &crucible_core::hash::Hash::from_b3(&extract_hash).expect("the digest parses"),
    );
    let study = crucible_engine::gates::Study::open(&config, &run_dir, &extract_dir)
        .expect("the study of the run opens");
    (root, study)
}

/// Copies a directory tree, files only.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("the directory is created");
    for entry in std::fs::read_dir(from).expect("the directory is read") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("the file is copied");
        }
    }
}

/// Changes **one value** of A that reaches B: the first text cell of
/// `AE.AETERM` in the snapshot of an extract, re-encoded canonically. The two
/// auditors compare B, so a column no mapping reads would show no difference.
/// Returns what was changed, never the value.
fn tamper_one_value(extract: &Path, data_root: &Path, project_id: &str) -> String {
    let identity = crucible_engine::keys::load_data_identity(data_root, project_id)
        .expect("the data key is read")
        .expect("the project has a data key");
    crucible_pipeline::atrest::register_key(extract, &identity);
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(extract.join("manifest.json")).expect("the manifest"),
    )
    .expect("the manifest parses");
    let object = manifest["objects"]
        .as_array()
        .expect("objects")
        .iter()
        .find(|object| object["name"] == "AE")
        .expect("the AE object");
    // A snapshot names its columns by their letter; the manifest says which one
    // is `AETERM`.
    let letter = object["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .find(|column| column["name"] == "AETERM")
        .and_then(|column| column["letter"].as_str())
        .expect("the letter of AETERM")
        .to_string();
    let relative = object["blocks"][0]["snapshot"]["path"]
        .as_str()
        .expect("a snapshot path");
    let path = extract.join(relative);
    let bytes =
        crucible_pipeline::atrest::read_plain_with(&path, &identity).expect("the snapshot is read");
    let file = crucible_core::parquet::read(&bytes).expect("the snapshot is a Parquet file");
    let mut columns = file.columns.clone();
    let mut changed = false;
    for column in columns.iter_mut() {
        if column.name != letter {
            continue;
        }
        let crucible_core::parquet::Values::ByteArray(values) = &mut column.values else {
            continue;
        };
        let Some(first) = values.first().cloned() else {
            continue;
        };
        let Some(crucible_core::canonical::RawValue::Text(text)) =
            crucible_core::canonical::raw_decode(&first)
        else {
            continue;
        };
        let mut changed_text = text;
        changed_text.push('X');
        values[0] = crucible_core::canonical::raw_encode(
            &crucible_core::canonical::RawValue::Text(changed_text),
        );
        changed = true;
        break;
    }
    assert!(changed, "a text cell of A to change");
    let written =
        crucible_core::parquet::write(&columns, &crucible_core::parquet::WriteOptions::default())
            .expect("the snapshot is written");
    // The tampered snapshot is written back through the same at-rest
    // encryption: what differs is the value, not the container.
    crucible_pipeline::atrest::write_encrypted(&path, &identity, &written)
        .expect("the snapshot is replaced");
    "AE.AETERM".to_string()
}

/// Auditor 2 is `verifier-py`: the two auditors agree on the run, the artifacts
/// say the auditor is independent, and **one value that differs** for the
/// auditor makes GATE 3.2 refuse the run (docs/04 §3.2.4, level 1).
#[test]
#[ignore = "needs testdata/B_poor/source and the pinned Python; run with `cargo xtask fixtures`"]
fn a_difference_in_one_value_makes_gate_3_2_refuse_the_run() {
    let set = repo_root().join("testdata/B_poor");
    let (root, study) = study_until_signoff1(
        "host-run-auditor2",
        "prj_b-poor",
        &set,
        "template/b_poor_generic_odm.json",
        Some("rulepack"),
        None,
        None,
        Some(&repo_root().join("testdata/V_vault/sites.csv")),
        Some(&set.join("design_changes")),
        &[
            "DC-B_poor-01",
            "DC-B_poor-02",
            "DC-B_poor-03",
            "DC-B_poor-04",
            "DC-B_poor-05",
        ],
        1_000_000,
    );
    let (python, _pythonpath) = double();
    let mut inputs = crucible_engine::gates::auditor_inputs_of(&study).expect("auditor inputs");
    inputs.python = Some(python);
    inputs.module_path = Some(repo_root().join("verifier-py"));

    // The run as it is: the independent auditor recomputes the same B.
    let artifacts = crucible_engine::gates::transform_and_audit(&study, &inputs)
        .expect("the two auditors agree on the transformation");
    assert_eq!(
        artifacts.digest_of("auditor2_implementation"),
        Some("verifier-py"),
        "the artifacts name the independent implementation"
    );
    assert_eq!(
        artifacts.digest_of("auditor2_independent"),
        Some("true"),
        "the artifacts say the second auditor is independent"
    );
    assert!(
        artifacts.count_of("auditor_reports").unwrap_or(0) > 0,
        "every pair has a report from both auditors"
    );

    // One value of A differs for the auditor: GATE 3.2 refuses the run.
    let tampered = root.join("extract-tampered");
    copy_tree(&study.extract_dir, &tampered);
    let changed = tamper_one_value(&tampered, &root, "prj_b-poor");
    inputs.extract_dir = tampered;
    let error = crucible_engine::gates::transform_and_audit(&study, &inputs)
        .expect_err("a difference in one value is refused");
    let address = error.address.clone().unwrap_or_default();
    assert!(
        address.contains("the independent auditor disagrees"),
        "the refusal names the disagreement, not the value: {address}"
    );
    println!("the auditor read another {changed}; GATE 3.2 refused: {address}");
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// A crash between the load and the state of the run
// ---------------------------------------------------------------------------

/// The load of GATE 5.5 commits in the destination **before** the run records
/// that it verified. If the process dies in between, `gate.verify` is called
/// again on a destination that already holds the casebooks of the run: it must
/// not load them a second time, must not take them for somebody else's, and
/// must answer the same figures (docs/04 §5.5).
#[test]
#[ignore = "needs testdata/B_poor/source and the pinned Python; run with `cargo xtask fixtures`"]
fn a_verification_interrupted_after_the_load_compares_the_same_rows_again() {
    let set = repo_root().join("testdata/B_poor");
    let (root, study) = study_until_signoff1(
        "host-run-verify-twice",
        "prj_b-poor",
        &set,
        "template/b_poor_generic_odm.json",
        Some("rulepack"),
        None,
        None,
        Some(&repo_root().join("testdata/V_vault/sites.csv")),
        Some(&set.join("design_changes")),
        &[
            "DC-B_poor-01",
            "DC-B_poor-02",
            "DC-B_poor-03",
            "DC-B_poor-04",
            "DC-B_poor-05",
        ],
        1_000_000,
    );
    let host = host(&root, TestProbes::default());
    let run_id = study
        .run_dir
        .file_name()
        .expect("a run directory")
        .to_string_lossy()
        .to_string();
    let params = json!({ "project_id": "prj_b-poor", "run_id": run_id });
    for method in [
        "gate.transform",
        "gate.check",
        "gate.rehearse",
        "gate.signoff2",
    ] {
        call(&host, method, params.clone());
    }
    // The source changed after the extract: the cutover is refused, and the run
    // goes on when the source is the one that was read.
    let changed_source = root.join("changed_source");
    copy_tree(&set.join("source"), &changed_source);
    let queries = changed_source.join("queries.csv");
    let mut bytes = std::fs::read(&queries).expect("the queries are read");
    bytes.extend_from_slice(b"\n");
    std::fs::write(&queries, bytes).expect("the source changes");
    let config = root.join("prj_b-poor.toml");
    let text = std::fs::read_to_string(&config).expect("the configuration");
    let moved = text.replace(&toml_path(&set.join("source")), &toml_path(&changed_source));
    assert_ne!(moved, text, "the configuration names the source");
    std::fs::write(&config, moved).expect("the configuration is written");
    let refused = host
        .dispatch(
            &actor(),
            &crucible_engine::rpc::Request::new(
                1,
                "gate.cutover",
                cutover_params("prj_b-poor", &run_id),
            ),
        )
        .error
        .expect("the cutover is refused");
    let address = refused.data.address.unwrap_or_default();
    assert!(address.contains("queries.csv changed"), "{address}");
    std::fs::write(&config, text).expect("the configuration goes back");

    declare_cutover(&host, "prj_b-poor", &run_id);
    call(&host, "gate.load", params.clone());

    let machine = study.run_dir.join("machine.json");
    let before_verify = std::fs::read(&machine).expect("the state before the verification");
    let verified = |answer: &Value| answer["artifacts"]["VERIFIED"].clone();
    call(&host, "gate.verify", params.clone());
    let first = verified(&call(&host, "run.state", params.clone()));
    assert!(
        first["counts"]["equal"].as_u64().unwrap_or(0) > 0,
        "the first verification compares values: {first}"
    );

    // The process died after the load: the state of the run is the old one.
    std::fs::write(&machine, &before_verify).expect("the state goes back");
    call(&host, "gate.verify", params.clone());
    let second = verified(&call(&host, "run.state", params));
    assert_eq!(
        first, second,
        "the interrupted verification answers the same figures"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// docs/25 §4.2, variant `no_sponsor_signoff` (tests 99 and 108): the sponsor's
/// decision on `DM.ETHOTH` is missing, so sign-off 2 is refused and says what it
/// waits for. Once the decision is recorded, the same run is signed.
#[test]
#[ignore = "needs testdata/B_poor/source; run with `cargo xtask fixtures`"]
fn sign_off_2_waits_for_the_sponsor_and_for_every_row() {
    let base = repo_root().join("testdata/B_poor");
    let copies = scratch("host-signoff2-set");
    let set = copies.join("B_poor");
    copy_tree(&base, &set);
    for file in ["decisions.json", "template/b_poor_generic_odm.json"] {
        std::fs::copy(
            base.join("variants/no_sponsor_signoff").join(file),
            set.join(file),
        )
        .expect("the files of the variant");
    }
    // The main set loads the column through this change (H-265); here the
    // sponsor has not approved it, so the study does not hold it.
    std::fs::remove_file(set.join("design_changes/DC-B_poor-04.json"))
        .expect("the change nobody approved");
    std::fs::remove_file(set.join("design_changes/DC-B_poor-05.json"))
        .expect("the H-266 change depends on the declined one");
    let project_id = "prj_b-poor";
    let (root, _) = study_until_signoff1(
        "host-signoff2",
        project_id,
        &set,
        "template/b_poor_generic_odm.json",
        Some("rulepack"),
        None,
        None,
        Some(&repo_root().join("testdata/V_vault/sites.csv")),
        Some(&set.join("design_changes")),
        &["DC-B_poor-01", "DC-B_poor-02", "DC-B_poor-03"],
        1_000_000,
    );
    let host = host(&root, TestProbes::default());
    let params = json!({ "project_id": project_id, "run_id": "run_1" });
    let with = |key: &str, value: Value| {
        let mut all = params.clone();
        all[key] = value;
        all
    };
    let refused = || {
        let response = host.dispatch(
            &actor(),
            &crucible_engine::rpc::Request::new(1, "gate.signoff2", params.clone()),
        );
        let error = serde_json::to_value(response.error.expect("sign-off 2 is refused"))
            .expect("the error serialises")
            .to_string();
        println!("sign-off 2: {error}");
        error
    };
    for method in ["gate.transform", "gate.check", "gate.rehearse"] {
        call(&host, method, params.clone());
    }

    let error = refused();
    assert!(error.contains("PENDING_DECISION"), "{error}");
    assert!(error.contains("DM.ETHOTH"), "{error}");
    assert_eq!(
        call(&host, "run.state", params.clone())["stage"],
        json!("REHEARSED"),
        "a refused signature moves nothing"
    );

    // The sponsor declines the column in writing: nothing else was open.
    call(
        &host,
        "sponsor.signoff",
        with(
            "decision",
            json!({ "id": "SPN-01", "decision": "SPONSOR_DECLINED",
                    "design_change": "DC-B_poor-04" }),
        ),
    );
    assert!(
        refused().contains("DM.ETHOTH"),
        "the column names no reference yet"
    );
    call(
        &host,
        "column.decide",
        with(
            "decision",
            json!({ "dataset": "DM", "column": "ETHOTH", "triage": "CLINICAL",
                    "action": "SPONSOR_DECLINED", "sponsor_signoff": "SPN-01" }),
        ),
    );

    // A row put in quarantine stops it again, until it is released and GATE 3
    // runs with the decision.
    let row = |action: &str| json!({ "dataset": "VS", "xpt_row": 1, "action": action });
    call(&host, "row.decide", with("decision", row("QUARANTINE")));
    assert!(refused().contains("quarantine"));
    call(
        &host,
        "row.decide",
        with("decision", row("RELEASE_QUARANTINE")),
    );
    for method in ["gate.transform", "gate.check", "gate.rehearse"] {
        call(&host, method, params.clone());
    }
    let signed = call(&host, "gate.signoff2", params.clone());
    assert_eq!(signed["stage"], json!("SIGNED_OFF_2"));
    // After sign-off 2 the transformation is closed.
    let late = host.dispatch(
        &actor(),
        &crucible_engine::rpc::Request::new(1, "gate.transform", params.clone()),
    );
    assert!(late.error.is_some(), "GATE 3 does not run after sign-off 2");
    for root in [root, copies] {
        let _ = std::fs::remove_dir_all(&root);
    }
}

// ---------------------------------------------------------------------------
// N_nhanes (docs/25 §5A): the real data and its seeded defects through the host
// ---------------------------------------------------------------------------

/// The sealed B of a run: one outcome per pair (`b/outcomes.json`, GATE 3).
fn n_nhanes_outcomes(root: &Path, project_id: &str) -> Vec<Value> {
    let b_dir = root
        .join("projects")
        .join(project_id)
        .join("runs")
        .join("run_1")
        .join("b");
    let age = b_dir.join("outcomes.json.age");
    let plain = b_dir.join("outcomes.json");
    let path = if age.exists() { age } else { plain };
    let bytes = crucible_pipeline::atrest::read_plain(&path)
        .unwrap_or_else(|_| panic!("{} is read", path.display()));
    let value: Value = serde_json::from_slice(&bytes).expect("the outcomes parse");
    value.as_array().expect("an array of pair outcomes").clone()
}

/// The outcome of one pair, by its exact name (`CM→CM`, `LB→LBSUPP`, …).
fn n_nhanes_pair<'a>(outcomes: &'a [Value], pair: &str) -> &'a Value {
    outcomes
        .iter()
        .find(|outcome| outcome["pair"] == json!(pair))
        .unwrap_or_else(|| panic!("the pair {pair} is in the outcomes"))
}

/// The loss and exclusion register of a closed run (`archive/loss_register.json`).
fn n_nhanes_loss_register(root: &Path, project_id: &str) -> Value {
    let path = root
        .join("projects")
        .join(project_id)
        .join("archive")
        .join("loss_register.json");
    serde_json::from_str(
        &std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} is read", path.display())),
    )
    .expect("the loss register parses")
}

/// The rows of B of a pair.
fn n_nhanes_rows(pair: &Value) -> usize {
    pair["rows"].as_array().map(Vec::len).unwrap_or(0)
}

/// The rows held by a pair.
fn n_nhanes_held(pair: &Value) -> usize {
    pair["held"].as_array().map(Vec::len).unwrap_or(0)
}

/// The count of one reason code among the defects of the rows or of the held rows.
fn n_nhanes_reason_count(pair: &Value, reason: &str) -> usize {
    let mut count = 0;
    for list in ["rows", "held"] {
        for row in pair[list].as_array().into_iter().flatten() {
            for defect in row["defects"].as_array().into_iter().flatten() {
                if defect["reason"] == json!(reason) {
                    count += 1;
                }
            }
        }
    }
    count
}

/// The skipped rows of a pair, by the reason code of the decision that kept them out.
fn n_nhanes_skipped_by_reason(pair: &Value, reason: &str) -> usize {
    pair["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["reason"] == json!(reason))
        .count()
}

/// The rows of B of a pair whose shadow carries a legacy record id.
fn n_nhanes_rows_by_record<'a>(pair: &'a Value, record_id: &str) -> Vec<&'a Value> {
    pair["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["shadow"]["__legacy_record_id"] == json!(record_id))
        .collect()
}

/// The rows of B of a pair that satisfy a predicate on their items.
fn n_nhanes_rows_where(pair: &Value, mut keep: impl FnMut(&Value) -> bool) -> usize {
    pair["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| keep(row))
        .count()
}

/// H-265 (docs/23 §3.7): no column with information stays in the legacy archive
/// alone and the sponsor declines nothing in the main sets.
///
/// * no pair of the close act ends any row `ARCHIVED_ONLY`;
/// * no entry of the loss and exclusion register is `SPONSOR_DECLINED`, and no
///   `data_item` entry is `ARCHIVED_ONLY`: every source column reached the
///   vault, in the casebook or in its dataset's supplemental form.
fn assert_no_archive_only(name: &str, act: &Value, register: &Value) {
    if let Some(pairs) = act["final_row_status"].as_object() {
        for (pair, counts) in pairs {
            assert_eq!(
                counts["ARCHIVED_ONLY"].as_u64().unwrap_or(0),
                0,
                "{name}: {pair} ends rows ARCHIVED_ONLY"
            );
        }
    }
    for entry in register["entries"].as_array().into_iter().flatten() {
        assert_ne!(
            entry["source_outcome"],
            json!("SPONSOR_DECLINED"),
            "{name}: the register entry {} is SPONSOR_DECLINED",
            entry["entry"]
        );
        if entry["category"] == json!("data_item") {
            assert_ne!(
                entry["outcome"],
                json!("ARCHIVED_ONLY"),
                "{name}: the column {} is archived only",
                entry["source"]
            );
        }
    }
}

/// H-265 (docs/23 §3.7): every source column of the extract is mapped by some
/// pair of the plan, dropped by some pair (proved `NO_INFORMATION`), or is a
/// column the structural key and the event source consume. Returns the columns
/// that are none of those.
///
/// It reads the final plan (`plan.json`, after the design changes were applied)
/// and the extract's manifest (`manifest.json`), never the engine's internal
/// counter: a dataset that feeds two forms (a form and its supplemental form) is
/// counted once per pair in `PLANNED.new_items` (finding F-6).
fn n_nhanes_columns_without_destination(root: &Path, project_id: &str) -> Vec<String> {
    use std::collections::BTreeSet;
    let project = root.join("projects").join(project_id);
    let mut columns: Vec<String> = Vec::new();
    let extracts = project.join("extracts");
    let mut read = false;
    for entry in std::fs::read_dir(&extracts).expect("the extracts directory") {
        let manifest_path = entry.expect("an extract").path().join("manifest.json");
        if !manifest_path.exists() {
            continue;
        }
        let manifest: Value = serde_json::from_str(
            &std::fs::read_to_string(&manifest_path).expect("the manifest is read"),
        )
        .expect("the manifest parses");
        for object in manifest["objects"]
            .as_array()
            .expect("the objects of the extract")
        {
            let name = object["name"].as_str().unwrap_or_default();
            for column in object["columns"].as_array().into_iter().flatten() {
                let column = column["name"]
                    .as_str()
                    .or_else(|| column.as_str())
                    .unwrap_or_default();
                columns.push(format!("{name}.{column}"));
            }
        }
        read = true;
        break;
    }
    assert!(read, "the extract manifest is read");
    let plan: Value = serde_json::from_str(
        &std::fs::read_to_string(project.join("runs").join("run_1").join("plan.json"))
            .expect("the plan is read"),
    )
    .expect("the plan parses");
    let mut used: BTreeSet<String> = BTreeSet::new();
    let add = |value: &Value, dataset: &str, used: &mut BTreeSet<String>| {
        for source in value.as_array().into_iter().flatten() {
            if let Some(name) = source.as_str() {
                if name.contains('.') {
                    used.insert(name.to_string());
                } else {
                    used.insert(format!("{dataset}.{name}"));
                }
            }
        }
    };
    for object in plan["objects"].as_array().into_iter().flatten() {
        let form = object["form"].as_str().unwrap_or_default();
        for pair in object["pairs"].as_array().into_iter().flatten() {
            let dataset = pair["pair"]
                .as_str()
                .unwrap_or_default()
                .split('\u{2192}')
                .next()
                .unwrap_or_default()
                .to_string();
            for mapping in pair["columns"].as_array().into_iter().flatten() {
                add(&mapping["source"], &dataset, &mut used);
            }
            for dropped in pair["dropped"].as_array().into_iter().flatten() {
                if let Some(source) = dropped["source"].as_str() {
                    used.insert(source.to_string());
                }
            }
            if let Some(structure) = pair["structure"].as_object() {
                for key in ["site", "subject", "event_group", "event", "item_group"] {
                    if let Some(component) = structure.get(key) {
                        add(&component["source"], &dataset, &mut used);
                    }
                }
                for rule in structure
                    .get("sequences")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    add(&rule["order_by"], &dataset, &mut used);
                }
            }
            let _ = form;
        }
    }
    for source in plan["event_sources"].as_array().into_iter().flatten() {
        let dataset = source["dataset"].as_str().unwrap_or_default();
        for key in ["site", "subject", "event_group", "event"] {
            add(&source[key]["source"], dataset, &mut used);
        }
        if let Some(date) = source.get("event_date") {
            add(&date["source"], dataset, &mut used);
        }
        add(&source["legacy_identity"], dataset, &mut used);
        for rule in source["sequences"].as_array().into_iter().flatten() {
            add(&rule["order_by"], dataset, &mut used);
        }
    }
    columns
        .into_iter()
        .filter(|column| !used.contains(column))
        .collect()
}

/// Drives one N_nhanes variant through every gate from the host, applying the
/// four approved design changes of the H-265 settlement (`design_changes/`):
/// the laboratory codelists (DC-N_nhanes-01), the MH questionnaire form
/// (DC-N_nhanes-02), the clinical columns without a home (DC-N_nhanes-03) and
/// the supplemental forms `CMSUPP`, `DMSUPP`, `LBSUPP`, `SVSUPP` and `VSSUPP`
/// (DC-N_nhanes-04).
fn run_n_nhanes(
    name: &str,
    project_id: &str,
    set: &Path,
    template: &str,
    rulepack: &str,
) -> (PathBuf, RunResult) {
    let changes = repo_root().join("testdata/N_nhanes/design_changes");
    let (root, _host, result) = run_set(
        name,
        project_id,
        set,
        template,
        Some(rulepack),
        None,
        None,
        Some(&repo_root().join("testdata/N_nhanes/sites.csv")),
        Some(&changes),
        &[
            "DC-N_nhanes-01",
            "DC-N_nhanes-02",
            "DC-N_nhanes-03",
            "DC-N_nhanes-04",
        ],
        1_000_000,
        &PlanExtras::default(),
    );
    (root, result)
}

/// N_nhanes (docs/25 §5A) under H-265 (docs/23 §3.7): the real package and
/// `variants/seeded_defects` run from the host over the XP-301 design with the
/// settlement of `testdata/N_nhanes/TRIAGE.md`: every source column reaches the
/// vault (the casebook or the dataset's supplemental form), no row is held and
/// nothing is declined.
///
/// `EXPECTED.json` of N_nhanes states no engine outcome (docs/25 §5A.5: the
/// generator cannot run the engine). What the engine does is therefore
/// **recorded here from the run**, and each seeded defect of
/// `variants/seeded_defects/defects.json` is checked against what the engine
/// really reported for its cells and its rows:
///
/// * NN-01 `DUPLICATE_ROW` — detected: the four duplicate rows (VS ×2, CM ×2)
///   are the rows the signed `SKIP` decisions keep out of B, `NO_INFORMATION`.
/// * NN-02 `AMBIGUOUS_FORMAT` — **not reported**: with the per-site date
///   policy signed, the engine collapses the parse chain to the policy rule
///   (`ops_with_date_rule`), so the 11 ambiguous dates of site 144-1 parse as
///   `mdy` in a profile T1 row and no `AMBIGUOUS_FORMAT` defect is raised
///   (finding F-1 of `IMPLEMENTATION_NOTES.md`).
/// * NN-03 `normalize_unit` — **not expressed**: the XP-301 `LB` form has a
///   text result (`LBORRES`), so the template has no chain to normalise; the 22
///   seeded results of site 138-2 (`LBXHGB`, `LBXMC` in g/L) load as written
///   under the extended codelist code `LBUNIT.G_L` (finding F-2).
/// * NN-04 `ORPHAN_REFERENCE` — **not reported**: a subject key with no `DM`
///   row is not a reference the engine resolves (the subject is a string of
///   the structural key); the two `CORRECT` decisions load the rows under the
///   right subject (finding F-3).
/// * NN-05 whitespace — the values are trimmed by the template's `trim` step
///   (profile T1): a `rulepack` text rule other than `ascii-hyphen` is not in
///   the closed operation vocabulary of the template binder, so no rule effect
///   is recorded (finding F-4).
/// * NN-06 `KEY_CONFLICT` — **not reported**: the engine raises `KEY_CONFLICT`
///   only from `resolve_ref`; two rows with the same (subject, visit, test)
///   and different results are two item-group instances of the repeating `LB`
///   form (finding F-5).
#[test]
#[ignore = "needs testdata/N_nhanes/source and variants/seeded_defects/source"]
fn n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted() {
    // --- 1. the real package, through every gate -------------------------
    let real = repo_root().join("testdata/N_nhanes");
    let (root_real, real_result) = run_n_nhanes(
        "host-run-n-nhanes-h265",
        "prj_nhanes",
        &real,
        "template/n_nhanes_generic_odm.json",
        "rulepack",
    );
    assert_eq!(
        real_result.machine["stage"],
        json!("CLOSED"),
        "the real set closes"
    );
    assert!(
        n_nhanes_columns_without_destination(&root_real, "prj_nhanes").is_empty(),
        "real: every source column reaches the casebook or its dataset's supplemental form (H-265)"
    );
    assert_eq!(
        real_result.count("PLANNED", "event_sources"),
        1,
        "SV feeds the events"
    );
    assert_eq!(
        real_result.count("TRANSFORMED", "held_rows"),
        0,
        "no row is held"
    );
    assert_eq!(
        real_result.count("TRANSFORMED", "events"),
        600,
        "two events (SCREENING, EXAM) for each of the 300 subjects"
    );
    assert_eq!(
        real_result.count("VERIFIED", "readback_mismatch"),
        0,
        "nothing read back differs"
    );
    assert_eq!(
        real_result.count("VERIFIED", "missing_in_v"),
        0,
        "nothing of B is missing in V"
    );
    assert_eq!(
        real_result.count("VERIFIED", "unexpected_in_v"),
        0,
        "no value is unexpected in V"
    );
    assert_eq!(
        real_result.count("CHECKED", "design_check_defects"),
        0,
        "the design checks are clean"
    );
    let real_register = n_nhanes_loss_register(&root_real, "prj_nhanes");
    assert_no_archive_only("N_nhanes real", &real_result.act, &real_register);
    let real_outcomes = n_nhanes_outcomes(&root_real, "prj_nhanes");
    let real_pairs: [(&str, usize); 10] = [
        ("DM\u{2192}DM", 300),
        ("DM\u{2192}DMSUPP", 300),
        ("SV\u{2192}SVSUPP", 600),
        ("VS\u{2192}VS", 300),
        ("VS\u{2192}VSSUPP", 300),
        ("LB\u{2192}LB", 14_431),
        ("LB\u{2192}LBSUPP", 14_431),
        // 162 participants take no medicine: their answer is in CMSUPP and
        // there is no medication to record.
        ("CM\u{2192}CM", 484),
        ("CM\u{2192}CMSUPP", 646),
        ("MH\u{2192}MHQ", 300),
    ];
    assert_eq!(
        real_outcomes.len(),
        real_pairs.len(),
        "the pairs of the settlement"
    );
    for (pair, rows) in real_pairs {
        let outcome = n_nhanes_pair(&real_outcomes, pair);
        assert_eq!(n_nhanes_rows(outcome), rows, "real {pair}: rows of B");
        assert_eq!(n_nhanes_held(outcome), 0, "real {pair}: no held row");
    }
    println!(
        "N_nhanes real: {} pairs, every row loaded, no column archived only",
        real_outcomes.len()
    );

    // --- 2. the seeded variant, through every gate -----------------------
    let set = repo_root().join("testdata/N_nhanes/variants/seeded_defects");
    let (root, result) = run_n_nhanes(
        "host-run-n-nhanes-seeded-h265",
        "prj_nh-seed",
        &set,
        "../../template/n_nhanes_generic_odm.json",
        "../../rulepack",
    );
    assert_eq!(
        result.machine["stage"],
        json!("CLOSED"),
        "the seeded variant closes"
    );
    assert!(
        n_nhanes_columns_without_destination(&root, "prj_nh-seed").is_empty(),
        "seeded: every source column reaches the casebook or its dataset's supplemental form (H-265)"
    );
    assert_eq!(
        result.count("TRANSFORMED", "held_rows"),
        0,
        "no row is held"
    );
    assert_eq!(result.count("VERIFIED", "readback_mismatch"), 0);
    assert_eq!(result.count("VERIFIED", "missing_in_v"), 0);
    assert_eq!(result.count("VERIFIED", "unexpected_in_v"), 0);
    assert_eq!(
        result.count("CHECKED", "design_check_defects"),
        0,
        "the design checks are clean"
    );
    let register = n_nhanes_loss_register(&root, "prj_nh-seed");
    assert_no_archive_only("N_nhanes seeded", &result.act, &register);

    let outcomes = n_nhanes_outcomes(&root, "prj_nh-seed");
    let vs = n_nhanes_pair(&outcomes, "VS\u{2192}VS");
    let cm = n_nhanes_pair(&outcomes, "CM\u{2192}CM");
    let dm = n_nhanes_pair(&outcomes, "DM\u{2192}DM");
    let lb = n_nhanes_pair(&outcomes, "LB\u{2192}LB");
    let seeded_pairs: [(&str, usize); 10] = [
        ("DM\u{2192}DM", 300),
        ("DM\u{2192}DMSUPP", 300),
        ("SV\u{2192}SVSUPP", 600),
        ("VS\u{2192}VS", 300),
        ("VS\u{2192}VSSUPP", 300),
        ("LB\u{2192}LB", 14_433),
        ("LB\u{2192}LBSUPP", 14_433),
        ("CM\u{2192}CM", 486),
        ("CM\u{2192}CMSUPP", 648),
        ("MH\u{2192}MHQ", 300),
    ];
    assert_eq!(
        outcomes.len(),
        seeded_pairs.len(),
        "the pairs of the settlement"
    );
    for (pair, rows) in seeded_pairs {
        let outcome = n_nhanes_pair(&outcomes, pair);
        assert_eq!(n_nhanes_rows(outcome), rows, "seeded {pair}: rows of B");
        assert_eq!(n_nhanes_held(outcome), 0, "seeded {pair}: no held row");
    }
    println!(
        "N_nhanes seeded: VS rows {} skipped {} | CM rows {} skipped {} | DM rows {} | LB rows {} | MHQ rows {}",
        n_nhanes_rows(vs),
        vs["skipped"].as_array().map(Vec::len).unwrap_or(0),
        n_nhanes_rows(cm),
        cm["skipped"].as_array().map(Vec::len).unwrap_or(0),
        n_nhanes_rows(dm),
        n_nhanes_rows(lb),
        n_nhanes_rows(n_nhanes_pair(&outcomes, "MH\u{2192}MHQ")),
    );

    // NN-01 DUPLICATE_ROW: the four duplicate rows are skipped, NO_INFORMATION.
    assert_eq!(
        n_nhanes_skipped_by_reason(vs, "DUPLICATE_ROW"),
        2,
        "NN-01: the two duplicate VS rows are SKIP → NO_INFORMATION"
    );
    assert_eq!(
        n_nhanes_skipped_by_reason(cm, "DUPLICATE_ROW"),
        2,
        "NN-01: the two duplicate CM rows are SKIP → NO_INFORMATION"
    );
    assert_eq!(vs["totals"]["a_rows"], json!(302));
    assert_eq!(vs["totals"]["b_rows"], json!(300));
    assert_eq!(cm["totals"]["a_rows"], json!(650));
    assert_eq!(cm["totals"]["b_rows"], json!(486));

    // NN-02 AMBIGUOUS_FORMAT: the dates of site 144-1 parse (site policy mdy)
    // and the rows are T1: no AMBIGUOUS_FORMAT defect is reported (finding F-1).
    let consent = n_nhanes_rows_by_record(dm, "DM-000209");
    let row = consent.first().expect("the row DM-000209 is in B");
    assert_eq!(
        row["items"]["RFICDAT"],
        json!("2018-01-04"),
        "NN-02: 01/04/2018 of site 144-1 is read as mdy by the signed policy"
    );
    assert_eq!(
        row["profile"],
        json!("T1"),
        "NN-02: the policy leaves the row T1"
    );
    assert_eq!(
        n_nhanes_reason_count(dm, "AMBIGUOUS_FORMAT"),
        0,
        "NN-02: no date defect is reported for DM (finding F-1)"
    );

    // NN-03 normalize_unit: the 22 seeded results of site 138-2 (LBXHGB and
    // LBXMC in g/L) load as written under the extended codelist code G_L; no
    // conversion is expressed (finding F-2).
    let seeded_g_l = n_nhanes_rows_where(lb, |row| {
        row["key"]["site"] == json!("138-2")
            && matches!(row["items"]["LBTESTCD"].as_str(), Some("HGB" | "MCHC"))
            && row["items"]["LBORRESU"] == json!("G_L")
    });
    assert_eq!(
        seeded_g_l, 22,
        "NN-03: the 22 seeded g/L results are loaded (code G_L)"
    );
    assert_eq!(
        n_nhanes_rows_where(lb, |row| {
            row["items"]["LBTESTCD"] == json!("HGB")
                && row["items"]["LBORRES"] == json!("132")
                && row["items"]["LBORRESU"] == json!("G_L")
        }),
        1,
        "NN-03: the seeded value is carried as written (132 g/L)"
    );
    let real_lb = n_nhanes_pair(&real_outcomes, "LB\u{2192}LB");
    assert_eq!(
        n_nhanes_rows_where(real_lb, |row| {
            row["key"]["site"] == json!("138-2")
                && matches!(row["items"]["LBTESTCD"].as_str(), Some("HGB" | "MCHC"))
                && row["items"]["LBORRESU"] == json!("G_L")
        }),
        0,
        "NN-03: the real data has no g/L hemoglobin or MCHC"
    );

    // NN-04 ORPHAN_REFERENCE: the two corrected subjects load under the subject
    // the site named; the engine never reported the orphan (finding F-3).
    let correct_one = n_nhanes_rows_by_record(cm, "CM-000649");
    let correct_one = correct_one.first().expect("CM-000649 is in B");
    assert_eq!(
        correct_one["key"]["subject"],
        json!("93719"),
        "NN-04: the corrected subject"
    );
    assert_eq!(
        correct_one["shadow"]["__legacy_subject"],
        json!("93179"),
        "NN-04: the shadow keeps the raw subject"
    );
    let correct_two = n_nhanes_rows_by_record(cm, "CM-000650");
    let correct_two = correct_two.first().expect("CM-000650 is in B");
    assert_eq!(
        correct_two["key"]["subject"],
        json!("94029"),
        "NN-04: the corrected subject"
    );
    assert_eq!(
        n_nhanes_reason_count(cm, "ORPHAN_REFERENCE"),
        0,
        "NN-04: not reported (finding F-3)"
    );

    // NN-05 whitespace: the template's `trim` removes it (T1); no rule effect
    // is recorded because the rulepack text rule other than ascii-hyphen is
    // not in the closed vocabulary of the template (finding F-4).
    let whitespace = n_nhanes_rows_by_record(cm, "CM-000002");
    let whitespace = whitespace.first().expect("CM-000002 is in B");
    assert_eq!(
        whitespace["items"]["CMTRT"],
        json!("CETIRIZINE"),
        "NN-05: trimmed"
    );
    let leading = n_nhanes_rows_by_record(cm, "CM-000292");
    let leading = leading.first().expect("CM-000292 is in B");
    assert_eq!(
        leading["items"]["CMTRT"],
        json!("ACETAMINOPHEN; OXYCODONE"),
        "NN-05: leading spaces trimmed"
    );
    assert_eq!(
        result.count("REHEARSED", "rule_effect"),
        0,
        "NN-05: the template's trim is not a rulepack rule effect (finding F-4)"
    );

    // NN-06 KEY_CONFLICT: the two pairs load as two item-group instances each,
    // the added row corrected to the value the laboratory confirmed; no
    // KEY_CONFLICT is reported (finding F-5).
    assert_eq!(
        n_nhanes_rows_where(lb, |row| {
            row["key"]["subject"] == json!("93744")
                && row["items"]["LBTESTCD"] == json!("RBCNUCLE")
                && row["items"]["LBORRES"] == json!("0")
        }),
        2,
        "NN-06: both rows of the LBXNRBC pair are loaded with the confirmed result"
    );
    assert_eq!(
        n_nhanes_rows_where(lb, |row| {
            row["key"]["subject"] == json!("93957")
                && row["items"]["LBTESTCD"] == json!("NEUTSG")
                && row["items"]["LBORRES"] == json!("2")
        }),
        2,
        "NN-06: both rows of the LBDNENO pair are loaded with the confirmed result"
    );
    assert_eq!(
        n_nhanes_reason_count(lb, "KEY_CONFLICT"),
        0,
        "NN-06: KEY_CONFLICT is never reported by the pair (finding F-5)"
    );
    assert_eq!(
        n_nhanes_reason_count(lb, "PICKLIST_VALUE_ABSENT"),
        0,
        "the extended codelists hold every NHANES test code and unit"
    );

    // H-265: the supplemental forms carry the columns with no casebook item
    // RAW-exact (`identity`), with the same subject, event and repeat keys as
    // the casebook row they supplement (docs/23 §3.7).
    let template: Value = serde_json::from_str(
        &std::fs::read_to_string(
            repo_root().join("testdata/N_nhanes/template/n_nhanes_generic_odm.json"),
        )
        .expect("the template is read"),
    )
    .expect("the template parses");
    let mut supplemental_entries = 0;
    for entry in template["entries"].as_array().expect("the entries") {
        let form = entry["target"]["form"].as_str().unwrap_or_default();
        if !form.ends_with("SUPP") {
            continue;
        }
        supplemental_entries += 1;
        if form == "LBSUPP" && entry["target"]["item"] == json!("LBTESTCD") {
            // the natural key item of the LB pair: the coded test, not a payload column
            assert_eq!(
                entry["ops"],
                json!([
                    { "op": "trim" },
                    { "op": "map_enum", "table": "nhanes_lbtestcd_to_code" }
                ]),
                "LBSUPP.LBTESTCD is the key item of the LB natural key"
            );
            continue;
        }
        assert_eq!(
            entry["ops"],
            json!([{ "op": "identity" }]),
            "the supplemental entry {} is RAW-exact",
            entry["target"]["item"]
        );
    }
    assert_eq!(
        supplemental_entries, 37,
        "the supplemental entries of CM, DM, LB, SV and VS"
    );
    let cm_supp = n_nhanes_pair(&outcomes, "CM\u{2192}CMSUPP");
    for record in ["CM-000002", "CM-000012", "CM-000292", "CM-000619"] {
        let base = n_nhanes_rows_by_record(cm, record);
        let base = base.first().expect("the casebook row is in B");
        let supplemental = n_nhanes_rows_by_record(cm_supp, record);
        let supplemental = supplemental.first().expect("the supplemental row is in B");
        for key in ["site", "subject", "event_group", "event_group_seq", "event"] {
            assert_eq!(
                supplemental["key"][key], base["key"][key],
                "{record}: the supplemental row keeps the same {key} as the source row"
            );
        }
        assert_eq!(supplemental["key"]["form"], json!("CMSUPP"), "{record}");
        assert_eq!(
            supplemental["key"]["form_seq"], base["key"]["form_seq"],
            "{record}: the same form sequence as the casebook row"
        );
        assert_eq!(
            supplemental["key"]["item_group"],
            json!("CMSUPP"),
            "{record}"
        );
        assert_eq!(
            supplemental["key"]["item_group_seq"], base["key"]["item_group_seq"],
            "{record}: the same item group sequence as the casebook row"
        );
        assert!(
            base["items"].get("RXQSEEN").is_none(),
            "{record}: RXQSEEN has no casebook item"
        );
        assert_eq!(
            supplemental["items"]["RXQSEEN"],
            json!("1"),
            "{record}: RXQSEEN reaches the vault with its source value"
        );
    }
    // The supplemental forms carry the columns that have no casebook item: on
    // the real set DMSUPP has one row per DM row and all 17 of its columns
    // reach the vault there, never on the DM form; each DM row has its DMSUPP
    // row with the same site, subject and event.
    let dm_real = n_nhanes_pair(&real_outcomes, "DM\u{2192}DM");
    let dm_supp = n_nhanes_pair(&real_outcomes, "DM\u{2192}DMSUPP");
    assert_eq!(n_nhanes_rows(dm_real), 300, "the 300 DM rows");
    assert_eq!(n_nhanes_rows(dm_supp), 300, "one DMSUPP row per DM row");
    for item in [
        "SDDSRVYR", "RIDSTATR", "RIDEXMON", "SIALANG", "SIAPROXY", "SIAINTRP", "FIALANG",
        "FIAPROXY", "FIAINTRP", "MIALANG", "MIAPROXY", "MIAINTRP", "AIALANGA", "WTINT2YR",
        "WTMEC2YR", "SDMVPSU", "SDMVSTRA",
    ] {
        assert!(
            n_nhanes_rows_where(dm_supp, |row| row["items"].get(item).is_some()) > 0,
            "DMSUPP carries {item}"
        );
        assert_eq!(
            n_nhanes_rows_where(dm_real, |row| row["items"].get(item).is_some()),
            0,
            "{item} has no casebook item on the DM form"
        );
    }
    let mut supp_keys: std::collections::BTreeSet<(String, String, String)> =
        std::collections::BTreeSet::new();
    for row in dm_supp["rows"].as_array().expect("the DMSUPP rows") {
        let key = &row["key"];
        assert_eq!(key["form"], json!("DMSUPP"));
        assert_eq!(key["item_group"], json!("DMSUPP"));
        supp_keys.insert((
            key["site"].as_str().unwrap_or_default().to_string(),
            key["subject"].as_str().unwrap_or_default().to_string(),
            key["event"].as_str().unwrap_or_default().to_string(),
        ));
    }
    for row in dm_real["rows"].as_array().expect("the DM rows") {
        let key = &row["key"];
        assert!(
            supp_keys.contains(&(
                key["site"].as_str().unwrap_or_default().to_string(),
                key["subject"].as_str().unwrap_or_default().to_string(),
                key["event"].as_str().unwrap_or_default().to_string(),
            )),
            "the DM row of {} has its DMSUPP row",
            key["subject"]
        );
    }

    if std::env::var_os("CRUCIBLE_KEEP_SCRATCH").is_none() {
        let _ = std::fs::remove_dir_all(&root_real);
        let _ = std::fs::remove_dir_all(&root);
    }
}

// ---------------------------------------------------------------------------
// Injected defect variants (docs/25 §11): drive an injected generic_odm
// package through the engine from the host, using the base set's decisions,
// template, rulepack and design changes. The scorer reads the GATE 3 artifacts.
// ---------------------------------------------------------------------------

/// One injected set: `CRUCIBLE_INJECT_DIR` (the directory with `source/` and
/// `INJECTED.json`), `CRUCIBLE_INJECT_BASE` (`A_control` or `N_nhanes`), and
/// `CRUCIBLE_INJECT_OUT` where the run artifacts are copied for the scorer.
#[test]
#[ignore = "needs CRUCIBLE_INJECT_DIR, CRUCIBLE_INJECT_BASE and CRUCIBLE_INJECT_OUT"]
fn injected_variant_runs_from_the_host() {
    let injected =
        PathBuf::from(std::env::var("CRUCIBLE_INJECT_DIR").expect("CRUCIBLE_INJECT_DIR is set"));
    let base_name = std::env::var("CRUCIBLE_INJECT_BASE").expect("CRUCIBLE_INJECT_BASE is set");
    let out =
        PathBuf::from(std::env::var("CRUCIBLE_INJECT_OUT").expect("CRUCIBLE_INJECT_OUT is set"));
    let base = repo_root().join("testdata").join(&base_name);
    let (template, rulepack, seed, bindings, changes): (
        &str,
        Option<&str>,
        Option<&str>,
        Option<&str>,
        Vec<&str>,
    ) = match base_name.as_str() {
        "A_control" => (
            "template/mapping_template.json",
            None,
            Some("template/rulepack_seed.json"),
            Some("template/study_bindings.json"),
            vec!["DC-A-01"],
        ),
        "N_nhanes" => (
            "template/n_nhanes_generic_odm.json",
            Some("rulepack"),
            None,
            None,
            vec![
                "DC-N_nhanes-01",
                "DC-N_nhanes-02",
                "DC-N_nhanes-03",
                "DC-N_nhanes-04",
            ],
        ),
        other => panic!("unknown CRUCIBLE_INJECT_BASE {other}"),
    };
    let label = out
        .parent()
        .and_then(|parent| parent.file_name())
        .unwrap_or_else(|| out.file_name().unwrap_or_default())
        .to_string_lossy()
        .to_string();
    let name = format!("host-run-inject-{label}");
    let root = scratch(&name);
    let host = host(&root, TestProbes::default());
    let target_db = root.join("target").join("vault.db");
    std::fs::create_dir_all(target_db.parent().expect("a parent")).expect("target dir");
    std::fs::copy(repo_root().join("testdata/V_vault/vault.db"), &target_db)
        .expect("the target is copied");
    let (python, pythonpath) = double();
    let project_id = "prj_inj".to_string();
    let config = write_study_config(
        &root,
        &project_id,
        &base,
        template,
        rulepack,
        seed,
        bindings,
        Some(&base.join("sites.csv")),
        &repo_root().join("testdata/V_vault/cde.json"),
        Some(&base.join("design_changes")),
        &target_db,
        &python,
        &pythonpath,
        1_000_000,
    );
    // The source is the injected package, every other file is the base set's.
    let text = std::fs::read_to_string(&config).expect("the config is read");
    let base_source = toml_path(&base.join("source"));
    let injected_source = toml_path(&injected.join("source"));
    assert!(
        text.contains(&base_source),
        "the config names the base source"
    );
    std::fs::write(&config, text.replace(&base_source, &injected_source))
        .expect("the config is written");

    call(
        &host,
        "project.create",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    let extracted = call(
        &host,
        "extract.start",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    println!(
        "{name}: extract objects={} rows={}",
        extracted["totals"]["objects"], extracted["totals"]["rows"]
    );
    let extract_hash = extracted["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();
    let run = call(
        &host,
        "run.create",
        json!({ "project_id": project_id, "extract": extract_hash }),
    );
    let run_id = run["run_id"].as_str().expect("a run id").to_string();
    let params = json!({ "project_id": project_id, "run_id": run_id });
    call(&host, "contract.snapshot", params.clone());
    call(&host, "site.register", params.clone());
    record_decisions(&host, &project_id, &run_id, &base, &PlanExtras::default());
    let plan = call(&host, "gate.plan", params.clone());
    println!("{name}: gate.plan -> {} {}", plan["stage"], plan["gate"]);
    for change in &changes {
        call(
            &host,
            "design_change.approve",
            json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
        );
        let applied = call(
            &host,
            "design_change.apply",
            json!({ "project_id": project_id, "run_id": run_id, "change_id": change }),
        );
        println!(
            "{name}: design change {change} -> {} ({})",
            applied["casebook_version"], applied["verification"]
        );
    }
    if !changes.is_empty() {
        let plan = call(&host, "gate.plan", params.clone());
        println!("{name}: gate.plan -> {} {}", plan["stage"], plan["gate"]);
    }
    let plan_hash = call(&host, "run.state", params.clone())["artifacts"]["PLANNED"]["digests"]
        ["plan_hash"]
        .as_str()
        .expect("a plan hash")
        .to_string();
    signoff1_after_acking(&host, &project_id, &run_id, &plan_hash);
    record_decisions_after_signoff1(&host, &project_id, &run_id, &base);
    let transformed = call(&host, "gate.transform", params.clone());
    println!(
        "{name}: gate.transform -> {} {}",
        transformed["stage"], transformed["gate"]
    );
    // Try the remaining gates; pending decisions of the injected defects may
    // keep the run from closing, but GATE 3 artifacts are already on disk.
    for method in ["gate.check", "gate.rehearse", "gate.signoff2"] {
        let response = host.dispatch(&actor(), &Request::new(1, method, params.clone()));
        match (response.error, response.result) {
            (None, Some(result)) => {
                println!("{name}: {method} -> {} {}", result["stage"], result["gate"])
            }
            (error, _) => {
                println!("{name}: {method} refused: {error:?}");
                break;
            }
        }
    }
    let project = root.join("projects").join(&project_id);
    let run_dir = project.join("runs").join(&run_id);
    let _ = std::fs::remove_dir_all(out.join("run"));
    copy_tree(&run_dir, &out.join("run"));
    // The scorer (`testdata/gen/crucible_testdata/inject/score.py`, docs/25
    // §11.2) reads the plaintext B artifacts of the run; the engine keeps them
    // encrypted at rest (W6), so the scoring copy is materialised here with the
    // project's data key. The copied run keeps the `.age` files too.
    let identity = crucible_engine::keys::load_data_identity(&root, &project_id)
        .expect("the data key is read")
        .expect("the project has a data key");
    let out_b = out.join("run").join("b");
    for name in ["outcomes.json", "events.json"] {
        let encrypted = out_b.join(format!("{name}.age"));
        if encrypted.is_file() {
            let plain = crucible_pipeline::atrest::read_plain_with(&encrypted, &identity)
                .expect("the B artifact decrypts");
            std::fs::write(out_b.join(name), plain).expect("the scoring copy is written");
        }
    }
    if project.join("archive").is_dir() {
        let _ = std::fs::remove_dir_all(out.join("archive"));
        copy_tree(&project.join("archive"), &out.join("archive"));
    }
    if std::env::var_os("CRUCIBLE_KEEP_SCRATCH").is_none() {
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// docs/20 §7.2.3: the step editor. `plan.preview_column` shows what the steps
/// of a mapping make of its source rows without writing anything;
/// `plan.edit_steps` sets them on the unsigned plan, which must still compile,
/// sends the mapping back to review, survives a re-plan of GATE 2 and is what
/// sign-off 1 signs.
#[test]
#[ignore = "needs testdata/B_poor/source; run with `cargo xtask fixtures`"]
fn the_steps_of_a_mapping_are_previewed_and_edited_before_sign_off_1() {
    let set = repo_root().join("testdata/B_poor");
    let project_id = "prj_b-poor";
    let planned = study_until_plan(
        "host-edit-steps",
        project_id,
        &set,
        "template/b_poor_generic_odm.json",
        Some("rulepack"),
        None,
        None,
        Some(&repo_root().join("testdata/V_vault/sites.csv")),
        Some(&set.join("design_changes")),
        &[
            "DC-B_poor-01",
            "DC-B_poor-02",
            "DC-B_poor-03",
            "DC-B_poor-04",
            "DC-B_poor-05",
        ],
        1_000_000,
    );
    let host = &planned.host;
    let run_id = planned.run_id.as_str();
    let params = json!({ "project_id": project_id, "run_id": run_id });
    let run_dir = planned
        .root
        .join("projects")
        .join(project_id)
        .join("runs")
        .join(run_id);
    let plan: Value = serde_json::from_slice(&std::fs::read(run_dir.join("plan.json")).unwrap())
        .expect("the plan of the run");
    // A mapping with a date step: the steps the editor is for.
    let mapping = plan["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|object| object["pairs"].as_array().into_iter().flatten())
        .flat_map(|pair| pair["columns"].as_array().into_iter().flatten())
        .find(|mapping| {
            mapping["ops"]
                .as_array()
                .is_some_and(|ops| ops.iter().any(|op| op["op"] == "parse_date"))
        })
        .cloned()
        .expect("B_poor has a date mapping");
    let mapping_id = mapping["mapping_id"].as_str().unwrap().to_string();
    let with = |extra: Value| {
        let mut all = params.clone();
        all["mapping_id"] = json!(mapping_id);
        for (key, value) in extra.as_object().unwrap() {
            all[key] = value.clone();
        }
        all
    };

    // 1. The preview of the plan's own steps: exact coverage, at most 20 rows.
    let plan_before = std::fs::read(run_dir.join("plan.json")).unwrap();
    let preview = call(host, "plan.preview_column", with(json!({})));
    let rows = preview["rows"].as_array().expect("rows");
    assert!(!rows.is_empty() && rows.len() <= 20, "{preview}");
    let coverage = &preview["coverage"];
    assert_eq!(
        coverage["rows"].as_u64().unwrap(),
        coverage["ok"].as_u64().unwrap() + coverage["flagged"].as_u64().unwrap()
    );
    assert_eq!(preview["steps"], mapping["ops"]);
    // 2. The preview of other steps writes nothing.
    let identity = call(
        host,
        "plan.preview_column",
        with(json!({ "steps": [{ "op": "identity" }], "limit": 5 })),
    );
    assert!(identity["rows"].as_array().unwrap().len() <= 5);
    assert_eq!(
        std::fs::read(run_dir.join("plan.json")).unwrap(),
        plan_before
    );
    // 3. Steps that are not operations are refused before the plan is read.
    let error = refused_text(
        host,
        "plan.edit_steps",
        with(json!({ "steps": [{ "op": "no_such_operation" }] })),
    );
    assert!(error.contains("steps"), "{error}");

    // 4. The edit: the plan's own steps set again, so it still compiles; the
    //    mapping goes back to review and the plan hash of the run is the new one.
    let edited = call(
        host,
        "plan.edit_steps",
        with(json!({ "steps": mapping["ops"] })),
    );
    assert_eq!(edited["status"], "DRAFT");
    let state = call(host, "run.state", params.clone());
    assert_eq!(state["stage"], "PLANNED");
    assert_eq!(
        state["artifacts"]["PLANNED"]["digests"]["plan_hash"],
        edited["plan_hash"]
    );
    assert!(run_dir.join("plan_step_edits.json").is_file());
    let status_of = || {
        let plan: Value =
            serde_json::from_slice(&std::fs::read(run_dir.join("plan.json")).unwrap()).unwrap();
        plan["objects"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|object| object["pairs"].as_array().into_iter().flatten())
            .flat_map(|pair| pair["columns"].as_array().into_iter().flatten())
            .find(|candidate| {
                candidate["source"] == mapping["source"] && candidate["target"] == mapping["target"]
            })
            .map(|candidate| candidate["status"].clone())
            .expect("the mapping is still in the plan")
    };
    assert_eq!(status_of(), "NEEDS_REVIEW");

    // 5. A re-plan of GATE 2 applies the edit again.
    call(host, "gate.plan", params.clone());
    assert_eq!(status_of(), "NEEDS_REVIEW");
    let state = call(host, "run.state", params.clone());
    assert!(state["artifacts"]["PLANNED"]["counts"]
        .get("step_edits_unmatched")
        .is_none());

    // 6. Sign-off 1 signs the edited plan, and then the plan cannot be edited.
    let plan_hash = state["artifacts"]["PLANNED"]["digests"]["plan_hash"]
        .as_str()
        .unwrap()
        .to_string();
    signoff1_after_acking(host, project_id, run_id, &plan_hash);
    let error = refused_text(
        host,
        "plan.edit_steps",
        with(json!({ "steps": mapping["ops"] })),
    );
    assert!(
        error.contains("PLANNED") || error.contains("plan.edit_steps"),
        "{error}"
    );
    let _ = (&planned.config, &planned.extract_hash);
}
