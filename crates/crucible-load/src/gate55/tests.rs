//! Tests of the GATE 5.5 closure against the ledger (docs/22 §3.4, H-190).

use super::*;

use std::path::{Path, PathBuf};

use crucible_core::hash::Hash;
use crucible_core::sink::{BlockOut, LoadMode, Record, TargetKey};

use crate::broker::{DestinationWriter, RecordOutcome, RecordStatus};
use crate::gate5::{run, LoadRequest, ObjectLoad};
use crate::ledger::LOADED_CREATED;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-load-gate55-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn record(key: &str) -> Record {
    Record {
        key: TargetKey::Idempotency(key.to_string()),
        fields: vec![("VSORRES".to_string(), b"\"72.4\"".to_vec())],
    }
}

/// A destination that creates everything it is given.
#[derive(Debug, Default)]
struct Double {
    last_rate: Option<crucible_core::sink::RateHeaders>,
}

impl DestinationWriter for Double {
    fn max_batch_records(&self) -> Option<u32> {
        None
    }

    fn exists(
        &self,
        _object: &str,
        _keys: &[TargetKey],
    ) -> Result<Vec<crucible_core::sink::ExistingRecord>> {
        Ok(Vec::new())
    }

    fn write(
        &mut self,
        _object: &str,
        _mode: LoadMode,
        records: &[Record],
    ) -> Result<Vec<Vec<RecordOutcome>>> {
        Ok(vec![records
            .iter()
            .map(|record| RecordOutcome {
                key: record.key.clone(),
                status: RecordStatus::Created,
                remote_id: Some(crucible_core::sink::RemoteId("V1".to_string())),
                message_hash: None,
            })
            .collect()])
    }

    fn last_rate(&self) -> Option<crucible_core::sink::RateHeaders> {
        self.last_rate.clone()
    }
}

fn load(dir: &Path, age: &AgeIdentity, keys: &[&str]) -> (LoadOutcome, Ledger) {
    let mut ledger = Ledger::open(dir, "prod", age.recipient()).unwrap();
    let mut sink = Double::default();
    let request = LoadRequest {
        run_id: "run_1".to_string(),
        identity: "prod".to_string(),
        extract_hash: "b3:extract".to_string(),
        plan_hash: "b3:plan".to_string(),
        exec_hash: "b3:exec".to_string(),
        policy_hash: "b3:policy".to_string(),
        objects: vec![ObjectLoad {
            object: "VS".to_string(),
            union_tag: "VS".to_string(),
            mode: LoadMode::Upsert,
            blocks: vec![BlockOut {
                block_id: "VS/b0".to_string(),
                object: "VS".to_string(),
                records: keys.iter().map(|key| record(key)).collect(),
            }],
        }],
        resume: false,
    };
    let outcome = run(&mut sink, &request, &mut ledger, age).unwrap();
    (outcome, ledger)
}

fn readback(keys: &[&str]) -> LedgerReadback {
    LedgerReadback {
        found: keys
            .iter()
            .map(|key| (key.to_string(), Some("V1".to_string())))
            .collect(),
        prefixed_in_v: Some(keys.len() as u64),
        unchanged: BTreeSet::new(),
    }
}

#[test]
fn the_closure_fills_the_readback_and_compacts() {
    let dir = scratch("closes");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a", "cr1-b"]);
    assert_eq!(outcome.written(), 2);

    let closed = close_against_ledger(
        &mut ledger,
        &age,
        "run_1",
        &outcome,
        &readback(&["cr1-a", "cr1-b"]),
        "evt_readback",
    )
    .unwrap();
    assert_eq!(closed.rows_without_purged, 2);
    assert_eq!(closed.prefixed_in_v, Some(2));
    assert_eq!(closed.written_by_run, 2);
    assert_eq!(closed.unchanged, 0);

    let state = ledger.current(&age).unwrap();
    assert_eq!(
        state["cr1-a"].readback_event.as_deref(),
        Some("evt_readback")
    );
    assert_eq!(
        state["cr1-b"].readback_event.as_deref(),
        Some("evt_readback")
    );
    // The compaction kept the history and the chain verifies.
    assert_eq!(ledger.segments().len(), 1);
    assert!(!ledger.superseded().is_empty());
    ledger.verify().unwrap();
}

#[test]
fn a_row_whose_value_did_not_change_becomes_loaded_unchanged() {
    let dir = scratch("unchanged");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a", "cr1-b"]);
    let mut back = readback(&["cr1-a", "cr1-b"]);
    back.unchanged.insert("cr1-b".to_string());
    let closed =
        close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt_readback").unwrap();
    assert_eq!(closed.unchanged, 1);
    let state = ledger.current(&age).unwrap();
    assert_eq!(state["cr1-a"].final_row_status, LOADED_CREATED);
    assert_eq!(
        state["cr1-b"].final_row_status,
        FinalRowStatus::LoadedUnchanged.as_str()
    );
}

#[test]
fn a_ledger_row_that_v_does_not_have_stops_the_gate() {
    let dir = scratch("missing-in-v");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a", "cr1-b"]);
    let back = readback(&["cr1-a"]);
    let err = close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt").unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ReadbackMismatch));
    // Nothing was written: the ledger still has one segment.
    assert_eq!(ledger.segments().len(), 1);
}

#[test]
fn a_record_of_v_that_the_ledger_does_not_know_stops_the_gate() {
    let dir = scratch("unknown-in-v");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a"]);
    let mut back = readback(&["cr1-a"]);
    back.found
        .insert("cr1-z".to_string(), Some("V9".to_string()));
    back.prefixed_in_v = Some(2);
    let err = close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt").unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ReadbackMismatch));
}

#[test]
fn the_identity_equation_is_checked_when_v_can_count_by_prefix() {
    let dir = scratch("identity-equation");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a", "cr1-b"]);
    let mut back = readback(&["cr1-a", "cr1-b"]);
    back.prefixed_in_v = Some(3);
    let err = close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt").unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ReadbackMismatch));

    // When the destination cannot count by prefix, the check is not made and
    // the report declares it (docs/22 §3.4).
    back.prefixed_in_v = None;
    let closed = close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt").unwrap();
    assert_eq!(closed.prefixed_in_v, None);
}

#[test]
fn the_per_run_equation_is_checked() {
    let dir = scratch("run-equation");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a"]);
    // The load claims one row more than the ledger holds for this run.
    let mut inflated = outcome.clone();
    inflated.objects[0].created = 2;
    let err = close_against_ledger(
        &mut ledger,
        &age,
        "run_1",
        &inflated,
        &readback(&["cr1-a"]),
        "evt",
    )
    .unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ReadbackMismatch));
}

#[test]
fn a_purged_row_is_not_expected_in_v() {
    let dir = scratch("purged");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a", "cr1-b"]);
    // `purge-dest` appends; the row stays in the ledger.
    let state = ledger.current(&age).unwrap();
    let mut purged = state["cr1-b"].clone();
    purged.purged_event = Some("evt_purge".to_string());
    ledger.append(vec![purged]).unwrap();

    let mut back = readback(&["cr1-a"]);
    back.prefixed_in_v = Some(1);
    let closed = close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt").unwrap();
    assert_eq!(closed.rows_without_purged, 1);
    let state = ledger.current(&age).unwrap();
    assert_eq!(state["cr1-b"].purged_event.as_deref(), Some("evt_purge"));
    assert_eq!(state["cr1-b"].readback_event, None);
}

#[test]
fn a_key_that_is_not_of_the_prefix_is_not_expected_in_the_ledger() {
    let dir = scratch("no-prefix");
    let age = AgeIdentity::generate();
    let (outcome, mut ledger) = load(&dir, &age, &["cr1-a"]);
    // A readable key of another integration (I11) is not a CRUCIBLE write.
    let mut back = readback(&["cr1-a"]);
    back.found
        .insert("XP301-012-0044".to_string(), Some("V7".to_string()));
    let closed = close_against_ledger(&mut ledger, &age, "run_1", &outcome, &back, "evt").unwrap();
    assert_eq!(closed.rows_without_purged, 1);
    let _ = Hash::of(b"unused");
}
