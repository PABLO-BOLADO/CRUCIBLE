//! The `Sink` trait and its vocabulary (docs/05 §2).
//!
//! ```text
//! trait Sink {
//!   fn kind(&self) -> SinkKind;                    // Direct | Package (H-223)
//!   fn write_block(&mut self, block: &BlockOut, mode: LoadMode) -> Result<WriteReport>;
//!   fn exists(&self, object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>>;
//!   fn lookup(&self, object: &str, field: &str, values: &[CmpForm]) -> Result<Vec<(CmpForm, Vec<RemoteId>)>>;
//!   fn read_back(&self, object: &str, keys: &[TargetKey]) -> Result<ReadBack>;
//!   fn sample_existing(&self, object: &str, max_rows: u32) -> Result<Option<Sample>>;  // read only
//!   fn change_log(&self, since: Seq) -> Result<Option<ChangeLog>>;
//!   fn identity(&self) -> Result<Identity>;        // includes the remote_id read
//! }
//! ```
//!
//! The signatures are the ones of docs/05 §2. The trait does **not** open
//! connections: it builds requests and hands them to the egress-broker
//! (docs/20 §9). `SinkKind::Package` writes files and never connects.
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-03).** docs/05 names twelve types
//! used by the signature without defining them (`SinkKind`, `BlockOut`,
//! `LoadMode`, `ExistingRecord`, `CmpForm`, `RemoteId`, `ReadBack`, `Sample`,
//! `Seq`, `ChangeLog`, `IdempotencyKey`, `StructuralKey`) and gives no error
//! type. They are defined here as the minimum that carries the documented
//! meaning; `Result` is [`crate::error::Result`], the PHI-free boundary.

use crate::canonical::RawValue;
use crate::contract::Identity;
use crate::error::Result;
use crate::hash::Hash;
use crate::ids::StructuralKey;
use serde::{Deserialize, Serialize};

/// Whether a sink writes through the broker or writes a package (H-223).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SinkKind {
    /// Writes to V through the egress-broker.
    Direct,
    /// Writes a load package to the data root and never connects.
    Package,
}

/// The stable key of a record in the destination (docs/05 §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetKey {
    /// Object sinks: the `cr1-…` idempotency key (docs/04 §5.3).
    Idempotency(String),
    /// EDC sinks: the position in the casebook hierarchy (docs/02 §B.10).
    Structural(StructuralKey),
}

/// Comparison form of a value used in a lookup (docs/02 §A.9).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CmpForm(pub String);

impl CmpForm {
    /// Comparison form of a RAW value, when it has one.
    pub fn of(value: &RawValue) -> Option<CmpForm> {
        crate::canonical::cmp_form(value).ok().map(CmpForm)
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Identifier assigned by the destination.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RemoteId(pub String);

/// How a block is written (docs/04 §5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadMode {
    /// Create only, with a prior existence check.
    CreateOnly,
    /// Upsert by the stable key.
    Upsert,
    /// Replace the block.
    ReplaceBlock,
    /// Delete in the destination: irreversible by default.
    PurgeDest,
}

/// A block prepared for the sink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockOut {
    /// Block identifier, `<object>/b<base36>` (docs/02 §B.3).
    pub block_id: String,
    /// Target object; for the EDC sinks, a form definition.
    pub object: String,
    /// Records, already serialized for the wire.
    pub records: Vec<Record>,
}

/// One record of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The stable key.
    pub key: TargetKey,
    /// Destination fields only: never shadow columns (docs/01 §6.3).
    pub fields: Vec<(String, Vec<u8>)>,
}

/// Result of writing a block (docs/05 §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    /// Block identifier.
    pub block_id: String,
    /// Records sent.
    pub sent: u64,
    /// Records accepted.
    pub accepted: u64,
    /// Records rejected, with the per-record response status.
    pub rejected: Vec<Rejection>,
    /// Bytes written.
    pub bytes_out: u64,
    /// Rate headers, when the destination provides them.
    pub rate_headers: Option<RateHeaders>,
}

/// A rejected record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// The stable key of the record.
    pub key: TargetKey,
    /// Destination status code; never the destination's message, which may
    /// repeat the values that were sent (docs/20 §9.2).
    pub status: String,
    /// Digest of the discarded destination message; `None` when the
    /// destination gave none. Never a digest of something that was not said.
    pub message_hash: Option<Hash>,
}

/// Rate headers of a destination response (docs/20 §9.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateHeaders {
    /// Remaining requests in the burst window.
    pub burst_remaining: Option<u64>,
    /// Delay the destination asked for, in milliseconds.
    pub response_delay_ms: Option<u64>,
}

/// A record that already exists in the destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingRecord {
    /// The stable key.
    pub key: TargetKey,
    /// Destination id.
    pub remote_id: Option<RemoteId>,
}

/// Result of a read-back by target key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadBack {
    /// Records found, in the order of the requested keys.
    pub records: Vec<ExistingRecord>,
    /// Keys that were not found.
    pub missing: Vec<TargetKey>,
}

/// A read-only sample of existing records (GATE 2 and 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// Object the sample was taken from.
    pub object: String,
    /// Rows, ordered by a total key: the sample is deterministic.
    pub rows: u32,
    /// Digest of the sample content; the sample itself carries PHI and lives
    /// encrypted under `v_sample/`.
    pub content_hash: Hash,
}

/// A position in a change log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seq(pub u64);

/// A change-log page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeLog {
    /// First position of the page.
    pub since: Seq,
    /// Next position to ask for.
    pub next: Seq,
    /// Number of entries in the page.
    pub entries: u64,
}

/// The load step, as a pluggable adapter.
pub trait Sink {
    /// Direct or package (H-223).
    fn kind(&self) -> SinkKind;

    /// Writes a block; idempotent by contract (docs/04 §5.3).
    fn write_block(&mut self, block: &BlockOut, mode: LoadMode) -> Result<WriteReport>;

    /// Existence check by key (GATE 4 §4.6 and GATE 5 resume).
    fn exists(&self, object: &str, keys: &[TargetKey]) -> Result<Vec<ExistingRecord>>;

    /// Exhaustive lookup: for each value, every record of V that has it in
    /// that field (0, 1 or several). It never depends on a sample.
    fn lookup(
        &self,
        object: &str,
        field: &str,
        values: &[CmpForm],
    ) -> Result<Vec<(CmpForm, Vec<RemoteId>)>>;

    /// Read-back by target key, not by block id.
    fn read_back(&self, object: &str, keys: &[TargetKey]) -> Result<ReadBack>;

    /// Read-only sample; `None` when `readable_sample = false`.
    fn sample_existing(&self, object: &str, max_rows: u32) -> Result<Option<Sample>>;

    /// Change log; `None` when `exposes_change_log = false`.
    fn change_log(&self, since: Seq) -> Result<Option<ChangeLog>>;

    /// The identity, including the `remote_id` read from the target.
    fn identity(&self) -> Result<Identity>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_modes_use_the_documented_wire_names() {
        assert_eq!(
            serde_json::to_string(&LoadMode::CreateOnly).unwrap(),
            "\"create_only\""
        );
        assert_eq!(
            serde_json::to_string(&LoadMode::Upsert).unwrap(),
            "\"upsert\""
        );
        assert_eq!(
            serde_json::to_string(&LoadMode::ReplaceBlock).unwrap(),
            "\"replace_block\""
        );
        assert_eq!(
            serde_json::to_string(&LoadMode::PurgeDest).unwrap(),
            "\"purge_dest\""
        );
    }

    #[test]
    fn target_key_has_both_forms() {
        let idem = TargetKey::Idempotency("cr1-abc".to_string());
        let structural = TargetKey::Structural(StructuralKey {
            site: "014".to_string(),
            subject: "XP301-014-4471".to_string(),
            event_group: "SCR".to_string(),
            event_group_seq: 1,
            event: "SCR".to_string(),
            form: "DM".to_string(),
            form_seq: 1,
            item_group: "DM".to_string(),
            item_group_seq: 1,
        });
        let a = serde_json::to_string(&idem).unwrap();
        let b = serde_json::to_string(&structural).unwrap();
        assert!(a.contains("Idempotency"));
        assert!(b.contains("Structural"));
        assert_eq!(serde_json::from_str::<TargetKey>(&a).unwrap(), idem);
        assert_eq!(serde_json::from_str::<TargetKey>(&b).unwrap(), structural);
    }

    #[test]
    fn cmp_form_comes_from_the_raw_layer() {
        assert_eq!(
            CmpForm::of(&RawValue::Int(4471)),
            Some(CmpForm("4471".to_string()))
        );
        assert_eq!(CmpForm::of(&RawValue::Null), None);
    }
}
