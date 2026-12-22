//! The worker side of the egress-broker protocol (docs/20 §9, docs/04 §5.0).
//!
//! **The split.** The worker builds the batch with the values already
//! serialized and writes it, encrypted, to `load/batches/`; the broker — the
//! only component with a network — sends it and writes the response to
//! `load/responses/`. This module is the worker: it never opens a socket.
//!
//! **What it checks.** The batch id, the schema, the closed set of operations
//! and the **uniqueness of the idempotency keys within a batch** (H-213: a
//! duplicate `idParam` fails the whole batch in Vault). The response must name
//! the batch and carry the hash of the plaintext of the batch it answers.
//!
//! **What it never keeps.** The `error.message` of a rejected record may repeat
//! the values that were sent: only its digest crosses into the engine
//! (docs/20 §9.2).
//!
//! **Not covered by the protocol.** The batch schema has no operation for a
//! change log and no field for a sample, so [`BrokerSink::sample_existing`] and
//! [`BrokerSink::change_log`] answer `None` — the declarations of docs/05 §1.4
//! (`readable_sample`, `exposes_change_log`) say what the caller may expect.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crucible_core::age::{Identity as AgeIdentity, Recipient};
use crucible_core::contract::Identity;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::ids::StructuralKey;
use crucible_core::sink::{
    BlockOut, ChangeLog, CmpForm, ExistingRecord, LoadMode, RateHeaders, ReadBack, Record,
    Rejection, RemoteId, Sample, Seq, Sink, SinkKind, TargetKey, WriteReport,
};
use crucible_ledger::fsutil::atomic_write;
use serde::{Deserialize, Serialize};

/// Schema identifier of a batch (docs/20 §9.1).
pub const BATCH_SCHEMA: &str = "crucible.dest_batch.v1";
/// Schema identifier of a response (docs/20 §9.2).
pub const RESPONSE_SCHEMA: &str = "crucible.dest_response.v1";

/// The closed set of operations of a batch.
pub const OPERATIONS: [&str; 7] = [
    "create",
    "upsert",
    "exists",
    "lookup",
    "read_back",
    "sample",
    "delete",
];

/// The closed set of per-record statuses of a response.
pub const STATUSES: [&str; 7] = [
    "created",
    "updated",
    "unchanged",
    "rejected",
    "found",
    "not_found",
    "not_sent",
];

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("broker: {what}"))
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("broker: {what}"))
}

/// One record of a batch: destination fields only (docs/20 §9.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchRecord {
    /// The stable key `cr1-…`, for the object sinks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    /// The structural key, for the EDC sinks (H-225).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structural_key: Option<StructuralKey>,
    /// Field name → the value as the destination expects it.
    pub fields: BTreeMap<String, serde_json::Value>,
}

/// The query of a batch that asks instead of writing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchQuery {
    /// Field the values belong to.
    pub field: String,
    /// Values to look for.
    pub values: Vec<String>,
}

/// A batch built by the worker (docs/20 §9.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    /// `crucible.dest_batch.v1`.
    pub schema: String,
    /// `bat_<n>`.
    pub batch_id: String,
    /// The run that builds it.
    pub run_id: String,
    /// `prod` or `test`.
    pub identity: String,
    /// Digest of the identity it is addressed to.
    pub identity_hash: String,
    /// The sink of docs/03 §14.1.
    pub sink: String,
    /// One of [`OPERATIONS`].
    pub operation: String,
    /// Destination object.
    pub object: String,
    /// Digest of the plan that produced the records.
    pub plan_hash: String,
    /// Tranches the records come from.
    pub tranches: Vec<String>,
    /// Records; empty for a query.
    pub records: Vec<BatchRecord>,
    /// The query of an `exists`, `lookup` or `read_back` batch.
    pub query: Option<BatchQuery>,
}

/// The error of a rejected record; its message never leaves the response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseError {
    /// Destination code.
    pub code: String,
    /// Destination message; it may repeat the values that were sent.
    pub message: String,
}

/// One per-record result of a response (docs/20 §9.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseResult {
    /// The key of the record the result belongs to; for a `lookup`, the value
    /// that was asked for.
    pub idempotency_key: String,
    /// One of [`STATUSES`].
    pub status: String,
    /// Id of the record in V, when the destination returns one.
    #[serde(default)]
    pub remote_id: Option<String>,
    /// The error of a rejected record.
    #[serde(default)]
    pub error: Option<ResponseError>,
}

/// The rate headers of a response (docs/20 §9.2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseRate {
    /// `X-VaultAPI-BurstLimitRemaining`.
    pub burst_remaining: Option<u64>,
    /// `X-VaultAPI-ResponseDelay`, in milliseconds.
    pub response_delay_ms: Option<u64>,
}

/// A response written by the broker (docs/20 §9.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    /// `crucible.dest_response.v1`.
    pub schema: String,
    /// The batch it answers.
    pub batch_id: String,
    /// Digest of the plaintext of the batch.
    pub batch_hash: String,
    /// How many attempts the broker made.
    pub attempts: u32,
    /// The id the broker read from the destination and compared with the
    /// identity (H-215).
    #[serde(default)]
    pub remote_id_checked: Option<String>,
    /// Rate headers.
    #[serde(default)]
    pub rate: Option<ResponseRate>,
    /// Per-record results, in input order.
    pub results: Vec<ResponseResult>,
}

/// The outcome of one record, as the load needs it (docs/22 §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordOutcome {
    /// The key of the record.
    pub key: TargetKey,
    /// What the destination did with it.
    pub status: RecordStatus,
    /// Id of the record in V.
    pub remote_id: Option<RemoteId>,
    /// Digest of the discarded destination message of a rejection.
    pub message_hash: Option<Hash>,
}

/// What the destination did with a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordStatus {
    /// `created` → `LOADED_CREATED`.
    Created,
    /// `updated` → `LOADED_UPDATED`.
    Updated,
    /// `unchanged` → `LOADED_UNCHANGED` (docs/20 §9.2.1).
    Unchanged,
    /// `rejected` → `DEST_REJECTED`.
    Rejected,
    /// `not_sent`: the worker did not send it.
    NotSent,
}

impl RecordStatus {
    /// The `final_row_status` of docs/03 §6.3, for a written record.
    pub const fn final_row_status(self) -> Option<&'static str> {
        match self {
            RecordStatus::Created => Some(crate::ledger::LOADED_CREATED),
            RecordStatus::Updated => Some(crate::ledger::LOADED_UPDATED),
            RecordStatus::Unchanged => Some(crate::ledger::LOADED_UNCHANGED),
            RecordStatus::Rejected | RecordStatus::NotSent => None,
        }
    }
}

/// The destination as GATE 5 needs it: per record, not only per block.
pub trait DestinationWriter {
    /// Maximum records per batch, when the destination declares one.
    fn max_batch_records(&self) -> Option<u32>;

    /// What already exists in the destination, by key.
    fn exists(&self, object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>>;

    /// Writes records of one object in one mode.
    ///
    /// The outcomes come **per response batch** (docs/22 §3.3: one ledger
    /// segment per `DEST_RESPONSE` batch), each inner vector in input order.
    fn write(
        &mut self,
        object: &str,
        mode: LoadMode,
        records: &[Record],
    ) -> Result<Vec<Vec<RecordOutcome>>>;

    /// The rate headers of the last response.
    fn last_rate(&self) -> Option<RateHeaders>;
}

/// The queue of batches and responses on disk.
#[derive(Debug)]
pub struct BrokerQueue {
    batches: PathBuf,
    responses: PathBuf,
    recipient: Recipient,
    identity: AgeIdentity,
    wait: Duration,
}

impl BrokerQueue {
    /// Opens the queue of `dir` (`batches/` and `responses/` inside it).
    pub fn new(dir: &Path, recipient: Recipient, identity: AgeIdentity) -> Result<BrokerQueue> {
        let batches = dir.join("batches");
        let responses = dir.join("responses");
        for directory in [&batches, &responses] {
            std::fs::create_dir_all(directory).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("broker: the queue directory")
            })?;
        }
        Ok(BrokerQueue {
            batches,
            responses,
            recipient,
            identity,
            wait: Duration::from_secs(300),
        })
    }

    /// Sets how long `submit` waits for the response of the broker.
    pub fn with_wait(mut self, wait: Duration) -> BrokerQueue {
        self.wait = wait;
        self
    }

    /// Path of the batch file.
    pub fn batch_path(&self, batch_id: &str) -> PathBuf {
        self.batches.join(format!("{batch_id}.json.age"))
    }

    /// Path of the response file.
    pub fn response_path(&self, batch_id: &str) -> PathBuf {
        self.responses.join(format!("{batch_id}.json.age"))
    }

    /// Writes the batch, waits for its response and checks what it answers.
    pub fn submit(&self, batch: &Batch) -> Result<Response> {
        batch.check()?;
        let bytes = crucible_core::jcs::jcs_of(batch)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("broker: a batch"))?;
        let plaintext_hash = Hash::of(&bytes).to_b3();
        let ciphertext = crucible_core::age::encrypt(&self.recipient, &bytes)?;
        atomic_write(&self.batch_path(&batch.batch_id), &ciphertext)?;

        let path = self.response_path(&batch.batch_id);
        let deadline = Instant::now() + self.wait;
        loop {
            if path.exists() {
                break;
            }
            if Instant::now() >= deadline {
                return Err(CrucibleError::new(ErrorCode::Io)
                    .with_address("broker: the response of a batch did not arrive"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let bytes = std::fs::read(&path)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("broker: a response"))?;
        let plaintext = crucible_core::age::decrypt(&self.identity, &bytes)?;
        let response: Response = serde_json::from_slice(&plaintext)
            .map_err(|_| refused("the response is not a crucible.dest_response.v1"))?;
        if response.schema != RESPONSE_SCHEMA {
            return Err(refused("the response is not a crucible.dest_response.v1"));
        }
        if response.batch_id != batch.batch_id {
            return Err(refused("the response answers another batch"));
        }
        if response.batch_hash != plaintext_hash {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("broker: the response does not answer this batch"));
        }
        for result in &response.results {
            if !STATUSES.contains(&result.status.as_str()) {
                return Err(refused("a per-record status is not of the closed set"));
            }
        }
        Ok(response)
    }
}

impl Batch {
    /// Checks what the worker can check before the broker sees the batch.
    pub fn check(&self) -> Result<()> {
        if self.schema != BATCH_SCHEMA {
            return Err(refused("the batch is not a crucible.dest_batch.v1"));
        }
        let digits = self
            .batch_id
            .strip_prefix("bat_")
            .filter(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()));
        if digits.is_none() {
            return Err(refused("the batch id is bat_<n>"));
        }
        if !OPERATIONS.contains(&self.operation.as_str()) {
            return Err(refused("the operation is not of the closed set"));
        }
        if !matches!(self.identity.as_str(), "prod" | "test") {
            return Err(refused("the identity is prod or test"));
        }
        // H-213: a duplicate key fails the whole batch in the destination.
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for record in &self.records {
            let key = record_key_text(record)?;
            if !seen.insert(key.clone()) {
                return Err(invalid(&format!(
                    "the key {key} is twice in the batch {0}",
                    self.batch_id
                )));
            }
        }
        Ok(())
    }
}

/// The text of the key of a batch record, as a query would carry it.
fn record_key_text(record: &BatchRecord) -> Result<String> {
    match (&record.idempotency_key, &record.structural_key) {
        (Some(key), None) => Ok(key.clone()),
        (None, Some(key)) => Ok(structural_key_text(key)?),
        _ => Err(refused(
            "a record has exactly one of idempotency_key and structural_key",
        )),
    }
}

/// The text of a structural key, as a query carries it: the hexadecimal of
/// its machine form (docs/02 §B.10), which is stable and has no separator to
/// escape.
fn structural_key_text(key: &StructuralKey) -> Result<String> {
    let bytes = key
        .to_machine()
        .map_err(|_| refused("a structural key cannot be encoded"))?;
    Ok(crucible_core::b64::hex_lower(&bytes))
}

/// The text of a target key, as a query carries it.
fn target_key_text(key: &TargetKey) -> Result<String> {
    match key {
        TargetKey::Idempotency(text) => Ok(text.clone()),
        TargetKey::Structural(key) => structural_key_text(key),
    }
}

/// What a [`BrokerSink`] writes, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerSinkConfig {
    /// The identity of the destination.
    pub identity: Identity,
    /// `prod` or `test`, as the batch carries it.
    pub identity_label: String,
    /// The sink of docs/03 §14.1.
    pub sink: String,
    /// The run that loads.
    pub run_id: String,
    /// Digest of the plan that produced the records.
    pub plan_hash: String,
    /// Tranches the records come from.
    pub tranches: Vec<String>,
    /// Maximum records per batch, when the destination declares one.
    pub max_batch_records: Option<u32>,
}

/// A sink that writes through the broker queue.
#[derive(Debug)]
pub struct BrokerSink {
    queue: BrokerQueue,
    identity: Identity,
    /// `prod` or `test`, as the batch carries it.
    identity_label: String,
    sink: String,
    run_id: String,
    plan_hash: String,
    tranches: Vec<String>,
    max_batch_records: Option<u32>,
    /// Batch ids are unique, not reproducible: a rerun is another run.
    counter: AtomicU64,
    last_rate: Option<RateHeaders>,
}

impl BrokerSink {
    /// A sink that writes through `queue` with the declared configuration.
    pub fn new(queue: BrokerQueue, config: BrokerSinkConfig) -> BrokerSink {
        BrokerSink {
            queue,
            identity: config.identity,
            identity_label: config.identity_label,
            sink: config.sink,
            run_id: config.run_id,
            plan_hash: config.plan_hash,
            tranches: config.tranches,
            max_batch_records: config.max_batch_records,
            counter: AtomicU64::new(0),
            last_rate: None,
        }
    }

    fn batch_id(&self) -> String {
        format!("bat_{}", self.counter.fetch_add(1, Ordering::Relaxed))
    }

    fn identity_hash(&self) -> Result<String> {
        Ok(self.identity.identity_hash()?.to_b3())
    }

    fn batch(
        &self,
        operation: &str,
        object: &str,
        records: Vec<BatchRecord>,
        query: Option<BatchQuery>,
    ) -> Result<Batch> {
        Ok(Batch {
            schema: BATCH_SCHEMA.to_string(),
            batch_id: self.batch_id(),
            run_id: self.run_id.clone(),
            identity: self.identity_label.clone(),
            identity_hash: self.identity_hash()?,
            sink: self.sink.clone(),
            operation: operation.to_string(),
            object: object.to_string(),
            plan_hash: self.plan_hash.clone(),
            tranches: self.tranches.clone(),
            records,
            query,
        })
    }

    /// Sends one query batch and returns its results.
    fn ask(
        &self,
        object: &str,
        operation: &str,
        field: &str,
        values: Vec<String>,
    ) -> Result<Vec<ResponseResult>> {
        let batch = self.batch(
            operation,
            object,
            Vec::new(),
            Some(BatchQuery {
                field: field.to_string(),
                values,
            }),
        )?;
        Ok(self.queue.submit(&batch)?.results)
    }

    /// The records of a block as batch records.
    fn batch_records(records: &[Record]) -> Result<Vec<BatchRecord>> {
        let mut out = Vec::with_capacity(records.len());
        for record in records {
            let mut fields = BTreeMap::new();
            for (name, bytes) in &record.fields {
                let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| {
                    invalid("a field of a record is not the JSON the batch schema requires")
                })?;
                fields.insert(name.clone(), value);
            }
            let (idempotency_key, structural_key) = match &record.key {
                TargetKey::Idempotency(key) => (Some(key.clone()), None),
                TargetKey::Structural(key) => (None, Some(key.clone())),
            };
            out.push(BatchRecord {
                idempotency_key,
                structural_key,
                fields,
            });
        }
        Ok(out)
    }
}

impl DestinationWriter for BrokerSink {
    fn max_batch_records(&self) -> Option<u32> {
        self.max_batch_records
    }

    fn exists(&self, object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>> {
        let values: Vec<String> = keys
            .iter()
            .map(target_key_text)
            .collect::<Result<Vec<String>>>()?;
        // `exists` is a query: it needs a sink that can ask.
        let results = self.ask(object, "exists", "idempotency_key", values)?;
        Ok(results
            .into_iter()
            .filter(|result| result.status == "found")
            .map(|result| ExistingRecord {
                key: TargetKey::Idempotency(result.idempotency_key),
                remote_id: result.remote_id.map(RemoteId),
            })
            .collect())
    }

    fn write(
        &mut self,
        object: &str,
        mode: LoadMode,
        records: &[Record],
    ) -> Result<Vec<Vec<RecordOutcome>>> {
        if records.is_empty() {
            return Ok(Vec::new());
        }
        let mut batches: Vec<Vec<RecordOutcome>> = Vec::new();
        let operation = match mode {
            LoadMode::CreateOnly => "create",
            LoadMode::Upsert | LoadMode::ReplaceBlock => "upsert",
            LoadMode::PurgeDest => "delete",
        };
        let batch_records = Self::batch_records(records)?;
        let size = self
            .max_batch_records
            .map(|max| usize::try_from(max).unwrap_or(usize::MAX).max(1))
            .unwrap_or(usize::MAX);
        for (chunk_records, chunk_batch) in batch_records.chunks(size).zip(records.chunks(size)) {
            let mut outcomes: Vec<RecordOutcome> = Vec::with_capacity(chunk_batch.len());
            let batch = self.batch(operation, object, chunk_records.to_vec(), None)?;
            let response = self.queue.submit(&batch)?;
            self.last_rate = response.rate.as_ref().map(|rate| RateHeaders {
                burst_remaining: rate.burst_remaining,
                response_delay_ms: rate.response_delay_ms,
            });
            // The destination answers in input order (H-213); a missing result
            // is a record the destination did not answer.
            for (index, record) in chunk_batch.iter().enumerate() {
                let Some(result) = response.results.get(index) else {
                    return Err(refused(
                        "the response has fewer results than the batch had records",
                    ));
                };
                if result.status == "rejected" && result.error.is_none() {
                    return Err(refused("a rejected record without an error"));
                }
                let status = match result.status.as_str() {
                    "created" => RecordStatus::Created,
                    "updated" => RecordStatus::Updated,
                    "unchanged" => RecordStatus::Unchanged,
                    "rejected" => RecordStatus::Rejected,
                    "not_sent" => RecordStatus::NotSent,
                    other => {
                        return Err(refused(&format!(
                            "the status {other} does not answer a write"
                        )))
                    }
                };
                outcomes.push(RecordOutcome {
                    key: record.key.clone(),
                    status,
                    remote_id: result.remote_id.clone().map(RemoteId),
                    message_hash: result
                        .error
                        .as_ref()
                        .map(|error| Hash::of(error.message.as_bytes())),
                });
            }
            batches.push(outcomes);
        }
        Ok(batches)
    }

    fn last_rate(&self) -> Option<RateHeaders> {
        self.last_rate.clone()
    }
}

impl Sink for BrokerSink {
    fn kind(&self) -> SinkKind {
        SinkKind::Direct
    }

    fn write_block(&mut self, block: &BlockOut, mode: LoadMode) -> Result<WriteReport> {
        let batches = DestinationWriter::write(self, &block.object, mode, &block.records)?;
        let outcomes: Vec<&RecordOutcome> = batches.iter().flatten().collect();
        let sent = outcomes.len() as u64;
        let mut rejected = Vec::new();
        let mut accepted = 0u64;
        for outcome in &outcomes {
            match outcome.status {
                RecordStatus::Rejected => rejected.push(Rejection {
                    key: outcome.key.clone(),
                    status: "rejected".to_string(),
                    message_hash: outcome.message_hash,
                }),
                RecordStatus::NotSent => {}
                _ => accepted += 1,
            }
        }
        Ok(WriteReport {
            block_id: block.block_id.clone(),
            sent,
            accepted,
            rejected,
            bytes_out: sent,
            rate_headers: self.last_rate.clone(),
        })
    }

    fn exists(&self, object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>> {
        DestinationWriter::exists(self, object, keys)
    }

    fn lookup(
        &self,
        object: &str,
        field: &str,
        values: &[CmpForm],
    ) -> Result<Vec<(CmpForm, Vec<RemoteId>)>> {
        let results = self.ask(
            object,
            "lookup",
            field,
            values
                .iter()
                .map(|value| value.as_str().to_string())
                .collect(),
        )?;
        // A lookup may answer several records for one value: they repeat the
        // key of the query.
        let mut found: BTreeMap<String, Vec<RemoteId>> = BTreeMap::new();
        for result in results {
            if result.status == "found" {
                let ids = found.entry(result.idempotency_key).or_default();
                if let Some(remote) = result.remote_id {
                    ids.push(RemoteId(remote));
                }
            }
        }
        Ok(values
            .iter()
            .map(|value| {
                let ids = found.get(value.as_str()).cloned().unwrap_or_default();
                (value.clone(), ids)
            })
            .collect())
    }

    fn read_back(&self, object: &str, keys: &[TargetKey]) -> Result<ReadBack> {
        let values: Vec<String> = keys
            .iter()
            .map(target_key_text)
            .collect::<Result<Vec<String>>>()?;
        let results = self.ask(object, "read_back", "idempotency_key", values)?;
        let mut records = Vec::new();
        let mut missing = Vec::new();
        for key in keys {
            let text = target_key_text(key)?;
            let found = results
                .iter()
                .find(|result| result.idempotency_key == text && result.status == "found");
            match found {
                Some(result) => records.push(ExistingRecord {
                    key: key.clone(),
                    remote_id: result.remote_id.clone().map(RemoteId),
                }),
                None => missing.push(key.clone()),
            }
        }
        Ok(ReadBack { records, missing })
    }

    fn sample_existing(&self, _object: &str, _max_rows: u32) -> Result<Option<Sample>> {
        // The batch schema has no field for a sample: the sink declares
        // `readable_sample = false` for the broker path.
        Ok(None)
    }

    fn change_log(&self, _since: Seq) -> Result<Option<ChangeLog>> {
        // No operation of the closed set reads a change log.
        Ok(None)
    }

    fn identity(&self) -> Result<Identity> {
        Ok(self.identity.clone())
    }
}

#[cfg(test)]
mod tests;
