//! The operation vectors of docs/21 (docs/15 §2.4, Phase 3a).
//!
//! Every line of `tests/vectors/ops.jsonl` is one operation with its inputs and
//! the values and defects it must produce. The vectors run against the B_poor
//! rulepack (`testdata/B_poor/rulepack`), which is tracked in git, and every
//! operation of a vector must conform to `schemas/ops.v1.json`.
//!
//! The file names of these tests contain `vector`, so the `vectors` step of
//! `cargo xtask ci` runs them (docs/15 §2.2 step 4).

use crucible_core::canonical::{RawValue, Value};
use crucible_core::schema::Schema;
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::transform::ops::{
    apply, apply_first, explode_elements, Context, Op, Tables,
};
use crucible_pipeline::transform::rulepack::Rulepack;
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()))
}

fn vectors() -> Vec<Json> {
    read("tests/vectors/ops.jsonl")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("every line is JSON"))
        .collect()
}

fn rulepack() -> Rulepack {
    let directory = repo_root().join("testdata").join("B_poor").join("rulepack");
    Rulepack::load(&directory).expect("the B_poor rulepack loads")
}

/// The i128 of a JSON value, without going through `f64`: an exact decimal of
/// 38 digits does not fit a JSON number, so the vectors carry it as text
/// (IMPLEMENTATION_NOTES.md D-72).
fn i128_of(json: &Json) -> i128 {
    let text = match json {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    };
    text.parse::<i128>()
        .unwrap_or_else(|_| panic!("not an integer: {text}"))
}

/// Decodes one INTERP value of a vector.
fn decode(json: &Json) -> Value {
    let kind = json["kind"].as_str().expect("a value has a kind");
    match kind {
        "null" => Value::Null,
        "empty" => Value::Empty,
        "whitespace" => Value::Whitespace(json["v"].as_str().expect("v").to_string()),
        "sentinel" => Value::Sentinel,
        "text" => Value::Text(json["v"].as_str().expect("v").to_string()),
        "integer" => Value::Integer(json["v"].as_i64().expect("v")),
        "decimal" => Value::Decimal {
            scale: json["scale"].as_u64().expect("scale") as u8,
            value: i128_of(&json["value"]),
        },
        "date" => Value::Date(json["days"].as_i64().expect("days") as i32),
        "instant" => Value::Instant {
            secs: json["secs"].as_i64().expect("secs"),
            nanos: json["nanos"].as_u64().expect("nanos") as u32,
            offset_min: json["offset_min"].as_i64().expect("offset_min") as i16,
        },
        "boolean" => Value::Boolean(json["v"].as_bool().expect("v")),
        "error" => Value::Error,
        "list" => Value::List(
            json["v"]
                .as_array()
                .expect("v")
                .iter()
                .map(|item| item.as_str().expect("a text").to_string())
                .collect(),
        ),
        "reference" => Value::Reference {
            parent_object: json["parent_object"].as_str().expect("parent").to_string(),
            lookup_field: json["lookup_field"].as_str().expect("field").to_string(),
            key: Box::new(decode(&json["key"])),
        },
        other => panic!("unknown value kind {other}"),
    }
}

/// The tables a vector declares for `map_enum` and `resolve_ref`.
fn tables_of(json: Option<&Json>) -> Tables {
    let mut tables = Tables::default();
    let Some(json) = json else {
        return tables;
    };
    if let Some(enums) = json.get("enums").and_then(Json::as_object) {
        for (name, entries) in enums {
            let map: BTreeMap<String, String> = entries
                .as_object()
                .expect("an enum table")
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().expect("a text").to_string()))
                .collect();
            tables.enums.insert(name.clone(), map);
        }
    }
    if let Some(parents) = json.get("parents_in_b").and_then(Json::as_object) {
        for (object, keys) in parents {
            let set: BTreeSet<String> = keys
                .as_array()
                .expect("a list of keys")
                .iter()
                .map(|key| key.as_str().expect("a text").to_string())
                .collect();
            tables.parents_in_b.insert(object.clone(), set);
        }
    }
    if let Some(lookup) = json.get("v_lookup").and_then(Json::as_object) {
        for (key, entries) in lookup {
            let (object, field) = key.split_once('|').expect("`object|field`");
            let map: BTreeMap<String, u64> = entries
                .as_object()
                .expect("a lookup")
                .iter()
                .map(|(form, count)| (form.clone(), count.as_u64().expect("a count")))
                .collect();
            tables
                .v_lookup
                .insert((object.to_string(), field.to_string()), map);
        }
    }
    tables
}

/// The full text of a value, for a failure message. The vectors are synthetic
/// data committed with the tests, never a run's cells.
fn show(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_string(),
        Value::Empty => "EMPTY".to_string(),
        Value::Whitespace(text) => format!("WHITESPACE({text:?})"),
        Value::Sentinel => "SENTINEL".to_string(),
        Value::Text(text) => format!("TEXT({text:?})"),
        Value::Integer(v) => format!("INTEGER({v})"),
        Value::Decimal { scale, value } => format!("DECIMAL({value}e-{scale})"),
        Value::Date(days) => format!("DATE({days})"),
        Value::Instant {
            secs,
            nanos,
            offset_min,
        } => format!("INSTANT({secs}.{nanos:09}{offset_min:+})"),
        Value::Boolean(v) => format!("BOOLEAN({v})"),
        Value::Binary(bytes) => format!("BINARY({} bytes)", bytes.len()),
        Value::Error => "ERROR".to_string(),
        Value::List(items) => format!("LIST({items:?})"),
        Value::Reference {
            parent_object,
            lookup_field,
            key,
        } => format!("REFERENCE({parent_object}.{lookup_field} = {})", show(key)),
    }
}

#[test]
fn the_operation_vectors_of_docs_21_hold() {
    let schema = Schema::from_json(&read("schemas/ops.v1.json")).expect("ops.v1.json compiles");
    let rulepack = rulepack();
    let all = vectors();
    assert!(
        all.len() >= 100,
        "the vector file is truncated: {}",
        all.len()
    );
    let mut failures: Vec<String> = Vec::new();

    for vector in &all {
        let id = vector["id"].as_str().expect("an id");
        // The operation is one of the 17 and conforms to the schema.
        schema
            .validate(&vector["op"])
            .unwrap_or_else(|err| panic!("{id}: the operation does not conform: {err}"));
        let op: Op = serde_json::from_value(vector["op"].clone())
            .unwrap_or_else(|err| panic!("{id}: {err}"));
        let tables = tables_of(vector.get("tables"));
        let zone = vector
            .get("source_zone")
            .and_then(Json::as_str)
            .unwrap_or("UTC");
        // The site table of the vector (`zone = site`, H-258); a vector that
        // declares none leaves the table out, exactly like a run without one.
        let site_zones: Option<BTreeMap<String, String>> = vector
            .get("site_zones")
            .and_then(Json::as_object)
            .map(|map| {
                map.iter()
                    .map(|(site, zone)| {
                        (site.clone(), zone.as_str().unwrap_or_default().to_string())
                    })
                    .collect()
            });
        let context = Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: zone,
            site_zones: site_zones.as_ref(),
            row_site: vector.get("row_site").and_then(Json::as_str),
        };

        let inputs = vector["inputs"].as_array().expect("inputs");
        let expected: Vec<Value> = vector["expect"]
            .as_array()
            .expect("expect")
            .iter()
            .map(decode)
            .collect();
        let defects: Vec<ReasonCode> = vector
            .get("defects")
            .map(|list| {
                list.as_array()
                    .expect("defects")
                    .iter()
                    .map(|reason| {
                        ReasonCode::parse(reason.as_str().expect("a reason")).expect("a reason")
                    })
                    .collect()
            })
            .unwrap_or_default();

        let (values, reasons) = if op.name() == "explode" {
            let (elements, reason) = explode_elements(&op, &decode(&inputs[0]));
            (elements, reason.into_iter().collect::<Vec<ReasonCode>>())
        } else if inputs.len() == 1 && inputs[0]["kind"] == "float" {
            // A RAW_FLOAT has no initial value: the first operation sees the
            // exact binary64 (docs/21 §0.2).
            let raw = RawValue::Float(
                inputs[0]["v"]
                    .as_str()
                    .expect("v")
                    .parse::<f64>()
                    .expect("a binary64"),
            );
            let outcome = apply_first(&op, &raw, &context);
            (
                outcome.values,
                outcome
                    .defects
                    .iter()
                    .map(|defect| defect.reason)
                    .collect::<Vec<ReasonCode>>(),
            )
        } else {
            let values: Vec<Value> = inputs.iter().map(decode).collect();
            let outcome = apply(&op, &values, &context);
            (
                outcome.values,
                outcome
                    .defects
                    .iter()
                    .map(|defect| defect.reason)
                    .collect::<Vec<ReasonCode>>(),
            )
        };

        if values != expected {
            failures.push(format!(
                "{id}: values [{}] != [{}]",
                values.iter().map(show).collect::<Vec<_>>().join(", "),
                expected.iter().map(show).collect::<Vec<_>>().join(", ")
            ));
        }
        if reasons != defects {
            failures.push(format!("{id}: defects {reasons:?} != {defects:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} vectors failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_vector_id_of_the_ops_file_is_unique() {
    let mut seen = BTreeSet::new();
    for vector in vectors() {
        let id = vector["id"].as_str().expect("an id").to_string();
        assert!(seen.insert(id.clone()), "duplicated vector id {id}");
    }
}

#[test]
fn the_ops_vectors_cover_every_operation() {
    let names: BTreeSet<String> = vectors()
        .iter()
        .map(|vector| vector["op"]["op"].as_str().expect("an op").to_string())
        .collect();
    let expected: BTreeSet<String> = [
        "identity",
        "trim",
        "cast",
        "parse_date",
        "parse_timestamp",
        "normalize_case",
        "map_enum",
        "null_map",
        "regex_extract",
        "split",
        "concat",
        "normalize_unit",
        "to_json",
        "coalesce",
        "constant",
        "resolve_ref",
        "explode",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert_eq!(
        names, expected,
        "every operation of docs/04 §2.11 has vectors"
    );
}
