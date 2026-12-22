//! GATE 1 over a synthetic source: tests 2, 5, 26 (unit), 33, 37 and 39 of
//! docs/15 §4.
//!
//! | # | Test | What is checked here |
//! | --- | --- | --- |
//! | 2 | Reproducibility | two extractions of the same source give byte-identical manifests and files, also with a different run size |
//! | 5 | Column totality | `cells = rows × columns`, the blocks cover the rows without overlap, every cell appears once |
//! | 33 | Address stability | the `row_ordinal` of a row is the same in two extractions |
//! | 37 | Rulepack independence | the digests of A are computed over the RAW layer only |
//! | 39 | Order without a key | exact duplicates give a stable order and a `DUPLICATE_ROW` group |
//!
//! The B_poor half of GATE 1 lives in `test_gate1_b_poor.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::canonical::{raw_encode, RawValue};
use crucible_core::config::SourceDecl;
use crucible_core::error::Result;
use crucible_core::hash::{DigestKeys, Hash, Layer, TEST_KEY};
use crucible_core::source::{
    CellFinding, RowStream, SourceAdapter, SourceColumn, SourceObject, SourceRow,
};
use crucible_core::taxonomy::{ReasonCode, SourceProfile};
use crucible_pipeline::extract::{
    extract, read_manifest, verify_extract, ExtractManifest, ExtractRequest, SourceFacts,
};

/// A source object held in memory.
struct Object {
    name: &'static str,
    columns: Vec<&'static str>,
    rows: Vec<Vec<RawValue>>,
    /// Rows whose first cell does not decode with the declared encoding.
    undecodable: Vec<usize>,
}

struct MemorySource {
    objects: Vec<Object>,
}

struct MemoryStream<'a> {
    object: &'a Object,
    index: usize,
}

impl RowStream for MemoryStream<'_> {
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        let Some(cells) = self.object.rows.get(self.index) else {
            return Ok(None);
        };
        if self.object.undecodable.contains(&self.index) {
            findings.push(CellFinding {
                read_seq: self.index as u64,
                col: 0,
                reason: ReasonCode::EncodingInvalid,
            });
        }
        let row = SourceRow {
            read_seq: self.index as u64,
            phys: format!("observation {} of {}.xpt", self.index + 1, self.object.name),
            cells: cells.clone(),
        };
        self.index += 1;
        Ok(Some(row))
    }
}

impl SourceAdapter for MemorySource {
    fn profile(&self) -> SourceProfile {
        SourceProfile::GenericOdm
    }

    fn objects(&self) -> Result<Vec<SourceObject>> {
        Ok(self
            .objects
            .iter()
            .map(|object| SourceObject {
                name: object.name.to_string(),
                columns: object
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(ordinal, name)| SourceColumn {
                        ordinal: ordinal as u16,
                        name: name.to_string(),
                    })
                    .collect(),
                declared_rows: Some(object.rows.len() as u64),
            })
            .collect())
    }

    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>> {
        let found = self
            .objects
            .iter()
            .find(|candidate| candidate.name == object)
            .expect("the object exists");
        Ok(Box::new(MemoryStream {
            object: found,
            index: 0,
        }))
    }
}

fn text(value: &str) -> RawValue {
    RawValue::Text(value.to_string())
}

fn source() -> MemorySource {
    MemorySource {
        objects: vec![
            Object {
                name: "DM",
                columns: vec!["SUBJID", "BRTHDAT", "AGE"],
                rows: vec![
                    vec![text("S-0002"), text("03 OCT 2024"), text("19")],
                    vec![text("S-0001"), text("10 MAY 2005"), RawValue::Null],
                    vec![text("S-0003"), text("01 JAN 2000"), text("24")],
                ],
                undecodable: Vec::new(),
            },
            Object {
                name: "VS",
                columns: vec!["SUBJID", "SYSBP", "WEIGHT"],
                rows: vec![
                    vec![text("S-0001"), text("120"), text("70")],
                    vec![text("S-0001"), text("120"), text("70")], // exact duplicate
                    vec![
                        text("S-0002"),
                        RawValue::Bytes(b"Parac\xE9tamol".to_vec()),
                        text("80"),
                    ],
                ],
                undecodable: vec![2],
            },
        ],
    }
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-gate1-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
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

fn request(scratch: &Scratch, rows_per_block: u64, run_bytes: u64) -> ExtractRequest {
    ExtractRequest {
        project_id: "prj_test".to_string(),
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
        extracts_dir: scratch.path().join("extracts"),
        tmp_dir: scratch.path().join("tmp").join("job_1"),
        run_bytes,
        profile_mem_bytes: 1 << 20,
        max_bytes_per_block: 1 << 30,
    }
}

fn facts() -> SourceFacts {
    SourceFacts {
        connector: "xpt-v5".to_string(),
        connector_version: 1,
        ..SourceFacts::default()
    }
}

fn snapshot_cells(
    directory: &Path,
    manifest: &ExtractManifest,
    object: &str,
) -> Vec<Vec<RawValue>> {
    let object = manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == object)
        .unwrap();
    let mut rows = Vec::new();
    for block in &object.blocks {
        let bytes =
            crucible_pipeline::atrest::read_plain(&directory.join(&block.snapshot.path)).unwrap();
        let file = crucible_core::parquet::read(&bytes).unwrap();
        for position in 0..block.rows as usize {
            let mut cells = Vec::new();
            for column in &object.columns {
                let values = match &file.column(&column.letter).unwrap().values {
                    crucible_core::parquet::Values::ByteArray(values) => values,
                    other => panic!("unexpected {other:?}"),
                };
                cells
                    .push(crucible_pipeline::extract::run::decode_cell(&values[position]).unwrap());
            }
            rows.push(cells);
        }
    }
    rows
}

#[test]
fn test_2_two_extractions_are_byte_identical() {
    let first = Scratch::new("repro-1");
    let second = Scratch::new("repro-2");
    let a = extract(&source(), facts(), None, &request(&first, 2, 1 << 20)).unwrap();
    let b = extract(&source(), facts(), None, &request(&second, 2, 1 << 20)).unwrap();
    assert_eq!(a.extract_hash, b.extract_hash);
    let manifest_a = std::fs::read(a.directory.join("manifest.json")).unwrap();
    let manifest_b = std::fs::read(b.directory.join("manifest.json")).unwrap();
    assert_eq!(
        manifest_a, manifest_b,
        "the manifests must be byte-identical"
    );
    // Every file of the two extracts is byte-identical.
    for object in &a.manifest.objects {
        for block in &object.blocks {
            for path in [
                &block.snapshot.path,
                &block.cellindex.path,
                &block.preclass.path,
                &block.coverage.path,
            ] {
                // The plaintext of an encrypted artifact is byte-identical;
                // the age ciphertext of two writes is randomised (docs/14 §9.1).
                let left = crucible_pipeline::atrest::read_plain(&a.directory.join(path)).unwrap();
                let right = crucible_pipeline::atrest::read_plain(&b.directory.join(path)).unwrap();
                assert_eq!(left, right, "{path} must be byte-identical");
            }
        }
    }
}

#[test]
fn test_2_a_different_run_size_gives_the_same_content() {
    let first = Scratch::new("runs-1");
    let second = Scratch::new("runs-2");
    // A run size that forces several sorted runs in one extraction and a
    // single run in the other: the content must not change.
    let a = extract(&source(), facts(), None, &request(&first, 2, 1 << 20)).unwrap();
    let b = extract(&source(), facts(), None, &request(&second, 2, 1)).unwrap();
    assert_eq!(a.manifest.objects, b.manifest.objects);
    assert_eq!(a.manifest.merkle_root, b.manifest.merkle_root);
    assert_eq!(a.extract_hash, b.extract_hash);
}

#[test]
fn test_5_column_totality_holds() {
    let scratch = Scratch::new("totality");
    let outcome = extract(&source(), facts(), None, &request(&scratch, 2, 1 << 20)).unwrap();
    let manifest = &outcome.manifest;
    assert!(manifest.totals.totality_verified);
    assert_eq!(manifest.totals.objects, 2);
    assert_eq!(manifest.totals.rows, 6);
    assert_eq!(manifest.totals.cells, 6 * 3);
    for object in &manifest.objects {
        assert_eq!(object.cells, object.rows * object.columns.len() as u64);
        let mut next = 0u64;
        for block in &object.blocks {
            assert_eq!(block.first_row, next);
            assert_eq!(block.cells, block.rows * object.columns.len() as u64);
            next += block.rows;
        }
        assert_eq!(next, object.rows);
    }
    // The cells of the snapshot are exactly the cells of the source.
    let rows = snapshot_cells(&outcome.directory, manifest, "DM");
    assert_eq!(rows.len(), 3);
    let mut subjects: Vec<String> = rows
        .iter()
        .map(|cells| match &cells[0] {
            RawValue::Text(text) => text.clone(),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    subjects.sort();
    assert_eq!(subjects, vec!["S-0001", "S-0002", "S-0003"]);
    // `verify_extract` re-checks every digest, the Merkle root and the
    // totality.
    verify_extract(&outcome.directory).unwrap();
}

#[test]
fn test_33_the_row_ordinal_is_stable_across_extractions() {
    let first = Scratch::new("stable-1");
    let second = Scratch::new("stable-2");
    let a = extract(&source(), facts(), None, &request(&first, 2, 1 << 20)).unwrap();
    let b = extract(&source(), facts(), None, &request(&second, 2, 1 << 20)).unwrap();
    let rows_a = snapshot_cells(&a.directory, &a.manifest, "DM");
    let rows_b = snapshot_cells(&b.directory, &b.manifest, "DM");
    assert_eq!(rows_a, rows_b);
    // The order is the canonical RAW bytes of the whole row: the subject
    // "S-0001" (with its null AGE) comes first, then S-0002, then S-0003.
    let order: Vec<String> = rows_a
        .iter()
        .map(|cells| match &cells[0] {
            RawValue::Text(text) => text.clone(),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(order, vec!["S-0001", "S-0002", "S-0003"]);
    assert_eq!(a.manifest.objects[0].order, "canonical_raw_bytes");
}

#[test]
fn test_37_the_digests_of_a_depend_on_the_raw_layer_only() {
    let scratch = Scratch::new("rulepack");
    let outcome = extract(&source(), facts(), None, &request(&scratch, 2, 1 << 20)).unwrap();
    let manifest = &outcome.manifest;
    let keys = DigestKeys::from_project_key(&TEST_KEY);
    let object = manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "DM")
        .unwrap();
    for block in &object.blocks {
        let bytes =
            crucible_pipeline::atrest::read_plain(&outcome.directory.join(&block.snapshot.path))
                .unwrap();
        let file = crucible_core::parquet::read(&bytes).unwrap();
        for column in &object.columns {
            let values = match &file.column(&column.letter).unwrap().values {
                crucible_core::parquet::Values::ByteArray(values) => values,
                other => panic!("unexpected {other:?}"),
            };
            let digests: Vec<Hash> = values
                .iter()
                .map(|cell| keys.cell_digest_raw(cell))
                .collect();
            let expected = keys.col_block_digest(Layer::Raw, &digests).to_b3();
            assert_eq!(
                block.col_digests.get(&column.letter),
                Some(&expected),
                "the column digest of {} must be the RAW digest",
                column.letter
            );
            // The INTERP layer of the same bytes is a different digest: the two
            // domains never collide (docs/02 §A.6).
            let interp = keys.col_block_digest(Layer::Interp, &digests).to_b3();
            assert_ne!(interp, expected);
        }
    }
}

#[test]
fn test_39_exact_duplicates_are_stable_and_reported() {
    let scratch = Scratch::new("duplicates");
    let outcome = extract(&source(), facts(), None, &request(&scratch, 2, 1 << 20)).unwrap();
    let manifest = &outcome.manifest;
    let vs = manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "VS")
        .unwrap();
    assert_eq!(vs.duplicate_groups, 1);
    assert_eq!(vs.duplicate_rows, 1);
    assert_eq!(vs.duplicates.len(), 1);
    assert_eq!(vs.duplicates[0].rows, 2);
    assert_eq!(vs.duplicates[0].first_row, 0);
    assert_eq!(vs.duplicates[0].first_read_seq, 0);
    assert_eq!(manifest.totals.duplicate_groups, 1);
    assert_eq!(manifest.totals.duplicate_rows, 1);
    // The finding of the adapter reaches the manifest: one cell that did not
    // decode with the declared encoding.
    assert_eq!(vs.encoding_invalid, 1);
    assert_eq!(manifest.totals.encoding_invalid, 1);
    // The two duplicate rows are adjacent and identical.
    let rows = snapshot_cells(&outcome.directory, manifest, "VS");
    assert_eq!(rows[0], rows[1]);
    assert_ne!(rows[0], rows[2]);
}

#[test]
fn a_declared_key_orders_the_extract_when_it_is_unique() {
    let scratch = Scratch::new("declared-key");
    let mut declaration = SourceDecl::default();
    let mut key = BTreeMap::new();
    key.insert("DM".to_string(), vec!["SUBJID".to_string()]);
    declaration.sort_key = Some(key);
    let mut request = request(&scratch, 2, 1 << 20);
    request.declaration = declaration;
    let outcome = extract(&source(), facts(), None, &request).unwrap();
    let dm = outcome
        .manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "DM")
        .unwrap();
    assert_eq!(dm.order, "declared_key");
    assert_eq!(dm.declared_key_unique, Some(true));
    let rows = snapshot_cells(&outcome.directory, &outcome.manifest, "DM");
    let order: Vec<String> = rows
        .iter()
        .map(|cells| match &cells[0] {
            RawValue::Text(text) => text.clone(),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(order, vec!["S-0001", "S-0002", "S-0003"]);
    // VS has no declared key and keeps the canonical order.
    let vs = outcome
        .manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "VS")
        .unwrap();
    assert_eq!(vs.order, "canonical_raw_bytes");
    assert_eq!(vs.declared_key_unique, None);
}

#[test]
fn a_declared_key_that_is_not_unique_falls_back_to_the_row_bytes() {
    let scratch = Scratch::new("nonunique-key");
    let mut declaration = SourceDecl::default();
    let mut key = BTreeMap::new();
    key.insert("VS".to_string(), vec!["SUBJID".to_string()]);
    declaration.sort_key = Some(key);
    let mut request = request(&scratch, 2, 1 << 20);
    request.declaration = declaration;
    let outcome = extract(&source(), facts(), None, &request).unwrap();
    let vs = outcome
        .manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "VS")
        .unwrap();
    assert_eq!(vs.declared_key_unique, Some(false));
    assert_eq!(vs.order, "canonical_raw_bytes");
    // The fallback order is the canonical RAW bytes of the whole row.
    let rows = snapshot_cells(&outcome.directory, &outcome.manifest, "VS");
    let mut previous: Option<Vec<u8>> = None;
    for row in &rows {
        let mut bytes = Vec::new();
        for cell in row {
            bytes.extend_from_slice(&raw_encode(cell));
        }
        if let Some(before) = &previous {
            assert!(before <= &bytes, "the rows must be in canonical order");
        }
        previous = Some(bytes);
    }
}

#[test]
fn the_profile_tables_are_written_and_the_keymaps_exist() {
    let scratch = Scratch::new("profile");
    let outcome = extract(&source(), facts(), None, &request(&scratch, 2, 1 << 20)).unwrap();
    let manifest = &outcome.manifest;
    for object in &manifest.objects {
        assert!(!object.distinct.is_empty());
        assert!(!object.shapes.is_empty());
        assert!(!object.tokens.is_empty());
        assert!(!object.forms.is_empty());
        for (name, keymap) in &object.keymaps {
            let bytes =
                crucible_pipeline::atrest::read_plain(&outcome.directory.join(&keymap.path))
                    .unwrap();
            let file = crucible_core::parquet::read(&bytes).unwrap();
            assert_eq!(file.num_rows, object.rows as usize, "{name}");
            // Sorted by key_hash, with no key text (docs/02 §B.8).
            let hashes = match &file.column("key_hash").unwrap().values {
                crucible_core::parquet::Values::ByteArray(values) => values.clone(),
                other => panic!("unexpected {other:?}"),
            };
            assert!(hashes.windows(2).all(|pair| pair[0] <= pair[1]));
            assert!(file.column("key_text").is_none());
        }
    }
    // DM: SUBJID and BRTHDAT are unique and comparable, so both are candidate
    // keys; AGE holds a null, which has no comparison form, so it is not.
    let dm = manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "DM")
        .unwrap();
    let names: Vec<&String> = dm.keymaps.keys().collect();
    assert_eq!(names, vec!["A", "B"]);
    // VS: SUBJID has an exact duplicate, WEIGHT repeats, and the middle column
    // holds bytes with no comparison form: no candidate key at all.
    let vs = manifest
        .objects
        .iter()
        .find(|candidate| candidate.name == "VS")
        .unwrap();
    assert!(vs.keymaps.is_empty(), "{:?}", vs.keymaps.keys());
    // The exact table of distinct values of DM holds three columns × three
    // distinct values.
    let bytes =
        crucible_pipeline::atrest::read_plain(&outcome.directory.join(&dm.distinct[0].path))
            .unwrap();
    let file = crucible_core::parquet::read(&bytes).unwrap();
    assert_eq!(file.num_rows, 9, "A: 3, B: 3, C: 3 (19, 24 and the null)");
}

#[test]
fn the_manifest_is_the_sealed_artifact_of_the_extract() {
    let scratch = Scratch::new("manifest");
    let outcome = extract(&source(), facts(), None, &request(&scratch, 2, 1 << 20)).unwrap();
    let manifest = read_manifest(&outcome.directory).unwrap();
    assert_eq!(manifest.schema, "crucible.extract_manifest.v1");
    assert_eq!(manifest.layout, "crucible.parquet_layout.v1");
    assert!(!manifest.unencrypted);
    assert_eq!(manifest.rows_per_block, 2);
    assert_eq!(manifest.extract_hash, outcome.extract_hash.to_b3());
    assert_eq!(manifest.merkle_root, outcome.manifest.merkle_root);
    assert_eq!(manifest.totals.coverage_codes.get("0"), Some(&18));
    // The directory is named by the extract hash (docs/20 §8), in the
    // hexadecimal form a Windows path can hold.
    assert_eq!(
        outcome.directory.file_name().unwrap().to_string_lossy(),
        outcome.extract_hash.to_hex()
    );
    // `tmp\<job_id>\` is gone: GATE 1 leaves nothing behind.
    assert!(!scratch.path().join("tmp").join("job_1").exists());
}

#[test]
fn a_failure_keeps_no_extract_and_no_temporary_files() {
    struct Failing;

    struct FailingStream;

    impl RowStream for FailingStream {
        fn next_row(&mut self, _findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
            Err(crucible_core::error::CrucibleError::new(
                crucible_core::error::ErrorCode::Io,
            ))
        }
    }

    impl SourceAdapter for Failing {
        fn profile(&self) -> SourceProfile {
            SourceProfile::GenericOdm
        }

        fn objects(&self) -> Result<Vec<SourceObject>> {
            Ok(vec![SourceObject {
                name: "DM".to_string(),
                columns: vec![SourceColumn {
                    ordinal: 0,
                    name: "A".to_string(),
                }],
                declared_rows: None,
            }])
        }

        fn open(&self, _object: &str) -> Result<Box<dyn RowStream + '_>> {
            Ok(Box::new(FailingStream))
        }
    }

    let scratch = Scratch::new("failure");
    let err = extract(&Failing, facts(), None, &request(&scratch, 2, 1 << 20)).unwrap_err();
    assert!(err.is_failure());
    // No extract was published and `tmp\<job_id>\` was deleted.
    let published: Vec<_> = std::fs::read_dir(scratch.path().join("extracts"))
        .map(|entries| entries.flatten().collect())
        .unwrap_or_default();
    assert!(published.is_empty(), "no extract may be kept");
    assert!(!scratch.path().join("tmp").join("job_1").exists());
}
