//! Test 35, Phase 2 — rejection of a foreign extract (docs/15 §4, docs/02 §B.7).
//!
//! > **Rejection of a foreign extract.** An address is only valid within one
//! > extract; the CLI refuses to resolve an address from another extract, with
//! > an explicit message; a run cannot be pinned to an extract of another
//! > project.
//!
//! The extracts are written by the pipeline from a source held in memory, so
//! the test needs no test set: what is checked is the host's behaviour over a
//! real extract directory and a real project chain.

mod common;

use common::*;
use crucible_engine::rpc::Request;
use serde_json::{json, Value};
use std::path::Path;

fn create_project(host: &crucible_engine::host::Host, project_id: &str, config: &Path) -> Value {
    let response = host.dispatch(
        &actor(),
        &Request::new(
            1,
            "project.create",
            json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
        ),
    );
    assert!(
        response.error.is_none(),
        "project.create: {:?}",
        response.error
    );
    response.result.expect("a result")
}

fn run_new(host: &crucible_engine::host::Host, project_id: &str, extract: &str) -> Value {
    let response = host.dispatch(
        &actor(),
        &Request::new(
            2,
            "run.create",
            json!({ "project_id": project_id, "extract": extract }),
        ),
    );
    assert!(response.error.is_none(), "run.create: {:?}", response.error);
    response.result.expect("a result")
}

fn goto(
    host: &crucible_engine::host::Host,
    project_id: &str,
    run_id: &str,
    params: Value,
) -> crucible_engine::rpc::Response {
    let mut all = json!({ "project_id": project_id, "run_id": run_id });
    if let Some(map) = all.as_object_mut() {
        for (key, value) in params.as_object().expect("an object") {
            map.insert(key.clone(), value.clone());
        }
    }
    host.dispatch(&actor(), &Request::new(3, "goto", all))
}

/// Two extracts of one project, one run pinned to the first.
fn fixture(
    name: &str,
) -> (
    std::path::PathBuf,
    crucible_engine::host::Host,
    crucible_core::hash::Hash,
    crucible_core::hash::Hash,
) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_t35", &source, &cde, true, 1000);
    create_project(&host, "prj_t35", &config);
    let key = project_key(&root, "prj_t35");
    let first = build_extract(&root, "prj_t35", key, 1000);
    let second = build_extract(&root, "prj_t35", key, 500);
    assert_ne!(first, second, "two block sizes give two extracts");
    run_new(&host, "prj_t35", &first.to_b3());
    (root, host, first, second)
}

#[test]
fn an_address_of_another_extract_is_refused_with_the_documented_message() {
    let (_root, host, first, second) = fixture("t35-foreign");

    // A bare address resolves against the run's extract.
    let ok = goto(&host, "prj_t35", "run_1", json!({ "addr": "DM!A1" }));
    assert!(ok.error.is_none(), "{:?}", ok.error);
    let result = ok.result.expect("a result");
    assert_eq!(result["address"], json!("DM!A1"));
    assert_eq!(result["block"], json!("DM/b0"));
    assert_eq!(result["extract_hash"], json!(first.to_b3()));
    assert_eq!(result["column"], json!("A"));
    assert_eq!(result["row"], json!(0));

    // The qualified address of the run's own extract resolves too.
    let mine = format!("{}/DM!A1", first.to_b3());
    let ok = goto(&host, "prj_t35", "run_1", json!({ "addr": mine }));
    assert!(ok.error.is_none(), "{:?}", ok.error);

    // The address of the other extract is refused, with the message of
    // docs/02 §B.7.
    let foreign = format!("{}/DM!A1", second.to_b3());
    let refused = goto(&host, "prj_t35", "run_1", json!({ "addr": foreign }));
    let (exit, reason, address) = refusal(&refused);
    // `EXTRACT_MISMATCH` implies exit 2, a finding that requires a decision
    // (docs/03 §13): which run, and therefore which extract, is meant.
    assert_eq!(exit, 2);
    assert_eq!(reason, "EXTRACT_MISMATCH");
    assert_eq!(
        address.as_deref(),
        Some(
            format!(
                "this address belongs to extract {}; the current run uses {}",
                second.to_b3(),
                first.to_b3()
            )
            .as_str()
        )
    );
}

#[test]
fn a_key_resolves_to_an_address_of_the_run_s_extract() {
    let (_root, host, first, _second) = fixture("t35-key");
    let ordinal = expected_ordinal(&dm_rows(), "S-0002");
    let response = goto(&host, "prj_t35", "run_1", json!({ "key": "DM.A=S-0002" }));
    assert!(response.error.is_none(), "{:?}", response.error);
    let result = response.result.expect("a result");
    assert_eq!(result["row"], json!(ordinal));
    assert_eq!(result["address"], json!(format!("DM!A{}", ordinal + 1)));
    assert_eq!(result["extract_hash"], json!(first.to_b3()));
    assert!(result["key_hash"].as_str().unwrap().starts_with("b3:"));

    // A key that no row has, and a column that is not a candidate key: `AGE`
    // holds a null, which has no comparison form (docs/02 §A.9).
    let unknown = goto(&host, "prj_t35", "run_1", json!({ "key": "DM.A=S-9999" }));
    let (exit, reason, _address) = refusal(&unknown);
    assert_eq!(exit, 2);
    assert_eq!(reason, "LOOKUP_UNRESOLVED");
    let not_a_key = goto(&host, "prj_t35", "run_1", json!({ "key": "DM.C=19" }));
    let (exit, reason, address) = refusal(&not_a_key);
    assert_eq!(exit, 2);
    assert_eq!(reason, "LOOKUP_UNRESOLVED");
    assert!(address.unwrap().contains("is not a candidate key"));
    // `BRTHDAT` is unique and comparable: it is a candidate key of the extract.
    let second_key = goto(
        &host,
        "prj_t35",
        "run_1",
        json!({ "key": "DM.B=03 OCT 2024" }),
    );
    assert!(second_key.error.is_none(), "{:?}", second_key.error);
}

#[test]
fn an_address_outside_the_object_is_refused() {
    let (_root, host, _first, _second) = fixture("t35-bounds");
    let row = goto(&host, "prj_t35", "run_1", json!({ "addr": "DM!A99" }));
    assert!(row.error.is_some(), "the row is not in the object");
    let column = goto(&host, "prj_t35", "run_1", json!({ "addr": "DM!Z1" }));
    assert!(column.error.is_some(), "the column is not in the object");
    let object = goto(&host, "prj_t35", "run_1", json!({ "addr": "XX!A1" }));
    assert!(object.error.is_some(), "the object is not in the extract");
    let nothing = goto(&host, "prj_t35", "run_1", json!({}));
    let (exit, _reason, address) = refusal(&nothing);
    assert_eq!(exit, 1);
    assert!(address.unwrap().contains("--addr or --key"));
}

#[test]
fn an_extract_of_another_project_cannot_be_pinned_by_a_run() {
    let root = scratch("t35-other-project");
    let host = host(&root, TestProbes::default());
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    for project in ["prj_t35", "prj_t35b"] {
        let config = write_config(&root, project, &source, &cde, true, 1000);
        create_project(&host, project, &config);
    }
    let key = project_key(&root, "prj_t35");
    let mine = build_extract(&root, "prj_t35", key, 1000);
    let theirs = build_extract(&root, "prj_t35b", key, 1000);
    assert_ne!(mine, theirs, "the project is part of the extract");

    let refused = host.dispatch(
        &actor(),
        &Request::new(
            2,
            "run.create",
            json!({ "project_id": "prj_t35", "extract": theirs.to_b3() }),
        ),
    );
    let (exit, reason, address) = refusal(&refused);
    assert_eq!(
        exit, 2,
        "EXTRACT_MISMATCH implies a finding that needs a decision"
    );
    assert_eq!(reason, "EXTRACT_MISMATCH");
    assert!(address.unwrap().contains("is not an extract of project"));

    // The project's own extract is accepted, and the run gets the next id.
    let created = run_new(&host, "prj_t35", &mine.to_b3());
    assert_eq!(created["run_id"], json!("run_1"));
    let second = run_new(&host, "prj_t35", &mine.to_b3());
    assert_eq!(second["run_id"], json!("run_2"));
    let listed = host.dispatch(
        &actor(),
        &Request::new(3, "run.list", json!({ "project_id": "prj_t35" })),
    );
    let runs = listed.result.expect("a result")["runs"]
        .as_array()
        .expect("an array")
        .clone();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["run_id"], json!("run_1"));
    assert_eq!(runs[1]["state"], json!("ACTIVE"));
}

#[test]
fn an_unknown_run_and_a_malformed_digest_are_refused() {
    let (_root, host, _first, _second) = fixture("t35-arguments");
    let unknown = goto(&host, "prj_t35", "run_9", json!({ "addr": "DM!A1" }));
    let (exit, _reason, address) = refusal(&unknown);
    assert_eq!(exit, 1);
    assert!(address.unwrap().contains("is not a run of project"));

    let malformed = host.dispatch(
        &actor(),
        &Request::new(
            4,
            "run.create",
            json!({ "project_id": "prj_t35", "extract": "not-a-digest" }),
        ),
    );
    let (exit, reason, _address) = refusal(&malformed);
    assert_eq!(exit, 2);
    assert_eq!(reason, "EXTRACT_MISMATCH");

    // `--scope delta` needs the extract diff, which is Phase 7.
    let delta = host.dispatch(
        &actor(),
        &Request::new(
            5,
            "run.create",
            json!({ "project_id": "prj_t35", "extract": _first.to_b3(), "scope": "delta" }),
        ),
    );
    let (exit, _reason, address) = refusal(&delta);
    assert_eq!(exit, 1);
    assert!(address.unwrap().contains("Phase 7"));
}
