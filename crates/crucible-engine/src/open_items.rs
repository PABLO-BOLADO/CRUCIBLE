//! What sign-off 2 refuses to sign over (docs/04 §4.5.1; H-100, H-249, H-250).
//!
//! Sign-off 2 approves the exact set of tranches that will be loaded. It is
//! refused while anything of A waits for a person:
//!
//! * a row GATE 3 held, or a row of a dataset that only feeds events and
//!   produced no event;
//! * a row that breaks a soft rule of the rulepack and is in B (T4), with no
//!   signed correction or acceptance (docs/06 §2, H-192);
//! * a row somebody put in quarantine;
//! * a row or a column declined in the name of the sponsor, with no recorded
//!   decision of the sponsor behind it;
//! * a source column that carries information and has no destination, no proof
//!   and no decision.
//!
//! The check reads the sealed results of the run and its recorded decisions; it
//! never carries a value of A.

use std::collections::BTreeSet;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::decisions::{ColumnDecision, Decisions, RowAction};

/// What still waits for a person.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenItems {
    /// Rows held with no decision, and rows of an event dataset that produced
    /// no event.
    pub pending_rows: u64,
    /// Rows of B that break a soft rule and nobody decided: their pattern is
    /// still `OPEN`.
    pub undecided_soft_rows: u64,
    /// Rows in quarantine.
    pub quarantined_rows: u64,
    /// Rows and columns declined with no recorded decision of the sponsor:
    /// `<dataset>:<row>` or `<dataset>.<column>`.
    pub waiting_for_sponsor: Vec<String>,
    /// Source columns nobody decided: `<dataset>.<column>`.
    pub undecided_columns: Vec<String>,
}

/// Did the sponsor decline, under this reference?
fn sponsor_declined(decisions: &Decisions, reference: Option<&str>) -> bool {
    let Some(reference) = reference.map(str::trim).filter(|text| !text.is_empty()) else {
        return false;
    };
    decisions.sponsor_decisions.iter().any(|decision| {
        decision.id == reference
            && matches!(decision.decision.as_str(), "SPONSOR_DECLINED" | "DECLINED")
    })
}

/// Does the decision decline the column in the name of the sponsor?
fn declines(decision: &ColumnDecision) -> bool {
    [&decision.action, &decision.source_outcome]
        .iter()
        .any(|value| value.as_deref() == Some("SPONSOR_DECLINED"))
}

/// Does the decision declare that the column carries no information, with one of
/// the three classes that can prove it (docs/23 §3.5)?
fn declares_no_information(decision: &ColumnDecision) -> bool {
    let outcome = [&decision.action, &decision.source_outcome]
        .iter()
        .any(|value| value.as_deref() == Some("NO_INFORMATION"));
    outcome
        && matches!(
            decision.triage.as_deref(),
            Some("EMPTY" | "REDUNDANT" | "TECHNICAL")
        )
}

/// Collects what still waits for a person.
///
/// `pending_rows` are the rows GATE 3 sealed as held and the rows of the
/// datasets that only feed events and produced no event; `soft_rows` are the
/// rows it sealed in B with a broken soft rule; `undecided` are the source
/// columns GATE 2 found with information and no destination.
pub fn collect(
    pending_rows: u64,
    soft_rows: u64,
    undecided: &[String],
    decisions: &Decisions,
) -> OpenItems {
    let mut open = OpenItems {
        pending_rows,
        undecided_soft_rows: soft_rows,
        ..OpenItems::default()
    };
    let mut waiting: BTreeSet<String> = BTreeSet::new();
    for decision in &decisions.row_decisions {
        match decision.action {
            RowAction::Quarantine => open.quarantined_rows += 1,
            RowAction::SponsorDeclined
                if !sponsor_declined(decisions, decision.sponsor_signoff.as_deref()) =>
            {
                waiting.insert(format!("{}:{}", decision.dataset, decision.xpt_row));
            }
            _ => {}
        }
    }
    for decision in &decisions.column_decisions {
        if declines(decision) && !sponsor_declined(decisions, decision.sponsor_signoff.as_deref()) {
            waiting.insert(format!(
                "{}.{}",
                decision.dataset,
                decision.column.as_deref().unwrap_or("*")
            ));
        }
    }
    open.waiting_for_sponsor = waiting.into_iter().collect();
    for source in undecided {
        let decided = decisions.column_decisions.iter().any(|decision| {
            let named = decision
                .column
                .as_ref()
                .map(|column| format!("{}.{column}", decision.dataset));
            // A declined column is decided; whether the sponsor signed it is
            // the other list.
            named.as_deref() == Some(source.as_str())
                && (declines(decision) || declares_no_information(decision))
        });
        if !decided {
            open.undecided_columns.push(source.clone());
        }
    }
    open
}

impl OpenItems {
    /// `true` when nothing waits.
    pub fn is_empty(&self) -> bool {
        *self == OpenItems::default()
    }

    /// Refuses when anything waits, and says all of it at once.
    pub fn refuse(&self) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let mut parts: Vec<String> = Vec::new();
        if self.pending_rows > 0 {
            parts.push(format!("{} rows wait for a decision", self.pending_rows));
        }
        if self.undecided_soft_rows > 0 {
            parts.push(format!(
                "{} rows in B break a declared rule and nobody corrected or accepted them",
                self.undecided_soft_rows
            ));
        }
        if self.quarantined_rows > 0 {
            parts.push(format!("{} rows are in quarantine", self.quarantined_rows));
        }
        if !self.waiting_for_sponsor.is_empty() {
            parts.push(format!(
                "declined with no recorded decision of the sponsor: {}",
                self.waiting_for_sponsor.join(", ")
            ));
        }
        if !self.undecided_columns.is_empty() {
            parts.push(format!(
                "columns with information and no decision: {}",
                self.undecided_columns.join(", ")
            ));
        }
        Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PendingDecision)
            .with_address(format!("signoff2: {}", parts.join("; "))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decisions(value: serde_json::Value) -> Decisions {
        serde_json::from_value(value).expect("the decisions parse")
    }

    #[test]
    fn nothing_open_is_signed() {
        let open = collect(0, 0, &[], &Decisions::default());
        assert!(open.is_empty());
        open.refuse().unwrap();
    }

    #[test]
    fn a_held_row_stops_the_signature() {
        let open = collect(4, 0, &[], &Decisions::default());
        let error = open.refuse().unwrap_err();
        assert_eq!(error.reason_code, Some(ReasonCode::PendingDecision));
        assert!(error.address.unwrap().contains("4 rows wait"));
    }

    #[test]
    fn a_row_of_b_that_breaks_a_rule_stops_the_signature() {
        let open = collect(0, 3, &[], &Decisions::default());
        let error = open.refuse().unwrap_err();
        assert_eq!(error.reason_code, Some(ReasonCode::PendingDecision));
        assert!(error.address.unwrap().contains("3 rows in B break"));
    }

    #[test]
    fn a_row_in_quarantine_stops_the_signature_even_when_it_reached_b() {
        let open = collect(
            0,
            0,
            &[],
            &decisions(json!({ "row_decisions": [
                { "dataset": "VS", "xpt_row": 4, "action": "QUARANTINE" }] })),
        );
        assert_eq!(open.quarantined_rows, 1);
        assert!(open.refuse().is_err());
    }

    #[test]
    fn a_decline_needs_the_recorded_decision_of_the_sponsor() {
        let declined = |sponsor: serde_json::Value| {
            decisions(json!({
                "row_decisions": [{ "dataset": "LB", "xpt_row": 7, "action": "SPONSOR_DECLINED",
                                    "sponsor_signoff": "SPN-02" }],
                "column_decisions": [{ "dataset": "DM", "column": "ETHOTH",
                                       "action": "SPONSOR_DECLINED", "sponsor_signoff": "SPN-01" }],
                "sponsor_decisions": sponsor,
            }))
        };
        let undecided = ["DM.ETHOTH".to_string()];
        let open = collect(0, 0, &undecided, &declined(json!([])));
        assert_eq!(open.waiting_for_sponsor, ["DM.ETHOTH", "LB:7"]);
        assert!(open.undecided_columns.is_empty());
        // An approval under the same reference is not a decline.
        let open = collect(
            0,
            0,
            &undecided,
            &declined(json!([{ "id": "SPN-01", "decision": "APPROVED" },
                             { "id": "SPN-02", "decision": "SPONSOR_DECLINED" }])),
        );
        assert_eq!(open.waiting_for_sponsor, ["DM.ETHOTH"]);
        let open = collect(
            0,
            0,
            &undecided,
            &declined(json!([{ "id": "SPN-01", "decision": "SPONSOR_DECLINED" },
                             { "id": "SPN-02", "decision": "SPONSOR_DECLINED" }])),
        );
        assert!(open.is_empty());
    }

    #[test]
    fn a_column_with_information_needs_a_decision_that_can_hold() {
        let undecided = ["DM.DTHFL".to_string()];
        let with = |value: serde_json::Value| {
            collect(
                0,
                0,
                &undecided,
                &decisions(json!({ "column_decisions": [value] })),
            )
            .undecided_columns
        };
        assert_eq!(
            collect(0, 0, &undecided, &Decisions::default()).undecided_columns,
            undecided
        );
        // `CLINICAL` is information: it cannot be declared NO_INFORMATION.
        assert_eq!(
            with(
                json!({ "dataset": "DM", "column": "DTHFL", "triage": "CLINICAL",
                         "source_outcome": "NO_INFORMATION", "action": "INTENTIONAL_DROP" })
            ),
            undecided
        );
        // The decision on another dataset decides nothing here.
        assert_eq!(
            with(
                json!({ "dataset": "AE", "column": "DTHFL", "triage": "REDUNDANT",
                         "source_outcome": "NO_INFORMATION" })
            ),
            undecided
        );
        assert!(with(
            json!({ "dataset": "DM", "column": "DTHFL", "triage": "REDUNDANT",
                         "source_outcome": "NO_INFORMATION", "action": "INTENTIONAL_DROP" })
        )
        .is_empty());
    }
}
