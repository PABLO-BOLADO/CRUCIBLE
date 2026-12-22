//! Test 80 — the `generic_odm` source adapter, B_poor half (docs/15 §4.4).
//!
//! > **`generic_odm` source adapter:** the XPT v5 datasets, `odm.xml`,
//! > `queries.csv` and `attributes.csv` of A_control and B_poor are read into A
//! > with every file hashed in the extract manifest; SAS datetimes captured as
//! > serials; B_poor `truncated_xpt` stops GATE 1 with `EXTRACT_ABORTED`;
//! > `truncated_rows` stops with `EXTRACT_MISMATCH`; `BP-03` cells are
//! > `ENCODING_INVALID`.
//!
//! **The A_control half and the C_massive scale half** live in
//! `test_80_pending_sets.rs`, `#[ignore]`d for the same reason as these.
//!
//! These tests read `testdata/B_poor/source`, which is **regenerated and not
//! committed** (docs/25 §6.1), so they are `#[ignore]`d and `cargo xtask
//! fixtures` runs them when the package is present, reporting SKIPPED with the
//! reason when it is not. Nothing here is skipped in silence: the step of the
//! local CI prints what it did.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::canonical::{raw_encode, RawValue};
use crucible_core::config::SourceDecl;
use crucible_core::source::{read_object, SourceAdapter};
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::consistency::{check_declared_rows, RecordSets};
use crucible_pipeline::source::profile::GenericOdmSource;
use crucible_pipeline::source::sas::XptFile;
use crucible_pipeline::source::{Connector, SourceType, SourceValue};
use serde_json::Value as Json;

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

fn package_dir() -> PathBuf {
    b_poor().join("source")
}

fn expected() -> Json {
    let path = b_poor().join("EXPECTED.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    serde_json::from_str(&text).expect("EXPECTED.json is JSON")
}

fn manifest() -> Json {
    let path = b_poor().join("MANIFEST.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    serde_json::from_str(&text).expect("MANIFEST.json is JSON")
}

fn declaration() -> SourceDecl {
    SourceDecl::default()
}

fn open() -> GenericOdmSource {
    GenericOdmSource::open(&package_dir(), &declaration())
        .expect("the B_poor package opens with the default declaration")
}

/// The `RECORDID` cell of a row, as the bytes the check compares.
fn record_id_bytes(cells: &[RawValue], ordinal: usize) -> Option<Vec<u8>> {
    match cells.get(ordinal) {
        Some(RawValue::Text(text)) => Some(text.as_bytes().to_vec()),
        Some(RawValue::Bytes(bytes)) => Some(bytes.clone()),
        _ => None,
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_package_declares_eight_datasets_and_149_columns() {
    let source = open();
    let package = source.package();
    assert_eq!(package.datasets.len(), 8);
    let columns: usize = package
        .datasets
        .iter()
        .map(|dataset| dataset.columns.len())
        .sum();
    assert_eq!(columns, 149);
    let objects = source.objects().unwrap();
    assert_eq!(objects.len(), 8);
    for object in &objects {
        let declared = package.dataset(&object.name).unwrap();
        assert_eq!(object.columns.len(), declared.columns.len());
        assert_eq!(object.declared_rows, Some(declared.rows));
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn every_dataset_holds_the_rows_its_package_declares_and_148025_cells() {
    let source = open();
    let package = source.package();
    let mut cells = 0u64;
    for dataset in &package.datasets {
        let xpt = source.xpt(&dataset.name).unwrap();
        assert_eq!(
            xpt.dataset().rows,
            dataset.rows,
            "{}: the file and the package must agree",
            dataset.name
        );
        cells += xpt.dataset().rows * dataset.columns.len() as u64;
    }
    // The census of docs/25 §5: 16 339 430 cells is XP-301; B_poor is the sum
    // of its rows × columns.
    assert_eq!(cells, 148_025);
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_row_counts_match_the_manifest_of_the_set() {
    let source = open();
    let manifest = manifest();
    let files = manifest["files"].as_array().expect("files");
    for dataset in &source.package().datasets {
        let path = format!("source/{}", dataset.file);
        let entry = files
            .iter()
            .find(|entry| entry["path"].as_str() == Some(path.as_str()))
            .unwrap_or_else(|| panic!("{path} is in MANIFEST.json"));
        let bytes = std::fs::metadata(package_dir().join(&dataset.file))
            .unwrap()
            .len();
        assert_eq!(bytes, entry["bytes"].as_u64().unwrap(), "{path} bytes");
        assert_eq!(dataset.rows, entry["rows"].as_u64().unwrap(), "{path} rows");
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_odm_is_streamed_once_and_its_counts_are_the_expected_ones() {
    let source = open();
    let scan = source.scan_odm().unwrap();
    let expected = expected();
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
    assert_eq!(
        scan.counts.study_events,
        odm["study_events"].as_u64().unwrap()
    );
    assert_eq!(scan.counts.forms, odm["forms"].as_u64().unwrap());
    assert_eq!(
        scan.counts.item_groups,
        odm["item_groups"].as_u64().unwrap()
    );
    let by_transaction = odm["by_transaction"].as_object().unwrap();
    for (kind, count) in by_transaction {
        assert_eq!(
            scan.counts.by_transaction.get(kind).copied(),
            Some(count.as_u64().unwrap()),
            "transaction {kind}"
        );
    }
    // The audit-archive gaps of docs/23 §6.1: three ItemData with no
    // AuditRecord.
    assert_eq!(
        scan.counts.item_data_without_audit_record,
        expected["audit_archive"]["gaps_by_kind"]["ITEMDATA_WITHOUT_AUDITRECORD"]
            .as_u64()
            .unwrap()
    );
    assert_eq!(scan.record_id_namespace, "urn:crucible:testdata:legacy");
    // The ODM carries the seven CRF datasets and not the lab transfer.
    assert_eq!(scan.item_groups("DM"), 50);
    assert_eq!(scan.item_groups("SV"), 534);
    assert_eq!(scan.item_groups("VS"), 534);
    assert_eq!(scan.item_groups("LBLOC"), 123);
    assert_eq!(scan.item_groups("AE"), 152);
    assert_eq!(scan.item_groups("CM"), 200);
    assert_eq!(scan.item_groups("SC"), 50);
    assert_eq!(scan.item_groups("LB"), 0);
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_side_streams_are_counted_as_the_set_expects() {
    let source = open();
    let side = source.side_streams().unwrap();
    let expected = expected();
    assert_eq!(
        side.queries.messages,
        expected["source"]["queries"]["messages"].as_u64().unwrap()
    );
    assert_eq!(
        side.queries.threads,
        expected["source"]["queries"]["threads"].as_u64().unwrap()
    );
    assert_eq!(
        side.attributes.rows,
        expected["source"]["attributes"].as_u64().unwrap()
    );
    // 297 messages in 120 threads: one row per message.
    assert_eq!(side.queries.messages, 297);
    assert_eq!(side.queries.threads, 120);
    assert_eq!(side.attributes.rows, 101);
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn every_odm_record_has_an_xpt_row_and_two_rows_exist_only_in_the_export() {
    let source = open();
    let scan = source.scan_odm().unwrap();
    let (mut sets, _counts) = RecordSets::from_scan(scan);
    let package = source.package().clone();
    for dataset in &package.datasets {
        if !dataset.in_odm {
            continue;
        }
        let ordinal = package.record_id_column(&dataset.name).unwrap() as usize;
        let mut stream = source.open(&dataset.name).unwrap();
        let mut findings = Vec::new();
        while let Some(row) = stream.next_row(&mut findings).unwrap() {
            let id = record_id_bytes(&row.cells, ordinal);
            sets.observe_xpt_row(&dataset.name, id.as_deref());
        }
    }
    let check = sets.finish();
    assert!(
        check.is_consistent(),
        "the main package has no ODM record without an XPT row: {check:?}"
    );
    assert_eq!(check.odm_records_without_xpt_row, 0);
    // BP-31: the two rows of the collision subjects exist only in the XPT.
    assert_eq!(check.xpt_rows_without_odm_record, 2);
    assert_eq!(check.per_dataset["VS"].xpt_without_odm, 2);
    check.ensure_consistent().unwrap();
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_declared_row_counts_hold() {
    let source = open();
    for dataset in &source.package().datasets {
        let xpt = source.xpt(&dataset.name).unwrap();
        check_declared_rows(&dataset.name, dataset.rows, xpt.dataset().rows).unwrap();
    }
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0, "an even number of hex digits");
    (0..hex.len() / 2)
        .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex"))
        .collect()
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_four_bp_03_cells_are_encoding_invalid() {
    let source = open();
    let expected = expected();
    let patches = expected["source"]["raw_byte_patches"].as_array().unwrap();
    assert_eq!(patches.len(), 4);
    let mut found = Vec::new();
    for patch in patches {
        let dataset = patch["dataset"].as_str().unwrap();
        let column = patch["column"].as_str().unwrap();
        // The generator's `xpt_row` is 1-based (the first observation is row
        // 1); `read_seq` is 0-based.
        let read_seq = patch["xpt_row"].as_u64().unwrap() - 1;
        let offset = patch["offset"].as_u64().unwrap();
        let xpt = source.xpt(dataset).unwrap();
        let ordinal = xpt.dataset().column_of(column).unwrap() as usize;
        let variable = &xpt.dataset().variables[ordinal];
        // The geometry of the reader explains the offset the generator patched.
        let cell_offset = xpt.dataset().data_offset
            + read_seq * xpt.dataset().row_len as u64
            + variable.position as u64;
        assert_eq!(cell_offset, offset, "{dataset} row {read_seq} {column}");
        found.push((
            dataset.to_string(),
            read_seq,
            ordinal as u16,
            hex_bytes(patch["bytes"].as_str().unwrap()),
        ));
    }
    // Read the rows and collect the findings.
    let mut findings = Vec::new();
    let mut stream = source.open("CM").unwrap();
    while let Some(_row) = stream.next_row(&mut findings).unwrap() {}
    assert_eq!(findings.len(), 4, "{findings:?}");
    for finding in &findings {
        assert_eq!(finding.reason, ReasonCode::EncodingInvalid);
        assert_eq!(finding.col, found[0].2);
        assert!(found.iter().any(|(dataset, row, col, _)| dataset == "CM"
            && *row == finding.read_seq
            && *col == finding.col));
    }
    // The four cells are RAW_BYTES holding exactly the windows-1252 bytes the
    // generator patched, and nothing else.
    let (rows, _) = read_object(&source, "CM").unwrap();
    for (_, row_index, ordinal, bytes) in &found {
        match &rows[*row_index as usize].cells[*ordinal as usize] {
            RawValue::Bytes(cell) => assert_eq!(cell, bytes),
            other => panic!("a BP-03 cell must be RAW_BYTES, not {other:?}"),
        }
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_sas_datetime_is_captured_as_a_serial() {
    // docs/04 §1.8: SAS dates and datetimes are captured as their numeric
    // serial in the RAW layer; converting them is a plan operation.
    let source = open();
    let (rows, findings) = read_object(&source, "LB").unwrap();
    assert!(findings.is_empty());
    let xpt = source.xpt("LB").unwrap();
    let ordinal = xpt.dataset().column_of("LBDTM").unwrap() as usize;
    assert!(xpt.dataset().variables[ordinal].numeric);
    match &rows[0].cells[ordinal] {
        RawValue::Float(value) => {
            // Seconds since 1960-01-01: a value of the order of 10^9.
            assert!(*value > 1.0e9 && *value < 3.0e9, "{value}");
        }
        other => panic!("LBDTM must be RAW_FLOAT, not {other:?}"),
    }
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_two_exact_duplicate_rows_are_in_vs() {
    // docs/04 §1.0.2: each group of exact duplicates produces a DUPLICATE_ROW
    // defect. B_poor expects 2 (docs/25 §4.1, `gate1.duplicate_rows`).
    let source = open();
    let (rows, _) = read_object(&source, "VS").unwrap();
    let mut seen: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    for row in &rows {
        let mut key = Vec::new();
        for cell in &row.cells {
            key.extend_from_slice(&raw_encode(cell));
        }
        *seen.entry(key).or_insert(0) += 1;
    }
    let duplicated: u64 = seen.values().map(|count| count - 1).sum();
    let groups = seen.values().filter(|count| **count > 1).count();
    assert_eq!(duplicated, 2);
    assert_eq!(groups, 2);
    assert_eq!(expected()["gate1"]["duplicate_rows"].as_u64().unwrap(), 2);
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn every_package_file_is_hashed() {
    let source = open();
    let files = source.package_files().unwrap();
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "package.json",
            "DM.xpt",
            "SV.xpt",
            "VS.xpt",
            "LB.xpt",
            "LBLOC.xpt",
            "AE.xpt",
            "CM.xpt",
            "SC.xpt",
            "odm.xml",
            "queries.csv",
            "attributes.csv"
        ]
    );
    for file in &files {
        let bytes = std::fs::metadata(package_dir().join(&file.name))
            .unwrap()
            .len();
        assert_eq!(file.bytes, bytes, "{}", file.name);
    }
    // The digest of a file is the digest of its bytes.
    let odm = files.iter().find(|file| file.name == "odm.xml").unwrap();
    let bytes = std::fs::read(package_dir().join("odm.xml")).unwrap();
    assert_eq!(odm.digest, crucible_core::hash::Hash::of(&bytes));
}

/// A scratch directory, removed when the test ends.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-test80-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        Scratch { dir }
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Builds a package directory: the main package with one file replaced by a
/// variant's.
fn variant_package(variant: &str, file: &str) -> Scratch {
    let scratch = Scratch::new(variant);
    let main = package_dir();
    for entry in std::fs::read_dir(&main).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), scratch.path().join(entry.file_name())).unwrap();
    }
    let replacement = b_poor()
        .join("variants")
        .join(variant)
        .join("source")
        .join(file);
    std::fs::copy(&replacement, scratch.path().join(file)).unwrap();
    scratch
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_truncated_xpt_variant_is_aborted_and_keeps_no_extract() {
    // BP-01: VS.xpt loses its last 100 bytes → EXTRACT_ABORTED, structural,
    // exit code 2, no extract kept.
    let dir = variant_package("truncated_xpt", "VS.xpt");
    let err = GenericOdmSource::open(dir.path(), &declaration()).unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
    assert_eq!(err.exit_code as u8, 2);
    let address = err.address.unwrap();
    assert!(address.contains("VS.xpt"), "{address}");
    // Nothing of the source was written anywhere: the failure happens before
    // the first row is read.
    let variant = b_poor()
        .join("variants")
        .join("truncated_xpt")
        .join("variant.json");
    let text = std::fs::read_to_string(variant).unwrap();
    let json: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(
        json["expected"]["reason_code"].as_str(),
        Some("EXTRACT_ABORTED")
    );
    assert_eq!(json["expected"]["exit_code"].as_u64(), Some(2));
    assert_eq!(json["expected"]["extract_kept"].as_bool(), Some(false));
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_truncated_rows_variant_is_a_mismatch_with_five_odm_records_without_a_row() {
    // BP-02: the last 5 rows of AE.xpt are removed at a record boundary and
    // odm.xml is intact → EXTRACT_MISMATCH.
    let dir = variant_package("truncated_rows", "AE.xpt");
    let source = GenericOdmSource::open(dir.path(), &declaration()).unwrap();
    let scan = source.scan_odm().unwrap();
    let (mut sets, _counts) = RecordSets::from_scan(scan);
    let package = source.package().clone();
    for dataset in &package.datasets {
        if !dataset.in_odm {
            continue;
        }
        let ordinal = package.record_id_column(&dataset.name).unwrap() as usize;
        let mut stream = source.open(&dataset.name).unwrap();
        let mut findings = Vec::new();
        while let Some(row) = stream.next_row(&mut findings).unwrap() {
            let id = record_id_bytes(&row.cells, ordinal);
            sets.observe_xpt_row(&dataset.name, id.as_deref());
        }
    }
    let check = sets.finish();
    assert_eq!(check.odm_records_without_xpt_row, 5);
    assert_eq!(check.per_dataset["AE"].odm_without_xpt, 5);
    let err = check.ensure_consistent().unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ExtractMismatch));
    assert_eq!(err.exit_code as u8, 2);
    // The declared count of the package also breaks.
    let declared = package.dataset("AE").unwrap().rows;
    let observed = source.xpt("AE").unwrap().dataset().rows;
    assert_eq!(declared, 152);
    assert_eq!(observed, 147);
    assert!(check_declared_rows("AE", declared, observed).is_err());
}

#[test]
#[ignore = "needs testdata/B_poor/source (regenerated, not committed); run with `cargo xtask fixtures`"]
fn the_connector_of_the_package_is_xpt_v5_and_its_mapping_version_is_one() {
    let source = open();
    assert_eq!(source.package().profile, "generic_odm");
    assert_eq!(Connector::XptV5.as_str(), "xpt-v5");
    assert_eq!(Connector::XptV5.version(), 1);
    // The connector's table maps an XPT numeric to RAW_FLOAT: the SAS
    // datetime of LB is a serial, never a date.
    let decoded = crucible_pipeline::source::mapping::decode(
        Connector::XptV5,
        SourceType::XptNumeric,
        SourceValue::Bytes(&[0x41, 0x10, 0, 0, 0, 0, 0, 0]),
        source.encoding(),
    )
    .unwrap();
    assert_eq!(decoded.value, RawValue::Float(1.0));
    // A file of the package is an XPT v5 file.
    let xpt = XptFile::open(&package_dir().join("DM.xpt"), source.encoding()).unwrap();
    assert_eq!(xpt.dataset().name, "DM");
}
