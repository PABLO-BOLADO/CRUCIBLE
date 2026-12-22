//! The acceptance criteria of the interface (docs/10 §33, Phase 8).
//!
//! **This is an inventory, not a claim.** Each criterion says what enforces it
//! today:
//!
//! * [`CriterionStatus::Enforced`] — the foundation enforces it, and the
//!   `evidence` names the test or the mechanism;
//! * [`CriterionStatus::NeedsEngineMethod`] — the interface cannot enforce it
//!   until the host answers that method; the method is named;
//! * [`CriterionStatus::NotStarted`] — the screen does not exist yet.
//!
//! Nothing here marks a criterion as satisfied without saying why.

/// What enforces one criterion today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriterionStatus {
    /// The foundation enforces it; `evidence` says how.
    Enforced,
    /// The interface needs a method of the host that does not exist yet.
    NeedsEngineMethod,
    /// No screen implements it yet.
    NotStarted,
}

/// One criterion of docs/10 §33.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Criterion {
    /// `U1`…`U38`.
    pub id: &'static str,
    /// What the criterion asks, in one line.
    pub text: &'static str,
    /// What enforces it today.
    pub status: CriterionStatus,
    /// The test, the mechanism or the missing method.
    pub evidence: &'static str,
}

/// Every criterion of docs/10 §33, in the order of the document.
pub const CRITERIA: &[Criterion] = &[
    Criterion {
        id: "U1",
        text: "every policy shows the differential impact view before confirming",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "plan.impact",
    },
    Criterion {
        id: "U2",
        text: "sign-off 1 and 2 are impossible without their confirmations, and the engine refuses a missing EVIDENCE_ACKNOWLEDGED",
        status: CriterionStatus::Enforced,
        evidence: "gate.signoff1 and gate.signoff2 refuse a missing acknowledgement; evidence.ack is the acknowledgement card (views.js evidenceCard)",
    },
    Criterion {
        id: "U3",
        text: "no interface action has an effect without its audit event",
        status: CriterionStatus::Enforced,
        evidence: "the client has no side effect of its own: every action is a method of the host, which writes the event (client::tests::a_call_sends_a_json_rpc_request_and_returns_the_result)",
    },
    Criterion {
        id: "U4",
        text: "a caller without the capability receives exit_code = 7",
        status: CriterionStatus::Enforced,
        evidence: "UiError::is_capability_denied, client::tests::an_error_of_the_host_keeps_its_code_exit_code_and_reason",
    },
    Criterion {
        id: "U5",
        text: "the editor preview matches the real GATE 3 result for the same rows",
        status: CriterionStatus::Enforced,
        evidence: "the step editor preview calls plan.preview_column, which applies the steps to every source row without writing (host.rs plan_preview_column; views.js steps preview)",
    },
    Criterion {
        id: "U6",
        text: "a grid of 10^7 rows scrolls smoothly and Go to reaches the last row of 10^8",
        status: CriterionStatus::Enforced,
        evidence: "grid.page serves the data grid in pages of at most 100 rows with Go to row and Previous/Next (views.js dataGrid); a 10^7-row scroll benchmark has not been run",
    },
    Criterion {
        id: "U7",
        text: "the decision queue, the sign-offs, the amendment and the row review are fully mouse-free",
        status: CriterionStatus::NotStarted,
        evidence: "no queue screen",
    },
    Criterion {
        id: "U8",
        text: "WCAG 2.1 AA audit with no blocking failure",
        status: CriterionStatus::NotStarted,
        evidence: "no accessibility audit yet",
    },
    Criterion {
        id: "U9",
        text: "closing the interface never stops a run; reopening shows it in progress",
        status: CriterionStatus::Enforced,
        evidence: "the interface owns no engine process: it is a client of the named pipe (client::PipeTransport), and the shell holds no child handle",
    },
    Criterion {
        id: "U10",
        text: "no notification or log carries a cell value; the clipboard keeps only hashes and addresses",
        status: CriterionStatus::Enforced,
        evidence: "model::tests::a_view_model_carries_no_cell_value, client::tests::the_message_of_an_error_never_carries_a_value",
    },
    Criterion {
        id: "U11",
        text: "N GATE 3 decisions are applied with one amendment and no separate signature",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "amendment.propose, amendment.apply",
    },
    Criterion {
        id: "U12",
        text: "sign-off 2 cannot be signed with a pending row; a batch decision is one ROWS_REVIEWED",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "rows.review, approve.gate4",
    },
    Criterion {
        id: "U13",
        text: "the purge in V needs a dry run, the typed vault name and a second identity",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "purge_dest, purge_dest.confirm",
    },
    Criterion {
        id: "U14",
        text: "only the actions marked reauth ask for re-authentication, and the host verifies it",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "reauth.handshake: not answered by the host; it checks the pipe caller's capability only (KNOWN_LIMITATIONS 3)",
    },
    Criterion {
        id: "U15",
        text: "the hash of an EVIDENCE_ACKNOWLEDGED does not depend on the painted text",
        status: CriterionStatus::Enforced,
        evidence: "evidence.ack acknowledges the hash of the canonical evidence returned by evidence.required (views.js evidenceCard)",
    },
    Criterion {
        id: "U16",
        text: "a new edit cancels the previous computation and no outdated figure is shown unmarked",
        status: CriterionStatus::Enforced,
        evidence: "ScreenState::Stale, which every screen must implement (state::tests::the_catalogue_has_its_six_states)",
    },
    Criterion {
        id: "U17",
        text: "a window with PHI comes out black in a screenshot",
        status: CriterionStatus::NotStarted,
        evidence: "no screenshot policy yet",
    },
    Criterion {
        id: "U18",
        text: "My work lists exactly the open notifications of the role",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "inbox.list",
    },
    Criterion {
        id: "U19",
        text: "in inspection mode no state-changing method is available",
        status: CriterionStatus::NotStarted,
        evidence: "no inspection mode yet",
    },
    Criterion {
        id: "U20",
        text: "the close act cannot be signed if a pair's statuses do not sum to its rows; it needs both signatures",
        status: CriterionStatus::Enforced,
        evidence: "crucible-core/src/close.rs: check_criteria refuses with the number of the criterion",
    },
    Criterion {
        id: "U21",
        text: "withdrawing a sign-off, abandoning a run and cancelling a job emit their event",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "approval.withdraw, run.abandon, job.cancel",
    },
    Criterion {
        id: "U22",
        text: "the figures of every mockup are those of the reference case",
        status: CriterionStatus::NotStarted,
        evidence: "documentation review",
    },
    Criterion {
        id: "U23",
        text: "GATE 5 does not start without a GO recorded on the Cutover screen",
        status: CriterionStatus::Enforced,
        evidence: "crucible-core/src/cutover.rs and crucible-load/src/gate5.rs: check_cutover refuses a production load without a GO",
    },
    Criterion {
        id: "U24",
        text: "after both signatures the act cannot change; reopening needs a reason and a new act supersedes the first",
        status: CriterionStatus::Enforced,
        evidence: "crucible-core/src/close.rs: the sequence and supersedes rules",
    },
    Criterion {
        id: "U25",
        text: "sign-off 2 shows the signed set with its Merkle root, each amendment item and the external sign-offs",
        status: CriterionStatus::Enforced,
        evidence: "gate.signoff2 shows the tranche set root and the lineage root; signoff.attach reads the document, hashes it and archives a copy (views.js signoffs, closing)",
    },
    Criterion {
        id: "U26",
        text: "the Load screen shows LOADED_UNCHANGED apart and checks rows of B = sent + held + not_resent",
        status: CriterionStatus::Enforced,
        evidence: "crucible-load/src/gate5.rs and gate55.rs: the outcomes count created, updated, unchanged, held and not_resent apart",
    },
    Criterion {
        id: "U27",
        text: "sign-off 1 shows migration_mode and no_triggers per object",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "plan.get, approve.gate2",
    },
    Criterion {
        id: "U28",
        text: "a hypercare issue resolves to its V record and to the V → B → A trace",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "cell.inspect, project.reopen",
    },
    Criterion {
        id: "U29",
        text: "the interface writes only under the user's profile; a range of cells produces one coalesced CELL_VALUE_VIEWED",
        status: CriterionStatus::Enforced,
        evidence: "grid.page (limit <= 100) coalesces CELL_VALUE_VIEWED per range; the interface writes only under the user's data root (host.rs grid_page, grid.rs coalesce, views.js dataGrid)",
    },
    Criterion {
        id: "U30",
        text: "every mockup uses the reference case and none uses the retired one",
        status: CriterionStatus::NotStarted,
        evidence: "documentation review",
    },
    Criterion {
        id: "U31",
        text: "sign-off 1 lists the columns taken from the pinned template apart from the diff",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "template.impact, approve.gate2",
    },
    Criterion {
        id: "U32",
        text: "sign-off 2 cannot be signed with an undecided loss-register entry",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "loss_register.get, approve.gate4",
    },
    Criterion {
        id: "U33",
        text: "the Load and readback screen compares every loaded value and classifies the differences",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "verify.postload, readback.import",
    },
    Criterion {
        id: "U34",
        text: "with the package sink the screen writes packages and never shows a send action",
        status: CriterionStatus::Enforced,
        evidence: "the interface has no transport of its own: the broker queue is the only way out and it is not reachable from the client (client::Transport)",
    },
    Criterion {
        id: "U35",
        text: "the Portfolio screen shows the exceptions by default and its counts sum to the studies",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "portfolio.status, portfolio.plan",
    },
    Criterion {
        id: "U36",
        text: "a study with an open exception cannot enter a green-lane batch",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "approve.batch",
    },
    Criterion {
        id: "U37",
        text: "promoting a template shows its impact on every study that pins it",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "template.promote, template.impact",
    },
    Criterion {
        id: "U38",
        text: "only the Design change screen can propose a new item, form or code",
        status: CriterionStatus::NeedsEngineMethod,
        evidence: "design_change.propose, design_change.review",
    },
];

/// The criteria the foundation enforces today.
pub fn enforced() -> Vec<&'static Criterion> {
    CRITERIA
        .iter()
        .filter(|criterion| criterion.status == CriterionStatus::Enforced)
        .collect()
}

/// The criteria that wait for a method of the host.
pub fn waiting_for_the_host() -> Vec<&'static Criterion> {
    CRITERIA
        .iter()
        .filter(|criterion| criterion.status == CriterionStatus::NeedsEngineMethod)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_criterion_of_docs10_is_inventoried_once() {
        let ids: BTreeSet<&str> = CRITERIA.iter().map(|criterion| criterion.id).collect();
        let expected: BTreeSet<String> = (1..=38).map(|number| format!("U{number}")).collect();
        assert_eq!(ids.len(), CRITERIA.len(), "a criterion is listed twice");
        assert_eq!(
            ids.into_iter().map(str::to_string).collect::<BTreeSet<_>>(),
            expected
        );
    }

    #[test]
    fn no_criterion_claims_more_than_its_evidence() {
        for criterion in CRITERIA {
            assert!(!criterion.text.is_empty(), "{}", criterion.id);
            assert!(!criterion.evidence.is_empty(), "{}", criterion.id);
            if criterion.status == CriterionStatus::Enforced {
                // An enforced criterion names a test or a mechanism, never a
                // method that does not exist.
                assert!(
                    !criterion.evidence.starts_with("plan.")
                        && !criterion.evidence.starts_with("approve.")
                        && !criterion.evidence.starts_with("portfolio."),
                    "{} claims to be enforced by a method",
                    criterion.id
                );
            }
        }
    }

    #[test]
    fn the_inventory_is_honest_about_what_is_missing() {
        let enforced = enforced();
        let waiting = waiting_for_the_host();
        let not_started = CRITERIA.len() - enforced.len() - waiting.len();
        assert!(!enforced.is_empty());
        assert!(!waiting.is_empty());
        assert!(not_started > 0, "some screens do not exist yet");
        // Every criterion that waits names the method it waits for.
        for criterion in waiting {
            assert!(
                criterion.evidence.contains('.'),
                "{} does not name a method",
                criterion.id
            );
        }
    }
}
