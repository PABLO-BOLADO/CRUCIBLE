//! The operation vectors of `tests/vectors/ops.jsonl` that need **no rulepack**.
//!
//! `vectors_ops.rs` runs every vector against the B_poor rulepack, which lives
//! under `testdata/` and is regenerated (docs/25 section 6.1). This file runs
//! the vectors whose operation reads no rulepack rule, table or sentinel, so
//! that the semantics of docs/21 are checked even when `testdata` is absent.
//!
//! The skipped operations are `parse_date` and `parse_timestamp` (rules),
//! `null_map` (sentinel lists) and `normalize_unit` (unit conversions).
//! `map_enum` and `resolve_ref` declare their tables in the vector itself.

use crucible_core::canonical::{RawValue, Value};
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::transform::ops::{
    apply, apply_first, explode_elements, Context, Op, Tables,
};
use crucible_pipeline::transform::rulepack::Rulepack;
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const NEEDS_RULEPACK: [&str; 4] = [
    "parse_date",
    "parse_timestamp",
    "null_map",
    "normalize_unit",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn vectors() -> Vec<Json> {
    let path = repo_root().join("tests/vectors/ops.jsonl");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("every line is JSON"))
        .collect()
}

fn i128_of(json: &Json) -> i128 {
    let text = match json {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    };
    text.parse::<i128>()
        .unwrap_or_else(|_| panic!("not an integer: {text}"))
}

fn decode(json: &Json) -> Value {
    match json["kind"].as_str().expect("a value has a kind") {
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

#[test]
fn the_vectors_that_need_no_rulepack_hold() {
    let rulepack = Rulepack::default();
    let all = vectors();
    let mut checked = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for vector in &all {
        let id = vector["id"].as_str().expect("an id");
        let op: Op = serde_json::from_value(vector["op"].clone())
            .unwrap_or_else(|err| panic!("{id}: {err}"));
        if NEEDS_RULEPACK.contains(&op.name()) {
            continue;
        }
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

        checked += 1;
        if values != expected {
            failures.push(format!("{id}: values {values:?} != {expected:?}"));
        }
        if reasons != defects {
            failures.push(format!("{id}: defects {reasons:?} != {defects:?}"));
        }
    }

    assert!(
        checked >= 100,
        "the rulepack-free subset must stay large: {checked}"
    );
    assert!(
        failures.is_empty(),
        "{} vectors failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
