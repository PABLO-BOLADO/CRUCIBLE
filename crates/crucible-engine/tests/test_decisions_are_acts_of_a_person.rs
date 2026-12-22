//! A decision is a person's act (docs/11 §3, docs/07 §9, U10).
//!
//! The six methods that record a decision of a run (`plan.declare`,
//! `policy.decide`, `amendment.apply`, `row.decide`, `column.decide`,
//! `sponsor.signoff`) change what the run will load. Each of them must
//!
//! 1. refuse a caller that does not hold the capability of the decision,
//!    **before** anything is written;
//! 2. leave an event in the project's chain that names the decision and the
//!    digest of the decisions file after it; and
//! 3. keep what the person typed out of that event.
//!
//! The extract is written from a source held in memory, so the test needs no
//! test set.

mod common;

use common::*;
use crucible_engine::auth::Actor;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};

const PROJECT: &str = "prj_decide";

/// A value a person could type in a row decision. It must never reach the
/// chain.
const TYPED: &str = "TYPED-BY-A-PERSON-1987-03-04";

fn call(host: &crucible_engine::host::Host, who: &Actor, method: &str, params: Value) -> Response {
    host.dispatch(who, &Request::new(1, method, params))
}

/// An account the roles file does not name: it holds no capability.
fn stranger() -> Actor {
    Actor {
        sid: "S-1-5-21-1-4004".to_string(),
        name: "DOM\\stranger".to_string(),
    }
}

/// A project with one ACTIVE run.
fn fixture(name: &str) -> (std::path::PathBuf, crucible_engine::host::Host) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, PROJECT, &source, &cde, true, 1000);
    let created = call(
        &host,
        &actor(),
        "project.create",
        json!({ "project_id": PROJECT, "config_path": config.to_string_lossy() }),
    );
    assert!(created.error.is_none(), "{:?}", created.error);
    let key = project_key(&root, PROJECT);
    let extract = build_extract(&root, PROJECT, key, 1000);
    let run = call(
        &host,
        &actor(),
        "run.create",
        json!({ "project_id": PROJECT, "extract": extract.to_b3() }),
    );
    assert!(run.error.is_none(), "{:?}", run.error);
    let snapshot = call(
        &host,
        &actor(),
        "contract.snapshot",
        json!({ "project_id": PROJECT, "run_id": "run_1" }),
    );
    assert!(snapshot.error.is_none(), "{:?}", snapshot.error);
    (root, host)
}

/// One call of each decision method, with the smallest valid decision.
fn decisions() -> Vec<(&'static str, Value, &'static str, &'static str)> {
    let base = |extra: Value| {
        let mut all = json!({ "project_id": PROJECT, "run_id": "run_1" });
        for (key, value) in extra.as_object().expect("an object") {
            all[key] = value.clone();
        }
        all
    };
    vec![
        (
            "plan.declare",
            base(json!({ "did_not_occur": [] })),
            "plan_declare",
            "POLICY_DECIDED",
        ),
        (
            "policy.decide",
            base(json!({ "policy": { "id": "POL-1", "kind": "sentinel" } })),
            "policy:POL-1",
            "POLICY_DECIDED",
        ),
        (
            "amendment.apply",
            base(json!({ "amendment": { "id": "AM-1" } })),
            "amendment:AM-1",
            "POLICY_DECIDED",
        ),
        (
            "row.decide",
            base(json!({ "decision": {
                "dataset": "DM", "xpt_row": 1, "action": "CORRECT",
                "value": { "BRTHDTC": TYPED },
            } })),
            "row:DM:1",
            "MANUAL_INTERVENTION",
        ),
        (
            "column.decide",
            base(json!({ "decision": { "dataset": "DM", "column": "LEGACY1" } })),
            "column:DM.LEGACY1",
            "POLICY_DECIDED",
        ),
        (
            "sponsor.signoff",
            base(json!({ "decision": { "id": "SD-1", "decision": "DECLINED" } })),
            "sponsor:SD-1",
            "POLICY_DECIDED",
        ),
    ]
}

#[test]
fn a_caller_without_the_capability_records_no_decision() {
    let (root, host) = fixture("decide-refused");
    let before = events(&root, PROJECT).len();
    let file = root
        .join("projects")
        .join(PROJECT)
        .join("runs")
        .join("run_1")
        .join("decisions.json");
    for (method, params, _, _) in decisions() {
        let response = call(&host, &stranger(), method, params);
        let (exit_code, reason, _) = refusal(&response);
        assert_eq!(exit_code, 7, "{method}: exit code 7 is CAPABILITY_DENIED");
        assert_eq!(reason, "CAPABILITY_DENIED", "{method}");
        assert!(!file.exists(), "{method}: nothing is written on a refusal");
    }
    assert_eq!(
        events(&root, PROJECT).len(),
        before,
        "a refused decision leaves no event behind"
    );
}

#[test]
fn every_decision_is_an_event_that_names_it_and_carries_no_typed_value() {
    let (root, host) = fixture("decide-recorded");
    for (method, params, address, kind) in decisions() {
        let before = events(&root, PROJECT).len();
        let response = call(&host, &actor(), method, params);
        assert!(response.error.is_none(), "{method}: {:?}", response.error);
        let result = response.result.expect("a result");
        let all = events(&root, PROJECT);
        assert_eq!(all.len(), before + 1, "{method}: exactly one event");
        let event = all.last().expect("an event");
        assert_eq!(event.kind.as_str(), kind, "{method}");
        assert_eq!(event.event_id, result["event_id"].as_str().expect("an id"));
        assert_eq!(event.data["decision"], json!(address), "{method}");
        assert_eq!(
            event.data["decisions_hash"], result["decisions_hash"],
            "{method}: the event carries the digest the caller was answered"
        );
        assert_eq!(event.subject["run"], json!("run_1"), "{method}");
        assert_eq!(
            event.actor.as_ref().map(|who| who.sid.as_str()),
            Some(SID),
            "{method}: the event names who decided"
        );
    }
    // What the person typed is in the decisions file of the run, and nowhere
    // in the chain.
    let chain = serde_json::to_string(&events(&root, PROJECT)).expect("the chain serialises");
    assert!(
        !chain.contains(TYPED),
        "a typed value never reaches the audit chain"
    );
    // The decisions file is encrypted at rest (W6); it is read through the
    // at-rest reader with the project data key.
    let file = crucible_pipeline::atrest::read_plain(
        &root
            .join("projects")
            .join(PROJECT)
            .join("runs")
            .join("run_1")
            .join("decisions.json"),
    )
    .expect("the decisions file");
    let file = String::from_utf8(file).expect("the decisions are UTF-8");
    assert!(
        file.contains(TYPED),
        "the decision itself is kept with the run"
    );
}

/// Sign-off 2 signs the decisions with the set to load (docs/04 §4.5.1): a
/// later one is refused and changes nothing.
#[test]
fn no_decision_is_recorded_after_sign_off_2() {
    let (root, host) = fixture("decide-late");
    let run = root
        .join("projects")
        .join(PROJECT)
        .join("runs")
        .join("run_1");
    let machine = run.join("machine.json");
    let mut state: Value =
        serde_json::from_slice(&std::fs::read(&machine).expect("the state of the run"))
            .expect("the state is JSON");
    state["stage"] =
        serde_json::to_value(crucible_engine::machine::Stage::SignedOff2).expect("a stage");
    std::fs::write(&machine, state.to_string()).expect("the run is signed");
    let before = events(&root, PROJECT).len();
    for (method, params, _, _) in decisions() {
        let (_, reason, _) = refusal(&call(&host, &actor(), method, params));
        assert_eq!(reason, "PRECONDITION_FAILED", "{method}");
    }
    assert!(!run.join("decisions.json").exists());
    assert_eq!(events(&root, PROJECT).len(), before);
}

/// GATE 5.5 writes to the destination: verifying is not enough (docs/14 §1).
#[test]
fn the_verification_of_a_load_needs_the_capability_to_load() {
    let (_, mut host) = fixture("verify-needs-load");
    host.roles = crucible_engine::auth::Roles::from_toml(&ROLES.replace(
        r#"["Operator", "Supervisor", "Auditor", "Release"]"#,
        r#"["Auditor"]"#,
    ))
    .expect("the roles are read");
    let (exit_code, reason, _) = refusal(&call(
        &host,
        &actor(),
        "gate.verify",
        json!({ "project_id": PROJECT, "run_id": "run_1" }),
    ));
    assert_eq!((exit_code, reason.as_str()), (7, "CAPABILITY_DENIED"));
}

/// docs/04 GATE 0: the machine is checked again for the run, so one that
/// stopped being safe after the extract plans nothing.
#[test]
fn a_machine_that_stopped_being_safe_plans_nothing() {
    let (root, _) = fixture("plan-unsafe");
    let unsafe_host = host(
        &root,
        TestProbes {
            synced: true,
            ..TestProbes::default()
        },
    );
    let (exit_code, _, address) = refusal(&call(
        &unsafe_host,
        &actor(),
        "gate.plan",
        json!({ "project_id": PROJECT, "run_id": "run_1" }),
    ));
    assert_eq!(exit_code, 8, "{address:?}");
    assert!(
        address
            .as_deref()
            .is_some_and(|text| text.contains("data_root_not_synced")),
        "{address:?}"
    );
}
