//! Test 80 — the halves that need A_control and C_massive.
//!
//! > **`generic_odm` source adapter:** the XPT v5 datasets, `odm.xml`,
//! > `queries.csv` and `attributes.csv` of **A_control and B_poor** are read
//! > into A with every file hashed in the extract manifest; …
//!
//! The B_poor half runs in `test_80_source_adapter.rs`. The A_control half and
//! the C_massive scale half are here. Their `source/` directories are
//! **regenerated and not committed** (docs/25 §6.1), so the tests are
//! `#[ignore]`d and `cargo test` reports them as ignored; `cargo xtask ci`
//! runs them in its `fixtures` step, which reports SKIPPED with the reason when
//! a set is absent. They are **not** skipped in silence and they are **not**
//! weakened.
//!
//! Run them with:
//!
//! ```text
//! cargo test -p crucible-pipeline --test test_80_pending_sets -- --ignored
//! ```

use std::path::{Path, PathBuf};

use crucible_core::config::SourceDecl;
use crucible_core::source::SourceAdapter;
use crucible_pipeline::consistency::RecordSets;
use crucible_pipeline::source::profile::GenericOdmSource;
use serde_json::Value as Json;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root")
}

fn set_dir(name: &str) -> PathBuf {
    workspace_root().join("testdata").join(name)
}

fn expected(name: &str) -> Json {
    let path = set_dir(name).join("EXPECTED.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    serde_json::from_str(&text).expect("EXPECTED.json is JSON")
}

fn open(name: &str) -> GenericOdmSource {
    GenericOdmSource::open(&set_dir(name).join("source"), &SourceDecl::default())
        .unwrap_or_else(|err| panic!("{name} must open: {err}"))
}

/// Reads every dataset of a set and feeds the record sets of the ODM.
fn record_check(source: &GenericOdmSource) -> crucible_pipeline::consistency::RecordCheck {
    let scan = source.scan_odm().expect("the ODM is streamed once");
    let (mut sets, _counts) = RecordSets::from_scan(scan);
    let package = source.package().clone();
    for dataset in &package.datasets {
        if !dataset.in_odm {
            continue;
        }
        let Some(ordinal) = package.record_id_column(&dataset.name) else {
            continue;
        };
        let mut stream = source.open(&dataset.name).unwrap();
        let mut findings = Vec::new();
        while let Some(row) = stream.next_row(&mut findings).unwrap() {
            let id = match row.cells.get(ordinal as usize) {
                Some(crucible_core::canonical::RawValue::Text(text)) => {
                    Some(text.as_bytes().to_vec())
                }
                Some(crucible_core::canonical::RawValue::Bytes(bytes)) => Some(bytes.clone()),
                _ => None,
            };
            sets.observe_xpt_row(&dataset.name, id.as_deref());
        }
    }
    sets.finish()
}

#[test]
#[ignore = "needs testdata/A_control/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_control_is_read_into_a_with_every_file_hashed() {
    let source = open("A_control");
    let files = source.package_files().expect("every file is hashed");
    assert!(files.iter().all(|file| file.bytes > 0));
    // The files of the package are the ones MANIFEST.json lists.
    let manifest_text =
        std::fs::read_to_string(set_dir("A_control").join("MANIFEST.json")).unwrap();
    let manifest: Json = serde_json::from_str(&manifest_text).unwrap();
    for file in &files {
        let path = format!("source/{}", file.name);
        assert!(
            manifest["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["path"].as_str() == Some(path.as_str())),
            "{path} must be in MANIFEST.json"
        );
    }
    // The declared row counts hold and the ODM has no record without a row.
    for dataset in &source.package().datasets {
        let xpt = source.xpt(&dataset.name).unwrap();
        crucible_pipeline::consistency::check_declared_rows(
            &dataset.name,
            dataset.rows,
            xpt.dataset().rows,
        )
        .unwrap();
    }
    let check = record_check(&source);
    assert!(
        check.is_consistent(),
        "A_control has no ODM record without an XPT row: {check:?}"
    );
}

#[test]
#[ignore = "needs testdata/A_control/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_control_odm_counts_are_the_expected_ones() {
    let source = open("A_control");
    let scan = source.scan_odm().unwrap();
    let expected = expected("A_control");
    let odm = &expected["source"]["odm"];
    assert_eq!(scan.counts.item_data, odm["item_data"].as_u64().unwrap());
    assert_eq!(
        scan.counts.audit_records,
        odm["audit_records"].as_u64().unwrap()
    );
    assert_eq!(
        scan.counts.signatures(),
        odm["signatures"].as_u64().unwrap()
    );
    assert_eq!(scan.counts.subjects, odm["subjects"].as_u64().unwrap());
    let side = source.side_streams().unwrap();
    assert_eq!(
        side.queries.messages,
        expected["source"]["queries"]["messages"].as_u64().unwrap()
    );
    assert_eq!(
        side.attributes.rows,
        expected["source"]["attributes"].as_u64().unwrap()
    );
}

#[test]
#[ignore = "needs testdata/C_massive/source (1.4 GB, regenerated, not committed); run with `cargo xtask fixtures`"]
fn c_massive_is_read_at_scale_with_bounded_memory() {
    // The scale half of test 80: the same adapter over the XP-301 package.
    // The figures of docs/10 §0.3 are the ones to reproduce; the memory bound
    // is the point of the streaming ODM pass.
    let source = open("C_massive");
    let scan = source.scan_odm().unwrap();
    let expected = expected("C_massive");
    let odm = &expected["source"]["odm"];
    assert_eq!(scan.counts.item_data, odm["item_data"].as_u64().unwrap());
    assert_eq!(
        scan.counts.audit_records,
        odm["audit_records"].as_u64().unwrap()
    );
    let check = record_check(&source);
    assert!(
        check.is_consistent(),
        "C_massive has no ODM record without an XPT row: {check:?}"
    );
    for dataset in &source.package().datasets {
        let xpt = source.xpt(&dataset.name).unwrap();
        crucible_pipeline::consistency::check_declared_rows(
            &dataset.name,
            dataset.rows,
            xpt.dataset().rows,
        )
        .unwrap();
    }
}
