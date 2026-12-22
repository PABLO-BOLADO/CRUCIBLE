//! The exhaustive search of docs/23 §3.4 step 1 (test 103).
//!
//! Before CRUCIBLE may propose a new item it must show that **no existing item
//! of the design** can carry the column. The search is exhaustive by
//! construction: every item of **every form** of the design is scored against
//! the column (docs/04 §2.5), and every candidate chain of the closed
//! vocabulary is generated for the pair (docs/21). The evidence keeps the five
//! closest items and the **exact reason** each was rejected, from the closed
//! list of docs/20 §11.7:
//!
//! | Reason | When |
//! | --- | --- |
//! | `hard_gate` | a hard gate of docs/04 §2.5 vetoed the pair |
//! | `form` | the item belongs to a form this dataset is not mapped to |
//! | `codelist` | the item is a codelist and no chain reaches one of its active codes |
//! | `length` | the item is a text shorter than the longest observed value |
//! | `cardinality` | the item is unique and the column has fewer distinct values than rows |
//! | `score_below_min` | none of the above and `S(a,v) < S_min_assign` |
//!
//! Nothing here reads a value of A into an artifact: the evidence carries
//! names, counts and digests only.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::config::Semantics;
use crucible_core::hash::{Hash, PlainHasher};
use serde::{Deserialize, Serialize};

use super::build::{field_profile, ColumnFacts};
use super::propose;
use super::scoring::score;
use crate::plan::contract::{ContractView, FieldType};
use crate::transform::rulepack::Rulepack;

/// Why an item was rejected by the exhaustive search (docs/20 §11.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    /// A hard gate of docs/04 §2.5 vetoed the pair.
    HardGate,
    /// The item belongs to a form this dataset is not mapped to.
    Form,
    /// The item is a codelist and no chain reaches one of its active codes.
    Codelist,
    /// The item is a text shorter than the longest observed value.
    Length,
    /// The item is unique and the column has fewer distinct values than rows.
    Cardinality,
    /// None of the above and the score is below `S_min_assign`.
    ScoreBelowMin,
}

impl Rejection {
    /// The textual form of docs/20 §11.7.
    pub const fn as_str(self) -> &'static str {
        match self {
            Rejection::HardGate => "hard_gate",
            Rejection::Form => "form",
            Rejection::Codelist => "codelist",
            Rejection::Length => "length",
            Rejection::Cardinality => "cardinality",
            Rejection::ScoreBelowMin => "score_below_min",
        }
    }
}

/// One of the five closest items and why it was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rejected {
    /// The form of the item.
    pub form: String,
    /// The item group of the item.
    pub item_group: String,
    /// The item.
    pub item: String,
    /// `S(a,v)` in basis points; `0` when a hard gate vetoed the pair.
    pub score_bp: u32,
    /// The exact reason, from the closed list.
    pub rejected_because: Rejection,
}

/// The evidence of the exhaustive search (docs/20 §11.7 `search`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEvidence {
    /// Every item of every form of the base design.
    pub items_scored: u32,
    /// The operations of the closed vocabulary that were tried, in the order
    /// of docs/04 §2.11.
    pub transformations_tried: Vec<String>,
    /// The five closest items, best first; the order is deterministic.
    pub top5: Vec<Rejected>,
    /// The digest of the evidence.
    pub evidence_hash: String,
}

impl Default for SearchEvidence {
    /// The evidence of a search that was **not** run: no item scored, no
    /// transformation tried, and the digest of that empty result. The digest is
    /// never an empty string, because docs/20 §11.7 declares it a `b3-digest`.
    fn default() -> Self {
        let mut hasher = PlainHasher::new();
        hasher.update(&0u32.to_be_bytes());
        SearchEvidence {
            items_scored: 0,
            transformations_tried: Vec::new(),
            top5: Vec::new(),
            evidence_hash: hasher.finish().to_b3(),
        }
    }
}

/// The closed order of the operations of docs/04 §2.11; an operation that was
/// not generated for any pair is not listed.
const VOCABULARY: [&str; 17] = [
    "identity",
    "trim",
    "cast",
    "parse_date",
    "parse_timestamp",
    "normalize_case",
    "map_enum",
    "null_map",
    "regex_extract",
    "split",
    "concat",
    "normalize_unit",
    "to_json",
    "coalesce",
    "constant",
    "resolve_ref",
    "explode",
];

/// Runs the exhaustive search of one column against the whole design.
///
/// `forms_of_dataset` are the forms the dataset is already mapped to; an item
/// of any other form is rejected with `form`. `item_groups` maps a form to the
/// item group of each of its items, so that the evidence names the placement
/// the design declares.
#[allow(clippy::too_many_arguments)]
pub fn exhaustive(
    column: &ColumnFacts,
    contract: &ContractView,
    item_groups: &BTreeMap<String, BTreeMap<String, String>>,
    forms_of_dataset: &BTreeSet<String>,
    rulepack: &Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
    semantics: &Semantics,
) -> SearchEvidence {
    let profile = column.profile();
    let mut tried: BTreeSet<&'static str> = BTreeSet::new();
    let mut scored: Vec<Rejected> = Vec::new();
    let mut items_scored = 0u32;

    for (form_name, object) in &contract.objects {
        for (item_name, field) in &object.fields {
            items_scored += 1;
            let mut field_profile = field_profile(field);
            field_profile.name = format!("{form_name}.{item_name}");
            let scored_pair = score(&profile, &field_profile, semantics);
            let chains = propose::candidates(&column.summary, field, rulepack, enums);
            for ops in &chains {
                for op in ops {
                    if let Some(name) = VOCABULARY.iter().find(|name| **name == op.name()) {
                        tried.insert(name);
                    }
                }
            }
            let item_group = item_groups
                .get(form_name)
                .and_then(|items| items.get(item_name))
                .cloned()
                .unwrap_or_else(|| form_name.clone());
            let reason = classify(
                &scored_pair,
                column,
                field,
                chains.is_empty(),
                forms_of_dataset.contains(form_name),
                semantics,
            );
            scored.push(Rejected {
                form: form_name.clone(),
                item_group,
                item: item_name.clone(),
                score_bp: scored_pair.total_bp,
                rejected_because: reason,
            });
        }
    }

    // The five closest: the highest score first, and ties broken by the form
    // and item names so that the order never depends on a hash map.
    scored.sort_by(|left, right| {
        right
            .score_bp
            .cmp(&left.score_bp)
            .then_with(|| left.form.cmp(&right.form))
            .then_with(|| left.item.cmp(&right.item))
    });
    scored.truncate(5);

    let transformations_tried: Vec<String> = VOCABULARY
        .iter()
        .filter(|name| tried.contains(*name))
        .map(|name| (*name).to_string())
        .collect();

    let mut hasher = PlainHasher::new();
    hasher.update(&items_scored.to_be_bytes());
    for name in &transformations_tried {
        hasher.update(name.as_bytes());
        hasher.update(&[0u8]);
    }
    for entry in &scored {
        hasher.update(entry.form.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(entry.item_group.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(entry.item.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(&entry.score_bp.to_be_bytes());
        hasher.update(entry.rejected_because.as_str().as_bytes());
        hasher.update(&[0u8]);
    }

    SearchEvidence {
        items_scored,
        transformations_tried,
        top5: scored,
        evidence_hash: hasher.finish().to_b3(),
    }
}

/// The reason an item was rejected; the first that holds wins, in the order of
/// the closed list of docs/20 §11.7.
fn classify(
    scored: &super::scoring::Score,
    column: &ColumnFacts,
    field: &crate::plan::contract::ContractField,
    no_chain: bool,
    same_form: bool,
    semantics: &Semantics,
) -> Rejection {
    if scored.veto.is_some() {
        return Rejection::HardGate;
    }
    if !same_form {
        return Rejection::Form;
    }
    if field.data_type == FieldType::Codelist && no_chain {
        return Rejection::Codelist;
    }
    if let (Some(length), Some(max_length)) = (field.length, column.summary.max_length()) {
        if max_length > length {
            return Rejection::Length;
        }
    }
    if field.unique && column.summary.distinct_count < column.summary.n {
        return Rejection::Cardinality;
    }
    if scored.total_bp < semantics.s_min_assign_bp {
        return Rejection::ScoreBelowMin;
    }
    // The pair survived every check: it would have been assigned. The
    // exhaustive search is only reached for a column the assignment did not
    // place, so a surviving pair is reported with the reason of the threshold
    // that keeps it out of an automatic assignment.
    Rejection::ScoreBelowMin
}

/// The digest of the exhaustive search of a set of columns, for the event.
pub fn digest(evidences: &BTreeMap<String, SearchEvidence>) -> Hash {
    let mut hasher = PlainHasher::new();
    for (column, evidence) in evidences {
        hasher.update(column.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(evidence.evidence_hash.as_bytes());
        hasher.update(&[0u8]);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rejection_has_the_textual_form_of_docs20() {
        let expected = [
            (Rejection::HardGate, "hard_gate"),
            (Rejection::Form, "form"),
            (Rejection::Codelist, "codelist"),
            (Rejection::Length, "length"),
            (Rejection::Cardinality, "cardinality"),
            (Rejection::ScoreBelowMin, "score_below_min"),
        ];
        for (reason, text) in expected {
            assert_eq!(reason.as_str(), text);
            let json = serde_json::to_string(&reason).expect("the reason serialises");
            assert_eq!(json, format!("\"{text}\""));
        }
    }

    #[test]
    fn the_vocabulary_is_the_closed_list_of_docs04() {
        assert_eq!(VOCABULARY.len(), 17);
        assert_eq!(VOCABULARY[0], "identity");
        assert_eq!(VOCABULARY[16], "explode");
        let mut sorted = VOCABULARY.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 17, "no operation is listed twice");
    }
}
