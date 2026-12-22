//! The scheduler: an algorithm, not a list of columns (docs/06 §5).
//!
//! ```text
//! coordinator loop:
//!   1. reconcile state.db with the artifacts (the cache never wins)
//!   2. for each column, count the current cards
//!   3. candidates = cards in the previous column with the previous one green
//!   4. candidates = candidates − BLOCKED − those that exceed the WIP of the target column
//!   5. sort by (risk_priority asc, block_id asc, tranche_id asc)
//!        → T1 first: clean work advances and problematic work does not hold it back
//!   6. dispatch up to n_workers, each to one card
//!   7. wait for an event; repeat
//! ```
//!
//! **A single dispatcher.** Workers do not take work by themselves: this avoids
//! race conditions on WIP. **The order is deterministic** (three stable keys):
//! two executions with the same state dispatch in the same order.
//!
//! **The topological order of the objects (H-104).** A child object is not
//! assigned until **all the blocks** of its parents are assigned; within one
//! level of the order, the order of §5 still holds. A reference cycle does not
//! count for the ordering: its cascade applies when the parent's disposition
//! changes, which re-queues the child in `PLANNED`.

use std::collections::BTreeMap;

use crucible_core::error::{CrucibleError, ErrorCode, Result};

/// The columns of the board (docs/06 §6, docs/10 §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Column {
    /// A block that is not indexed yet.
    Pending,
    /// A block with its index.
    Indexed,
    /// A block with its profile.
    Profiled,
    /// A tranche that is planned.
    Planned,
    /// A tranche that is transformed.
    Transformed,
    /// A tranche on which Auditor 1 has not emitted.
    Auditor1,
    /// A tranche on which Auditor 2 has not emitted.
    Auditor2,
    /// A tranche whose two verdicts are compared.
    Arbitrated,
    /// A tranche that is reconciled.
    Reconciled,
    /// A tranche that is done.
    Done,
}

impl Column {
    /// The name of the column, as `state.db` and the board write it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Column::Pending => "PENDING",
            Column::Indexed => "INDEXED",
            Column::Profiled => "PROFILED",
            Column::Planned => "PLANNED",
            Column::Transformed => "TRANSFORMED",
            Column::Auditor1 => "AUDITOR1",
            Column::Auditor2 => "AUDITOR2",
            Column::Arbitrated => "ARBITRATED",
            Column::Reconciled => "RECONCILED",
            Column::Done => "DONE",
        }
    }

    /// `true` for the three columns of the blocks.
    pub const fn is_block(self) -> bool {
        matches!(self, Column::Pending | Column::Indexed | Column::Profiled)
    }
}

/// The profile of a tranche (docs/04 §3.1): T1…T5, and T6 as a flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Profile {
    /// Clean work.
    T1,
    /// Work that needs a policy.
    T2,
    /// Work that needs a format decision.
    T3,
    /// Work that needs a manual review.
    T4,
    /// Work that is held.
    T5,
}

impl Profile {
    /// The risk priority: lower is dispatched earlier, T1 always first
    /// (docs/06 §5.1). T6 does not change it.
    pub const fn priority(self) -> u8 {
        match self {
            Profile::T1 => 1,
            Profile::T2 => 2,
            Profile::T3 => 3,
            Profile::T4 => 4,
            Profile::T5 => 5,
        }
    }

    /// Parses the name of a profile.
    pub fn parse(name: &str) -> Option<Profile> {
        match name {
            "T1" => Some(Profile::T1),
            "T2" => Some(Profile::T2),
            "T3" => Some(Profile::T3),
            "T4" => Some(Profile::T4),
            "T5" => Some(Profile::T5),
            _ => None,
        }
    }
}

/// One card of the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// Identifier of the card.
    pub id: String,
    /// The block it belongs to.
    pub block_id: String,
    /// The tranche, for a tranche card.
    pub tranche_id: Option<String>,
    /// The column it is in.
    pub column: Column,
    /// Its profile, for a tranche card.
    pub profile: Option<Profile>,
    /// `reason_code` when the card is blocked; a blocked card is never
    /// dispatched.
    pub blocked: Option<String>,
    /// `true` when Auditor 1 has emitted.
    pub a1_emitted: bool,
    /// `true` when Auditor 2 has emitted.
    pub a2_emitted: bool,
    /// `false` while a block of a parent object is not assigned (H-104).
    pub parents_assigned: bool,
    /// `true` when the card is `STALE`; it is re-queued in `PLANNED` instead of
    /// advancing.
    pub stale: bool,
}

impl Card {
    /// The columns this card may enter now, with the reason it may not.
    fn targets(&self) -> Vec<Column> {
        if self.blocked.is_some() || self.stale || !self.parents_assigned {
            return Vec::new();
        }
        match self.column {
            Column::Pending => vec![Column::Indexed],
            Column::Indexed => vec![Column::Profiled],
            Column::Profiled => Vec::new(),
            Column::Planned => vec![Column::Transformed],
            Column::Transformed => {
                // The two auditors are parallel; when both have emitted, the
                // card goes to the bottleneck of ARBITRATED.
                if self.a1_emitted && self.a2_emitted {
                    return vec![Column::Arbitrated];
                }
                let mut out = Vec::new();
                if !self.a1_emitted {
                    out.push(Column::Auditor1);
                }
                if !self.a2_emitted {
                    out.push(Column::Auditor2);
                }
                out
            }
            Column::Auditor1 | Column::Auditor2 => {
                if self.a1_emitted && self.a2_emitted {
                    vec![Column::Arbitrated]
                } else {
                    Vec::new()
                }
            }
            Column::Arbitrated => vec![Column::Reconciled],
            Column::Reconciled => vec![Column::Done],
            Column::Done => Vec::new(),
        }
    }

    /// The sort key of §5: risk, then block, then tranche.
    fn sort_key(&self) -> (u8, &str, &str) {
        (
            self.profile.map(Profile::priority).unwrap_or(0),
            self.block_id.as_str(),
            self.tranche_id.as_deref().unwrap_or(""),
        )
    }
}

/// One dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    /// The card.
    pub card_id: String,
    /// The column it goes to.
    pub target: Column,
}

/// Dispatches up to `workers` cards.
///
/// The WIP of a column is the number of cards it may hold; a card is not
/// dispatched into a column that is full.
pub fn dispatch(
    cards: &[Card],
    wip: &BTreeMap<Column, usize>,
    workers: usize,
) -> Result<Vec<Assignment>> {
    if workers == 0 {
        return Ok(Vec::new());
    }
    // How many cards each column holds now.
    let mut occupied: BTreeMap<Column, usize> = BTreeMap::new();
    for card in cards {
        *occupied.entry(card.column).or_insert(0) += 1;
    }
    let mut candidates: Vec<(&Card, Column)> = Vec::new();
    for card in cards {
        for target in card.targets() {
            candidates.push((card, target));
        }
    }
    // The order of §5: risk, block, tranche; the target breaks the tie of a
    // card that may enter two columns.
    candidates.sort_by(|left, right| {
        left.0
            .sort_key()
            .cmp(&right.0.sort_key())
            .then(left.1.cmp(&right.1))
    });
    let mut out: Vec<Assignment> = Vec::new();
    for (card, target) in candidates {
        if out.len() >= workers {
            break;
        }
        let limit = wip.get(&target).copied().unwrap_or(usize::MAX);
        let held = occupied.entry(target).or_insert(0);
        if *held >= limit {
            continue;
        }
        *held += 1;
        out.push(Assignment {
            card_id: card.id.clone(),
            target,
        });
    }
    Ok(out)
}

/// The WIP of the board of docs/10 §9: `ARBITRATED` with WIP 1 is a deliberate
/// bottleneck.
pub fn default_wip() -> BTreeMap<Column, usize> {
    BTreeMap::from([
        (Column::Indexed, 6),
        (Column::Profiled, 6),
        (Column::Transformed, 6),
        (Column::Auditor1, 6),
        (Column::Auditor2, 6),
        (Column::Arbitrated, 1),
        (Column::Reconciled, 6),
        (Column::Done, usize::MAX),
    ])
}

/// Refuses a state the dispatcher cannot interpret: a tranche card without a
/// profile, or a block card with one.
pub fn check_cards(cards: &[Card]) -> Result<()> {
    for card in cards {
        if card.column.is_block() && card.profile.is_some() {
            return Err(
                CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                    "scheduler: the block card {} has a profile",
                    card.id
                )),
            );
        }
        if !card.column.is_block() && card.profile.is_none() {
            return Err(
                CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                    "scheduler: the tranche card {} has no profile",
                    card.id
                )),
            );
        }
        if !card.column.is_block() && card.tranche_id.is_none() {
            return Err(
                CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                    "scheduler: the tranche card {} has no tranche",
                    card.id
                )),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tranche(id: &str, block: &str, column: Column, profile: Profile) -> Card {
        Card {
            id: id.to_string(),
            block_id: block.to_string(),
            tranche_id: Some(id.to_string()),
            column,
            profile: Some(profile),
            blocked: None,
            a1_emitted: false,
            a2_emitted: false,
            parents_assigned: true,
            stale: false,
        }
    }

    fn block(id: &str, column: Column) -> Card {
        Card {
            id: id.to_string(),
            block_id: id.to_string(),
            tranche_id: None,
            column,
            profile: None,
            blocked: None,
            a1_emitted: false,
            a2_emitted: false,
            parents_assigned: true,
            stale: false,
        }
    }

    #[test]
    fn clean_work_goes_first_and_the_order_is_deterministic() {
        let cards = vec![
            tranche("VS/VS/b0/T5", "VS/b0", Column::Planned, Profile::T5),
            tranche("LB/LB/b0/T1", "LB/b0", Column::Planned, Profile::T1),
            tranche("DM/DM/b0/T3", "DM/b0", Column::Planned, Profile::T3),
            tranche("LB/LB/b0/T2", "LB/b0", Column::Planned, Profile::T2),
        ];
        let wip = default_wip();
        let first = dispatch(&cards, &wip, 4).unwrap();
        let second = dispatch(&cards, &wip, 4).unwrap();
        assert_eq!(first, second);
        let order: Vec<&str> = first.iter().map(|a| a.card_id.as_str()).collect();
        assert_eq!(
            order,
            vec!["LB/LB/b0/T1", "LB/LB/b0/T2", "DM/DM/b0/T3", "VS/VS/b0/T5"]
        );
        assert!(first.iter().all(|a| a.target == Column::Transformed));
    }

    #[test]
    fn a_blocked_card_a_stale_card_and_a_child_without_parents_are_not_dispatched() {
        let mut blocked = tranche("VS/VS/b0/T4", "VS/b0", Column::Planned, Profile::T4);
        blocked.blocked = Some("DECISION_PENDING".to_string());
        let mut stale = tranche("LB/LB/b0/T1", "LB/b0", Column::Planned, Profile::T1);
        stale.stale = true;
        let mut child = tranche("DM/DM/b0/T1", "DM/b0", Column::Planned, Profile::T1);
        child.parents_assigned = false;
        let cards = vec![blocked, stale, child];
        assert!(dispatch(&cards, &default_wip(), 4).unwrap().is_empty());
    }

    #[test]
    fn the_two_auditors_are_parallel_and_arbitration_needs_both() {
        let mut card = tranche("VS/VS/b0/T1", "VS/b0", Column::Transformed, Profile::T1);
        let wip = default_wip();
        let both = dispatch(&[card.clone()], &wip, 4).unwrap();
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].target, Column::Auditor1);
        assert_eq!(both[1].target, Column::Auditor2);

        card.column = Column::Auditor1;
        card.a1_emitted = true;
        assert!(dispatch(&[card.clone()], &wip, 4).unwrap().is_empty());
        card.a2_emitted = true;
        let arbitrated = dispatch(&[card], &wip, 4).unwrap();
        assert_eq!(arbitrated[0].target, Column::Arbitrated);
    }

    #[test]
    fn the_wip_of_a_column_is_never_exceeded() {
        // Two cards already in TRANSFORMED with WIP 6: four more may enter.
        // They have both auditors' verdicts, so they are candidates for the
        // bottleneck of ARBITRATED, which lets one through.
        let mut emitted = tranche("A", "A/b0", Column::Transformed, Profile::T1);
        emitted.a1_emitted = true;
        emitted.a2_emitted = true;
        let mut emitted_b = tranche("B", "B/b0", Column::Transformed, Profile::T1);
        emitted_b.a1_emitted = true;
        emitted_b.a2_emitted = true;
        let mut cards = vec![emitted, emitted_b];
        for index in 0..8 {
            cards.push(tranche(
                &format!("C{index}"),
                "C/b0",
                Column::Planned,
                Profile::T1,
            ));
        }
        let assignments = dispatch(&cards, &default_wip(), 8).unwrap();
        let into_transformed = assignments
            .iter()
            .filter(|assignment| assignment.target == Column::Transformed)
            .count();
        assert_eq!(into_transformed, 4);
        let into_arbitrated = assignments
            .iter()
            .filter(|assignment| assignment.target == Column::Arbitrated)
            .count();
        assert_eq!(into_arbitrated, 1);

        // The bottleneck of ARBITRATED is one card.
        let mut waiting = Vec::new();
        for index in 0..3 {
            let mut card = tranche(&format!("V{index}"), "VS/b0", Column::Auditor1, Profile::T1);
            card.a1_emitted = true;
            card.a2_emitted = true;
            waiting.push(card);
        }
        let assignments = dispatch(&waiting, &default_wip(), 3).unwrap();
        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].target, Column::Arbitrated);
    }

    #[test]
    fn no_worker_dispatches_nothing() {
        let cards = vec![tranche("A", "A/b0", Column::Planned, Profile::T1)];
        assert!(dispatch(&cards, &default_wip(), 0).unwrap().is_empty());
    }

    #[test]
    fn a_block_card_advances_through_its_three_columns() {
        let cards = vec![
            block("DM/b0", Column::Pending),
            block("DM/b1", Column::Indexed),
            block("DM/b2", Column::Profiled),
        ];
        let assignments = dispatch(&cards, &default_wip(), 4).unwrap();
        assert_eq!(assignments.len(), 2);
        assert_eq!(assignments[0].target, Column::Indexed);
        assert_eq!(assignments[1].target, Column::Profiled);
    }

    #[test]
    fn a_state_the_dispatcher_cannot_interpret_is_refused() {
        let mut card = tranche("A", "A/b0", Column::Planned, Profile::T1);
        card.profile = None;
        assert!(check_cards(&[card]).is_err());
        let mut card = block("DM/b0", Column::Pending);
        card.profile = Some(Profile::T1);
        assert!(check_cards(&[card]).is_err());
        let mut card = tranche("A", "A/b0", Column::Planned, Profile::T1);
        card.tranche_id = None;
        assert!(check_cards(&[card]).is_err());
    }

    #[test]
    fn t6_does_not_change_the_priority() {
        assert!(Profile::T1.priority() < Profile::T2.priority());
        assert!(Profile::T4.priority() < Profile::T5.priority());
        assert_eq!(Profile::parse("T3"), Some(Profile::T3));
        assert_eq!(Profile::parse("T6"), None);
    }
}
