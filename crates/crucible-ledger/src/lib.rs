//! CRUCIBLE audit chains, manifests, signing and external anchors.
//!
//! | Module | Contract | Source |
//! | --- | --- | --- |
//! | [`event`] | `crucible.event.v1` | docs/20 §1 |
//! | [`chain`] | `append(Event)`, `verify(Chain)` | docs/20 §1.2.2, docs/01 §6.1-§6.2 |
//! | [`anchor`] | global root, external anchor | docs/20 §1.2.3-§1.2.4 |
//! | [`manifest`] | `seal(Manifest)`, `verify(Manifest)` | docs/20 §0.1, docs/01 §3.2 |
//! | [`sign`] | `sign`, `verify_strict` (Ed25519) | docs/01 §3.2, docs/14 §4.3 |
//! | [`fsutil`] | the write rules on NTFS | docs/01 §6.2 |
//!
//! **Log separation (docs/14 §5).** This crate is the **audit log**: chained,
//! signed JSONL, evidence, never deleted. The **application log** is
//! `crucible_core::log`: typed, no PHI, rotated. The application log
//! references audit events by `event_id` and never duplicates them.
//!
//! Chains are **sharded** (docs/01 §6.1): a single hash chain would serialize
//! every write. Each chain is verified separately and the global root is the
//! Merkle tree of the heads in byte order of the chain name.

#![deny(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod anchor;
pub mod chain;
pub mod event;
pub mod fsutil;
pub mod manifest;
pub mod sign;

pub use anchor::{anchor, global_root, short_code, verify_anchor, Anchor, ChainHeadRef};
pub use chain::{first_prev, verify_file, Chain, ChainHead, ChainReport, TornTail};
pub use event::{Actor, Event, EventDraft, EVENT_SCHEMA};
pub use manifest::{artifact_hash, from_value, seal, verify, Sealed};
pub use sign::{Signature, SigningKey, VerifyingKey, SIGNATURE_DOMAIN};

// The chain name is the one piece of the taxonomy the ledger cannot work
// without; it is re-exported so that a writer does not have to reach into
// `crucible-core` for it.
pub use crucible_core::taxonomy::ChainName;
