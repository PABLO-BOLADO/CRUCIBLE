//! Writes `tests/vectors/source_types.jsonl`: the vectors of the source type
//! → RAW type table (docs/02 §A.3.1 rule 4c).
//!
//! > *"The source type → RAW type mapping is a fixed table per connector,
//! > versioned and with vectors (`tests/vectors/source_types.jsonl`). Two
//! > connector versions with different tables produce different `extract_hash`
//! > values."*
//!
//! ```text
//! cargo run -p crucible-pipeline --example emit_source_type_vectors > tests/vectors/source_types.jsonl
//! ```
//!
//! The inputs are fixed and every pair the table declares must appear at least
//! once: the generator fails instead of writing a file that leaves a pair of
//! the table unpinned.

use crucible_core::b64::hex_lower;
use crucible_core::canonical::{raw_encode, raw_kind};
use crucible_core::encoding::Encoding;
use crucible_pipeline::source::mapping::{decode, Connector, SourceType, SourceValue, MAPPINGS};
use std::collections::BTreeSet;

/// One input of a vector.
enum Input {
    Bytes(Vec<u8>),
    I64(i64),
    F64(f64),
    Missing,
    SpecialMissing(u8),
    Null,
    Bool(bool),
    Decimal { scale: u8, value: i128 },
    BigDecimal(String),
    InvalidWide(Vec<u8>),
    Error { code: u16, bytes: Vec<u8> },
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn inputs() -> Vec<(Connector, SourceType, Input, Encoding)> {
    use Connector::{CsvRfc4180, Excel, Odbc, Odm132, Parquet, Sqlite, XptV5};
    use Encoding::{Utf8, Windows1252};
    use SourceType::*;
    vec![
        // XPT v5.
        (
            XptV5,
            XptNumeric,
            Input::Bytes(hex_vec("4110000000000000")),
            Utf8,
        ),
        (
            XptV5,
            XptNumeric,
            Input::Bytes(hex_vec("c110000000000000")),
            Utf8,
        ),
        (
            XptV5,
            XptNumeric,
            Input::Bytes(hex_vec("2e00000000000000")),
            Utf8,
        ),
        (
            XptV5,
            XptNumeric,
            Input::Bytes(hex_vec("4100000000000000")),
            Utf8,
        ),
        (XptV5, XptNumeric, Input::Missing, Utf8),
        (XptV5, XptNumeric, Input::SpecialMissing(b'Z'), Utf8),
        (XptV5, XptCharacter, Input::Bytes(hex_vec("4142")), Utf8),
        (
            XptV5,
            XptCharacter,
            Input::Bytes(hex_vec("4142202020")),
            Utf8,
        ),
        (XptV5, XptCharacter, Input::Bytes(hex_vec("20202020")), Utf8),
        (
            XptV5,
            XptCharacter,
            Input::Bytes(hex_vec("5061726163e974616d6f6c")),
            Utf8,
        ),
        (
            XptV5,
            XptCharacter,
            Input::Bytes(hex_vec("5061726163e974616d6f6c")),
            Windows1252,
        ),
        // CSV.
        (CsvRfc4180, CsvField, Input::Bytes(hex_vec("4142")), Utf8),
        (CsvRfc4180, CsvField, Input::Bytes(Vec::new()), Utf8),
        (CsvRfc4180, CsvField, Input::Bytes(hex_vec("20")), Utf8),
        // SQLite.
        (Sqlite, SqlNull, Input::Null, Utf8),
        (Sqlite, SqlInteger, Input::I64(42), Utf8),
        (Sqlite, SqlReal, Input::F64(7.2), Utf8),
        (Sqlite, SqlText, Input::Bytes(hex_vec("4142")), Utf8),
        (Sqlite, SqlBlob, Input::Bytes(hex_vec("000102")), Utf8),
        // Parquet.
        (Parquet, ParquetInt64, Input::I64(-1), Utf8),
        (Parquet, ParquetInt32, Input::I64(2_147_483_647), Utf8),
        (
            Parquet,
            ParquetByteArray,
            Input::Bytes(hex_vec("00ff")),
            Utf8,
        ),
        // ODM.
        (Odm132, OdmItemValue, Input::Bytes(hex_vec("3132")), Utf8),
        (Odm132, OdmItemIsNull, Input::Null, Utf8),
        (Odm132, OdmItemAbsent, Input::Null, Utf8),
        // Excel.
        (Excel, ExcelNumber, Input::F64(44197.0), Utf8),
        (Excel, ExcelNumber, Input::F64(0.5), Utf8),
        (Excel, ExcelText, Input::Bytes(hex_vec("4142")), Utf8),
        (Excel, ExcelText, Input::Bytes(Vec::new()), Utf8),
        (Excel, ExcelEmpty, Input::Null, Utf8),
        (Excel, ExcelBool, Input::Bool(true), Utf8),
        (Excel, ExcelBool, Input::Bool(false), Utf8),
        (
            Excel,
            ExcelError,
            Input::Error {
                code: 65_535,
                bytes: b"#N/A".to_vec(),
            },
            Utf8,
        ),
        (
            Excel,
            ExcelIsoDateTime,
            Input::Bytes(b"2024-01-31".to_vec()),
            Utf8,
        ),
        // ODBC.
        (Odbc, OdbcNull, Input::Null, Utf8),
        (Odbc, OdbcInteger, Input::I64(42), Utf8),
        (Odbc, OdbcInteger, Input::I64(i64::MIN), Utf8),
        (
            Odbc,
            OdbcBigInteger,
            Input::Decimal {
                scale: 0,
                value: "123456789012345678901234567890".parse().expect("i128"),
            },
            Utf8,
        ),
        (Odbc, OdbcFloat, Input::F64(7.2), Utf8),
        (
            Odbc,
            OdbcDecimal,
            Input::Decimal {
                scale: 2,
                value: 1234,
            },
            Utf8,
        ),
        (
            Odbc,
            OdbcDecimal,
            Input::Decimal {
                scale: 0,
                value: -5,
            },
            Utf8,
        ),
        (
            Odbc,
            OdbcBigDecimal,
            Input::BigDecimal("1234567890123456789012345678901234567890.12".to_string()),
            Utf8,
        ),
        (Odbc, OdbcText, Input::Bytes(hex_vec("4142")), Utf8),
        (
            Odbc,
            OdbcText,
            Input::Bytes(hex_vec("5061726163e974616d6f6c")),
            Utf8,
        ),
        (
            Odbc,
            OdbcText,
            Input::Bytes(hex_vec("5061726163e974616d6f6c")),
            Windows1252,
        ),
        (Odbc, OdbcWideText, Input::Bytes(hex_vec("4142")), Utf8),
        // A wide column is delivered as UTF-8 whatever the declaration says.
        (
            Odbc,
            OdbcWideText,
            Input::Bytes(hex_vec("c3a9")),
            Windows1252,
        ),
        // An unpaired surrogate keeps its code units, as little-endian bytes.
        (
            Odbc,
            OdbcWideText,
            Input::InvalidWide(hex_vec("00d8")),
            Utf8,
        ),
        (Odbc, OdbcBinary, Input::Bytes(hex_vec("000102")), Utf8),
        (Odbc, OdbcBit, Input::Bool(true), Utf8),
        (
            Odbc,
            OdbcDateTime,
            Input::Bytes(b"2024-01-31".to_vec()),
            Utf8,
        ),
    ]
}

fn hex_vec(hex: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2), "an even number of hex digits");
    (0..hex.len() / 2)
        .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex"))
        .collect()
}

fn main() {
    let entries = inputs();
    let mut covered: BTreeSet<(&'static str, &'static str)> = BTreeSet::new();
    let mut lines: Vec<String> = Vec::new();
    for (connector, source, input, encoding) in &entries {
        covered.insert((connector.as_str(), source.as_str()));
        let (input_json, value) = match input {
            Input::Bytes(bytes) => (
                serde_json::json!({ "kind": "bytes", "hex": hex(bytes) }),
                SourceValue::Bytes(bytes),
            ),
            Input::I64(v) => (
                serde_json::json!({ "kind": "i64", "v": v }),
                SourceValue::I64(*v),
            ),
            Input::F64(v) => (
                serde_json::json!({ "kind": "f64", "v": v }),
                SourceValue::F64(*v),
            ),
            Input::Missing => (
                serde_json::json!({ "kind": "missing" }),
                SourceValue::Missing,
            ),
            Input::SpecialMissing(letter) => (
                serde_json::json!({ "kind": "special_missing", "letter": (*letter as char).to_string() }),
                SourceValue::SpecialMissing(*letter),
            ),
            Input::Null => (serde_json::json!({ "kind": "null" }), SourceValue::Null),
            Input::Bool(v) => (
                serde_json::json!({ "kind": "bool", "v": v }),
                SourceValue::Bool(*v),
            ),
            Input::Decimal { scale, value } => (
                serde_json::json!({ "kind": "decimal", "scale": scale, "v": value.to_string() }),
                SourceValue::Decimal {
                    scale: *scale,
                    value: *value,
                },
            ),
            Input::BigDecimal(text) => (
                serde_json::json!({ "kind": "bigdec", "text": text }),
                SourceValue::BigDecimal(text),
            ),
            Input::InvalidWide(bytes) => (
                serde_json::json!({ "kind": "invalid_wide", "hex": hex(bytes) }),
                SourceValue::InvalidWide(bytes),
            ),
            Input::Error { code, bytes } => (
                serde_json::json!({ "kind": "error", "code": code, "hex": hex(bytes) }),
                SourceValue::Error { code: *code, bytes },
            ),
        };
        let decoded = decode(*connector, *source, value, *encoding)
            .unwrap_or_else(|err| panic!("{} / {}: {err}", connector.as_str(), source.as_str()));
        let line = serde_json::json!({
            "connector": connector.as_str(),
            "version": connector.version(),
            "source_type": source.as_str(),
            "input": input_json,
            "encoding": encoding.as_str(),
            "raw_type": decoded.value.type_name(),
            "raw_kind": raw_kind(&decoded.value).as_str(),
            "raw_encode": hex_lower(&raw_encode(&decoded.value)),
        });
        lines.push(line.to_string());
    }
    for entry in MAPPINGS {
        assert!(
            covered.contains(&(entry.connector.as_str(), entry.source.as_str())),
            "no vector pins {} / {}",
            entry.connector.as_str(),
            entry.source.as_str()
        );
    }
    println!("{}", lines.join("\n"));
}
