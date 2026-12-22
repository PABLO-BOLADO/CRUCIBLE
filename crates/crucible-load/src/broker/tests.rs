//! Tests of the worker side of the broker protocol (docs/20 §9).

use super::*;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::JoinHandle;

use crucible_core::contract::{Host, IdentityKind};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-load-broker-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn identity() -> Identity {
    Identity {
        kind: IdentityKind::Http,
        dsn: Some("https://vault.example".to_string()),
        schema: None,
        api_version: Some("v25.3".to_string()),
        remote_id: Some("vault-1".to_string()),
        hosts: vec![Host {
            host: "vault.example".to_string(),
            port: 443,
        }],
        extra: BTreeMap::new(),
    }
}

fn record(key: &str, field: &str, value: &str) -> Record {
    Record {
        key: TargetKey::Idempotency(key.to_string()),
        fields: vec![(field.to_string(), format!("\"{value}\"").into_bytes())],
    }
}

/// A broker that answers every batch that appears in the queue.
struct FakeBroker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl FakeBroker {
    fn start(
        queue: &BrokerQueue,
        age_identity: AgeIdentity,
        recipient: Recipient,
        answer: impl Fn(&Batch) -> Vec<ResponseResult> + Send + 'static,
    ) -> FakeBroker {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let batches = queue.batches.clone();
        let responses = queue.responses.clone();
        let handle = std::thread::spawn(move || {
            let mut answered: BTreeSet<String> = BTreeSet::new();
            while !flag.load(Ordering::Relaxed) {
                let Ok(entries) = std::fs::read_dir(&batches) else {
                    break;
                };
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if !name.ends_with(".json.age") || answered.contains(&name) {
                        continue;
                    }
                    answered.insert(name.clone());
                    let Ok(bytes) = std::fs::read(entry.path()) else {
                        continue;
                    };
                    let Ok(plaintext) = crucible_core::age::decrypt(&age_identity, &bytes) else {
                        continue;
                    };
                    let Ok(batch) = serde_json::from_slice::<Batch>(&plaintext) else {
                        continue;
                    };
                    let response = Response {
                        schema: RESPONSE_SCHEMA.to_string(),
                        batch_id: batch.batch_id.clone(),
                        batch_hash: Hash::of(&plaintext).to_b3(),
                        attempts: 1,
                        remote_id_checked: Some("vault-1".to_string()),
                        rate: Some(ResponseRate {
                            burst_remaining: Some(1900),
                            response_delay_ms: Some(0),
                        }),
                        results: answer(&batch),
                    };
                    let bytes = crucible_core::jcs::jcs_of(&response).unwrap();
                    let ciphertext = crucible_core::age::encrypt(&recipient, &bytes).unwrap();
                    atomic_write(
                        &responses.join(format!("{}.json.age", batch.batch_id)),
                        &ciphertext,
                    )
                    .unwrap();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        FakeBroker {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for FakeBroker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn sink_and_queue(
    dir: &Path,
    max_batch_records: Option<u32>,
) -> (BrokerSink, BrokerQueue, AgeIdentity, Recipient) {
    let age_identity = AgeIdentity::generate();
    let recipient = age_identity.recipient();
    let queue = BrokerQueue::new(dir, recipient.clone(), age_identity.clone())
        .unwrap()
        .with_wait(Duration::from_secs(10));
    let sink = BrokerSink::new(
        BrokerQueue::new(dir, recipient.clone(), age_identity.clone())
            .unwrap()
            .with_wait(Duration::from_secs(10)),
        BrokerSinkConfig {
            identity: identity(),
            identity_label: "prod".to_string(),
            sink: "sink_vault_objects".to_string(),
            run_id: "run_1".to_string(),
            plan_hash: "b3:plan".to_string(),
            tranches: vec!["VS/VS/b0/T1".to_string()],
            max_batch_records,
        },
    );
    (sink, queue, age_identity, recipient)
}

#[test]
fn a_batch_is_written_encrypted_and_answered() {
    let dir = scratch("answered");
    let (mut sink, queue, age_identity, recipient) = sink_and_queue(&dir, None);
    let broker = FakeBroker::start(&queue, age_identity, recipient, |batch| {
        batch
            .records
            .iter()
            .map(|record| ResponseResult {
                idempotency_key: record.idempotency_key.clone().unwrap_or_default(),
                status: "created".to_string(),
                remote_id: Some("V1".to_string()),
                error: None,
            })
            .collect()
    });

    let batches = DestinationWriter::write(
        &mut sink,
        "VS",
        LoadMode::Upsert,
        &[record("cr1-a", "VSORRES", "72.4")],
    )
    .unwrap();
    assert_eq!(batches.len(), 1);
    let outcomes = &batches[0];
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].status, RecordStatus::Created);
    assert_eq!(outcomes[0].remote_id, Some(RemoteId("V1".to_string())));
    assert_eq!(outcomes[0].message_hash, None);
    assert_eq!(
        sink.last_rate(),
        Some(RateHeaders {
            burst_remaining: Some(1900),
            response_delay_ms: Some(0)
        })
    );

    // Both files are age: the batch carries values.
    for path in [
        dir.join("batches/bat_0.json.age"),
        dir.join("responses/bat_0.json.age"),
    ] {
        let bytes = std::fs::read(path).unwrap();
        assert!(bytes.starts_with(b"age-encryption.org/v1"));
    }
    drop(broker);
}

#[test]
fn a_duplicate_key_never_reaches_the_broker() {
    let dir = scratch("duplicate");
    let (mut sink, queue, age_identity, recipient) = sink_and_queue(&dir, None);
    let broker = FakeBroker::start(&queue, age_identity, recipient, |_| Vec::new());

    let err = DestinationWriter::write(
        &mut sink,
        "VS",
        LoadMode::Upsert,
        &[
            record("cr1-a", "VSORRES", "1"),
            record("cr1-a", "VSORRES", "2"),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
    assert!(!dir.join("batches/bat_0.json.age").exists());
    drop(broker);
}

#[test]
fn a_rejected_record_keeps_only_the_digest_of_its_message() {
    let dir = scratch("rejected");
    let (mut sink, queue, age_identity, recipient) = sink_and_queue(&dir, None);
    let message = "invalid value 72.4 for VSORRES".to_string();
    let expected = Hash::of(message.as_bytes());
    let broker = FakeBroker::start(&queue, age_identity, recipient, move |batch| {
        batch
            .records
            .iter()
            .map(|record| ResponseResult {
                idempotency_key: record.idempotency_key.clone().unwrap_or_default(),
                status: "rejected".to_string(),
                remote_id: None,
                error: Some(ResponseError {
                    code: "INVALID_DATA".to_string(),
                    message: message.clone(),
                }),
            })
            .collect()
    });

    let batches = DestinationWriter::write(
        &mut sink,
        "VS",
        LoadMode::CreateOnly,
        &[record("cr1-a", "VSORRES", "72.4")],
    )
    .unwrap();
    let outcomes = &batches[0];
    assert_eq!(outcomes[0].status, RecordStatus::Rejected);
    assert_eq!(outcomes[0].message_hash, Some(expected));
    // Nothing of the message survives in the outcome.
    let text = format!("{outcomes:?}");
    assert!(!text.contains("72.4"), "{text}");
    drop(broker);
}

#[test]
fn a_response_that_does_not_answer_the_batch_is_refused() {
    let dir = scratch("wrong-hash");
    let age_identity = AgeIdentity::generate();
    let recipient = age_identity.recipient();
    let queue = BrokerQueue::new(&dir, recipient.clone(), age_identity)
        .unwrap()
        .with_wait(Duration::from_secs(5));
    let batch = Batch {
        schema: BATCH_SCHEMA.to_string(),
        batch_id: "bat_0".to_string(),
        run_id: "run_1".to_string(),
        identity: "prod".to_string(),
        identity_hash: "b3:identity".to_string(),
        sink: "sink_vault_objects".to_string(),
        operation: "upsert".to_string(),
        object: "VS".to_string(),
        plan_hash: "b3:plan".to_string(),
        tranches: Vec::new(),
        records: vec![BatchRecord {
            idempotency_key: Some("cr1-a".to_string()),
            structural_key: None,
            fields: BTreeMap::new(),
        }],
        query: None,
    };
    let bytes = crucible_core::jcs::jcs_of(&batch).unwrap();
    let ciphertext = crucible_core::age::encrypt(&recipient, &bytes).unwrap();
    atomic_write(&dir.join("batches/bat_0.json.age"), &ciphertext).unwrap();

    // A response that carries the hash of something else.
    let lying = Response {
        schema: RESPONSE_SCHEMA.to_string(),
        batch_id: "bat_0".to_string(),
        batch_hash: Hash::of(b"another batch").to_b3(),
        attempts: 1,
        remote_id_checked: None,
        rate: None,
        results: Vec::new(),
    };
    let bytes = crucible_core::jcs::jcs_of(&lying).unwrap();
    let ciphertext = crucible_core::age::encrypt(&recipient, &bytes).unwrap();
    atomic_write(&dir.join("responses/bat_0.json.age"), &ciphertext).unwrap();

    let err = queue.submit(&batch).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvariantBroken);

    // And one that answers another batch.
    let other = Response {
        schema: RESPONSE_SCHEMA.to_string(),
        batch_id: "bat_9".to_string(),
        batch_hash: Hash::of(&crucible_core::jcs::jcs_of(&batch).unwrap()).to_b3(),
        attempts: 1,
        remote_id_checked: None,
        rate: None,
        results: Vec::new(),
    };
    let bytes = crucible_core::jcs::jcs_of(&other).unwrap();
    let ciphertext = crucible_core::age::encrypt(&recipient, &bytes).unwrap();
    atomic_write(&dir.join("responses/bat_0.json.age"), &ciphertext).unwrap();
    let err = queue.submit(&batch).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

#[test]
fn a_block_is_split_by_the_maximum_of_the_destination() {
    let dir = scratch("split");
    let (mut sink, queue, age_identity, recipient) = sink_and_queue(&dir, Some(2));
    let broker = FakeBroker::start(&queue, age_identity, recipient, |batch| {
        batch
            .records
            .iter()
            .map(|record| ResponseResult {
                idempotency_key: record.idempotency_key.clone().unwrap_or_default(),
                status: "updated".to_string(),
                remote_id: Some("V1".to_string()),
                error: None,
            })
            .collect()
    });

    let records: Vec<Record> = (0..5)
        .map(|index| record(&format!("cr1-{index}"), "VSORRES", "1"))
        .collect();
    let batches = DestinationWriter::write(&mut sink, "VS", LoadMode::Upsert, &records).unwrap();
    // Three response batches: 2 + 2 + 1.
    assert_eq!(batches.len(), 3);
    assert_eq!(batches.iter().map(Vec::len).sum::<usize>(), 5);
    assert!(batches
        .iter()
        .flatten()
        .all(|outcome| outcome.status == RecordStatus::Updated));
    // Three batches: 2 + 2 + 1.
    for id in ["bat_0", "bat_1", "bat_2"] {
        assert!(dir.join(format!("batches/{id}.json.age")).exists(), "{id}");
    }
    assert!(!dir.join("batches/bat_3.json.age").exists());
    drop(broker);
}

#[test]
fn the_queries_answer_what_the_destination_has() {
    let dir = scratch("queries");
    let (sink, queue, age_identity, recipient) = sink_and_queue(&dir, None);
    let broker = FakeBroker::start(&queue, age_identity, recipient, |batch| {
        let query = batch.query.as_ref().expect("a query");
        let mut results = Vec::new();
        for value in &query.values {
            match value.as_str() {
                "cr1-a" => results.push(ResponseResult {
                    idempotency_key: value.clone(),
                    status: "found".to_string(),
                    remote_id: Some("V1".to_string()),
                    error: None,
                }),
                "cr1-b" => {
                    // A lookup may find several records for one value.
                    for remote in ["V2", "V3"] {
                        results.push(ResponseResult {
                            idempotency_key: value.clone(),
                            status: "found".to_string(),
                            remote_id: Some(remote.to_string()),
                            error: None,
                        });
                    }
                }
                _ => results.push(ResponseResult {
                    idempotency_key: value.clone(),
                    status: "not_found".to_string(),
                    remote_id: None,
                    error: None,
                }),
            }
        }
        results
    });

    let keys = vec![
        TargetKey::Idempotency("cr1-a".to_string()),
        TargetKey::Idempotency("cr1-c".to_string()),
    ];
    let existing = Sink::exists(&sink, "VS", &keys).unwrap();
    assert_eq!(existing.len(), 1);
    assert_eq!(existing[0].remote_id, Some(RemoteId("V1".to_string())));

    let read_back = Sink::read_back(&sink, "VS", &keys).unwrap();
    assert_eq!(read_back.records.len(), 1);
    assert_eq!(read_back.missing.len(), 1);
    assert_eq!(read_back.missing[0], keys[1]);

    let values = vec![CmpForm("cr1-b".to_string()), CmpForm("cr1-z".to_string())];
    let found = Sink::lookup(&sink, "VS", "USUBJID", &values).unwrap();
    assert_eq!(found[0].0, values[0]);
    assert_eq!(
        found[0].1,
        vec![RemoteId("V2".to_string()), RemoteId("V3".to_string())]
    );
    assert!(found[1].1.is_empty());

    // The protocol has no operation for a sample or a change log.
    assert!(Sink::sample_existing(&sink, "VS", 10).unwrap().is_none());
    assert!(Sink::change_log(&sink, Seq(0)).unwrap().is_none());
    drop(broker);
}

#[test]
fn a_response_that_never_arrives_times_out() {
    let dir = scratch("timeout");
    let age_identity = AgeIdentity::generate();
    let recipient = age_identity.recipient();
    let queue = BrokerQueue::new(&dir, recipient, age_identity)
        .unwrap()
        .with_wait(Duration::from_millis(50));
    let batch = Batch {
        schema: BATCH_SCHEMA.to_string(),
        batch_id: "bat_0".to_string(),
        run_id: "run_1".to_string(),
        identity: "test".to_string(),
        identity_hash: "b3:identity".to_string(),
        sink: "sink_vault_objects".to_string(),
        operation: "exists".to_string(),
        object: "VS".to_string(),
        plan_hash: "b3:plan".to_string(),
        tranches: Vec::new(),
        records: Vec::new(),
        query: Some(BatchQuery {
            field: "idempotency_key".to_string(),
            values: vec!["cr1-a".to_string()],
        }),
    };
    let err = queue.submit(&batch).unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
}

#[test]
fn a_batch_that_is_not_of_the_schema_is_refused() {
    let mut batch = Batch {
        schema: "crucible.dest_batch.v2".to_string(),
        batch_id: "bat_0".to_string(),
        run_id: "run_1".to_string(),
        identity: "prod".to_string(),
        identity_hash: "b3:identity".to_string(),
        sink: "sink_vault_objects".to_string(),
        operation: "upsert".to_string(),
        object: "VS".to_string(),
        plan_hash: "b3:plan".to_string(),
        tranches: Vec::new(),
        records: Vec::new(),
        query: None,
    };
    assert_eq!(batch.check().unwrap_err().code, ErrorCode::SchemaViolation);
    batch.schema = BATCH_SCHEMA.to_string();
    batch.batch_id = "batch-0".to_string();
    assert_eq!(batch.check().unwrap_err().code, ErrorCode::SchemaViolation);
    batch.batch_id = "bat_0".to_string();
    batch.operation = "merge".to_string();
    assert_eq!(batch.check().unwrap_err().code, ErrorCode::SchemaViolation);
    batch.operation = "upsert".to_string();
    batch.identity = "staging".to_string();
    assert_eq!(batch.check().unwrap_err().code, ErrorCode::SchemaViolation);
    batch.identity = "prod".to_string();
    batch.check().unwrap();
}
