//! GATE 1 over `testdata/B_poor/source` (docs/15 §4.4 test 80, checkpoint of
//! docs/15 §2.3).
//!
//! > **Phase 2**: project and run created; extract + index + profile +
//! > pre-classification + coverage of A with verified totality.
//!
//! The package is regenerated and not committed (docs/25 §6.1), so these tests
//! are `#[ignore]`d and `cargo xtask fixtures` runs them when the package is
//! present.

use std::path::{Path, PathBuf};

use crucible_core::config::SourceDecl;
use crucible_core::hash::TEST_KEY;
use crucible_core::taxonomy::SourceProfile;
use crucible_pipeline::extract::{
    extract_generic_odm_package, verify_extract, ExtractRequest, ObjectManifest,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root")
}

fn b_poor() -> PathBuf {
    workspace_root().join("testdata").join("B_poor")
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-bpoor-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn request(scratch: &Scratch, rows_per_block: u64) -> ExtractRequest {
    ExtractRequest {
        project_id: "prj_b_poor".to_string(),
        profile: SourceProfile::GenericOdm,
        declaration: SourceDecl::default(),
        rows_per_block,
        key: TEST_KEY,
        data_key: crucible_core::age::Identity::parse(
            "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
        )
        .expect("the test data key parses"),
        engine_version: "0.1.0".to_string(),
        unicode_version: crucible_core::canonical::UNICODE_VERSION.to_string(),
        extracts_dir: scratch.dir.join("extracts"),
        tmp_dir: scratch.dir.join("tmp").join("job_1"),
        run_bytes: 8 << 20,
        profile_mem_bytes: 16 << 20,
        max_bytes_per_block: 256 << 20,
    }
}

fn object<'a>(
    manifest: &'a crucible_pipeline::extract::ExtractManifest,
    name: &str,
) -> &'a ObjectManifest {
    manifest
        .objects
        .iter()
        .find(|object| object.name == name)
        .unwrap_or_else(|| panic!("{name} is in the extract"))
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_extract_of_b_poor_has_verified_totality() {
    let scratch = Scratch::new("totality");
    let outcome = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(&scratch, 1000),
    )
    .unwrap();
    let manifest = &outcome.manifest;
    assert!(manifest.totals.totality_verified);
    assert_eq!(manifest.totals.objects, 8);
    // The census of the package: 11,260 rows and 148,025 cells.
    assert_eq!(manifest.totals.rows, 11_260);
    assert_eq!(manifest.totals.cells, 148_025);
    for object in &manifest.objects {
        assert_eq!(object.cells, object.rows * object.columns.len() as u64);
        let mut next = 0u64;
        for block in &object.blocks {
            assert_eq!(block.first_row, next);
            next += block.rows;
        }
        assert_eq!(next, object.rows);
    }
    // The expected rows per dataset of EXPECTED.json.
    let expected_rows = [
        ("DM", 50u64),
        ("SV", 534),
        ("VS", 536),
        ("LB", 9615),
        ("LBLOC", 123),
        ("AE", 152),
        ("CM", 200),
        ("SC", 50),
    ];
    for (name, rows) in expected_rows {
        assert_eq!(object(manifest, name).rows, rows, "{name}");
    }
    // Every file is hashed and the whole extract verifies.
    assert_eq!(manifest.source.package_files.len(), 12);
    verify_extract(&outcome.directory).unwrap();
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_extract_records_the_two_duplicate_rows_and_the_four_encoding_findings() {
    let scratch = Scratch::new("findings");
    let outcome = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(&scratch, 1000),
    )
    .unwrap();
    let manifest = &outcome.manifest;
    // docs/25 §4.1: `gate1.duplicate_rows = 2`, `ENCODING_INVALID = 4`.
    assert_eq!(manifest.totals.duplicate_rows, 2);
    assert_eq!(manifest.totals.duplicate_groups, 2);
    assert_eq!(manifest.totals.encoding_invalid, 4);
    let cm = object(manifest, "CM");
    assert_eq!(cm.encoding_invalid, 4);
    // The ODM counts and the record check are part of the manifest.
    let odm = manifest.odm.as_ref().unwrap();
    assert_eq!(odm.item_data, 13_661);
    assert_eq!(odm.audit_records, 13_658);
    assert_eq!(odm.signatures, 47);
    assert_eq!(odm.item_data_without_audit_record, 3);
    let check = manifest.record_check.as_ref().unwrap();
    assert_eq!(check.odm_records_without_xpt_row, 0);
    assert_eq!(check.xpt_rows_without_odm_record, 2);
    let side = manifest.side_streams.as_ref().unwrap();
    assert_eq!(side.query_messages, 297);
    assert_eq!(side.query_threads, 120);
    assert_eq!(side.attribute_rows, 101);
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn two_extractions_of_b_poor_are_byte_identical() {
    let first = Scratch::new("repro-1");
    let second = Scratch::new("repro-2");
    let a = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(&first, 1000),
    )
    .unwrap();
    let b = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(&second, 1000),
    )
    .unwrap();
    assert_eq!(a.extract_hash, b.extract_hash);
    assert_eq!(
        std::fs::read(a.directory.join("manifest.json")).unwrap(),
        std::fs::read(b.directory.join("manifest.json")).unwrap()
    );
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn a_different_block_size_changes_the_blocks_and_not_the_content() {
    let first = Scratch::new("blocks-1");
    let second = Scratch::new("blocks-2");
    let a = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(&first, 1000),
    )
    .unwrap();
    let b = extract_generic_odm_package(
        &b_poor().join("source"),
        &SourceDecl::default(),
        &request(&second, 400),
    )
    .unwrap();
    // The rows and cells are the same; only the blocks differ.
    assert_eq!(a.manifest.totals.rows, b.manifest.totals.rows);
    assert_eq!(a.manifest.totals.cells, b.manifest.totals.cells);
    assert!(b.manifest.totals.blocks > a.manifest.totals.blocks);
    // The row order is the same: the first row of DM is the same cell.
    let read_first = |outcome: &crucible_pipeline::extract::ExtractOutcome| {
        let object = object(&outcome.manifest, "DM");
        let bytes = crucible_pipeline::atrest::read_plain(
            &outcome.directory.join(&object.blocks[0].snapshot.path),
        )
        .unwrap();
        let file = crucible_core::parquet::read(&bytes).unwrap();
        match &file.column("A").unwrap().values {
            crucible_core::parquet::Values::ByteArray(values) => values[0].clone(),
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(read_first(&a), read_first(&b));
}
