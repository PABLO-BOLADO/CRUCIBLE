//! Writes a sample file of `crucible.parquet_layout.v1` and the values it
//! holds, for the check against a real Parquet reader (`cargo xtask
//! parquet-pyarrow`).
//!
//! ```text
//! cargo run -p crucible-core --example write_parquet_sample -- <out.parquet>
//! ```
//!
//! It writes `<out.parquet>` and `<out.parquet>.expected.json`. The Python
//! checker reads the first with pyarrow and compares it with the second.

use crucible_core::parquet::{write, Column, ColumnType, Values, WriteOptions};
use serde_json::{json, Map, Value};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("the output path");
    let rows = 70_000usize; // more than one row group of 65,536

    let mut columns = vec![
        Column {
            name: "__row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64((0..rows as i64).collect()),
        },
        Column {
            name: "__read_seq".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64((0..rows as i64).map(|i| i * 3 - 7).collect()),
        },
        Column {
            name: "__phys".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                (0..rows)
                    .map(|i| format!("observation {} of vs.xpt", i + 1).into_bytes())
                    .collect(),
            ),
        },
        Column {
            name: "A".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                (0..rows)
                    .map(|i| match i % 5 {
                        0 => vec![0x10],
                        1 => vec![0x11, 0, 0, 0, 0],
                        2 => {
                            let mut v = vec![0x12];
                            v.extend_from_slice(&((i as i64) * 1_000_003).to_be_bytes());
                            v
                        }
                        3 => Vec::new(),
                        _ => vec![0x17, 1],
                    })
                    .collect(),
            ),
        },
        Column {
            name: "B".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32((0..rows as i32).map(|i| i - 35_000).collect()),
        },
        Column {
            name: "C".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                (0..rows)
                    .map(|i| {
                        // A value longer than the data page limit, once.
                        if i == 1 {
                            vec![0x5Au8; 3 * 1024 * 1024]
                        } else {
                            vec![(i % 251) as u8; i % 23]
                        }
                    })
                    .collect(),
            ),
        },
    ];

    // A second, small file with one row group and one page per column.
    let small = vec![
        Column {
            name: "__row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(vec![0, 1, 2]),
        },
        Column {
            name: "A".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(vec![vec![0x10], vec![], vec![0x18, 0, 0, 0, 1, 0xFF]]),
        },
    ];

    let options = WriteOptions::default();
    let bytes = write(&columns, &options).expect("the sample is written");
    std::fs::write(&path, &bytes).expect("the sample file is written");

    let small_path = format!("{path}.small");
    let small_bytes = write(&small, &options).expect("the small sample is written");
    std::fs::write(&small_path, &small_bytes).expect("the small sample file is written");

    // The expected values, as the checker will read them.
    let expected = |columns: &[Column]| -> Value {
        let mut map = Map::new();
        for column in columns {
            let values: Vec<Value> = match &column.values {
                Values::Int64(values) => values.iter().map(|v| json!(v)).collect(),
                Values::Int32(values) => values.iter().map(|v| json!(v)).collect(),
                Values::ByteArray(values) => values
                    .iter()
                    .map(|v| {
                        let hex: String = v.iter().map(|b| format!("{b:02x}")).collect();
                        json!(hex)
                    })
                    .collect(),
            };
            map.insert(column.name.clone(), Value::Array(values));
        }
        Value::Object(map)
    };

    let document = json!({
        "layout": crucible_core::parquet::LAYOUT,
        "created_by": options.created_by,
        "files": [
            { "path": path.clone(), "rows": rows, "columns": expected(&columns) },
            { "path": small_path, "rows": 3, "columns": expected(&small) },
        ],
    });
    let expected_path = format!("{path}.expected.json");
    std::fs::write(
        &expected_path,
        serde_json::to_vec(&document).expect("the expected document serialises"),
    )
    .expect("the expected document is written");

    // Keep the compiler honest about the two files.
    assert!(!bytes.is_empty());
    assert!(!small_bytes.is_empty());
    columns.clear();
    let _ = columns;
}
