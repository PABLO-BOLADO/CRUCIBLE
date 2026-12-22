//! Test 59 — PHI canaries (docs/15 §4.2, H-135).
//!
//! > **PHI canaries:** canary values in the `dirty` dataset; after forcing
//! > third-party errors, `Debug` and a *panic*, no canary appears in logs,
//! > events, error messages or dumps.
//!
//! Phase 0 has no dataset, so the canary is seeded in a value of **every**
//! RAW and INTERP type and pushed through every path that can render it: the
//! `Debug` of the value, the conversion of a dependency error at the boundary,
//! the JSON-RPC error a client receives, a typed log record, a panic, and an
//! audit event. Every one of them must be free of the canary.

use crucible_core::canonical::{RawValue, Value};
use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::Hash;
use crucible_core::log::{Level, LogRecord, LogSink, MemorySink, RecordKind};
use crucible_core::taxonomy::ReasonCode;
use crucible_engine::panic;
use crucible_engine::rpc::{Request, RpcError};
use std::sync::Arc;

const CANARY: &str = "CANARIO-7f3a";

fn assert_clean(text: &str, where_: &str) {
    assert!(
        !text.contains(CANARY),
        "the canary leaked through {where_}: {text}"
    );
}

#[test]
fn debug_of_every_value_type_is_clean() {
    let raw = [
        RawValue::Text(CANARY.into()),
        RawValue::Bytes(CANARY.as_bytes().to_vec()),
        RawValue::Error {
            code: 1,
            bytes: CANARY.as_bytes().to_vec(),
        },
        RawValue::BigDec(CANARY.into()),
    ];
    for value in raw {
        assert_clean(&format!("{value:?}"), "RawValue Debug");
    }
    let interp = [
        Value::Text(CANARY.into()),
        Value::Whitespace(CANARY.into()),
        Value::Binary(CANARY.as_bytes().to_vec()),
        Value::List(vec![CANARY.into()]),
        Value::Reference {
            parent_object: CANARY.into(),
            lookup_field: CANARY.into(),
            key: Box::new(Value::Text(CANARY.into())),
        },
    ];
    for value in interp {
        assert_clean(&format!("{value:?}"), "Value Debug");
    }
}

#[test]
fn a_third_party_error_is_converted_at_the_boundary() {
    // The classic leak: a date parser that quotes the value it could not parse.
    let err = CrucibleError::external(format!("invalid digit found in \"{CANARY}\""));
    assert_clean(&err.to_string(), "the error boundary");
    assert!(
        err.detail_hash.is_some(),
        "only the digest of the message is kept"
    );

    // The JSON-RPC error a client receives (docs/20 §7.4).
    let rpc = RpcError::from_crucible(&err);
    assert_clean(&serde_json::to_string(&rpc).unwrap(), "the JSON-RPC error");
    assert_eq!(
        rpc.data.exit_code,
        crucible_core::taxonomy::ExitCode::Internal.code()
    );
}

#[test]
fn a_typed_log_record_is_clean() {
    let sink = MemorySink::new();
    sink.append(
        &LogRecord::new(Level::Error, RecordKind::MethodRefused)
            .method("preflight.run")
            .error(ErrorCode::CapabilityDenied)
            .reason(ReasonCode::CapabilityDenied)
            .digest(Hash::of(CANARY.as_bytes()))
            .id("evt_project-1"),
    );
    assert_clean(&sink.to_text(), "the application log");
}

#[test]
fn an_audit_event_is_clean() {
    // An event carries counts, digests and addresses; a value would be a
    // violation of docs/14 §5.
    let event = crucible_ledger::Event {
        schema: crucible_ledger::EVENT_SCHEMA.to_string(),
        event_id: "evt_project-1".to_string(),
        chain: "project".to_string(),
        seq: 1,
        prev: Hash::of(CANARY.as_bytes()),
        caused_by: vec![],
        ts_unix_ms: 1_765_010_040_123,
        project_id: Some("prj_xp-301".to_string()),
        run_id: None,
        gate: None,
        kind: crucible_core::taxonomy::EventKind::PreconditionChecked,
        actor: None,
        subject: serde_json::json!({ "project": "prj_xp-301" }),
        data: serde_json::json!({ "manifest": Hash::of(CANARY.as_bytes()).to_b3() }),
        reason_code: None,
        signature: None,
    };
    let line = String::from_utf8(event.to_line().unwrap()).unwrap();
    assert_clean(&line, "the audit event");
}

#[test]
fn a_panic_records_location_and_message_hash_only() {
    let sink = Arc::new(MemorySink::new());
    panic::install(sink.clone());
    let canary = String::from(CANARY);
    let result = std::panic::catch_unwind(move || {
        panic!("value {canary} could not be transformed");
    });
    assert!(result.is_err());
    let text = sink.to_text();
    assert!(text.contains("kind=PANIC_HOOK"), "{text}");
    assert!(text.contains("location="), "{text}");
    assert!(text.contains("digest=b3:"), "{text}");
    assert_clean(&text, "the panic hook");
}

#[test]
fn a_refused_method_never_echoes_the_parameters() {
    // The host answers a capability error with the capability name, not with
    // what the client sent.
    let error = RpcError::capability_denied("RUN");
    let text = serde_json::to_string(&error).unwrap();
    assert!(text.contains("CAPABILITY_DENIED"));
    assert_clean(&text, "a capability error");

    // And an invalid request keeps nothing of the payload.
    let request = Request::new(1, "preflight.run", serde_json::json!({ "x": CANARY }));
    let response = crucible_engine::Response::err(
        request.id.clone(),
        RpcError::protocol(
            crucible_engine::rpc::CODE_INVALID_PARAMS,
            "INVALID_PARAMS",
            crucible_core::taxonomy::ExitCode::ConfigOrArgument,
        ),
    );
    let text = serde_json::to_string(&response).unwrap();
    assert_clean(&text, "an invalid-params response");
}
