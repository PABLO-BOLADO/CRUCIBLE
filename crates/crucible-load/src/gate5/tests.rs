//! Tests of GATE 5 (docs/04 §5, docs/15 test 45).

use super::*;

use std::path::{Path, PathBuf};

use crucible_core::contract::{Host, IdentityKind};
use crucible_core::sink::ExistingRecord;

use crate::broker::RecordOutcome;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-load-gate5-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn identity(remote: &str, api: &str) -> Identity {
    Identity {
        kind: IdentityKind::Http,
        dsn: Some("https://vault.example".to_string()),
        schema: None,
        api_version: Some(api.to_string()),
        remote_id: Some(remote.to_string()),
        hosts: vec![Host {
            host: "vault.example".to_string(),
            port: 443,
        }],
        extra: BTreeMap::new(),
    }
}

fn record(key: &str, value: &str) -> Record {
    Record {
        key: TargetKey::Idempotency(key.to_string()),
        fields: vec![("VSORRES".to_string(), value.as_bytes().to_vec())],
    }
}

fn block(object: &str, id: &str, records: Vec<Record>) -> BlockOut {
    BlockOut {
        block_id: id.to_string(),
        object: object.to_string(),
        records,
    }
}

/// A destination double: what it has, what it rejects, and what it received.
#[derive(Debug, Default)]
struct Double {
    existing: BTreeSet<String>,
    rejected: BTreeSet<String>,
    max: Option<u32>,
    last_rate: Option<RateHeaders>,
    received: Vec<(String, LoadMode, usize)>,
    remote_seq: u64,
}

impl DestinationWriter for Double {
    fn max_batch_records(&self) -> Option<u32> {
        self.max
    }

    fn exists(&self, _object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>> {
        Ok(keys
            .iter()
            .filter(|key| match key {
                TargetKey::Idempotency(text) => self.existing.contains(text),
                TargetKey::Structural(_) => false,
            })
            .map(|key| ExistingRecord {
                key: key.clone(),
                remote_id: Some(crucible_core::sink::RemoteId("V0".to_string())),
            })
            .collect())
    }

    fn write(
        &mut self,
        object: &str,
        mode: LoadMode,
        records: &[Record],
    ) -> Result<Vec<Vec<RecordOutcome>>> {
        self.received
            .push((object.to_string(), mode, records.len()));
        let size = self
            .max
            .map(|max| usize::try_from(max).unwrap_or(usize::MAX).max(1))
            .unwrap_or(usize::MAX);
        let mut batches = Vec::new();
        for chunk in records.chunks(size) {
            let mut outcomes = Vec::new();
            for record in chunk {
                let TargetKey::Idempotency(text) = &record.key else {
                    unreachable!("the double only knows idempotency keys")
                };
                if self.rejected.contains(text) {
                    outcomes.push(RecordOutcome {
                        key: record.key.clone(),
                        status: RecordStatus::Rejected,
                        remote_id: None,
                        message_hash: Some(Hash::of(b"invalid value")),
                    });
                    continue;
                }
                self.remote_seq += 1;
                outcomes.push(RecordOutcome {
                    key: record.key.clone(),
                    status: if self.existing.contains(text) {
                        RecordStatus::Updated
                    } else {
                        RecordStatus::Created
                    },
                    remote_id: Some(crucible_core::sink::RemoteId(format!(
                        "V{}",
                        self.remote_seq
                    ))),
                    message_hash: None,
                });
            }
            batches.push(outcomes);
        }
        self.last_rate = Some(RateHeaders {
            burst_remaining: Some(1900),
            response_delay_ms: Some(0),
        });
        Ok(batches)
    }

    fn last_rate(&self) -> Option<RateHeaders> {
        self.last_rate.clone()
    }
}

fn request(objects: Vec<ObjectLoad>, resume: bool) -> LoadRequest {
    LoadRequest {
        run_id: "run_1".to_string(),
        identity: "prod".to_string(),
        extract_hash: "b3:extract".to_string(),
        plan_hash: "b3:plan".to_string(),
        exec_hash: "b3:exec".to_string(),
        policy_hash: "b3:policy".to_string(),
        objects,
        resume,
    }
}

fn ledger(dir: &Path, identity: &str, age: &AgeIdentity) -> Ledger {
    Ledger::open(dir, identity, age.recipient()).unwrap()
}

#[test]
fn the_objects_load_in_order_and_the_ledger_records_every_write() {
    let dir = scratch("order");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "prod", &age);
    let mut sink = Double::default();
    let request = request(
        vec![
            ObjectLoad {
                object: "STUDY".to_string(),
                union_tag: "DM".to_string(),
                mode: LoadMode::CreateOnly,
                blocks: vec![block("STUDY", "STUDY/b0", vec![record("cr1-s", "XP301")])],
            },
            ObjectLoad {
                object: "VS".to_string(),
                union_tag: "VS".to_string(),
                mode: LoadMode::Upsert,
                blocks: vec![block(
                    "VS",
                    "VS/b0",
                    vec![record("cr1-a", "72.4"), record("cr1-b", "80.1")],
                )],
            },
        ],
        false,
    );
    let outcome = run(&mut sink, &request, &mut ledger, &age).unwrap();
    assert_eq!(outcome.objects.len(), 2);
    assert_eq!(outcome.objects[0].object, "STUDY");
    assert_eq!(outcome.objects[0].created, 1);
    assert_eq!(outcome.objects[1].updated + outcome.objects[1].created, 2);
    assert_eq!(outcome.written(), 3);
    assert!(outcome.holds.is_empty());
    // One segment per response batch.
    assert_eq!(outcome.segments.len(), 2);
    assert_eq!(outcome.rate.len(), 2);

    // The order the destination saw is the declared one.
    assert_eq!(sink.received[0].0, "STUDY");
    assert_eq!(sink.received[1].0, "VS");

    let state = ledger.current(&age).unwrap();
    assert_eq!(state.len(), 3);
    assert_eq!(
        state["cr1-a"].final_row_status,
        crate::ledger::LOADED_CREATED
    );
    assert_eq!(state["cr1-a"].object, "VS");
    assert_eq!(state["cr1-a"].union_tag, "VS");
    assert_eq!(state["cr1-a"].previous_writer_run, None);
    assert_eq!(state["cr1-a"].run_id, "run_1");
    assert!(state["cr1-a"].remote_id.is_some());
}

#[test]
fn a_create_only_collision_is_held_and_never_sent() {
    let dir = scratch("collision");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "prod", &age);
    let mut sink = Double {
        existing: BTreeSet::from(["cr1-a".to_string()]),
        ..Double::default()
    };
    let request = request(
        vec![ObjectLoad {
            object: "VS".to_string(),
            union_tag: "VS".to_string(),
            mode: LoadMode::CreateOnly,
            blocks: vec![block(
                "VS",
                "VS/b0",
                vec![record("cr1-a", "1"), record("cr1-b", "2")],
            )],
        }],
        false,
    );
    let outcome = run(&mut sink, &request, &mut ledger, &age).unwrap();
    assert_eq!(outcome.objects[0].held, 1);
    assert_eq!(outcome.objects[0].created, 1);
    assert_eq!(outcome.holds.len(), 1);
    assert_eq!(outcome.holds[0].status, FinalRowStatus::Held);
    assert_eq!(outcome.holds[0].reason, Some(ReasonCode::DestCollision));
    // Only the record that does not exist was sent.
    assert_eq!(sink.received.len(), 1);
    assert_eq!(sink.received[0].2, 1);
    assert_eq!(ledger.current(&age).unwrap().len(), 1);
}

#[test]
fn a_resumption_sends_only_what_the_destination_does_not_have() {
    let dir = scratch("resume");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "prod", &age);
    let mut sink = Double {
        existing: BTreeSet::from(["cr1-a".to_string()]),
        ..Double::default()
    };
    let request = request(
        vec![ObjectLoad {
            object: "VS".to_string(),
            union_tag: "VS".to_string(),
            mode: LoadMode::Upsert,
            blocks: vec![block(
                "VS",
                "VS/b0",
                vec![record("cr1-a", "1"), record("cr1-b", "2")],
            )],
        }],
        true,
    );
    let outcome = run(&mut sink, &request, &mut ledger, &age).unwrap();
    assert_eq!(outcome.objects[0].not_resent, 1);
    assert_eq!(outcome.objects[0].written(), 1);
    assert!(outcome.holds.is_empty());
    assert_eq!(sink.received[0].2, 1);
}

#[test]
fn a_rejected_record_is_a_hold_and_never_a_ledger_row() {
    let dir = scratch("rejected");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "prod", &age);
    let mut sink = Double {
        rejected: BTreeSet::from(["cr1-b".to_string()]),
        ..Double::default()
    };
    let request = request(
        vec![ObjectLoad {
            object: "VS".to_string(),
            union_tag: "VS".to_string(),
            mode: LoadMode::Upsert,
            blocks: vec![block(
                "VS",
                "VS/b0",
                vec![record("cr1-a", "1"), record("cr1-b", "2")],
            )],
        }],
        false,
    );
    let outcome = run(&mut sink, &request, &mut ledger, &age).unwrap();
    assert_eq!(outcome.objects[0].rejected, 1);
    assert_eq!(outcome.holds.len(), 1);
    assert_eq!(outcome.holds[0].status, FinalRowStatus::DestRejected);
    assert_eq!(outcome.holds[0].reason, None);
    // The ledger holds what was written, and only that.
    let state = ledger.current(&age).unwrap();
    assert_eq!(state.len(), 1);
    assert!(state.contains_key("cr1-a"));
}

#[test]
fn a_second_load_records_the_run_that_wrote_before() {
    let dir = scratch("previous-writer");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "prod", &age);
    let mut sink = Double::default();
    let objects = vec![ObjectLoad {
        object: "VS".to_string(),
        union_tag: "VS".to_string(),
        mode: LoadMode::Upsert,
        blocks: vec![block("VS", "VS/b0", vec![record("cr1-a", "1")])],
    }];
    run(
        &mut sink,
        &request(objects.clone(), false),
        &mut ledger,
        &age,
    )
    .unwrap();

    let mut second = request(objects, false);
    second.run_id = "run_2".to_string();
    let mut sink = Double {
        existing: BTreeSet::from(["cr1-a".to_string()]),
        ..Double::default()
    };
    let outcome = run(&mut sink, &second, &mut ledger, &age).unwrap();
    assert_eq!(outcome.objects[0].updated, 1);
    let state = ledger.current(&age).unwrap();
    assert_eq!(state["cr1-a"].run_id, "run_2");
    assert_eq!(state["cr1-a"].previous_writer_run.as_deref(), Some("run_1"));
}

#[test]
fn a_response_batch_becomes_one_ledger_segment() {
    let dir = scratch("segments");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "prod", &age);
    let mut sink = Double {
        max: Some(2),
        ..Double::default()
    };
    let records: Vec<Record> = (0..5)
        .map(|index| record(&format!("cr1-{index}"), "1"))
        .collect();
    let request = request(
        vec![ObjectLoad {
            object: "VS".to_string(),
            union_tag: "VS".to_string(),
            mode: LoadMode::Upsert,
            blocks: vec![block("VS", "VS/b0", records)],
        }],
        false,
    );
    let outcome = run(&mut sink, &request, &mut ledger, &age).unwrap();
    // Three response batches, three segments.
    assert_eq!(outcome.segments.len(), 3);
    assert_eq!(outcome.segments[2].entries, 1);
    ledger.verify().unwrap();
}

#[test]
fn the_topological_order_follows_the_relations_and_splits_a_cycle() {
    let objects = vec![
        "STUDY".to_string(),
        "SITE".to_string(),
        "SUBJECT".to_string(),
        "VS".to_string(),
    ];
    let relations = vec![
        ("STUDY".to_string(), "SITE".to_string()),
        ("SITE".to_string(), "SUBJECT".to_string()),
        ("SUBJECT".to_string(), "VS".to_string()),
    ];
    let order = topological_order(&objects, &relations).unwrap();
    assert_eq!(order.first, vec!["STUDY", "SITE", "SUBJECT", "VS"]);
    assert!(order.second.is_empty());

    // A cycle: A and B reference each other, and C depends on A. The cycle is
    // broken at A, whose reference stays null; B and C follow, and the second
    // pass fills A's reference.
    let objects = vec!["A".to_string(), "B".to_string(), "C".to_string()];
    let relations = vec![
        ("A".to_string(), "B".to_string()),
        ("B".to_string(), "A".to_string()),
        ("A".to_string(), "C".to_string()),
    ];
    let order = topological_order(&objects, &relations).unwrap();
    assert_eq!(order.first, vec!["A", "B", "C"]);
    assert_eq!(order.second, vec!["A"]);

    // The second pass updates: `create_only` cannot be in a cycle (H-120).
    let mut modes = BTreeMap::new();
    modes.insert("A".to_string(), LoadMode::CreateOnly);
    let err = check_cycle_modes(&order, &modes).unwrap_err();
    assert_eq!(err.code, ErrorCode::PreconditionFailed);
    modes.insert("A".to_string(), LoadMode::Upsert);
    check_cycle_modes(&order, &modes).unwrap();

    // A self-reference is a cycle of one.
    let order =
        topological_order(&["A".to_string()], &[("A".to_string(), "A".to_string())]).unwrap();
    assert_eq!(order.first, vec!["A"]);
    assert_eq!(order.second, vec!["A"]);
}

#[test]
fn the_order_refuses_what_it_cannot_order() {
    let objects = vec!["A".to_string(), "A".to_string()];
    let err = topological_order(&objects, &[]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
    let objects = vec!["A".to_string()];
    let err = topological_order(&objects, &[("B".to_string(), "A".to_string())]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn the_preconditions_refuse_what_they_must() {
    // The destination is not the approved identity.
    let err =
        check_identity(&identity("vault-1", "v25.3"), &identity("vault-2", "v25.3")).unwrap_err();
    assert_eq!(err.code, ErrorCode::PreconditionFailed);
    assert_eq!(err.reason_code, Some(ReasonCode::IdentityMismatch));
    // A pinned API version that changed is contract drift.
    let err =
        check_identity(&identity("vault-1", "v25.3"), &identity("vault-1", "v25.4")).unwrap_err();
    assert_eq!(err.reason_code, Some(ReasonCode::ContractDrift));
    check_identity(&identity("vault-1", "v25.3"), &identity("vault-1", "v25.3")).unwrap();

    // A manifest that sign-off 2 did not sign.
    let manifests = vec![Hash::of(b"m0"), Hash::of(b"m1")];
    let signed = crucible_core::merkle::root_of_hashes(&manifests);
    check_manifest_membership(&manifests, &signed).unwrap();
    let err = check_manifest_membership(&manifests, &Hash::of(b"another root")).unwrap_err();
    assert_eq!(err.code, ErrorCode::PreconditionFailed);

    // A production load without a GO.
    let err = check_cutover("prod", None).unwrap_err();
    assert_eq!(err.code, ErrorCode::PreconditionFailed);
    let err = check_cutover("prod", Some(GoNoGo::NoGo)).unwrap_err();
    assert_eq!(err.code, ErrorCode::PreconditionFailed);
    check_cutover("prod", Some(GoNoGo::Go)).unwrap();
    // The rehearsal needs no decision.
    check_cutover("test", None).unwrap();
}

#[test]
fn the_load_refuses_a_ledger_of_another_identity() {
    let dir = scratch("other-ledger");
    let age = AgeIdentity::generate();
    let mut ledger = ledger(&dir, "test", &age);
    let mut sink = Double::default();
    let err = run(&mut sink, &request(Vec::new(), false), &mut ledger, &age).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}
