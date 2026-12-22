//! The portfolio methods of the host (docs/24 §3, §5, §9.4, §10, H-232).
//!
//! Two projects are created and enqueued. The test checks that a hold and a
//! dependency block a study and that a release clears it, that the state of a
//! study cannot be set by hand, that every change is a signed event of the
//! `portfolio` chain, that the dry schedule writes nothing, that the report
//! is sealed, and that `portfolio.run` is refused because this build has no
//! scheduler.

mod common;

use common::*;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};
use std::path::Path;

fn call(host: &crucible_engine::host::Host, method: &str, params: Value) -> Response {
    host.dispatch(&actor(), &Request::new(1, method, params))
}

fn ok(host: &crucible_engine::host::Host, method: &str, params: Value) -> Value {
    let response = call(host, method, params);
    assert!(response.error.is_none(), "{method}: {:?}", response.error);
    response.result.expect("a result")
}

fn project(host: &crucible_engine::host::Host, root: &Path, project_id: &str) {
    let source = root.join(format!("source-{project_id}"));
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(root, project_id, &source, &cde, true, 1000);
    ok(
        host,
        "project.create",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
}

fn study<'a>(status: &'a Value, project_id: &str) -> &'a Value {
    status["studies"]
        .as_array()
        .expect("the studies")
        .iter()
        .find(|study| study["project_id"] == project_id)
        .expect("the study is listed")
}

fn portfolio_events(root: &Path) -> Vec<crucible_ledger::Event> {
    crucible_engine::portfolio::events(root).expect("the portfolio chain is read")
}

#[test]
fn the_portfolio_queues_holds_orders_and_reports_the_studies() {
    let root = scratch("portfolio");
    let host = host(&root, TestProbes::default());
    project(&host, &root, "prj_pilot");
    project(&host, &root, "prj_wave");

    // A study must exist as a project first, and is enqueued once.
    let missing = call(&host, "portfolio.add", json!({ "project_id": "prj_none" }));
    assert!(missing.error.is_some(), "an unknown project is refused");
    let added = ok(
        &host,
        "portfolio.add",
        json!({ "project_id": "prj_pilot", "priority": 2, "wave": "W1" }),
    );
    assert_eq!(added["study_state"], "INTAKE");
    ok(&host, "portfolio.add", json!({ "project_id": "prj_wave" }));
    let twice = call(&host, "portfolio.add", json!({ "project_id": "prj_wave" }));
    assert!(twice.error.is_some(), "a study is enqueued once");
    let priority = call(
        &host,
        "portfolio.add",
        json!({ "project_id": "prj_wave", "priority": 12 }),
    );
    assert!(priority.error.is_some(), "a priority above 9 is refused");

    let status = ok(&host, "portfolio.status", json!({}));
    assert_eq!(status["by_state"]["INTAKE"], 2);
    assert_eq!(study(&status, "prj_wave")["priority"], 5);
    assert_eq!(
        study(&status, "prj_pilot")["next_step"],
        "GATE 0 and GATE 1: preflight, extract and contract snapshot"
    );

    // The state is derived, never set.
    let forced = call(
        &host,
        "portfolio.set",
        json!({ "project_id": "prj_wave", "study_state": "CLOSED" }),
    );
    assert!(forced.error.is_some(), "the state cannot be set by hand");

    // A dependency the other study has not reached blocks the study.
    ok(
        &host,
        "portfolio.set",
        json!({
            "project_id": "prj_wave",
            "depends_on": [{ "project_id": "prj_pilot", "state": "RECONCILED" }],
        }),
    );
    let status = ok(&host, "portfolio.status", json!({ "blocked": true }));
    let blocked = study(&status, "prj_wave");
    assert_eq!(blocked["study_state"], "BLOCKED");
    assert_eq!(blocked["blocked_on"], "DEPENDENCY");
    assert!(blocked["blocked_from"].is_string());
    assert!(
        status["studies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|study| study["project_id"] != "prj_pilot"),
        "--blocked lists only the exceptions"
    );

    // A hold blocks too; a release and an empty dependency list clear both.
    ok(
        &host,
        "portfolio.set",
        json!({ "project_id": "prj_pilot", "hold": "the sponsor asked to wait" }),
    );
    let status = ok(&host, "portfolio.status", json!({}));
    assert_eq!(study(&status, "prj_pilot")["blocked_on"], "HOLD");
    ok(
        &host,
        "portfolio.set",
        json!({ "project_id": "prj_pilot", "release": true }),
    );
    ok(
        &host,
        "portfolio.set",
        json!({ "project_id": "prj_wave", "depends_on": [] }),
    );
    let status = ok(&host, "portfolio.status", json!({}));
    assert_eq!(status["by_state"]["INTAKE"], 2);
    assert_eq!(status["by_state"]["BLOCKED"], 0);

    // Capacity keys and wave windows are checked.
    let bad = call(
        &host,
        "portfolio.set",
        json!({ "capacity": { "max_share": "2" } }),
    );
    assert!(bad.error.is_some(), "a share above 1 is refused");
    ok(
        &host,
        "portfolio.set",
        json!({
            "capacity": { "cpu_workers": 8 },
            "wave_window": { "wave": "W1", "from": "2027-03-01", "to": "2027-03-31" },
        }),
    );
    ok(
        &host,
        "portfolio.set",
        json!({ "project_id": "prj_pilot", "target_cutover": "2027-04-15" }),
    );

    // The dry schedule writes nothing and names the calendar conflict.
    let chain_before = std::fs::read(crucible_engine::portfolio::chain_path(&root)).unwrap();
    let plan = ok(&host, "portfolio.plan", json!({ "horizon_days": 30 }));
    let chain_after = std::fs::read(crucible_engine::portfolio::chain_path(&root)).unwrap();
    assert_eq!(
        chain_before, chain_after,
        "portfolio.plan has no side effects"
    );
    let queue = plan["queue"].as_array().expect("the queue");
    assert_eq!(queue[0]["project_id"], "prj_pilot", "priority 2 goes first");
    assert_eq!(plan["capacity"]["cpu_workers"], 8);
    assert!(
        plan["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|conflict| conflict["project_id"] == "prj_pilot"),
        "a target cutover outside its wave window is a conflict: {plan}"
    );

    // The report is sealed and recorded.
    let report = ok(&host, "portfolio.report", json!({}));
    let sealed = crucible_ledger::from_value(&report["report"]).expect("a sealed report");
    let audit = ok(&host, "audit.verify", json!({ "project_id": "prj_pilot" }));
    let public = audit["report"]["signing_public_key"]
        .as_str()
        .expect("the public key of the installation");
    let public = crucible_ledger::VerifyingKey::from_text(public).expect("a public key");
    crucible_ledger::verify(&sealed, &public).expect("the report verifies");
    assert_eq!(
        audit["report"]["result"], "OK",
        "the project chain still verifies"
    );
    assert_eq!(report["report"]["by_state"]["INTAKE"], 2);
    assert!(report["report"]["lead_time_ms"]["prj_pilot"].is_object());

    // No scheduler in this build: the method says so instead of pretending.
    let run = call(&host, "portfolio.run", json!({}));
    assert!(run.error.is_some(), "portfolio.run is refused");

    // Every change is a signed event of the portfolio chain, and the state
    // changes are also in each project's own chain.
    let chain = portfolio_events(&root);
    let kinds: Vec<&str> = chain.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == "STUDY_ENQUEUED")
            .count(),
        2
    );
    assert!(kinds.contains(&"CONFIG_CHANGED"));
    assert!(kinds.contains(&"STUDY_STATE_CHANGED"));
    assert!(kinds.contains(&"REPORT_SIGNED"));
    assert!(chain.iter().all(|event| event.signature.is_some()));
    let binding = crucible_ledger::first_prev("", "", "portfolio");
    crucible_ledger::verify_file(&crucible_engine::portfolio::chain_path(&root), &binding)
        .expect("the portfolio chain verifies");
    assert!(events(&root, "prj_wave")
        .iter()
        .any(|event| event.kind.as_str() == "STUDY_STATE_CHANGED"));
}
