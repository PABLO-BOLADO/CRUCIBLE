//! The project ledger per identity (docs/22 §3, H-201).
//!
//! `project/ledger/<identity>/seg-<n>.parquet.age`, **one segment per
//! destination response batch**, hash-chained to the previous one, plus the
//! segment manifest `manifest.json`. The current state of a key is its **last
//! entry across the segments**; a row is never deleted: `purge-dest`,
//! `reset-test` and GATE 5.5 append a new entry for the key with
//! `purged_event` or `readback_event` filled.
//!
//! It carries no cell value and no PHI (docs/20 §8): idempotency keys, ids of
//! V, hashes and states.
//!
//! **What the chain detects.** `verify` recomputes the hash of every segment
//! file on disk and follows the `previous` links: truncating, reordering or
//! rewriting a segment breaks it, without decrypting anything. The hash of the
//! plaintext is recorded as well, so an auditor that holds the identity can
//! also check the content.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::age::{Identity, Recipient};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::parquet::{
    read as parquet_read, write as parquet_write, Column, ColumnType, ParquetFile, Values,
    WriteOptions,
};
use crucible_ledger::fsutil::atomic_write;
use serde::{Deserialize, Serialize};

/// Identifier of the manifest this module writes.
pub const LEDGER_MANIFEST: &str = "crucible.ledger_manifest.v1";

/// The states a row of the ledger may hold (docs/03 §6.3): the ledger records
/// what CRUCIBLE **wrote**.
pub const LOADED_CREATED: &str = "LOADED_CREATED";
/// See [`LOADED_CREATED`].
pub const LOADED_UPDATED: &str = "LOADED_UPDATED";
/// See [`LOADED_CREATED`].
pub const LOADED_UNCHANGED: &str = "LOADED_UNCHANGED";

/// The written states, as the closed enum of docs/03 §6.3.
pub const WRITTEN_STATES: [crucible_core::taxonomy::FinalRowStatus; 3] = [
    crucible_core::taxonomy::FinalRowStatus::LoadedCreated,
    crucible_core::taxonomy::FinalRowStatus::LoadedUpdated,
    crucible_core::taxonomy::FinalRowStatus::LoadedUnchanged,
];

/// The columns of docs/22 §3.2, in the order they are written.
pub const COLUMNS: [&str; 15] = [
    "idempotency_key",
    "object",
    "union_tag",
    "remote_id",
    "run_id",
    "previous_writer_run",
    "extract_hash",
    "plan_hash",
    "exec_hash",
    "policy_hash",
    "final_row_status",
    "b_row_digest",
    "written_event",
    "readback_event",
    "purged_event",
];

/// One row of the ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// The stable key `cr1-…` (docs/04 §5.3); the unique key of the ledger.
    pub idempotency_key: String,
    /// Destination object.
    pub object: String,
    /// Source table of a united object (§2.2).
    pub union_tag: String,
    /// Id of the record in V, read from the destination response.
    pub remote_id: Option<String>,
    /// Last run that wrote it, its reference run.
    pub run_id: String,
    /// The run that had written it before, if any (H-201).
    pub previous_writer_run: Option<String>,
    /// What produced what was written.
    pub extract_hash: String,
    /// See [`LedgerEntry::extract_hash`].
    pub plan_hash: String,
    /// See [`LedgerEntry::extract_hash`].
    pub exec_hash: String,
    /// See [`LedgerEntry::extract_hash`].
    pub policy_hash: String,
    /// `LOADED_CREATED`, `LOADED_UPDATED` or `LOADED_UNCHANGED`.
    pub final_row_status: String,
    /// Keyed digest of the B row as it was sent.
    pub b_row_digest: String,
    /// `event_id` of the `DEST_RESPONSE` that confirmed the write.
    pub written_event: Option<String>,
    /// `event_id` of the GATE 5.5 `READBACK_COMPARED`, when read back.
    pub readback_event: Option<String>,
    /// `event_id` of the `PURGE_EXECUTED` that deleted it from V.
    pub purged_event: Option<String>,
}

impl LedgerEntry {
    /// Checks what the ledger promises: a key, a written state, and no empty
    /// text where a value is present.
    fn check(&self) -> Result<()> {
        let refused = |what: &str| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("ledger: {what}"))
        };
        if self.idempotency_key.is_empty() {
            return Err(refused("an entry without an idempotency key"));
        }
        if !WRITTEN_STATES
            .iter()
            .any(|state| state.as_str() == self.final_row_status)
        {
            return Err(refused(
                "the ledger records what was written: LOADED_CREATED, LOADED_UPDATED or LOADED_UNCHANGED",
            ));
        }
        for (name, value) in [
            ("remote_id", &self.remote_id),
            ("previous_writer_run", &self.previous_writer_run),
            ("written_event", &self.written_event),
            ("readback_event", &self.readback_event),
            ("purged_event", &self.purged_event),
        ] {
            if value.as_deref() == Some("") {
                return Err(refused(&format!("{name} is absent, never an empty text")));
            }
        }
        Ok(())
    }
}

/// One segment of the chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentRef {
    /// 0-based position in the chain.
    pub index: u64,
    /// File name inside the ledger directory.
    pub file: String,
    /// Digest of the encrypted file on disk.
    pub file_hash: String,
    /// Digest of the Parquet bytes before encryption.
    pub plaintext_hash: String,
    /// Digest of the previous segment's file; `None` for the first.
    pub previous: Option<String>,
    /// Number of entries.
    pub entries: usize,
}

/// The segment manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerManifest {
    /// `crucible.ledger_manifest.v1`.
    pub schema: String,
    /// `test` or `prod`.
    pub identity: String,
    /// The live chain, in order.
    pub segments: Vec<SegmentRef>,
    /// Segments replaced by a compaction; their files stay on disk.
    pub superseded: Vec<SegmentRef>,
}

/// The ledger of one identity.
#[derive(Debug)]
pub struct Ledger {
    dir: PathBuf,
    manifest: LedgerManifest,
    recipient: Recipient,
}

impl Ledger {
    /// Opens the ledger of `identity` in `dir`, creating an empty one.
    pub fn open(dir: &Path, identity: &str, recipient: Recipient) -> Result<Ledger> {
        std::fs::create_dir_all(dir)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("ledger: the directory"))?;
        let path = dir.join("manifest.json");
        let manifest = if path.exists() {
            let bytes = std::fs::read(&path)
                .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("ledger: manifest"))?;
            let manifest: LedgerManifest = serde_json::from_slice(&bytes).map_err(|_| {
                CrucibleError::new(ErrorCode::SchemaViolation).with_address("ledger: manifest")
            })?;
            if manifest.schema != LEDGER_MANIFEST || manifest.identity != identity {
                return Err(CrucibleError::new(ErrorCode::SchemaViolation)
                    .with_address("ledger: the manifest is of another schema or identity"));
            }
            manifest
        } else {
            LedgerManifest {
                schema: LEDGER_MANIFEST.to_string(),
                identity: identity.to_string(),
                segments: Vec::new(),
                superseded: Vec::new(),
            }
        };
        Ok(Ledger {
            dir: dir.to_path_buf(),
            manifest,
            recipient,
        })
    }

    /// The identity of this ledger.
    pub fn identity(&self) -> &str {
        &self.manifest.identity
    }

    /// The live chain.
    pub fn segments(&self) -> &[SegmentRef] {
        &self.manifest.segments
    }

    /// The segments a compaction replaced.
    pub fn superseded(&self) -> &[SegmentRef] {
        &self.manifest.superseded
    }

    /// Appends one segment — one destination response batch (H-201).
    pub fn append(&mut self, entries: Vec<LedgerEntry>) -> Result<SegmentRef> {
        if entries.is_empty() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("ledger: a segment without entries"));
        }
        for entry in &entries {
            entry.check()?;
        }
        let index = self
            .manifest
            .segments
            .last()
            .map(|segment| segment.index + 1)
            .unwrap_or(0);
        let previous = self
            .manifest
            .segments
            .last()
            .map(|segment| segment.file_hash.clone());
        let plaintext = parquet_write(&to_columns(&entries), &WriteOptions::default())?;
        let plaintext_hash = Hash::of(&plaintext);
        let ciphertext = crucible_core::age::encrypt(&self.recipient, &plaintext)?;
        let file = format!("seg-{index}.parquet.age");
        atomic_write(&self.dir.join(&file), &ciphertext)?;
        let segment = SegmentRef {
            index,
            file,
            file_hash: Hash::of(&ciphertext).to_b3(),
            plaintext_hash: plaintext_hash.to_b3(),
            previous,
            entries: entries.len(),
        };
        self.manifest.segments.push(segment.clone());
        self.write_manifest()?;
        Ok(segment)
    }

    /// Verifies the chain from the files on disk, without decrypting.
    pub fn verify(&self) -> Result<()> {
        let broken = |what: &str| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!("ledger: {what}"))
        };
        // The chain runs by index across the live segments and the ones a
        // compaction replaced: a compacted segment links to the last one.
        let mut chain: Vec<&SegmentRef> = self
            .manifest
            .segments
            .iter()
            .chain(self.manifest.superseded.iter())
            .collect();
        chain.sort_by_key(|segment| segment.index);
        let mut previous: Option<&str> = None;
        for segment in chain {
            let bytes = std::fs::read(self.dir.join(&segment.file))
                .map_err(|_| broken("a segment of the manifest is not on disk"))?;
            if Hash::of(&bytes).to_b3() != segment.file_hash {
                return Err(broken("a segment does not hash to what the manifest says"));
            }
            if segment.previous.as_deref() != previous {
                return Err(broken("the chain of the segments is broken"));
            }
            previous = Some(segment.file_hash.as_str());
        }
        Ok(())
    }

    /// Reads one segment; the identity must be the one that can decrypt it.
    pub fn read_segment(&self, index: u64, identity: &Identity) -> Result<Vec<LedgerEntry>> {
        let segment = self
            .manifest
            .segments
            .iter()
            .chain(self.manifest.superseded.iter())
            .find(|segment| segment.index == index)
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::NotFound).with_address("ledger: the segment")
            })?;
        let bytes = std::fs::read(self.dir.join(&segment.file))
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("ledger: a segment"))?;
        let plaintext = crucible_core::age::decrypt(identity, &bytes)?;
        if Hash::of(&plaintext).to_b3() != segment.plaintext_hash {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("ledger: the content of a segment"));
        }
        from_columns(&parquet_read(&plaintext)?)
    }

    /// The current state of every key: its **last** entry across the chain.
    pub fn current(&self, identity: &Identity) -> Result<BTreeMap<String, LedgerEntry>> {
        let mut state: BTreeMap<String, LedgerEntry> = BTreeMap::new();
        for segment in &self.manifest.segments {
            for entry in self.read_segment(segment.index, identity)? {
                state.insert(entry.idempotency_key.clone(), entry);
            }
        }
        Ok(state)
    }

    /// Compacts the live chain into one segment, chained to the last one
    /// (docs/22 §3.3). The replaced segments stay on disk as history.
    pub fn compact(&mut self, identity: &Identity) -> Result<SegmentRef> {
        let state = self.current(identity)?;
        if state.is_empty() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("ledger: there is nothing to compact"));
        }
        let entries: Vec<LedgerEntry> = state.into_values().collect();
        let superseded = std::mem::take(&mut self.manifest.segments);
        let previous = superseded.last().map(|segment| segment.file_hash.clone());
        // The new segment keeps the index of the last one plus one, so the
        // chain is never renumbered.
        let index = superseded
            .last()
            .map(|segment| segment.index + 1)
            .unwrap_or(0);
        let plaintext = parquet_write(&to_columns(&entries), &WriteOptions::default())?;
        let plaintext_hash = Hash::of(&plaintext);
        let ciphertext = crucible_core::age::encrypt(&self.recipient, &plaintext)?;
        let file = format!("seg-{index}.parquet.age");
        atomic_write(&self.dir.join(&file), &ciphertext)?;
        let segment = SegmentRef {
            index,
            file,
            file_hash: Hash::of(&ciphertext).to_b3(),
            plaintext_hash: plaintext_hash.to_b3(),
            previous,
            entries: entries.len(),
        };
        self.manifest.segments.push(segment.clone());
        self.manifest.superseded.extend(superseded);
        self.write_manifest()?;
        Ok(segment)
    }

    fn write_manifest(&self) -> Result<()> {
        let bytes = crucible_core::jcs::jcs_of(&self.manifest).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("ledger: the manifest")
        })?;
        atomic_write(&self.dir.join("manifest.json"), &bytes)
    }
}

/// The entries as Parquet columns; an absent value is the empty text.
fn to_columns(entries: &[LedgerEntry]) -> Vec<Column> {
    let text = |values: Vec<String>| Column {
        name: String::new(),
        ty: ColumnType::ByteArray,
        values: Values::ByteArray(values.into_iter().map(String::into_bytes).collect()),
    };
    let optional = |values: Vec<Option<String>>| {
        text(
            values
                .into_iter()
                .map(|value| value.unwrap_or_default())
                .collect(),
        )
    };
    let mut columns = vec![
        text(entries.iter().map(|e| e.idempotency_key.clone()).collect()),
        text(entries.iter().map(|e| e.object.clone()).collect()),
        text(entries.iter().map(|e| e.union_tag.clone()).collect()),
        optional(entries.iter().map(|e| e.remote_id.clone()).collect()),
        text(entries.iter().map(|e| e.run_id.clone()).collect()),
        optional(
            entries
                .iter()
                .map(|e| e.previous_writer_run.clone())
                .collect(),
        ),
        text(entries.iter().map(|e| e.extract_hash.clone()).collect()),
        text(entries.iter().map(|e| e.plan_hash.clone()).collect()),
        text(entries.iter().map(|e| e.exec_hash.clone()).collect()),
        text(entries.iter().map(|e| e.policy_hash.clone()).collect()),
        text(entries.iter().map(|e| e.final_row_status.clone()).collect()),
        text(entries.iter().map(|e| e.b_row_digest.clone()).collect()),
        optional(entries.iter().map(|e| e.written_event.clone()).collect()),
        optional(entries.iter().map(|e| e.readback_event.clone()).collect()),
        optional(entries.iter().map(|e| e.purged_event.clone()).collect()),
    ];
    for (column, name) in columns.iter_mut().zip(COLUMNS) {
        column.name = name.to_string();
    }
    columns
}

/// The entries of a Parquet file written by [`to_columns`].
fn from_columns(file: &ParquetFile) -> Result<Vec<LedgerEntry>> {
    let refused = || {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("ledger: a segment's columns")
    };
    if file.columns.len() != COLUMNS.len() {
        return Err(refused());
    }
    for (column, name) in file.columns.iter().zip(COLUMNS) {
        if column.name != name {
            return Err(refused());
        }
    }
    let rows = file.num_rows;
    let text = |index: usize, row: usize| -> Result<String> {
        match &file.columns[index].values {
            Values::ByteArray(values) => {
                String::from_utf8(values[row].clone()).map_err(|_| refused())
            }
            _ => Err(refused()),
        }
    };
    let optional = |index: usize, row: usize| -> Result<Option<String>> {
        let value = text(index, row)?;
        Ok(if value.is_empty() { None } else { Some(value) })
    };
    let mut entries = Vec::with_capacity(rows);
    for row in 0..rows {
        entries.push(LedgerEntry {
            idempotency_key: text(0, row)?,
            object: text(1, row)?,
            union_tag: text(2, row)?,
            remote_id: optional(3, row)?,
            run_id: text(4, row)?,
            previous_writer_run: optional(5, row)?,
            extract_hash: text(6, row)?,
            plan_hash: text(7, row)?,
            exec_hash: text(8, row)?,
            policy_hash: text(9, row)?,
            final_row_status: text(10, row)?,
            b_row_digest: text(11, row)?,
            written_event: optional(12, row)?,
            readback_event: optional(13, row)?,
            purged_event: optional(14, row)?,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests;
