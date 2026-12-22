//! The audit event (`crucible.event.v1`, docs/20 §1).
//!
//! One JSONL line in `audit/chains/<chain>.jsonl`:
//!
//! ```jsonc
//! {
//!   "schema": "crucible.event.v1",
//!   "event_id": "evt_w03-1842",
//!   "chain": "w03",
//!   "seq": 1842,
//!   "prev": "b3:…",
//!   "caused_by": ["evt_coord-912"],
//!   "ts_unix_ms": 1765010040123,
//!   "project_id": "prj_xp-301",
//!   "run_id": "run_3",
//!   "gate": "GATE_3_TRANSFORMATION",
//!   "kind": "TRANCHE_WRITTEN",
//!   "actor": null,
//!   "subject": { "tranche": "VS/VS/b0/T1" },
//!   "data": { "manifest": "b3:…", "rows": 61212 },
//!   "reason_code": null,
//!   "signature": null
//! }
//! ```
//!
//! * `hash(event) = BLAKE3(JCS(event))`; the next event's `prev` is that hash.
//! * **It never contains cell values** (docs/14 §5): only digests, counts and
//!   addresses.
//! * `ts_unix_ms` is metadata and never enters the hash of a **data** artifact
//!   (docs/20 §0, H-22); it is part of the event, whose integrity comes from
//!   the chain.

use crate::sign::{Signature, VerifyingKey};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::ids::event_id;
use crucible_core::jcs;
use crucible_core::taxonomy::{ChainName, EventKind, GateId, ReasonCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Schema tag of the event.
pub const EVENT_SCHEMA: &str = "crucible.event.v1";

/// Domain of the signature of an event: it never verifies as an artifact.
pub const EVENT_SIGNATURE_DOMAIN: &str = "crucible event v1";

/// The actor of a human action, taken by the engine host from the pipe
/// client's token at `SecurityIdentification` level; never sent by the client
/// (docs/20 §0, §7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    /// Windows SID, e.g. `S-1-5-21-…`.
    pub sid: String,
    /// `DOMAIN\user`.
    pub name: String,
}

/// An audit event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Schema tag; always [`EVENT_SCHEMA`].
    pub schema: String,
    /// `evt_<chain>-<seq>`: the position in its chain (docs/20 §0.2).
    pub event_id: String,
    /// Chain name.
    pub chain: String,
    /// Position in the chain, from 1, no gaps.
    pub seq: u64,
    /// Hash of the previous event; for the first one, the chain binding
    /// (docs/20 §1.2.2).
    pub prev: Hash,
    /// Causality across chains.
    pub caused_by: Vec<String>,
    /// Metadata: never enters any data hash.
    pub ts_unix_ms: i64,
    /// Project; `null` in the `portfolio` chain.
    pub project_id: Option<String>,
    /// Run; `null` in the `project` and `portfolio` chains.
    pub run_id: Option<String>,
    /// Gate the event belongs to.
    pub gate: Option<GateId>,
    /// Closed enum of what happened.
    pub kind: EventKind,
    /// The actor, for a human action.
    pub actor: Option<Actor>,
    /// What the event is about.
    pub subject: Value,
    /// Counts, digests and addresses; never a cell value.
    pub data: Value,
    /// `reason_code` of docs/03 §5, when the event carries one.
    pub reason_code: Option<ReasonCode>,
    /// Reserved for the personal signature of the target model (docs/14 §1.3).
    pub signature: Option<String>,
}

impl Event {
    /// Canonical bytes of the event: its JCS form.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        let value = jcs::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("event canonical bytes")
        })?;
        jcs::jcs(&value).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("event canonical bytes")
        })
    }

    /// `hash(event) = BLAKE3(JCS(event))` (docs/20 §1).
    pub fn hash(&self) -> Result<Hash> {
        Ok(Hash::of(&self.canonical_bytes()?))
    }

    /// What the installation signs: a domain and the hash of the event without
    /// its signature. The hash covers `prev`, so a signature binds the event to
    /// its place in the chain.
    pub fn signed_payload(&self) -> Result<Vec<u8>> {
        let mut unsigned = self.clone();
        unsigned.signature = None;
        let mut payload = EVENT_SIGNATURE_DOMAIN.as_bytes().to_vec();
        payload.push(0x00);
        payload.extend_from_slice(unsigned.hash()?.as_bytes());
        Ok(payload)
    }

    /// Checks the signature of the event. An event without one fails.
    pub fn verify_signature(&self, key: &VerifyingKey) -> Result<()> {
        let refused = || {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::HashMismatch)
                .with_address(format!("chain seq {}: the signature", self.seq))
        };
        let text = self.signature.as_deref().ok_or_else(refused)?;
        let signature = Signature::from_text(text).map_err(|_| refused())?;
        key.verify_strict(&self.signed_payload()?, &signature)
            .map_err(|_| refused())
    }

    /// The JSONL line of the event, with its trailing `\n`.
    pub fn to_line(&self) -> Result<Vec<u8>> {
        let mut line = self.canonical_bytes()?;
        line.push(b'\n');
        Ok(line)
    }

    /// Parses one JSONL line and checks the fields the chain depends on.
    pub fn from_line(line: &[u8]) -> Result<Event> {
        let event: Event = serde_json::from_slice(line).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("event line")
        })?;
        event.check_shape()?;
        Ok(event)
    }

    /// Checks the invariants that do not need the chain: schema tag, event id,
    /// chain name and sequence.
    pub fn check_shape(&self) -> Result<()> {
        if self.schema != EVENT_SCHEMA {
            return Err(CrucibleError::new(ErrorCode::SchemaViolation).with_address("event.schema"));
        }
        if self.seq == 0 {
            return Err(CrucibleError::new(ErrorCode::SchemaViolation).with_address("event.seq"));
        }
        if !self.subject.is_object() || !self.data.is_object() {
            return Err(CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address("event.subject/event.data"));
        }
        let expected = event_id(&self.chain, self.seq);
        if self.event_id != expected {
            return Err(
                CrucibleError::new(ErrorCode::SchemaViolation).with_address("event.event_id")
            );
        }
        if ChainName::parse(&self.chain).is_none() {
            return Err(CrucibleError::new(ErrorCode::SchemaViolation).with_address("event.chain"));
        }
        Ok(())
    }
}

/// A draft event: everything the writer decides, without the position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDraft {
    /// Gate the event belongs to.
    pub gate: Option<GateId>,
    /// What happened.
    pub kind: EventKind,
    /// The actor, for a human action.
    pub actor: Option<Actor>,
    /// What the event is about.
    pub subject: Value,
    /// Counts, digests and addresses.
    pub data: Value,
    /// `reason_code`.
    pub reason_code: Option<ReasonCode>,
    /// Causality across chains.
    pub caused_by: Vec<String>,
    /// Time in milliseconds since the epoch: **metadata only**.
    pub ts_unix_ms: i64,
}

impl EventDraft {
    /// A draft with the minimum fields.
    pub fn new(kind: EventKind, subject: Value, data: Value, ts_unix_ms: i64) -> Self {
        EventDraft {
            gate: None,
            kind,
            actor: None,
            subject,
            data,
            reason_code: None,
            caused_by: Vec::new(),
            ts_unix_ms,
        }
    }

    /// Sets the gate.
    pub fn gate(mut self, gate: GateId) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Sets the actor.
    pub fn actor(mut self, actor: Actor) -> Self {
        self.actor = Some(actor);
        self
    }

    /// Sets the reason code.
    pub fn reason(mut self, reason: ReasonCode) -> Self {
        self.reason_code = Some(reason);
        self
    }

    /// Adds a causal predecessor.
    pub fn caused_by(mut self, event: impl Into<String>) -> Self {
        self.caused_by.push(event.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event() -> Event {
        Event {
            schema: EVENT_SCHEMA.to_string(),
            event_id: "evt_project-1".to_string(),
            chain: "project".to_string(),
            seq: 1,
            prev: Hash::of(b"prev"),
            caused_by: vec![],
            ts_unix_ms: 1_765_010_040_123,
            project_id: Some("prj_xp-301".to_string()),
            run_id: None,
            gate: Some(GateId::Preconditions),
            kind: EventKind::PreconditionChecked,
            actor: None,
            subject: json!({}),
            data: json!({ "assertions": 5 }),
            reason_code: None,
            signature: None,
        }
    }

    #[test]
    fn hash_is_over_the_canonical_form() {
        let a = event();
        let mut b = a.clone();
        // Reordering the struct fields cannot change the hash: JCS sorts keys.
        b.data = json!({ "assertions": 5 });
        assert_eq!(a.hash().unwrap(), b.hash().unwrap());
        // Changing a field changes it.
        b.ts_unix_ms += 1;
        assert_ne!(a.hash().unwrap(), b.hash().unwrap());
    }

    #[test]
    fn a_line_round_trips() {
        let original = event();
        let line = original.to_line().unwrap();
        assert_eq!(line.last(), Some(&b'\n'));
        let parsed = Event::from_line(&line[..line.len() - 1]).unwrap();
        assert_eq!(parsed, original);
    }

    #[test]
    fn shape_is_checked() {
        let mut bad = event();
        bad.event_id = "evt_project-2".to_string();
        assert!(bad.check_shape().is_err());

        let mut bad = event();
        bad.seq = 0;
        assert!(bad.check_shape().is_err());

        let mut bad = event();
        bad.schema = "crucible.event.v2".to_string();
        assert!(bad.check_shape().is_err());

        let mut bad = event();
        bad.data = json!([1, 2]);
        assert!(bad.check_shape().is_err());

        let mut bad = event();
        bad.chain = "nope".to_string();
        assert!(bad.check_shape().is_err());
    }

    #[test]
    fn floats_are_refused_by_the_canonical_form() {
        let mut bad = event();
        bad.data = json!({ "ratio": 0.5 });
        assert!(bad.canonical_bytes().is_err());
    }

    #[test]
    fn non_ascii_keys_are_refused() {
        let mut bad = event();
        bad.data = json!({ "años": 1 });
        assert!(bad.canonical_bytes().is_err());
    }
}
