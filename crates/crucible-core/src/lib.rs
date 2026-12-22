//! CRUCIBLE primitives.
//!
//! `crucible-core` is the root of the dependency graph and depends on no other
//! workspace crate (docs/01 §2). It holds the definitions that two
//! implementations must agree on:
//!
//! | Module | Contract | Source |
//! | --- | --- | --- |
//! | [`canonical`] | RAW and INTERP cell encoding, `raw_kind`, `cmp_form` | docs/02 Part A |
//! | [`jcs`] | RFC 8785 canonical JSON for manifests | docs/02 Part C |
//! | [`hash`] | keyed BLAKE3, key derivation, `b3:` digests | docs/02 §A.6-A.7 |
//! | [`merkle`] | root, inclusion proof, verification | docs/20 §1.2.1 |
//! | [`ids`] | `CellAddr`, A1 addresses, block ids, idempotency keys | docs/02 Part B, docs/04 §5.3 |
//! | [`taxonomy`] | the closed enums of the whole system | docs/03, docs/20 §1.1 |
//! | [`config`] | versioned configuration and its canonical hash | docs/14 §2 |
//! | [`contract`] | `TargetContract` and `StudyDesign` | docs/05 §1 |
//! | [`sink`] | `Sink` and `TargetKey` | docs/05 §2 |
//! | [`source`] | `SourceAdapter`, `RowStream` and `source_profile` | docs/01 §3.1, docs/03 §14.2 |
//! | [`encoding`] | the declared source encoding, closed set | docs/02 §A.3.1 rule 5, docs/04 §1.0.1 |
//! | [`age`] | age/X25519 for the files with PHI, one stream per row group | docs/14 §4.2, §10 |
//! | [`csv`] | RFC 4180 reading with a declared dialect | docs/04 §1.8, docs/15 test 38 |
//! | [`tz`] | the pinned time-zone rules shared by the three implementations | docs/21 §0.4.2, §5 |
//! | [`sites`] | the study's site table (`site,name,country,tz`) | docs/23 §2.1 |
//! | [`parquet`] | the Parquet subset of `crucible.parquet_layout.v1` | docs/20 §10 |
//! | [`error`] | the PHI-free error boundary | docs/14 §5.1 |
//! | [`log`] | typed, PHI-free application log records | docs/14 §5 |
//! | [`schema`] | the JSON Schema subset used by `schemas/` | docs/20 |
//!
//! Nothing in this crate reads the clock, uses an unseeded RNG, iterates a
//! `HashMap` or hashes a floating-point value (docs/00 D2, D3).

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod age;
pub mod b64;
pub mod canonical;
pub mod close;
pub mod config;
pub mod contract;
pub mod csv;
pub mod cutover;
pub mod encoding;
pub mod error;
pub mod hash;
pub mod ids;
pub mod jcs;
pub mod log;
pub mod merkle;
pub mod parquet;
pub mod portfolio;
pub mod schema;
pub mod sink;
pub mod sites;
pub mod source;
pub mod taxonomy;
pub mod timefmt;
pub mod tz;

/// Version of this crate, used as `engine_version` in manifests and events
/// (docs/14 §11).
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Unicode version of the normalization tables embedded by the pinned crate.
///
/// The version is set by the crate, never by the configuration: the config
/// only checks it (docs/02 §A.5b).
pub const UNICODE_VERSION: &str = crate::canonical::UNICODE_VERSION;
