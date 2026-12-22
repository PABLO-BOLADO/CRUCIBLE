//! `crucible-pipeline`: the source adapters and GATE 1 (docs/01 §3.3).
//!
//! | Module | Contract | Depends on |
//! | --- | --- | --- |
//! | [`source`] | `open(SourceDecl) → Reader` and the adapters below | `core::source` |
//! | [`source::sas`] | SAS XPORT v5, one dataset per source object (docs/04 §1.8) | `core::source` |
//! | [`source::odm`] | CDISC ODM 1.3.2 `ClinicalData`, streamed once (H-224) | `core::source` |
//! | [`source::csv_export`] | CSV export with a declared dialect (`generic_csv`) | `core::source` |
//! | [`source::sqlite`] | SQLite in one read-only transaction | `core::source` |
//! | [`source::parquet`] | the Parquet subset of `core::parquet` | `core::source` |
//! | [`source::profile`] | applies a source profile: which adapter reads which file | `source::*` |
//! | [`package`] | the declaration of a `generic_odm` package (`package.json`) | `core` |
//! | [`consistency`] | the XPT ↔ ODM record-set check of the profile | `source::odm` |
//!
//! Nothing here interprets a value: every adapter delivers RAW cells
//! (docs/02 §A.3) and the mapping from a source type to a RAW type is the
//! fixed, versioned table of [`source::mapping`] (docs/02 §A.3.1 rule 4c).
//!
//! No cell value reaches a log, an error or a panic: the adapters report
//! positions and reason codes only (docs/14 §5).

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod atomic;
pub mod atrest;
pub mod consistency;
pub mod decisions;
pub mod extract;
pub mod gate2;
pub mod gate3;
pub mod gate4;
pub mod materialize;
pub mod package;
pub mod plan;
pub mod scheduler;
pub mod source;
pub mod transform;
