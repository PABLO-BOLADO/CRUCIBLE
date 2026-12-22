//! GATE 4: the final reconciliation, the package and the lineage closures
//! (docs/04 §4, docs/23 §5.1, docs/20 §11.4 and §11.8).
//!
//! | Module | Contract |
//! | --- | --- |
//! | [`package`] | `sink_edc_migrator_package`: one UTF-8 CSV per form definition, `events.csv` and the `crucible.migrator_package.v1` manifest, with the lint of docs/23 §5.1 |
//! | [`lineage`] | the B ↔ A closure of docs/04 §4.9 and the `crucible.lineage.v1` manifest of docs/20 §11.8 |
//! | [`readback`] | the value-level reconciliation of the study data extract with B (docs/21 §2.4, H-230) |
//! | [`checks`] | the total checks of B against the study design, before anything is sent (docs/04 §4.8) |
//! | [`report`] | the `crucible.report.v1` of docs/04 §4.7: the deterministic JSON that is signed |
//!
//! **Nothing here sends anything**: the package is written to a directory and
//! the target is the vendor's own loader.

pub mod checks;
pub mod lineage;
pub mod package;
pub mod provenance;
pub mod readback;
pub mod report;
