//! GATE 2: evaluation, plan, dry run and the triage of H-249 (docs/04 §2).
//!
//! | Module | Contract |
//! | --- | --- |
//! | [`read`] | the extract as GATE 2 reads it: profile, distinct values, snapshot (docs/04 §2.0) |
//! | [`scoring`] | the score of a (column, field) pair, in basis points (docs/04 §2.5) |
//! | [`assign`] | Jonker-Volgenant with the canonical assignment and the margins (docs/04 §2.6) |

pub mod assign;
pub mod build;
pub mod design_change;
pub mod design_sink;
pub mod dryrun;
pub mod propose;
pub mod read;
pub mod scoring;
pub mod search;
pub mod template;
pub mod triage;

pub use assign::{assign, Assignment, AssignmentOutcome};
pub use scoring::{score, ColumnProfile, Component, FieldProfile, Gate, Score, SourceType};
