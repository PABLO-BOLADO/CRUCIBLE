//! Contract adapters and sinks (docs/01 §3.5, docs/05 §3-§4).
//!
//! | Module | Contract | Source |
//! | --- | --- | --- |
//! | [`cde`] | reads the CDE-like design file into `StudyDesign`, strictly | docs/05 §1.6, docs/20 §11.6, docs/25 §2.8 |
//! | [`sds`] | reads the rules list of the SDS and its hash | docs/05 §1.6.1, §1.6.5 |
//! | [`edc`] | the `TargetContract` of an EDC sink | docs/05 §1, §1.6.6 |
//! | [`generic`] | the generic object contract, declared in JSON | docs/05 §3, §3.2 |
//! | [`file`] | the contract of a CSV file, from its header | docs/05 §3 |
//! | [`sql`] | the contract of a SQLite database | docs/05 §3 |
//! | [`sinks`] | the declared sinks and their capabilities | docs/05 §4, §1.6.6 |
//! | [`ledger`] | the project ledger per identity, in append-only segments | docs/22 §3, H-201 |
//! | [`broker`] | the worker side of the egress-broker protocol | docs/20 §9, docs/04 §5.0 |
//! | [`gate5`] | the load: order, preconditions, holds and ledger segments | docs/04 §5, docs/22 §3 |
//! | [`gate55`] | the closure against the ledger after the load | docs/04 §5.5, docs/22 §3.4 |
//! | [`edc_api`] | `sink_edc_api`: the calls and limits of the public Clinical Data API | docs/23 §5.2, §4.1 |
//! | [`vault_objects`] | `sink_vault_objects`: the bulk `/vobjects` request and its mapping | docs/23 §5.4, docs/09 §3–§7 |
//! | [`internal`] | `sink_edc_internal`: the interface and its conformance suite | docs/23 §5.3 |
//!
//! The crate depends on `core` and `ledger` only: it never knows `pipeline`
//! or `audit`, and they never know it (docs/01 §2).
//!
//! Nothing here writes to a destination: the contract **describes** the
//! target, the sink writes (docs/05 §1.5).

#![deny(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod broker;
pub mod cde;
pub mod edc;
pub mod edc_api;
pub mod file;
pub mod gate5;
pub mod gate55;
pub mod generic;
pub mod internal;
pub mod ledger;
pub mod sds;
pub mod sinks;
pub mod sql;
pub mod vault_objects;

pub use cde::{
    read_cde, read_cde_file, read_cde_with_sds, write_cde, CDE_FORMAT, CDE_FORMAT_VERSION,
};
pub use edc::EdcContract;
pub use generic::GenericContract;
pub use sds::{read_sds_dir, SdsRules};
pub use sinks::{declaration, edc_capabilities, SinkDeclaration, DECLARED_SINKS};
