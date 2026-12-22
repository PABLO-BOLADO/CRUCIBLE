//! GATE 1 over `testdata/R_ist/source`: real International Stroke Trial data
//! (IST-1 v2, ODC-By) in the shape of a Medidata Rave ODM snapshot, read by
//! the `rave` source profile (`source::rave`, docs/04 §1.8, docs/25 §5D).
//!
//! The package is committed, so these tests run with the suite. The figures
//! they check were computed independently of this reader, with Python's
//! `xml.etree` over the same file (last transaction of each item in document
//! order, `IsNull`/`Remove` as null), and from `testdata/R_ist/EXPECTED.json`.

use std::path::{Path, PathBuf};

use crucible_core::canonical::RawValue;
use crucible_core::config::SourceDecl;
use crucible_core::hash::TEST_KEY;
use crucible_core::source::{read_object, SourceAdapter};
use crucible_core::taxonomy::SourceProfile;
use crucible_pipeline::extract::{extract_rave_package, verify_extract, ExtractRequest};
use crucible_pipeline::source::rave::{RaveSource, KEY_COLUMNS};

fn source_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("testdata")
        .join("R_ist")
        .join("source")
}

fn declaration() -> SourceDecl {
    SourceDecl {
        encoding: "utf-8".to_string(),
        ..SourceDecl::default()
    }
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!(
            "crucible-pipeline-rist-{name}-{}",
            std::process::id()
        ));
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

fn request(scratch: &Scratch) -> ExtractRequest {
    ExtractRequest {
        project_id: "prj_r_ist".to_string(),
        profile: SourceProfile::Rave,
        declaration: declaration(),
        rows_per_block: 500,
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

/// Item columns per form in the committed subset (`ItemRef` order; `TRT14`
/// declares 16 items, 15 of which carry data in these 759 patients).
const ITEMS: [(&str, usize); 9] = [
    ("ALLOC", 6),
    ("DERIV", 28),
    ("DISCH", 9),
    ("DM", 5),
    ("DX14", 5),
    ("EVT14", 14),
    ("FU6", 11),
    ("RAND", 18),
    ("TRT14", 15),
];

#[test]
fn every_item_group_is_an_object_with_its_rows_and_columns() {
    let source = RaveSource::open(&source_dir(), &declaration()).unwrap();
    let objects = source.objects().unwrap();
    let shape: Vec<(String, usize)> = objects
        .iter()
        .map(|object| {
            (
                object.name.clone(),
                object.columns.len() - KEY_COLUMNS.len(),
            )
        })
        .collect();
    let expected: Vec<(String, usize)> = ITEMS
        .iter()
        .map(|(name, items)| (name.to_string(), *items))
        .collect();
    assert_eq!(shape, expected);
    for object in &objects {
        assert_eq!(object.declared_rows, Some(759), "{}", object.name);
    }
}

#[test]
fn the_final_state_has_the_values_an_independent_reader_finds() {
    let source = RaveSource::open(&source_dir(), &declaration()).unwrap();
    let mut rows = 0u64;
    let mut non_null_items = 0u64;
    let mut subjects = std::collections::BTreeSet::new();
    for object in source.objects().unwrap() {
        let (read, findings) = read_object(&source, &object.name).unwrap();
        assert!(findings.is_empty(), "{}", object.name);
        for (seq, row) in read.iter().enumerate() {
            assert_eq!(row.read_seq, seq as u64);
            assert!(row
                .phys
                .starts_with("odm.xml#/ODM/ClinicalData[@StudyOID=\"IST1\"]"));
            if let RawValue::Text(subject) = &row.cells[1] {
                subjects.insert(subject.clone());
            }
            non_null_items += row.cells[KEY_COLUMNS.len()..]
                .iter()
                .filter(|cell| !matches!(cell, RawValue::Null))
                .count() as u64;
        }
        rows += read.len() as u64;
    }
    assert_eq!(rows, 6_831);
    assert_eq!(subjects.len(), 759);
    assert_eq!(non_null_items, 70_656);
}

#[test]
fn counts_and_side_streams_match_the_package_facts() {
    let source = RaveSource::open(&source_dir(), &declaration()).unwrap();
    let counts = &source.survey().counts;
    assert_eq!(counts.study_oid, "IST1");
    assert_eq!(counts.subjects, 759);
    assert_eq!(counts.study_events, 3_036);
    assert_eq!(counts.forms, 6_831);
    assert_eq!(counts.item_groups, 6_831);
    assert_eq!(counts.item_data, 72_177);
    assert_eq!(counts.item_data_null, 47);
    assert_eq!(counts.audit_records, 72_177);
    assert_eq!(counts.item_data_without_audit_record, 0);
    assert_eq!(counts.by_transaction.get("Insert"), Some(&70_703));
    assert_eq!(counts.by_transaction.get("Update"), Some(&1_474));
    assert_eq!(counts.signatures(), 1_656);
    let streams = source.side_streams();
    assert_eq!(streams.queries.threads, 1_508);
    assert_eq!(
        streams.queries.messages, 3_001,
        "query texts and site responses"
    );
    assert_eq!(streams.queries.by_status.get("Closed"), Some(&2_948));
    assert_eq!(streams.attributes.by_attribute.get("SDV"), Some(&20_904));
    assert_eq!(streams.attributes.by_attribute.get("FREEZE"), Some(&7_431));
    assert_eq!(streams.attributes.by_attribute.get("LOCK"), Some(&4_111));
    assert_eq!(streams.attributes.by_attribute.get("ESIG"), Some(&1_656));
}

#[test]
fn gate_1_extracts_the_package_with_verified_totality() {
    let scratch = Scratch::new("extract");
    let outcome = extract_rave_package(&source_dir(), &declaration(), &request(&scratch)).unwrap();
    let manifest = &outcome.manifest;
    assert!(manifest.totals.totality_verified);
    assert_eq!(manifest.totals.objects, 9);
    assert_eq!(manifest.totals.rows, 6_831);
    let item_columns: u64 = ITEMS.iter().map(|(_, items)| *items as u64).sum();
    assert_eq!(
        manifest.totals.cells,
        6_831 * KEY_COLUMNS.len() as u64 + 759 * item_columns
    );
    assert_eq!(
        manifest.source.package_files.len(),
        2,
        "odm.xml and CITATIONS.json"
    );
    verify_extract(&outcome.directory).unwrap();

    // The same package extracts to the same bytes.
    let again = Scratch::new("extract-again");
    let second = extract_rave_package(&source_dir(), &declaration(), &request(&again)).unwrap();
    assert_eq!(outcome.extract_hash, second.extract_hash);
}
