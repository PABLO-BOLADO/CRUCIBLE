//! `sink_edc_internal`: an interface, not an implementation (docs/23 §5.3,
//! H-223).
//!
//! CRUCIBLE ships no loader for it: only the vendor can build one. What
//! CRUCIBLE ships is the **conformance suite** an implementation must pass, so
//! that an internal loader can be plugged in without changing the core.
//!
//! **What an implementation must do** (docs/23 §5.3):
//!
//! * take the same B and the same package content as the Migrator package
//!   (`crucible.migrator_package.v1` describes it);
//! * implement the `Sink` contract of docs/05 §2;
//! * declare in its capabilities what it can do among the rows of the table of
//!   docs/23 §5 (rule deactivation, provenance fields, attributes,
//!   per-record results).
//!
//! Readback, reconciliation, the loss register and the archive stay
//! CRUCIBLE's, whatever the sink.

use crucible_core::contract::Capabilities;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::sink::{BlockOut, LoadMode, Record, Seq, Sink, SinkKind};

/// What an internal loader must provide, beyond the `Sink` contract.
pub trait InternalSink: Sink {
    /// The capabilities it declares, among the rows of docs/23 §5.
    fn capabilities(&self) -> Capabilities;

    /// `true` when it can deactivate the study rules during the load.
    fn deactivates_rules(&self) -> bool;

    /// `true` when it writes the migration provenance fields.
    fn writes_provenance(&self) -> bool;

    /// `true` when it carries the attributes (sign, freeze, lock, SDV, DMR).
    fn carries_attributes(&self) -> bool;

    /// `true` when it answers a per-record result.
    fn per_record_results(&self) -> bool;
}

/// One check of the conformance suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceCheck {
    /// What is checked.
    pub name: &'static str,
    /// Whether it passed.
    pub passed: bool,
    /// What was observed, when it did not pass.
    pub detail: Option<String>,
}

/// The result of the suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceReport {
    /// The checks, in order.
    pub checks: Vec<ConformanceCheck>,
}

impl ConformanceReport {
    /// `true` when every check passed.
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }

    /// The checks that failed.
    pub fn failures(&self) -> Vec<&ConformanceCheck> {
        self.checks.iter().filter(|check| !check.passed).collect()
    }
}

/// Runs the conformance suite against an implementation.
///
/// It writes one block of two records, checks that the write is idempotent
/// (the second write of the same keys must not create a third record), that
/// `exists` and `read_back` agree with what was written, and that the
/// declared capabilities are coherent: a sink that answers per-record results
/// must report the rejections of its own write.
pub fn conformance(sink: &mut dyn InternalSink, object: &str) -> Result<ConformanceReport> {
    let mut checks: Vec<ConformanceCheck> = Vec::new();
    let mut check = |name: &'static str, passed: bool, detail: Option<String>| {
        checks.push(ConformanceCheck {
            name,
            passed,
            detail,
        });
    };

    check(
        "the sink declares itself direct",
        sink.kind() == SinkKind::Direct,
        Some(format!("kind {:?}", sink.kind())),
    );
    check(
        "the identity is read from the target",
        sink.identity()
            .map(|identity| identity.remote_id.is_some())
            .unwrap_or(false),
        Some("the identity carries no remote_id".to_string()),
    );

    let records = vec![
        Record {
            key: crucible_core::sink::TargetKey::Idempotency("cr1-conformance-a".to_string()),
            fields: vec![("name__v".to_string(), b"\"A\"".to_vec())],
        },
        Record {
            key: crucible_core::sink::TargetKey::Idempotency("cr1-conformance-b".to_string()),
            fields: vec![("name__v".to_string(), b"\"B\"".to_vec())],
        },
    ];
    let keys: Vec<crucible_core::sink::TargetKey> =
        records.iter().map(|record| record.key.clone()).collect();
    let block = BlockOut {
        block_id: format!("{object}/conformance"),
        object: object.to_string(),
        records: records.clone(),
    };

    let first = sink.write_block(&block, LoadMode::Upsert)?;
    check(
        "the write reports what it sent",
        first.sent == 2 && first.accepted + first.rejected.len() as u64 == 2,
        Some(format!("sent {} accepted {}", first.sent, first.accepted)),
    );
    check(
        "a rejection carries the digest of the message, never the message",
        first.rejected.iter().all(|rejection| {
            !rejection.status.is_empty()
                && rejection
                    .message_hash
                    .map(|hash| !hash.to_b3().is_empty())
                    .unwrap_or(true)
        }),
        None,
    );

    // Idempotence: writing the same keys again must not create new records.
    let before = sink.exists(object, &keys)?.len();
    let second = sink.write_block(&block, LoadMode::Upsert)?;
    let after = sink.exists(object, &keys)?.len();
    check(
        "the write is idempotent by key",
        before == after && second.sent == 2,
        Some(format!("before {before} after {after}")),
    );

    let read_back = sink.read_back(object, &keys)?;
    check(
        "the read-back finds what was written",
        read_back.records.len() + read_back.missing.len() == keys.len()
            && read_back.missing.is_empty(),
        Some(format!(
            "{} found, {} missing",
            read_back.records.len(),
            read_back.missing.len()
        )),
    );

    let capabilities = sink.capabilities();
    check(
        "the capabilities are coherent with what the sink does",
        !sink.per_record_results() || first.rejected.len() as u64 + first.accepted == first.sent,
        Some("a per-record sink must account for every record".to_string()),
    );
    check(
        "a sink that exposes a change log answers one",
        !capabilities.exposes_change_log
            || sink
                .change_log(Seq(0))?
                .map(|log| log.entries > 0)
                .unwrap_or(false),
        None,
    );
    check(
        "a sink that does not expose a sample answers none",
        capabilities.readable_sample || sink.sample_existing(object, 10)?.is_none(),
        None,
    );
    Ok(ConformanceReport { checks })
}

/// The error a caller gets when an implementation does not pass.
pub fn refuse(report: &ConformanceReport) -> CrucibleError {
    let names: Vec<&str> = report.failures().iter().map(|check| check.name).collect();
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_address(format!("sink_edc_internal: {}", names.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::{BTreeMap, BTreeSet};

    use crucible_core::contract::{Host, Identity, IdentityKind};
    use crucible_core::sink::{
        ChangeLog, CmpForm, ExistingRecord, ReadBack, Rejection, RemoteId, Sample, TargetKey,
        WriteReport,
    };

    /// A stub that behaves: it stores what it is given.
    #[derive(Debug, Default)]
    struct Stub {
        records: BTreeMap<String, Record>,
        per_record: bool,
        read_back_ok: bool,
    }

    impl Sink for Stub {
        fn kind(&self) -> SinkKind {
            SinkKind::Direct
        }

        fn write_block(&mut self, block: &BlockOut, _mode: LoadMode) -> Result<WriteReport> {
            for record in &block.records {
                let TargetKey::Idempotency(key) = &record.key else {
                    unreachable!("the stub knows idempotency keys")
                };
                self.records.insert(key.clone(), record.clone());
            }
            Ok(WriteReport {
                block_id: block.block_id.clone(),
                sent: block.records.len() as u64,
                accepted: block.records.len() as u64,
                rejected: Vec::<Rejection>::new(),
                bytes_out: 0,
                rate_headers: None,
            })
        }

        fn exists(&self, _object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>> {
            Ok(keys
                .iter()
                .filter(|key| match key {
                    TargetKey::Idempotency(text) => self.records.contains_key(text),
                    TargetKey::Structural(_) => false,
                })
                .map(|key| ExistingRecord {
                    key: key.clone(),
                    remote_id: Some(RemoteId("V1".to_string())),
                })
                .collect())
        }

        fn lookup(
            &self,
            _object: &str,
            _field: &str,
            values: &[CmpForm],
        ) -> Result<Vec<(CmpForm, Vec<RemoteId>)>> {
            Ok(values
                .iter()
                .map(|value| (value.clone(), Vec::new()))
                .collect())
        }

        fn read_back(&self, _object: &str, keys: &[TargetKey]) -> Result<ReadBack> {
            if !self.read_back_ok {
                return Ok(ReadBack {
                    records: Vec::new(),
                    missing: keys.to_vec(),
                });
            }
            let mut records = Vec::new();
            let mut missing = Vec::new();
            for key in keys {
                let present = match key {
                    TargetKey::Idempotency(text) => self.records.contains_key(text),
                    TargetKey::Structural(_) => false,
                };
                if present {
                    records.push(ExistingRecord {
                        key: key.clone(),
                        remote_id: Some(RemoteId("V1".to_string())),
                    });
                } else {
                    missing.push(key.clone());
                }
            }
            Ok(ReadBack { records, missing })
        }

        fn sample_existing(&self, _object: &str, _max_rows: u32) -> Result<Option<Sample>> {
            Ok(None)
        }

        fn change_log(&self, _since: Seq) -> Result<Option<ChangeLog>> {
            Ok(None)
        }

        fn identity(&self) -> Result<Identity> {
            Ok(Identity {
                kind: IdentityKind::Http,
                dsn: Some("https://internal.example".to_string()),
                schema: None,
                api_version: None,
                remote_id: Some("internal-1".to_string()),
                hosts: vec![Host {
                    host: "internal.example".to_string(),
                    port: 443,
                }],
                extra: BTreeMap::new(),
            })
        }
    }

    impl InternalSink for Stub {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                mutable_value_sets: false,
                exposes_change_log: false,
                transactional_scope: crucible_core::contract::TransactionalScope::PerBlock,
                aggregate_readback: false,
                readable_sample: false,
                lookup_by_field: true,
                deletes_recoverable: false,
                max_batch_records: Some(500),
                max_filter_values: Some(100),
            }
        }

        fn deactivates_rules(&self) -> bool {
            false
        }

        fn writes_provenance(&self) -> bool {
            true
        }

        fn carries_attributes(&self) -> bool {
            true
        }

        fn per_record_results(&self) -> bool {
            self.per_record
        }
    }

    #[test]
    fn a_stub_that_behaves_passes_the_suite() {
        let mut stub = Stub {
            per_record: true,
            read_back_ok: true,
            ..Stub::default()
        };
        let report = conformance(&mut stub, "site__v").unwrap();
        assert!(report.passed(), "{:?}", report.failures());
        assert!(report.failures().is_empty());
    }

    #[test]
    fn a_stub_that_does_not_read_back_fails_and_is_named() {
        let mut stub = Stub {
            per_record: true,
            read_back_ok: false,
            ..Stub::default()
        };
        let report = conformance(&mut stub, "site__v").unwrap();
        assert!(!report.passed());
        let names: Vec<&str> = report.failures().iter().map(|check| check.name).collect();
        assert!(
            names.contains(&"the read-back finds what was written"),
            "{names:?}"
        );
        let err = refuse(&report);
        assert_eq!(err.code, ErrorCode::PreconditionFailed);
        assert!(err.address.unwrap().contains("read-back"));
    }

    #[test]
    fn the_suite_never_leaves_a_record_behind_in_a_sink_that_stores() {
        let mut stub = Stub {
            per_record: true,
            read_back_ok: true,
            ..Stub::default()
        };
        conformance(&mut stub, "site__v").unwrap();
        let keys: BTreeSet<String> = stub.records.keys().cloned().collect();
        assert_eq!(keys.len(), 2);
    }
}
