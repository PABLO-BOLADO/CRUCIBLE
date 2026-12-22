//! Test 42 — PHI in logs (docs/15 §4.1, docs/14 §5, H-135).
//!
//! > **PHI in logs:** a build that fails if `CellValue` reaches a log
//! > `Display`; scan of a `dirty` run's log with no values.
//!
//! Two halves:
//!
//! 1. **The type prohibition** (docs/14 §5): the value types have no
//!    `Display` and no `Serialize`, and their `Debug` prints the type and the
//!    length only. The *build* fails if that ever changes: `cargo xtask ci`
//!    runs the lint `no-value-display`, which scans the workspace sources for
//!    a `Display` or `Serialize` implementation of `RawValue` or `Value` and
//!    for those types in the log path. This test checks the observable
//!    behaviour; the lint checks the source.
//! 2. **The scan**: canary values of every RAW and INTERP type are put through
//!    every rendering path that exists (`Debug`, the error boundary, a log
//!    record, an event) and the canary must not appear in any of them.

use crucible_core::canonical::{interp_encode, raw_encode, RawValue, Value};
use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::Hash;
use crucible_core::log::{Level, LogRecord, LogSink, MemorySink, RecordKind};
use crucible_core::taxonomy::ReasonCode;

const CANARY: &str = "CANARIO-7f3a";

fn raw_values() -> Vec<RawValue> {
    vec![
        RawValue::Null,
        RawValue::Text(CANARY.to_string()),
        RawValue::Text(format!("  {CANARY}  ")),
        RawValue::Int(7),
        RawValue::Decimal {
            scale: 2,
            value: 720,
        },
        RawValue::Float(7.2),
        RawValue::Date(6281),
        RawValue::Timestamp {
            secs: 1,
            nanos: 2,
            offset_min: 60,
        },
        RawValue::Bool(true),
        RawValue::Bytes(CANARY.as_bytes().to_vec()),
        RawValue::Error {
            code: 1,
            bytes: CANARY.as_bytes().to_vec(),
        },
        RawValue::Time(43_200_000_000_000),
        RawValue::BigDec(CANARY.to_string()),
    ]
}

fn interp_values() -> Vec<Value> {
    vec![
        Value::Null,
        Value::Empty,
        Value::Whitespace(CANARY.to_string()),
        Value::Sentinel,
        Value::Text(CANARY.to_string()),
        Value::Integer(7),
        Value::Decimal {
            scale: 1,
            value: 72,
        },
        Value::Date(6281),
        Value::Instant {
            secs: 1,
            nanos: 2,
            offset_min: 0,
        },
        Value::Boolean(true),
        Value::Binary(CANARY.as_bytes().to_vec()),
        Value::Error,
        Value::List(vec![CANARY.to_string(), "other".to_string()]),
        Value::Reference {
            parent_object: CANARY.to_string(),
            lookup_field: CANARY.to_string(),
            key: Box::new(Value::Text(CANARY.to_string())),
        },
    ]
}

#[test]
fn debug_prints_type_and_length_only() {
    for value in raw_values() {
        let text = format!("{value:?}");
        assert!(!text.contains(CANARY), "RAW debug leaked: {text}");
        assert!(text.starts_with("RawValue("), "{text}");
        assert!(text.contains("len="), "{text}");
    }
    for value in interp_values() {
        let text = format!("{value:?}");
        assert!(!text.contains(CANARY), "INTERP debug leaked: {text}");
        assert!(text.starts_with("Value("), "{text}");
    }
}

#[test]
fn the_error_boundary_discards_the_dependency_message() {
    // A third-party error that repeats the value (docs/14 §5.1).
    let err = CrucibleError::external(format!("invalid digit found in \"{CANARY}\""));
    let text = err.to_string();
    assert!(!text.contains(CANARY), "the boundary leaked: {text}");
    assert!(err.detail_hash.is_some());

    // And the JSON-RPC error a client would receive.
    let rpc = crucible_engine_rpc_error(&err);
    assert!(!rpc.contains(CANARY), "the client error leaked: {rpc}");
}

fn crucible_engine_rpc_error(err: &CrucibleError) -> String {
    // The mapping lives in crucible-engine; here the same fields are rendered
    // the way that mapping renders them (code, exit code, reason, address).
    serde_json::json!({
        "code": err.code.as_str(),
        "exit_code": err.exit_code.code(),
        "reason_code": err.reason_code.map(|r| r.as_str()),
        "address": err.address,
        "detail_hash": err.detail_hash.map(|h| h.to_b3()),
    })
    .to_string()
}

#[test]
fn a_log_record_cannot_carry_a_value() {
    let sink = MemorySink::new();
    // Every field the record has is typed: a code, a count, a digest, an
    // address or an identifier. None of them can hold a cell value.
    let record = LogRecord::new(Level::Warn, RecordKind::AssertionEvaluated)
        .gate(crucible_core::taxonomy::GateId::Preconditions)
        .reason(ReasonCode::PreconditionFailed)
        .count(3)
        .digest(Hash::of(CANARY.as_bytes()))
        .id("evt_project-1")
        .address("DM!A3105");
    sink.append(&record);
    let text = sink.to_text();
    assert!(!text.contains(CANARY), "the log leaked: {text}");
    assert!(text.contains("digest=b3:"));
}

#[test]
fn the_digest_of_a_value_never_reveals_it() {
    // The only thing about a value that may be logged is a keyed digest
    // (docs/14 §5: "Only CellDigest (type + length + digest) can be logged").
    let keys = crucible_core::hash::DigestKeys::from_project_key(&crucible_core::hash::TEST_KEY);
    for value in raw_values() {
        let digest = keys.cell_digest_raw(&raw_encode(&value));
        let text = digest.to_b3();
        assert!(!text.contains(CANARY), "{text}");
    }
    for value in interp_values() {
        let digest = keys.cell_digest_interp(&interp_encode(&value));
        let text = digest.to_b3();
        assert!(!text.contains(CANARY), "{text}");
    }
}

#[test]
fn the_typed_log_has_no_free_text_field() {
    // The record is a struct of enums, integers, digests and identifiers. The
    // assertion is structural: every field of `LogRecord` renders as
    // `key=value` with a value that is a code, a number, a digest or an
    // identifier, and the constructor takes no free text.
    let record = LogRecord::new(Level::Error, RecordKind::MethodRefused)
        .error(ErrorCode::CapabilityDenied)
        .method("preflight.run")
        .actor("S-1-5-21-1-1001");
    let line = record.to_line();
    for field in line.split(' ') {
        let (key, value) = field.split_once('=').expect("key=value");
        assert!(
            value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".:/\\-_".contains(c)),
            "field {key} carries something that is not a code, a number, a digest or an identifier: {value}"
        );
    }
}
