//! The source type → RAW type vectors (docs/02 §A.3.1 rule 4c).
//!
//! > *"The source type → RAW type mapping is a fixed table per connector,
//! > versioned and with vectors (`tests/vectors/source_types.jsonl`). Two
//! > connector versions with different tables produce different `extract_hash`
//! > values."*
//!
//! Every line of the vector file is one (connector, source type, input) that
//! must produce exactly the RAW type, the `raw_kind` and the `raw_encode`
//! bytes it pins. The test also checks that every pair the table declares has
//! at least one vector, so the table and the vectors cannot drift apart.
//!
//! The name of the test contains `vector` so that `cargo xtask ci`'s vectors
//! step runs it (docs/15 §2.2 step 4).

use crucible_core::b64::hex_lower;
use crucible_core::canonical::raw_encode;
use crucible_core::encoding::Encoding;
use crucible_pipeline::source::mapping::{
    declares, decode, Connector, SourceType, SourceValue, MAPPINGS,
};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn vectors_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("vectors")
        .join("source_types.jsonl")
}

fn read_vectors() -> Vec<Json> {
    let path = vectors_path();
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("a vector line must be JSON"))
        .collect()
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2), "an even number of hex digits");
    (0..hex.len() / 2)
        .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn source_type_vectors_are_reproduced_byte_for_byte() {
    let vectors = read_vectors();
    assert!(!vectors.is_empty(), "the vector file must not be empty");
    for (index, vector) in vectors.iter().enumerate() {
        let connector = Connector::parse(vector["connector"].as_str().expect("connector"))
            .unwrap_or_else(|_| panic!("vector {index}: unknown connector"));
        let version = vector["version"].as_u64().expect("version");
        assert_eq!(
            version,
            u64::from(connector.version()),
            "vector {index}: the vector pins another version of the table"
        );
        let source = SourceType::parse(vector["source_type"].as_str().expect("source_type"))
            .unwrap_or_else(|| panic!("vector {index}: unknown source type"));
        assert!(
            declares(connector, source),
            "vector {index}: the table does not declare this pair"
        );
        let encoding = Encoding::parse(vector["encoding"].as_str().expect("encoding"))
            .unwrap_or_else(|_| panic!("vector {index}: unknown encoding"));
        let input = &vector["input"];
        let bytes;
        let value = match input["kind"].as_str().expect("input kind") {
            "bytes" => {
                bytes = hex_bytes(input["hex"].as_str().expect("hex"));
                SourceValue::Bytes(&bytes)
            }
            "i64" => SourceValue::I64(input["v"].as_i64().expect("v")),
            "f64" => SourceValue::F64(input["v"].as_f64().expect("v")),
            "missing" => SourceValue::Missing,
            "special_missing" => {
                let letter = input["letter"].as_str().expect("letter");
                SourceValue::SpecialMissing(letter.as_bytes()[0])
            }
            "null" => SourceValue::Null,
            "bool" => SourceValue::Bool(input["v"].as_bool().expect("v")),
            "decimal" => SourceValue::Decimal {
                scale: u8::try_from(input["scale"].as_u64().expect("scale")).expect("scale 0-38"),
                value: input["v"]
                    .as_str()
                    .expect("an i128 travels as text")
                    .parse::<i128>()
                    .expect("an i128"),
            },
            "bigdec" => SourceValue::BigDecimal(input["text"].as_str().expect("text")),
            "invalid_wide" => {
                bytes = hex_bytes(input["hex"].as_str().expect("hex"));
                SourceValue::InvalidWide(&bytes)
            }
            "error" => {
                bytes = hex_bytes(input["hex"].as_str().expect("hex"));
                SourceValue::Error {
                    code: u16::try_from(input["code"].as_u64().expect("code")).expect("code u16"),
                    bytes: &bytes,
                }
            }
            other => panic!("vector {index}: unknown input kind {other}"),
        };
        let decoded = decode(connector, source, value, encoding)
            .unwrap_or_else(|err| panic!("vector {index}: {err}"));
        assert_eq!(
            decoded.value.type_name(),
            vector["raw_type"].as_str().expect("raw_type"),
            "vector {index}: the RAW type differs"
        );
        assert_eq!(
            crucible_pipeline::source::mapping::kind_of(&decoded.value).as_str(),
            vector["raw_kind"].as_str().expect("raw_kind"),
            "vector {index}: the raw_kind differs"
        );
        assert_eq!(
            hex_lower(&raw_encode(&decoded.value)),
            vector["raw_encode"].as_str().expect("raw_encode"),
            "vector {index}: the canonical bytes differ"
        );
    }
}

#[test]
fn every_pair_of_the_table_has_a_vector() {
    let vectors = read_vectors();
    let mut covered: BTreeSet<(String, String)> = BTreeSet::new();
    for vector in &vectors {
        covered.insert((
            vector["connector"].as_str().expect("connector").to_string(),
            vector["source_type"]
                .as_str()
                .expect("source_type")
                .to_string(),
        ));
    }
    for entry in MAPPINGS {
        let key = (
            entry.connector.as_str().to_string(),
            entry.source.as_str().to_string(),
        );
        assert!(
            covered.contains(&key),
            "the table declares {} / {} and no vector covers it",
            key.0,
            key.1
        );
    }
}

#[test]
fn a_vector_of_another_connector_version_is_refused() {
    // The version is part of the table: a vector that pins another version
    // must not pass silently (docs/02 §A.3.1 rule 4c).
    let vectors = read_vectors();
    for vector in &vectors {
        let connector = Connector::parse(vector["connector"].as_str().expect("connector")).unwrap();
        assert_eq!(
            vector["version"].as_u64().expect("version"),
            u64::from(connector.version())
        );
    }
}
