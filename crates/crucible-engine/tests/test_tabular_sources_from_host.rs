//! GATE 1 from the engine host for the `inform` and `generic_csv` profiles
//! (docs/04 §1.8, docs/03 §14.2).
//!
//! `extract.start` reads the committed InForm-style set `I_inform` (docs/25
//! §5C) and a directory of CSV files through the reader the project's profile
//! names, seals the extract and records `EXTRACT_WRITTEN`. The counts are the
//! ones `testdata/I_inform/EXPECTED.json` states.

mod common;

use common::*;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn call(host: &crucible_engine::host::Host, method: &str, params: Value) -> Response {
    host.dispatch(&actor(), &Request::new(1, method, params))
}

/// A project whose configuration declares `profile` and reads `source`.
fn project(
    host: &crucible_engine::host::Host,
    root: &Path,
    project_id: &str,
    profile: &str,
    source: &Path,
) -> PathBuf {
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(root, project_id, source, &cde, true, 1000);
    let text = std::fs::read_to_string(&config)
        .expect("the configuration")
        .replace(
            "source_profile = \"generic_odm\"",
            &format!("source_profile = \"{profile}\""),
        )
        .replace(
            "mapping_template = \"generic_odm/cdash-core@3\"",
            &format!("mapping_template = \"{profile}/cdash-core@1\""),
        );
    std::fs::write(&config, text).expect("the configuration is written");
    let created = call(
        host,
        "project.create",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    assert!(
        created.error.is_none(),
        "project.create: {:?}",
        created.error
    );
    config
}

fn extract(host: &crucible_engine::host::Host, project_id: &str, config: &Path) -> Value {
    let response = call(
        host,
        "extract.start",
        json!({ "project_id": project_id, "config_path": config.to_string_lossy() }),
    );
    assert!(
        response.error.is_none(),
        "extract.start: {:?}",
        response.error
    );
    response.result.expect("a result")
}

#[test]
fn the_inform_set_is_extracted_from_the_host() {
    let root = scratch("inform-host");
    let host = host(&root, TestProbes::default());
    let source = repo_root().join("testdata").join("I_inform").join("source");
    let config = project(&host, &root, "prj_inform", "inform", &source);
    let result = extract(&host, "prj_inform", &config);
    // EXPECTED.json: AE 10 x 13, DM 10 x 15, VS 20 x 16.
    assert_eq!(result["totals"]["objects"], json!(3));
    assert_eq!(result["totals"]["rows"], json!(40));
    assert_eq!(
        result["totals"]["cells"],
        json!(10 * 13 + 10 * 15 + 20 * 16)
    );
    let written = events(&root, "prj_inform")
        .into_iter()
        .any(|event| event.kind.as_str() == "EXTRACT_WRITTEN");
    assert!(written, "EXTRACT_WRITTEN is recorded");

    // The same export read twice is the same extract.
    let again = extract(&host, "prj_inform", &config);
    assert_eq!(again["extract_hash"], result["extract_hash"]);
}

#[test]
fn a_directory_of_csv_files_is_extracted_from_the_host() {
    let root = scratch("csv-host");
    let host = host(&root, TestProbes::default());
    let source = root.join("csv");
    std::fs::create_dir_all(&source).expect("the source directory");
    std::fs::write(source.join("dm.csv"), "USUBJID,AGE,SEX\nS1,30,F\nS2,41,M\n").unwrap();
    std::fs::write(
        source.join("vs.csv"),
        "USUBJID,VSTESTCD,VSORRES\nS1,SYSBP,120\n",
    )
    .unwrap();
    let config = project(&host, &root, "prj_csv", "generic_csv", &source);
    let result = extract(&host, "prj_csv", &config);
    assert_eq!(result["totals"]["objects"], json!(2));
    assert_eq!(result["totals"]["rows"], json!(3));
    assert_eq!(result["totals"]["cells"], json!(9));

    // A file whose records do not match its header is refused, and the
    // refusal is recorded as an aborted extract.
    std::fs::write(source.join("ae.csv"), "USUBJID,AETERM\nS1\n").unwrap();
    let refused = call(
        &host,
        "extract.start",
        json!({ "project_id": "prj_csv", "config_path": config.to_string_lossy() }),
    );
    assert!(refused.error.is_some(), "a ragged CSV file is refused");
    assert!(events(&root, "prj_csv")
        .iter()
        .any(|event| event.kind.as_str() == "EXTRACT_ABORTED"));
}

#[test]
fn a_re_extraction_reports_its_diff_by_key() {
    let root = scratch("csv-diff");
    let host = host(&root, TestProbes::default());
    let source = root.join("csv");
    std::fs::create_dir_all(&source).expect("the source directory");
    std::fs::write(source.join("dm.csv"), "USUBJID,AGE\nS1,30\nS2,41\nS3,52\n").unwrap();
    std::fs::write(source.join("vs.csv"), "USUBJID,SYSBP\nS1,120\nS2,118\n").unwrap();
    let config = project(&host, &root, "prj_diff", "generic_csv", &source);
    // `dm` has a declared unique key; `vs` has none.
    let text = std::fs::read_to_string(&config).unwrap().replacen(
        "[runtime]",
        "[source.sort_key]\ndm = [\"USUBJID\"]\n\n[runtime]",
        1,
    );
    std::fs::write(&config, text).unwrap();
    let first = extract(&host, "prj_diff", &config);
    assert!(first["diff"].is_null(), "a first extract has no diff");

    // S1 changes, S2 is the same, S3 is gone, S4 is new; one vs row changes.
    std::fs::write(source.join("dm.csv"), "USUBJID,AGE\nS1,31\nS2,41\nS4,63\n").unwrap();
    std::fs::write(source.join("vs.csv"), "USUBJID,SYSBP\nS1,121\nS2,118\n").unwrap();
    let response = call(
        &host,
        "extract.start",
        json!({
            "project_id": "prj_diff",
            "config_path": config.to_string_lossy(),
            "previous": first["extract_hash"],
        }),
    );
    assert!(response.error.is_none(), "{:?}", response.error);
    let second = response.result.expect("a result");
    let diff = &second["diff"];
    // dm by key: 1 added, 1 removed, 1 changed, 1 unchanged; vs by whole row:
    // the changed row is 1 removed plus 1 added, the other is unchanged.
    assert_eq!(diff["added"], json!(2), "{diff}");
    assert_eq!(diff["removed"], json!(2), "{diff}");
    assert_eq!(diff["changed"], json!(1), "{diff}");
    assert_eq!(diff["unchanged"], json!(2), "{diff}");
    assert_eq!(diff["unkeyed_objects"], json!(1));
    assert!(root
        .join("projects")
        .join("prj_diff")
        .join(diff["path"].as_str().unwrap())
        .exists());

    // A previous extract that is not of the project is refused.
    let foreign = call(
        &host,
        "extract.start",
        json!({
            "project_id": "prj_diff",
            "config_path": config.to_string_lossy(),
            "previous": "b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        }),
    );
    assert!(foreign.error.is_some());
}
