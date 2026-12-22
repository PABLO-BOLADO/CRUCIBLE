//! GATE 5.5 — the closure against the ledger (docs/04 §5.5, docs/22 §3.4).
//!
//! **The two equations of H-190.** The identity equation is computed over the
//! ledger of the identity, not only over the keys of this run:
//!
//! ```text
//! |records in V with prefix cr1- in the plan's objects|
//!     = |ledger rows of the identity without purged_event|
//! ```
//!
//! and the per-run equation counts what this run wrote:
//!
//! ```text
//! |ledger rows written by this run| = created + updated + unchanged
//! ```
//!
//! **What stops the gate.** A record in V with the prefix `cr1-` that is not
//! in the ledger is a write CRUCIBLE did not record; a ledger row without
//! `purged_event` that is not in V is a record deleted outside CRUCIBLE. Both
//! are `READBACK_MISMATCH` and nothing is written.
//!
//! **What it writes when it closes.** One segment that fills `readback_event`
//! on every row read back — and `LOADED_UNCHANGED` on the rows whose value
//! read back equals the digest the ledger held before the call, which is how
//! `sink_edc_api` tells an update from a no-op (docs/20 §9.2.1) — and then the
//! compaction of docs/22 §3.3.
//!
//! **What it does not do.** The value-level reconciliation of docs/04 §5.12
//! and the A → B → V closure of §5.13 are computed by the pipeline
//! (`gate4::readback`, `gate4::lineage`) from the same evidence; this module
//! closes the *ledger*, which is what the two equations need.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::age::Identity as AgeIdentity;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::{FinalRowStatus, ReasonCode};

use crate::gate5::LoadOutcome;
use crate::ledger::{Ledger, LedgerEntry, SegmentRef};

/// What the destination answered when the keys were read back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LedgerReadback {
    /// Keys V has, with the id it reports. The key is the text of the ledger:
    /// `cr1-…`, or the hexadecimal of a structural key.
    pub found: BTreeMap<String, Option<String>>,
    /// Records of the plan's objects that carry the `cr1-` prefix in V;
    /// `None` when the destination does not allow counting by prefix, which
    /// the report declares (docs/22 §3.4).
    pub prefixed_in_v: Option<u64>,
    /// Keys whose value read back equals the digest the ledger held before the
    /// call: `LOADED_UNCHANGED` (docs/20 §9.2.1).
    pub unchanged: BTreeSet<String>,
}

/// What the closure found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostloadOutcome {
    /// Ledger rows of the identity without `purged_event`.
    pub rows_without_purged: u64,
    /// The count V gave, when it can count by prefix.
    pub prefixed_in_v: Option<u64>,
    /// Ledger rows whose last entry is from this run.
    pub written_by_run: u64,
    /// Rows that became `LOADED_UNCHANGED`.
    pub unchanged: u64,
    /// The segment that filled `readback_event`.
    pub readback_segment: SegmentRef,
    /// The compacted segment.
    pub compacted: SegmentRef,
}

fn mismatch(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(ReasonCode::ReadbackMismatch)
        .with_address(format!("gate5.5: {what}"))
}

/// Closes GATE 5.5 against the ledger of the identity.
pub fn close_against_ledger(
    ledger: &mut Ledger,
    age: &AgeIdentity,
    run_id: &str,
    load: &LoadOutcome,
    readback: &LedgerReadback,
    readback_event: &str,
) -> Result<PostloadOutcome> {
    let state: BTreeMap<String, LedgerEntry> = ledger.current(age)?;
    let live: Vec<&LedgerEntry> = state
        .values()
        .filter(|entry| entry.purged_event.is_none())
        .collect();
    let rows_without_purged = live.len() as u64;
    let written_by_run = state
        .values()
        .filter(|entry| entry.run_id == run_id)
        .count() as u64;

    // The per-run equation (H-190).
    if written_by_run != load.written() {
        return Err(mismatch(&format!(
            "this run wrote {written_by_run} rows in the ledger and the load reports {}",
            load.written()
        )));
    }
    // The identity equation, when the destination can count by prefix.
    if let Some(prefixed) = readback.prefixed_in_v {
        if prefixed != rows_without_purged {
            return Err(mismatch(&format!(
                "V has {prefixed} records with the prefix and the ledger has {rows_without_purged} rows"
            )));
        }
    }
    // A ledger row that V does not have: deleted outside CRUCIBLE.
    let mut missing_in_v: Vec<&str> = Vec::new();
    for entry in &live {
        if !readback.found.contains_key(&entry.idempotency_key) {
            missing_in_v.push(entry.idempotency_key.as_str());
        }
    }
    if !missing_in_v.is_empty() {
        return Err(mismatch(&format!(
            "{} ledger rows are not in V",
            missing_in_v.len()
        )));
    }
    // A record of V with the prefix that the ledger does not know.
    let mut unknown_in_v: Vec<&str> = Vec::new();
    for key in readback.found.keys() {
        if key.starts_with("cr1-") && !state.contains_key(key) {
            unknown_in_v.push(key.as_str());
        }
    }
    if !unknown_in_v.is_empty() {
        return Err(mismatch(&format!(
            "{} records of V with the prefix are not in the ledger",
            unknown_in_v.len()
        )));
    }

    // The readback fills `readback_event`, and re-classifies the no-ops.
    let mut entries: Vec<LedgerEntry> = Vec::new();
    let mut unchanged = 0u64;
    for (key, entry) in &state {
        if !readback.found.contains_key(key) {
            continue;
        }
        let mut next = (*entry).clone();
        next.readback_event = Some(readback_event.to_string());
        if readback.unchanged.contains(key)
            && next.final_row_status != FinalRowStatus::LoadedUnchanged.as_str()
        {
            next.final_row_status = FinalRowStatus::LoadedUnchanged.as_str().to_string();
            unchanged += 1;
        }
        entries.push(next);
    }
    let readback_segment = ledger.append(entries)?;
    let compacted = ledger.compact(age)?;
    Ok(PostloadOutcome {
        rows_without_purged,
        prefixed_in_v: readback.prefixed_in_v,
        written_by_run,
        unchanged,
        readback_segment,
        compacted,
    })
}

#[cfg(test)]
mod tests;
