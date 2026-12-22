//! Tests of the project ledger (docs/22 §3, H-201).

use super::*;

use crucible_core::age::Identity;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-load-ledger-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entry(key: &str, run: &str, status: &str, remote: Option<&str>) -> LedgerEntry {
    LedgerEntry {
        idempotency_key: key.to_string(),
        object: "VS".to_string(),
        union_tag: "VS".to_string(),
        remote_id: remote.map(str::to_string),
        run_id: run.to_string(),
        previous_writer_run: None,
        extract_hash: "b3:extract".to_string(),
        plan_hash: "b3:plan".to_string(),
        exec_hash: "b3:exec".to_string(),
        policy_hash: "b3:policy".to_string(),
        final_row_status: status.to_string(),
        b_row_digest: format!("b3:{key}"),
        written_event: Some("evt_1".to_string()),
        readback_event: None,
        purged_event: None,
    }
}

fn keys() -> (Recipient, Identity) {
    let identity = Identity::generate();
    (identity.recipient(), identity)
}

#[test]
fn a_segment_is_appended_encrypted_and_chained() {
    let dir = scratch("append");
    let (recipient, identity) = keys();
    let mut ledger = Ledger::open(&dir, "prod", recipient).unwrap();
    assert_eq!(ledger.identity(), "prod");
    assert!(ledger.segments().is_empty());

    let first = ledger
        .append(vec![entry("cr1-a", "run_1", LOADED_CREATED, Some("V1"))])
        .unwrap();
    assert_eq!(first.index, 0);
    assert_eq!(first.previous, None);
    let second = ledger
        .append(vec![entry("cr1-b", "run_1", LOADED_UPDATED, Some("V2"))])
        .unwrap();
    assert_eq!(second.index, 1);
    assert_eq!(second.previous, Some(first.file_hash.clone()));

    // The segment on disk is age, not Parquet.
    let bytes = std::fs::read(dir.join("seg-0.parquet.age")).unwrap();
    assert!(!bytes.starts_with(b"PAR1"));
    assert!(bytes.starts_with(b"age-encryption.org/v1"));

    ledger.verify().unwrap();
    let state = ledger.current(&identity).unwrap();
    assert_eq!(state.len(), 2);
    assert_eq!(state["cr1-a"].remote_id.as_deref(), Some("V1"));
    assert_eq!(state["cr1-b"].final_row_status, LOADED_UPDATED);
}

#[test]
fn the_state_of_a_key_is_its_last_entry() {
    let dir = scratch("last-entry");
    let (recipient, identity) = keys();
    let mut ledger = Ledger::open(&dir, "test", recipient).unwrap();
    ledger
        .append(vec![entry("cr1-a", "run_1", LOADED_CREATED, Some("V1"))])
        .unwrap();
    // The purge appends; it never deletes a row.
    let mut purged = entry("cr1-a", "run_1", LOADED_CREATED, Some("V1"));
    purged.purged_event = Some("evt_purge".to_string());
    ledger.append(vec![purged]).unwrap();

    let state = ledger.current(&identity).unwrap();
    assert_eq!(state.len(), 1);
    assert_eq!(state["cr1-a"].purged_event.as_deref(), Some("evt_purge"));
    // The first segment still holds the row as it was written.
    let first = ledger.read_segment(0, &identity).unwrap();
    assert_eq!(first[0].purged_event, None);
}

#[test]
fn a_rewritten_segment_breaks_the_chain() {
    let dir = scratch("tamper");
    let (recipient, _identity) = keys();
    let mut ledger = Ledger::open(&dir, "prod", recipient).unwrap();
    ledger
        .append(vec![entry("cr1-a", "run_1", LOADED_CREATED, Some("V1"))])
        .unwrap();
    ledger.verify().unwrap();

    let path = dir.join("seg-0.parquet.age");
    let mut bytes = std::fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let err = ledger.verify().unwrap_err();
    assert_eq!(err.code, ErrorCode::InvariantBroken);
}

#[test]
fn a_manifest_that_names_another_identity_is_refused() {
    let dir = scratch("identity");
    let (recipient, _identity) = keys();
    let mut ledger = Ledger::open(&dir, "test", recipient.clone()).unwrap();
    ledger
        .append(vec![entry("cr1-a", "run_1", LOADED_CREATED, None)])
        .unwrap();
    drop(ledger);
    let err = Ledger::open(&dir, "prod", recipient).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

#[test]
fn compaction_keeps_the_state_and_the_history() {
    let dir = scratch("compact");
    let (recipient, identity) = keys();
    let mut ledger = Ledger::open(&dir, "prod", recipient).unwrap();
    ledger
        .append(vec![
            entry("cr1-a", "run_1", LOADED_CREATED, Some("V1")),
            entry("cr1-b", "run_1", LOADED_CREATED, Some("V2")),
        ])
        .unwrap();
    let mut updated = entry("cr1-a", "run_2", LOADED_UPDATED, Some("V1"));
    updated.previous_writer_run = Some("run_1".to_string());
    ledger.append(vec![updated]).unwrap();

    let compacted = ledger.compact(&identity).unwrap();
    assert_eq!(compacted.index, 2);
    assert_eq!(compacted.entries, 2);
    assert_eq!(ledger.segments().len(), 1);
    assert_eq!(ledger.superseded().len(), 2);
    ledger.verify().unwrap();

    let state = ledger.current(&identity).unwrap();
    assert_eq!(state.len(), 2);
    assert_eq!(state["cr1-a"].run_id, "run_2");
    assert_eq!(state["cr1-a"].previous_writer_run.as_deref(), Some("run_1"));
    // The replaced files stay on disk.
    assert!(dir.join("seg-0.parquet.age").exists());
    assert!(dir.join("seg-1.parquet.age").exists());
}

#[test]
fn the_ledger_refuses_what_it_did_not_write() {
    let dir = scratch("refusals");
    let (recipient, _identity) = keys();
    let mut ledger = Ledger::open(&dir, "prod", recipient).unwrap();
    let err = ledger.append(Vec::new()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);

    let mut rejected = entry("cr1-a", "run_1", "DEST_REJECTED", None);
    rejected.final_row_status = "DEST_REJECTED".to_string();
    let err = ledger.append(vec![rejected]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);

    let mut empty_key = entry("", "run_1", LOADED_CREATED, None);
    empty_key.idempotency_key = String::new();
    let err = ledger.append(vec![empty_key]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);

    let mut empty_optional = entry("cr1-a", "run_1", LOADED_CREATED, Some(""));
    empty_optional.remote_id = Some(String::new());
    let err = ledger.append(vec![empty_optional]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn the_ledger_survives_a_reopen() {
    let dir = scratch("reopen");
    let (recipient, identity) = keys();
    {
        let mut ledger = Ledger::open(&dir, "prod", recipient.clone()).unwrap();
        ledger
            .append(vec![entry("cr1-a", "run_1", LOADED_CREATED, Some("V1"))])
            .unwrap();
    }
    let ledger = Ledger::open(&dir, "prod", recipient).unwrap();
    assert_eq!(ledger.segments().len(), 1);
    ledger.verify().unwrap();
    assert_eq!(ledger.current(&identity).unwrap().len(), 1);
}
