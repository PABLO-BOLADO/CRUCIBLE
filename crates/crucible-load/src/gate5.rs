//! GATE 5 — the load (docs/04 §5, docs/22 §3).
//!
//! **What this module is.** The mechanical heart of the load: the topological
//! order, the preconditions, the write loop with its resumption and its
//! holds, and one ledger segment per destination response batch (H-201). It
//! knows nothing of the network: the destination is a
//! [`DestinationWriter`](crate::broker::DestinationWriter), which in
//! production is the broker queue and in a test is a double.
//!
//! **What it refuses.**
//!
//! * a destination whose identity is not the approved one (docs/04 §5.1);
//! * a tranche manifest that is not in the set sign-off 2 signed;
//! * a load in production without a `GO` decision (docs/22 §9, H-189);
//! * an object of a cycle whose mode is `create_only` (H-120).
//!
//! **Rows that do not reach V are not losses (H-250).** A record the
//! destination rejects, or one held because it already exists under
//! `create_only`, is a **hold** with its reason: it is fixed and loaded by a
//! corrective child run (§5.8) before the close act.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::age::Identity as AgeIdentity;
use crucible_core::contract::Identity;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::sink::{BlockOut, LoadMode, RateHeaders, Record, TargetKey};
use crucible_core::taxonomy::{FinalRowStatus, ReasonCode};

use crate::broker::{DestinationWriter, RecordStatus};
use crate::ledger::{Ledger, LedgerEntry, SegmentRef};

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed).with_address(format!("gate5: {what}"))
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("gate5: {what}"))
}

/// The go/no-go decision of the cutover (docs/22 §9.4, H-189).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoNoGo {
    /// The load may start.
    Go,
    /// The load does not start.
    NoGo,
}

/// The load of one object, in the order the request gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectLoad {
    /// Destination object.
    pub object: String,
    /// Source table of a united object (§2.2).
    pub union_tag: String,
    /// How its records are written (docs/04 §5.4).
    pub mode: LoadMode,
    /// Its sealed blocks.
    pub blocks: Vec<BlockOut>,
}

/// What one load sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadRequest {
    /// The run that loads.
    pub run_id: String,
    /// `prod` or `test`.
    pub identity: String,
    /// What produced what is written.
    pub extract_hash: String,
    /// See [`LoadRequest::extract_hash`].
    pub plan_hash: String,
    /// See [`LoadRequest::extract_hash`].
    pub exec_hash: String,
    /// See [`LoadRequest::extract_hash`].
    pub policy_hash: String,
    /// The objects, **already in topological order** ([`topological_order`]).
    pub objects: Vec<ObjectLoad>,
    /// `true` when the load resumes after a cut: what already exists in the
    /// destination is not sent again (docs/04 §5.5).
    pub resume: bool,
}

/// A record that did not reach V, with its state and its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hold {
    /// The key of the record.
    pub key: TargetKey,
    /// `HELD` or `DEST_REJECTED` (docs/03 §6.3).
    pub status: FinalRowStatus,
    /// Why it is held, when the hold has a reason code: a collision under
    /// `create_only`, a modification since the load.
    pub reason: Option<ReasonCode>,
}

/// What one object delivered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObjectOutcome {
    /// Destination object.
    pub object: String,
    /// `LOADED_CREATED`.
    pub created: u64,
    /// `LOADED_UPDATED`.
    pub updated: u64,
    /// `LOADED_UNCHANGED`.
    pub unchanged: u64,
    /// `DEST_REJECTED`.
    pub rejected: u64,
    /// Held before being sent.
    pub held: u64,
    /// Not sent because the destination already had it (a resumption).
    pub not_resent: u64,
}

impl ObjectOutcome {
    /// The per-run equation of docs/22 §3.4: what this run wrote.
    pub fn written(&self) -> u64 {
        self.created + self.updated + self.unchanged
    }
}

/// What one load delivered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadOutcome {
    /// Per object, in load order.
    pub objects: Vec<ObjectOutcome>,
    /// The ledger segments appended, one per response batch.
    pub segments: Vec<SegmentRef>,
    /// The records that did not reach V.
    pub holds: Vec<Hold>,
    /// The rate headers of the responses, in order.
    pub rate: Vec<RateHeaders>,
}

impl LoadOutcome {
    /// Rows written by this run.
    pub fn written(&self) -> u64 {
        self.objects.iter().map(ObjectOutcome::written).sum()
    }
}

/// The order of the objects, and the second pass when the relations cycle.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadOrder {
    /// Objects to load first, parents before children.
    pub first: Vec<String>,
    /// Objects of a cycle: loaded with a null reference, then filled by a
    /// second pass in `upsert` (docs/04 §5.2).
    pub second: Vec<String>,
}

/// The order of the objects from the relations of the contract and the
/// `resolve_ref` of the plan.
///
/// `relations` are `(referenced, referencing)`: the referenced object is
/// loaded first. Objects are tied by name, so the order is deterministic.
///
/// **A cycle is broken, not refused** (docs/04 §5.2): when nothing is ready,
/// the first object by name is loaded anyway — its reference stays null — and
/// it is listed in [`LoadOrder::second`], which the caller loads again in
/// `upsert` to fill the reference. Everything downstream of the cycle follows
/// in the first pass, because the object it depends on now exists.
pub fn topological_order(objects: &[String], relations: &[(String, String)]) -> Result<LoadOrder> {
    let mut known: BTreeSet<&str> = BTreeSet::new();
    for object in objects {
        if !known.insert(object.as_str()) {
            return Err(invalid("an object is declared twice"));
        }
    }
    for (referenced, referencing) in relations {
        if !known.contains(referenced.as_str()) || !known.contains(referencing.as_str()) {
            return Err(invalid("a relation names an object that is not loaded"));
        }
    }
    // Kahn's algorithm over the objects still waiting, in name order; when it
    // stalls, the first waiting object breaks the cycle.
    let mut waiting: BTreeSet<String> = objects.iter().cloned().collect();
    let mut first: Vec<String> = Vec::new();
    let mut second: Vec<String> = Vec::new();
    loop {
        let ready: Vec<String> = waiting
            .iter()
            .filter(|object| {
                !relations.iter().any(|(referenced, referencing)| {
                    referencing == *object && waiting.contains(referenced)
                })
            })
            .cloned()
            .collect();
        if !ready.is_empty() {
            for object in ready {
                waiting.remove(&object);
                first.push(object);
            }
            continue;
        }
        let Some(breaker) = waiting.iter().next().cloned() else {
            break;
        };
        waiting.remove(&breaker);
        first.push(breaker.clone());
        second.push(breaker);
    }
    Ok(LoadOrder { first, second })
}

/// A cycle forces `upsert` (H-120): the second pass updates what the first
/// one created, and `create_only` does not update.
pub fn check_cycle_modes(order: &LoadOrder, modes: &BTreeMap<String, LoadMode>) -> Result<()> {
    for object in &order.second {
        if matches!(modes.get(object), Some(LoadMode::CreateOnly)) {
            return Err(refused(
                "an object of a cycle has mode create_only, which cannot be updated by the second pass",
            ));
        }
    }
    Ok(())
}

/// The destination must be the identity approved at sign-off (docs/04 §5.1).
pub fn check_identity(expected: &Identity, actual: &Identity) -> Result<()> {
    if expected.remote_id.is_none() || expected.remote_id != actual.remote_id {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::IdentityMismatch)
            .with_address("gate5: the destination is not the approved identity"));
    }
    if expected.api_version != actual.api_version {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::ContractDrift)
            .with_address("gate5: the destination pins another API version"));
    }
    Ok(())
}

/// Every tranche manifest to load must belong to the set whose Merkle root
/// sign-off 2 signed (docs/04 §5.1, H-210a).
pub fn check_manifest_membership(manifests: &[Hash], signed_root: &Hash) -> Result<()> {
    let root = crucible_core::merkle::root_of_hashes(manifests);
    if &root != signed_root {
        return Err(refused(
            "the manifests to load are not the set that sign-off 2 signed",
        ));
    }
    Ok(())
}

/// A production load needs the `GO` of the cutover (docs/22 §9, H-189).
pub fn check_cutover(identity: &str, decision: Option<GoNoGo>) -> Result<()> {
    if identity == "prod" && decision != Some(GoNoGo::Go) {
        return Err(refused(
            "a production load needs the GO of the cutover (docs/22 §9)",
        ));
    }
    Ok(())
}

/// The digest of the B row as it was sent (docs/22 §3.2): the fields in name
/// order, each with its length.
pub fn b_row_digest(record: &Record) -> Hash {
    let mut fields: Vec<&(String, Vec<u8>)> = record.fields.iter().collect();
    fields.sort_by(|left, right| left.0.cmp(&right.0));
    let mut bytes: Vec<u8> = Vec::new();
    for (name, value) in fields {
        bytes.extend_from_slice(&(name.len() as u32).to_be_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&(value.len() as u32).to_be_bytes());
        bytes.extend_from_slice(value);
    }
    Hash::of(&bytes)
}

/// The text of a key, as the ledger and the queries carry it.
fn key_text(key: &TargetKey) -> String {
    match key {
        TargetKey::Idempotency(text) => text.clone(),
        TargetKey::Structural(key) => {
            let bytes = key.to_machine().unwrap_or_default();
            crucible_core::b64::hex_lower(&bytes)
        }
    }
}

/// Loads every object of the request, in order, and records what it wrote.
pub fn run(
    sink: &mut dyn DestinationWriter,
    request: &LoadRequest,
    ledger: &mut Ledger,
    age_identity: &AgeIdentity,
) -> Result<LoadOutcome> {
    if !matches!(request.identity.as_str(), "prod" | "test") {
        return Err(invalid("the identity is prod or test"));
    }
    if ledger.identity() != request.identity {
        return Err(invalid("the ledger is of another identity"));
    }
    // The identity's memory: what a previous run wrote.
    let previous: BTreeMap<String, LedgerEntry> = ledger.current(age_identity)?;
    let mut outcome = LoadOutcome::default();

    for object in &request.objects {
        let mut counts = ObjectOutcome {
            object: object.object.clone(),
            ..ObjectOutcome::default()
        };
        for block in &object.blocks {
            let keys: Vec<TargetKey> = block.records.iter().map(|r| r.key.clone()).collect();
            let ask = request.resume || object.mode == LoadMode::CreateOnly;
            let existing: BTreeSet<String> = if ask {
                sink.exists(&object.object, &keys)?
                    .into_iter()
                    .map(|record| key_text(&record.key))
                    .collect()
            } else {
                BTreeSet::new()
            };
            let mut to_send: Vec<Record> = Vec::new();
            let mut by_key: BTreeMap<String, &Record> = BTreeMap::new();
            for record in &block.records {
                let text = key_text(&record.key);
                if existing.contains(&text) {
                    if request.resume {
                        counts.not_resent += 1;
                    } else {
                        counts.held += 1;
                        outcome.holds.push(Hold {
                            key: record.key.clone(),
                            status: FinalRowStatus::Held,
                            reason: Some(ReasonCode::DestCollision),
                        });
                    }
                    continue;
                }
                by_key.insert(text, record);
                to_send.push(record.clone());
            }
            if to_send.is_empty() {
                continue;
            }
            let batches = sink.write(&object.object, object.mode, &to_send)?;
            for batch in batches {
                let mut entries: Vec<LedgerEntry> = Vec::new();
                for record_outcome in &batch {
                    let text = key_text(&record_outcome.key);
                    match record_outcome.status {
                        RecordStatus::Created | RecordStatus::Updated | RecordStatus::Unchanged => {
                            let Some(record) = by_key.get(&text) else {
                                return Err(CrucibleError::new(ErrorCode::Internal)
                                    .with_address("gate5: an outcome of an unknown record"));
                            };
                            let Some(status) = record_outcome.status.final_row_status() else {
                                return Err(CrucibleError::new(ErrorCode::Internal)
                                    .with_address("gate5: a written record without a status"));
                            };
                            let status = FinalRowStatus::parse(status).ok_or_else(|| {
                                CrucibleError::new(ErrorCode::Internal)
                                    .with_address("gate5: a status that is not of docs/03 §6.3")
                            })?;
                            match record_outcome.status {
                                RecordStatus::Created => counts.created += 1,
                                RecordStatus::Updated => counts.updated += 1,
                                _ => counts.unchanged += 1,
                            }
                            entries.push(LedgerEntry {
                                idempotency_key: text.clone(),
                                object: object.object.clone(),
                                union_tag: object.union_tag.clone(),
                                remote_id: record_outcome
                                    .remote_id
                                    .as_ref()
                                    .map(|remote| remote.0.clone()),
                                run_id: request.run_id.clone(),
                                previous_writer_run: previous
                                    .get(&text)
                                    .map(|entry| entry.run_id.clone()),
                                extract_hash: request.extract_hash.clone(),
                                plan_hash: request.plan_hash.clone(),
                                exec_hash: request.exec_hash.clone(),
                                policy_hash: request.policy_hash.clone(),
                                final_row_status: status.as_str().to_string(),
                                b_row_digest: b_row_digest(record).to_b3(),
                                written_event: None,
                                readback_event: None,
                                purged_event: None,
                            });
                        }
                        RecordStatus::Rejected => {
                            counts.rejected += 1;
                            outcome.holds.push(Hold {
                                key: record_outcome.key.clone(),
                                status: FinalRowStatus::DestRejected,
                                reason: None,
                            });
                        }
                        RecordStatus::NotSent => counts.not_resent += 1,
                    }
                }
                if !entries.is_empty() {
                    // One segment per response batch (docs/22 §3.3, H-201).
                    outcome.segments.push(ledger.append(entries)?);
                }
            }
            if let Some(rate) = sink.last_rate() {
                outcome.rate.push(rate);
            }
        }
        outcome.objects.push(counts);
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests;
