//! GATE 1 through the engine host over the B_poor package (docs/15 §2 Phase 2,
//! docs/04 §1, docs/22 §4).
//!
//! The pipeline's own tests cover the extract; this one covers the host around
//! it: the project-level GATE 0 before any byte of A, the job id, the sealed
//! manifest, the `EXTRACT_WRITTEN` event, and a run pinned to the result.
//!
//! `testdata/B_poor/source` is regenerated and not committed (docs/25 §6.1), so
//! the tests are `#[ignore]`d and `cargo xtask ci` runs them in its `fixtures`
//! step.

mod common;

use common::*;
use crucible_engine::rpc::{Request, Response};
use crucible_pipeline::extract::verify_extract;
use serde_json::{json, Value};

fn call(host: &crucible_engine::host::Host, id: u64, method: &str, params: Value) -> Response {
    host.dispatch(&actor(), &Request::new(id, method, params))
}

fn fixture(
    name: &str,
) -> (
    std::path::PathBuf,
    crucible_engine::host::Host,
    std::path::PathBuf,
) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = repo_root().join("testdata").join("B_poor").join("source");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_xp-301", &source, &cde, true, 1000);
    let created = call(
        &host,
        1,
        "project.create",
        json!({ "project_id": "prj_xp-301", "config_path": config.to_string_lossy() }),
    );
    assert!(created.error.is_none(), "{:?}", created.error);
    (root, host, config)
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn extract_start_writes_a_sealed_extract_and_records_the_event() {
    let (root, host, config) = fixture("host-extract");
    let response = call(
        &host,
        2,
        "extract.start",
        json!({ "project_id": "prj_xp-301", "config_path": config.to_string_lossy() }),
    );
    assert!(response.error.is_none(), "{:?}", response.error);
    let result = response.result.expect("a result");
    assert_eq!(result["job_id"], json!("job_1"));
    let extract_hash = result["extract_hash"]
        .as_str()
        .expect("a digest")
        .to_string();
    assert!(extract_hash.starts_with("b3:"));
    // The counts of the B_poor package (test 80 and the GATE 1 fixture).
    assert_eq!(result["totals"]["objects"], json!(8));
    assert_eq!(result["totals"]["rows"], json!(11_260));
    assert_eq!(result["totals"]["cells"], json!(148_025));

    // The manifest is sealed by the host and the extract verifies.
    let directory = root
        .join("projects")
        .join("prj_xp-301")
        .join("extracts")
        .join(
            crucible_core::hash::Hash::from_b3(&extract_hash)
                .expect("a digest")
                .to_hex(),
        );
    let text = std::fs::read_to_string(directory.join("manifest.json")).expect("the manifest");
    let manifest: Value = serde_json::from_str(&text).expect("JSON");
    assert!(
        manifest["signature"].as_str().is_some(),
        "the host sealed it"
    );
    assert_eq!(manifest["unencrypted"], json!(false));
    verify_extract(&directory).expect("the extract verifies");

    // The event carries the digest, the job and the fingerprint.
    let events = events(&root, "prj_xp-301");
    let written = events
        .iter()
        .find(|event| event.kind.as_str() == "EXTRACT_WRITTEN")
        .expect("EXTRACT_WRITTEN");
    assert_eq!(written.data["extract_hash"], json!(extract_hash));
    assert_eq!(written.data["job_id"], json!("job_1"));
    assert_eq!(written.data["rows"], json!(11_260));
    assert!(written.data["fingerprint"]
        .as_str()
        .unwrap()
        .starts_with("b3:"));
    assert_eq!(written.subject["extract"], json!(extract_hash));

    // A run can be pinned to it, and an address resolves inside it.
    let created = call(
        &host,
        3,
        "run.create",
        json!({ "project_id": "prj_xp-301", "extract": extract_hash }),
    );
    assert!(created.error.is_none(), "{:?}", created.error);
    let goto = call(
        &host,
        4,
        "goto",
        json!({ "project_id": "prj_xp-301", "run_id": "run_1", "addr": "DM!A1" }),
    );
    assert!(goto.error.is_none(), "{:?}", goto.error);
    assert_eq!(
        goto.result.expect("a result")["extract_hash"],
        json!(extract_hash)
    );
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_same_source_extracted_twice_is_the_same_extract() {
    let (_root, host, config) = fixture("host-extract-twice");
    let first = call(
        &host,
        2,
        "extract.start",
        json!({ "project_id": "prj_xp-301", "config_path": config.to_string_lossy() }),
    );
    let second = call(
        &host,
        3,
        "extract.start",
        json!({ "project_id": "prj_xp-301", "config_path": config.to_string_lossy() }),
    );
    assert!(first.error.is_none() && second.error.is_none());
    let first = first.result.expect("a result");
    let second = second.result.expect("a result");
    // Test 2: the same source gives byte-identical artifacts, so the same
    // extract; the second attempt gets its own job id.
    assert_eq!(first["extract_hash"], second["extract_hash"]);
    assert_eq!(first["manifest_hash"], second["manifest_hash"]);
    assert_eq!(first["job_id"], json!("job_1"));
    assert_eq!(second["job_id"], json!("job_2"));
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn extract_refuses_another_configuration_than_the_project_s() {
    let (root, host, config) = fixture("host-extract-config");
    // A second file with the same declarations and another block size: the
    // project is pinned to the file it was created with (D-56).
    let text = std::fs::read_to_string(&config).expect("the configuration");
    let other = root.join("other.toml");
    std::fs::write(
        &other,
        text.replace("rows_per_block = 1000", "rows_per_block = 500"),
    )
    .expect("the second configuration");
    let response = call(
        &host,
        2,
        "extract.start",
        json!({ "project_id": "prj_xp-301", "config_path": other.to_string_lossy() }),
    );
    let (exit, _reason, address) = refusal(&response);
    assert_eq!(exit, 1);
    assert!(address
        .unwrap()
        .contains("the configuration is not the one of the project"));
}
