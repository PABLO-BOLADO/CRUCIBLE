//! GATE 3: transformation by tranches and the two auditors (docs/04 §3).
//!
//! | Module | Contract |
//! | --- | --- |
//! | [`transform`] | the rows of B in the casebook model, with the structural key, the sequences, the item formats and the shadow columns (docs/04 §3.2–§3.3, §3.8) |
//! | [`coverage`] | the A→B and B→A coverage matrices and their invariants (docs/04 §7.1, tests 3 and 4) |
//! | [`tranche`] | the tranche manifests with `plan_hash`, `policy_hash`, `exec_hash`, the control totals and the Merkle root (docs/04 §3.2, §3.4, §3.6) |
//! | [`audit`] | Auditor 1 in flight, the blind Auditor 2 with the commitment and the reveal, the arbitration and the three-way decision (docs/04 §3.7, §3.2.1–§3.2.5) |
//! | [`writer`] | `B/blocks/` and `B/held/`, written through a temporary file and an atomic rename so that GATE 3 is resumable (docs/04 §3.2) |
//! | [`row_outcome`] | the outcome of every source row and the closed proofs of a `SKIP` (docs/03 §2.5, docs/04 §3.5, H-250, test 110) |
//! | [`rowmap`] | the named cells of a row of B, kept in one allocation per map (W0) |
//!
//! **D16 and H-250.** A row that does not reach B is **held**, never dropped:
//! it goes to `B/held/` with its disposition and its reason, and it waits for
//! an explicit decision.

pub mod audit;
pub mod coverage;
pub mod events;
pub mod row_outcome;
pub mod rowmap;
pub mod tranche;
pub mod transform;
pub mod writer;
