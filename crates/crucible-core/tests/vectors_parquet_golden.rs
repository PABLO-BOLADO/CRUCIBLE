//! Test 61 — the Parquet golden file (docs/15 §4.2).
//!
//! > **Parquet golden file:** a reference file of
//! > `crucible.parquet_layout.v1` is read with version N and N−1; content
//! > digests match even if `file.b3` changes.
//!
//! The vector `tests/vectors/parquet_golden.jsonl` pins the bytes of a
//! reference file and the digests of its content. This test checks that
//!
//! * the writer reproduces the reference bytes exactly;
//! * the reader reads them back with the same columns, rows and values;
//! * the **content** digests (per column, over the canonical bytes) are the
//!   pinned ones — they are what the auditors and `verifier-py` compare, and
//!   they do not depend on the file's own bytes (docs/20 §10.3);
//! * a file whose bytes differ but whose content is the same has the same
//!   content digests and a different `file.plain_b3`.
//!
//! The reference file is stored in hexadecimal because the anti-data hook
//! refuses `*.parquet` in the repository (IMPLEMENTATION_NOTES.md D-48). The
//! "version N and N−1" half needs a previous release of the engine, which does
//! not exist yet; the reader refuses an unknown `crucible.layout` instead.

use crucible_core::canonical::{raw_encode, RawValue};
use crucible_core::hash::{DigestKeys, Hash, Layer, TEST_KEY};
use crucible_core::parquet::{read, write, Column, ColumnType, Values, WriteOptions};
use serde_json::Value as Json;
use std::path::{Path, PathBuf};

fn vectors_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("vectors")
        .join("parquet_golden.jsonl")
}

fn golden() -> Json {
    let text = std::fs::read_to_string(vectors_path())
        .unwrap_or_else(|_| panic!("{} must exist", vectors_path().display()));
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .expect("the golden vector has one line");
    serde_json::from_str(line).expect("the golden vector is JSON")
}

fn unhex(hex: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2));
    (0..hex.len() / 2)
        .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex"))
        .collect()
}

fn reference_columns() -> Vec<Column> {
    vec![
        Column {
            name: "__row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(vec![0, 1, 2]),
        },
        Column {
            name: "__read_seq".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(vec![0, 1, 2]),
        },
        Column {
            name: "__phys".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(vec![
                b"observation 1 of DM.xpt".to_vec(),
                b"observation 2 of DM.xpt".to_vec(),
                b"observation 3 of DM.xpt".to_vec(),
            ]),
        },
        Column {
            name: "A".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(vec![
                vec![0x11, 0, 0, 0, 2, b'S', b'1'],
                vec![0x10],
                vec![0x11, 0, 0, 0, 0],
            ]),
        },
        Column {
            name: "B".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(vec![
                vec![0x12, 0, 0, 0, 0, 0, 0, 0, 7],
                vec![0x12, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
                vec![0x14, 0x40, 0x09, 0x21, 0xFB, 0x54, 0x44, 0x2D, 0x18],
            ]),
        },
        Column {
            name: "C".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(vec![0, -1, 2_147_483_647]),
        },
    ]
}

fn options() -> WriteOptions {
    WriteOptions {
        rows_per_group: 2,
        ..WriteOptions::default()
    }
}

/// The canonical bytes of a column's cells, as the content digest is computed.
fn canonical_cells(column: &Column) -> Vec<Vec<u8>> {
    match &column.values {
        Values::Int64(values) => values
            .iter()
            .map(|value| raw_encode(&RawValue::Int(*value)))
            .collect(),
        Values::Int32(values) => values
            .iter()
            .map(|value| raw_encode(&RawValue::Int(i64::from(*value))))
            .collect(),
        Values::ByteArray(values) => values.clone(),
    }
}

#[test]
fn the_writer_reproduces_the_golden_vector_bytes() {
    let vector = golden();
    let bytes = write(&reference_columns(), &options()).expect("the reference file is written");
    assert_eq!(
        crucible_core::b64::hex_lower(&bytes),
        vector["file_hex"].as_str().expect("file_hex"),
        "the writer must reproduce the golden bytes"
    );
    assert_eq!(
        Hash::of(&bytes).to_b3(),
        vector["file_plain_b3"].as_str().expect("file_plain_b3")
    );
}

#[test]
fn the_reader_reads_the_golden_vector_back() {
    let vector = golden();
    let bytes = unhex(vector["file_hex"].as_str().expect("file_hex"));
    let file = read(&bytes).expect("the golden file is readable");
    assert_eq!(file.num_rows, vector["rows"].as_u64().unwrap() as usize);
    let names: Vec<&str> = file
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let expected: Vec<&str> = vector["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert_eq!(names, expected);
    // The values are the ones the reference declares.
    let reference = reference_columns();
    for (read_column, written) in file.columns.iter().zip(reference.iter()) {
        assert_eq!(read_column.ty, written.ty);
        match (&read_column.values, &written.values) {
            (Values::Int64(a), Values::Int64(b)) => assert_eq!(a, b),
            (Values::Int32(a), Values::Int32(b)) => assert_eq!(a, b),
            (Values::ByteArray(a), Values::ByteArray(b)) => assert_eq!(a, b),
            (a, b) => panic!("the types differ: {a:?} vs {b:?}"),
        }
    }
}

#[test]
fn the_golden_vector_content_digests_are_the_pinned_ones() {
    let vector = golden();
    let keys = DigestKeys::from_project_key(&TEST_KEY);
    let reference = reference_columns();
    for pinned in vector["col_digests"].as_array().unwrap() {
        let name = pinned["column"].as_str().unwrap();
        let column = reference
            .iter()
            .find(|column| column.name == name)
            .unwrap_or_else(|| panic!("{name} is a column of the reference"));
        let digests: Vec<Hash> = canonical_cells(column)
            .iter()
            .map(|cell| keys.cell_digest_raw(cell))
            .collect();
        assert_eq!(
            keys.col_block_digest(Layer::Raw, &digests).to_b3(),
            pinned["col_block_digest"].as_str().unwrap(),
            "{name}"
        );
    }
}

#[test]
fn a_file_with_the_same_content_and_other_bytes_has_the_same_content_digests() {
    // docs/20 §10.3: the content level is normative, the file level is not.
    let keys = DigestKeys::from_project_key(&TEST_KEY);
    let reference = reference_columns();
    let mut other_options = options();
    other_options.rows_per_group = 3;
    let other = write(&reference, &other_options).expect("a second file is written");
    let golden = write(&reference, &options()).expect("the reference file is written");
    assert_ne!(other, golden, "the two files differ in their bytes");
    for column in &reference {
        let digests: Vec<Hash> = canonical_cells(column)
            .iter()
            .map(|cell| keys.cell_digest_raw(cell))
            .collect();
        let expected = keys.col_block_digest(Layer::Raw, &digests);
        // Recomputed from the *read* file, not from the writer's input.
        for bytes in [&other, &golden] {
            let file = read(bytes).unwrap();
            let read_column = file.column(&column.name).unwrap();
            let cells: Vec<Vec<u8>> = match &read_column.values {
                Values::Int64(values) => values
                    .iter()
                    .map(|value| raw_encode(&RawValue::Int(*value)))
                    .collect(),
                Values::Int32(values) => values
                    .iter()
                    .map(|value| raw_encode(&RawValue::Int(i64::from(*value))))
                    .collect(),
                Values::ByteArray(values) => values.clone(),
            };
            let digests: Vec<Hash> = cells
                .iter()
                .map(|cell| keys.cell_digest_raw(cell))
                .collect();
            assert_eq!(keys.col_block_digest(Layer::Raw, &digests), expected);
        }
    }
}

#[test]
fn a_file_of_another_layout_is_refused() {
    let mut bytes = write(&reference_columns(), &options()).unwrap();
    // The key-value metadata carries `crucible.layout`; the reader refuses a
    // layout it does not know.
    let needle = b"crucible.parquet_layout.v1";
    let position = bytes
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("the layout is in the footer");
    bytes[position..position + needle.len()].copy_from_slice(b"crucible.parquet_layout.v2");
    let err = read(&bytes).unwrap_err();
    assert!(
        err.address
            .as_deref()
            .is_some_and(|address| address.contains("layout")),
        "{err:?}"
    );
}
