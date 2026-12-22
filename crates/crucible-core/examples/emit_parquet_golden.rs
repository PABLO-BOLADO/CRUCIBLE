//! Emits the Parquet golden vector of docs/15 §4.2 test 61.
//!
//! ```text
//! cargo run -p crucible-core --example emit_parquet_golden > tests/vectors/parquet_golden.jsonl
//! ```
//!
//! The line holds the bytes of a reference file of `crucible.parquet_layout.v1`
//! in hexadecimal, with the digests its content must have. The test
//! `vectors_parquet_golden` then checks that the writer reproduces those bytes
//! and that the reader reads them back with the same content.

use crucible_core::hash::{DigestKeys, Hash, Layer, TEST_KEY};
use crucible_core::parquet::{write, Column, ColumnType, Values, WriteOptions};

fn main() {
    let columns = vec![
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
    ];
    let options = WriteOptions {
        rows_per_group: 2,
        ..WriteOptions::default()
    };
    let bytes = write(&columns, &options).expect("the reference file is written");
    let keys = DigestKeys::from_project_key(&TEST_KEY);
    let mut col_digests = Vec::new();
    for column in &columns {
        let cells: Vec<Vec<u8>> = match &column.values {
            Values::Int64(values) => values
                .iter()
                .map(|value| {
                    let mut out = vec![0x12u8];
                    out.extend_from_slice(&value.to_be_bytes());
                    out
                })
                .collect(),
            Values::Int32(values) => values
                .iter()
                .map(|value| {
                    let mut out = vec![0x12u8];
                    out.extend_from_slice(&i64::from(*value).to_be_bytes());
                    out
                })
                .collect(),
            Values::ByteArray(values) => values.clone(),
        };
        let digests: Vec<Hash> = cells
            .iter()
            .map(|cell| keys.cell_digest_raw(cell))
            .collect();
        col_digests.push(serde_json::json!({
            "column": column.name,
            "col_block_digest": keys.col_block_digest(Layer::Raw, &digests).to_b3(),
        }));
    }
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let line = serde_json::json!({
        "layout": crucible_core::parquet::LAYOUT,
        "created_by": options.created_by,
        "rows": 3,
        "columns": columns.iter().map(|column| column.name.clone()).collect::<Vec<_>>(),
        "file_hex": hex,
        "file_plain_b3": Hash::of(&bytes).to_b3(),
        "col_digests": col_digests,
    });
    println!(
        "{}",
        serde_json::to_string(&line).expect("the vector serialises")
    );
}
