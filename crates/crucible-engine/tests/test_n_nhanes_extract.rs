//! GATE 0-1 through the engine host over the real-data set `testdata/N_nhanes`
//! (CDC NHANES 2017-2018, public domain; docs/25 §5A).
//!
//! The set is a **source** set: it declares no target design and no oracle
//! load (`EXPECTED.json` says so). What is checked here is that the
//! `generic_odm` profile takes the real package as the generator wrote it —
//! the survey's own values, sentinel codes, structural missingness and a
//! 75-column questionnaire included — and that the extract reports the totals
//! the package declares and verifies against its manifest.
//!
//! `testdata/N_nhanes/source` is regenerated and not committed (docs/25 §6.1,
//! the set's README), so the test is `#[ignore]`d and `cargo xtask fixtures`
//! runs it.

mod common;

use common::*;
use crucible_engine::rpc::{Request, Response};
use crucible_pipeline::extract::verify_extract;
use serde_json::{json, Value};

fn call(host: &crucible_engine::host::Host, id: u64, method: &str, params: Value) -> Response {
    host.dispatch(&actor(), &Request::new(id, method, params))
}

fn n_nhanes_fixture(
    name: &str,
) -> (
    std::path::PathBuf,
    crucible_engine::host::Host,
    std::path::PathBuf,
) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = repo_root().join("testdata").join("N_nhanes").join("source");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_nhanes", &source, &cde, true, 1000);
    let created = call(
        &host,
        1,
        "project.create",
        json!({ "project_id": "prj_nhanes", "config_path": config.to_string_lossy() }),
    );
    assert!(
        created.error.is_none(),
        "project.create: {:?}",
        created.error
    );
    (root, host, config)
}

#[test]
#[ignore = "needs testdata/N_nhanes/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn n_nhanes_extracts_from_the_host() {
    let (root, host, config) = n_nhanes_fixture("host-n-nhanes");
    let response = call(
        &host,
        2,
        "extract.start",
        json!({ "project_id": "prj_nhanes", "config_path": config.to_string_lossy() }),
    );
    assert!(
        response.error.is_none(),
        "extract.start: {:?}",
        response.error
    );
    let result = response.result.expect("a result");
    let extract_hash = result["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();
    assert!(extract_hash.starts_with("b3:"));
    // EXPECTED.json `source`: the six datasets of the package and their rows.
    assert_eq!(result["totals"]["objects"], json!(6));
    assert_eq!(result["totals"]["rows"], json!(16_577));
    assert_eq!(result["totals"]["cells"], json!(223_622));
    // The manifest is sealed and the extract verifies against it.
    let directory = root
        .join("projects")
        .join("prj_nhanes")
        .join("extracts")
        .join(
            crucible_core::hash::Hash::from_b3(&extract_hash)
                .expect("a digest")
                .to_hex(),
        );
    verify_extract(&directory).expect("the extract verifies");
}
