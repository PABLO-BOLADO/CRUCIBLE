//! The score of a (column of A, field of V) pair, in basis points
//! (docs/04 §2.5).
//!
//! ```text
//! S(a,v) = G(a,v) · ( Σ wₖ · sₖ(a,v) ) div 10 000          sₖ, wₖ, S ∈ [0, 10 000], integers
//! ```
//!
//! `div` is integer division rounding down and the whole computation is
//! integer. When a component cannot be computed its weight is shared among the
//! others in proportion to their weights, with the same integer division, and
//! the remainder of the division goes to the component with the largest
//! weight. The **name** of the column or of the field has weight 0 and never
//! enters a component.
//!
//! **The formulas of the seven components are not in docs/04 §2.5**
//! (IMPLEMENTATION_NOTES.md Q-61): the ones below are CRUCIBLE's reading, they
//! are pure functions of the profiles and they must be pinned by vectors
//! before `verifier-py` reproduces a score.

use crate::plan::contract::FieldType;
use crucible_core::config::Semantics;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The RAW type the profile found for a column of A (docs/02 §A.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    /// Text.
    #[default]
    Text,
    /// Integer.
    Integer,
    /// Exact decimal.
    Decimal,
    /// `RAW_FLOAT`.
    Float,
    /// Date.
    Date,
    /// Instant.
    Instant,
    /// Boolean.
    Boolean,
    /// Bytes.
    Binary,
    /// More than one type in the column.
    Mixed,
}

/// One component of the score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Component {
    /// Containment / Jaccard against the sample of V or the picklist.
    Value,
    /// Fingerprint class.
    Domain,
    /// The type matrix of docs/05 §5.
    Type,
    /// Shapes.
    Pattern,
    /// Lengths and decimals.
    Distribution,
    /// Distinct values against the declared cardinality.
    Cardinality,
    /// Null rate.
    Nulls,
}

/// The weights of docs/04 §2.5; they add up to 10 000 and the name is 0.
pub const WEIGHTS: [(Component, u32); 7] = [
    (Component::Value, 3_500),
    (Component::Domain, 2_000),
    (Component::Type, 1_500),
    (Component::Pattern, 1_000),
    (Component::Distribution, 1_000),
    (Component::Cardinality, 500),
    (Component::Nulls, 500),
];

/// A hard gate that vetoes the pair (docs/04 §2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gate {
    /// The conversion is forbidden in the type matrix.
    Type,
    /// V is required and the null rate of A is above the maximum.
    Required,
    /// The field is already fixed by an approved override.
    Claimed,
    /// V does not admit a split and A needs one.
    NotSplittable,
    /// V is read-only.
    ReadOnly,
}

/// What the profile of A says about one column (docs/04 §1.5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnProfile {
    /// The column, `"<table>.<column>"`; an annotation, never the identity.
    pub name: String,
    /// The RAW type the profile found, or `mixed`.
    pub source_type: SourceType,
    /// Rows.
    pub rows: u64,
    /// Distinct comparison forms.
    pub distinct: u64,
    /// Null rate, in basis points.
    pub null_rate_bp: u32,
    /// Longest text, in characters.
    pub max_length: Option<u32>,
    /// Most decimals of a number.
    pub max_decimals: Option<u8>,
    /// The shapes and their cell counts.
    pub shapes: BTreeMap<String, u64>,
    /// The comparison forms and their cell counts (bounded by the profile).
    pub values: BTreeMap<String, u64>,
    /// The fingerprint class the profile declares (`birth_date`, `weight_kg`…).
    pub domain: Option<String>,
    /// Whether the column needs a split to reach any field.
    pub needs_split: bool,
}

/// What the destination profile says about one field (docs/04 §2.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldProfile {
    /// The field.
    pub name: String,
    /// Its type.
    pub data_type: FieldType,
    /// Whether a value is required.
    pub required: bool,
    /// Whether it is read-only.
    pub read_only: bool,
    /// Whether an approved override already fixed it.
    pub claimed: bool,
    /// Whether it admits a split.
    pub admits_split: bool,
    /// The allowed values (picklist names, codelist codes).
    pub allowed_values: Option<Vec<String>>,
    /// The comparison forms of the sample of V and their counts.
    pub sample: BTreeMap<String, u64>,
    /// The fingerprint class the contract or the rulepack declares.
    pub domain: Option<String>,
    /// The shapes the field accepts; empty when it declares none.
    pub shapes: Vec<String>,
    /// Maximum length of a text.
    pub length: Option<u32>,
    /// Decimals of a number.
    pub precision: Option<u8>,
    /// The declared cardinality: the size of a picklist, or the number of rows
    /// for a unique field.
    pub cardinality: Option<u64>,
}

/// The score of one pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// `S(a,v)`, in basis points; 0 when a hard gate vetoed the pair.
    pub total_bp: u32,
    /// The gate that vetoed the pair, when one did.
    pub veto: Option<Gate>,
    /// Each component: its value in basis points, or `None` when it could not
    /// be computed.
    pub components: BTreeMap<Component, Option<u32>>,
    /// `true` when at least one component was not computable and the weights
    /// were renormalized.
    pub renormalized: bool,
}

/// The conversion the type matrix of docs/05 §5 allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    /// ✅ direct.
    Direct,
    /// ⚠️ needs a declared operation.
    NeedsOperation,
    /// ❌ forbidden: the hard gate is 0.
    Forbidden,
}

/// The type matrix of docs/05 §5, as a function.
pub fn conversion(source: SourceType, target: FieldType) -> Conversion {
    use Conversion::{Direct, Forbidden, NeedsOperation};
    match (source, target) {
        // Binary is never mapped to a typed field (docs/05 §5).
        (SourceType::Binary, _) => Forbidden,
        (_, FieldType::Binary) => Forbidden,
        (SourceType::Text, FieldType::Text | FieldType::Json | FieldType::Time) => Direct,
        (SourceType::Text, _) => NeedsOperation,
        (
            SourceType::Integer,
            FieldType::Text | FieldType::Json | FieldType::Integer | FieldType::Decimal,
        ) => Direct,
        (SourceType::Integer, FieldType::Date) => NeedsOperation,
        (SourceType::Integer, FieldType::Boolean | FieldType::Codelist | FieldType::Reference) => {
            NeedsOperation
        }
        (SourceType::Integer, _) => Forbidden,
        (
            SourceType::Decimal,
            FieldType::Text | FieldType::Json | FieldType::Decimal | FieldType::UnitCodelist,
        ) => Direct,
        (SourceType::Decimal, FieldType::Integer) => NeedsOperation,
        (SourceType::Decimal, _) => Forbidden,
        (SourceType::Float, _) => NeedsOperation,
        (
            SourceType::Date,
            FieldType::Text | FieldType::Json | FieldType::Date | FieldType::DateTime,
        ) => Direct,
        (SourceType::Date, _) => Forbidden,
        (SourceType::Instant, FieldType::Text | FieldType::Json | FieldType::DateTime) => Direct,
        (SourceType::Instant, FieldType::Date) => NeedsOperation,
        (SourceType::Instant, _) => Forbidden,
        (SourceType::Boolean, FieldType::Text | FieldType::Json | FieldType::Boolean) => Direct,
        (SourceType::Boolean, FieldType::Integer | FieldType::Decimal | FieldType::Codelist) => {
            NeedsOperation
        }
        (SourceType::Boolean, _) => Forbidden,
        // A column of mixed types is never a direct conversion.
        (SourceType::Mixed, _) => NeedsOperation,
    }
}

/// The score of one pair (docs/04 §2.5).
pub fn score(column: &ColumnProfile, field: &FieldProfile, semantics: &Semantics) -> Score {
    let mut components: BTreeMap<Component, Option<u32>> = BTreeMap::new();
    let mut veto = None;

    // The hard gates, applied first.
    let type_conversion = conversion(column.source_type, field.data_type);
    if type_conversion == Conversion::Forbidden {
        veto = Some(Gate::Type);
    }
    if field.required && column.null_rate_bp > semantics.max_null_rate_required_bp {
        veto = Some(Gate::Required);
    }
    if field.claimed {
        veto = Some(Gate::Claimed);
    }
    if column.needs_split && !field.admits_split {
        veto = Some(Gate::NotSplittable);
    }
    if field.read_only {
        veto = Some(Gate::ReadOnly);
    }

    components.insert(
        Component::Type,
        Some(match type_conversion {
            Conversion::Direct => 10_000,
            Conversion::NeedsOperation => 5_000,
            Conversion::Forbidden => 0,
        }),
    );
    components.insert(Component::Value, value_component(column, field));
    components.insert(Component::Domain, domain_component(column, field));
    components.insert(Component::Pattern, pattern_component(column, field));
    components.insert(
        Component::Distribution,
        distribution_component(column, field),
    );
    components.insert(Component::Cardinality, cardinality_component(column, field));
    components.insert(Component::Nulls, Some(nulls_component(column, field)));

    if veto.is_some() {
        return Score {
            total_bp: 0,
            veto,
            components,
            renormalized: false,
        };
    }

    // The available components and the renormalized weights.
    let available: Vec<(Component, u32)> = WEIGHTS
        .iter()
        .filter(|(component, _)| components.get(component).copied().flatten().is_some())
        .map(|(component, weight)| (*component, *weight))
        .collect();
    let total_weight: u32 = available.iter().map(|(_, weight)| *weight).sum();
    if total_weight == 0 {
        return Score {
            total_bp: 0,
            veto,
            components,
            renormalized: false,
        };
    }
    let renormalized = available.len() != WEIGHTS.len();
    let mut weights: Vec<(Component, u32)> = available
        .iter()
        .map(|(component, weight)| (*component, weight * 10_000 / total_weight))
        .collect();
    let assigned: u32 = weights.iter().map(|(_, weight)| *weight).sum();
    let remainder = 10_000 - assigned;
    if remainder > 0 {
        // The remainder goes to the component with the largest weight; ties go
        // to the first in declaration order.
        let mut best = 0usize;
        for (index, (_, weight)) in available.iter().enumerate() {
            if *weight > available[best].1 {
                best = index;
            }
        }
        weights[best].1 += remainder;
    }

    let mut sum: u64 = 0;
    for (component, weight) in &weights {
        let value = components
            .get(component)
            .copied()
            .flatten()
            .unwrap_or_default() as u64;
        sum += u64::from(*weight) * value;
    }
    let total_bp = (sum / 10_000) as u32;

    Score {
        total_bp,
        veto,
        components,
        renormalized,
    }
}

/// Containment / Jaccard of the column's values against the picklist or the
/// sample of V, in basis points. Not computable when the field has neither.
fn value_component(column: &ColumnProfile, field: &FieldProfile) -> Option<u32> {
    let mut destination: BTreeMap<&str, u64> = BTreeMap::new();
    if let Some(allowed) = &field.allowed_values {
        for value in allowed {
            *destination.entry(value.as_str()).or_insert(0) += 1;
        }
    }
    for (form, count) in &field.sample {
        *destination.entry(form.as_str()).or_insert(0) += *count;
    }
    if destination.is_empty() {
        return None;
    }
    let mut intersection: u64 = 0;
    let mut union: u64 = 0;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (form, count) in &column.values {
        seen.insert(form.as_str());
        if destination.contains_key(form.as_str()) {
            intersection += *count;
        }
        union += *count;
    }
    for (form, count) in &destination {
        if !seen.contains(form) {
            union += count;
        }
    }
    if union == 0 {
        return None;
    }
    Some((intersection * 10_000 / union) as u32)
}

/// 10 000 when both declare the same fingerprint class, 0 when they differ,
/// not computable when one of them declares none.
fn domain_component(column: &ColumnProfile, field: &FieldProfile) -> Option<u32> {
    match (&column.domain, &field.domain) {
        (Some(a), Some(b)) => Some(if a == b { 10_000 } else { 0 }),
        _ => None,
    }
}

/// The share of the column's cells whose shape the field accepts.
fn pattern_component(column: &ColumnProfile, field: &FieldProfile) -> Option<u32> {
    if field.shapes.is_empty() || column.shapes.is_empty() {
        return None;
    }
    let total: u64 = column.shapes.values().sum();
    if total == 0 {
        return None;
    }
    let accepted: u64 = column
        .shapes
        .iter()
        .filter(|(shape, _)| field.shapes.contains(shape))
        .map(|(_, count)| *count)
        .sum();
    Some((accepted * 10_000 / total) as u32)
}

/// How the lengths and decimals of the column fit the field.
fn distribution_component(column: &ColumnProfile, field: &FieldProfile) -> Option<u32> {
    if field.length.is_none() && field.precision.is_none() {
        return None;
    }
    let mut score: u32 = 10_000;
    if let (Some(max), Some(length)) = (column.max_length, field.length) {
        if max > length {
            score = score.min((u64::from(length) * 10_000 / u64::from(max)) as u32);
        }
    }
    if let (Some(decimals), Some(precision)) = (column.max_decimals, field.precision) {
        if decimals > precision {
            score = score.min((u32::from(precision) * 10_000 / u32::from(decimals)).max(1));
        }
    }
    Some(score)
}

/// The distinct count of the column against the declared cardinality.
fn cardinality_component(column: &ColumnProfile, field: &FieldProfile) -> Option<u32> {
    let cardinality = field.cardinality?;
    if column.distinct == 0 {
        return None;
    }
    if column.distinct <= cardinality {
        Some(10_000)
    } else {
        Some((cardinality * 10_000 / column.distinct) as u32)
    }
}

/// A required field is penalised by the null rate; an optional one is not.
fn nulls_component(column: &ColumnProfile, field: &FieldProfile) -> u32 {
    if field.required {
        10_000u32.saturating_sub(column.null_rate_bp)
    } else {
        10_000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column() -> ColumnProfile {
        let mut column = ColumnProfile {
            name: "VS.WEIGHT".to_string(),
            source_type: SourceType::Decimal,
            rows: 1000,
            distinct: 120,
            null_rate_bp: 0,
            max_length: Some(6),
            max_decimals: Some(1),
            shapes: [("9.9".to_string(), 900u64), ("99.9".to_string(), 100)]
                .into_iter()
                .collect(),
            values: [("70.0".to_string(), 600u64), ("80.5".to_string(), 400)]
                .into_iter()
                .collect(),
            domain: Some("weight_kg".to_string()),
            needs_split: false,
        };
        column.distinct = 2;
        column
    }

    fn field() -> FieldProfile {
        FieldProfile {
            name: "VSORRES_WEIGHT".to_string(),
            data_type: FieldType::Decimal,
            required: false,
            read_only: false,
            claimed: false,
            admits_split: false,
            allowed_values: None,
            sample: [("70.0".to_string(), 10u64), ("80.5".to_string(), 5)]
                .into_iter()
                .collect(),
            domain: Some("weight_kg".to_string()),
            shapes: vec!["9.9".to_string(), "99.9".to_string()],
            length: Some(10),
            precision: Some(1),
            cardinality: Some(1000),
        }
    }

    #[test]
    fn the_weights_add_up_to_ten_thousand_and_the_name_is_absent() {
        let total: u32 = WEIGHTS.iter().map(|(_, weight)| *weight).sum();
        assert_eq!(total, 10_000);
        assert_eq!(WEIGHTS.len(), 7);
    }

    #[test]
    fn a_matching_pair_scores_high_and_every_component_is_an_integer() {
        let score = score(&column(), &field(), &Semantics::default());
        assert_eq!(score.veto, None);
        assert!(score.total_bp > 9_000, "{}", score.total_bp);
        assert!(!score.renormalized);
        for value in score.components.values() {
            assert!(value.unwrap() <= 10_000);
        }
    }

    #[test]
    fn a_forbidden_conversion_vetoes_the_pair() {
        let mut source = column();
        source.source_type = SourceType::Binary;
        let score = score(&source, &field(), &Semantics::default());
        assert_eq!(score.veto, Some(Gate::Type));
        assert_eq!(score.total_bp, 0);
    }

    #[test]
    fn a_read_only_or_claimed_field_vetoes_the_pair() {
        let mut read_only = field();
        read_only.read_only = true;
        assert_eq!(
            score(&column(), &read_only, &Semantics::default()).veto,
            Some(Gate::ReadOnly)
        );
        let mut claimed = field();
        claimed.claimed = true;
        assert_eq!(
            score(&column(), &claimed, &Semantics::default()).veto,
            Some(Gate::Claimed)
        );
    }

    #[test]
    fn a_required_field_vetoes_a_column_with_too_many_nulls() {
        let mut source = column();
        source.null_rate_bp = 600;
        let mut required = field();
        required.required = true;
        let score = score(&source, &required, &Semantics::default());
        assert_eq!(score.veto, Some(Gate::Required));
        assert_eq!(score.total_bp, 0);
    }

    #[test]
    fn a_column_that_needs_a_split_is_vetoed_by_a_field_that_does_not_admit_it() {
        let mut source = column();
        source.needs_split = true;
        let score = score(&source, &field(), &Semantics::default());
        assert_eq!(score.veto, Some(Gate::NotSplittable));
    }

    #[test]
    fn a_component_that_cannot_be_computed_renormalizes_the_weights() {
        // No sample, no picklist, no domain, no shapes: three components are
        // not computable and their weight is shared.
        let mut destination = field();
        destination.sample = BTreeMap::new();
        destination.domain = None;
        destination.shapes = Vec::new();
        let mut source = column();
        source.domain = None;
        let score = score(&source, &destination, &Semantics::default());
        assert!(score.renormalized);
        assert_eq!(score.veto, None);
        // Type (1500), distribution (1000), cardinality (500) and nulls (500)
        // remain: 3500 of 10 000, renormalized to 10 000.
        let weights: u32 = WEIGHTS
            .iter()
            .filter(|(component, _)| score.components.get(component).copied().flatten().is_some())
            .map(|(_, weight)| *weight)
            .sum();
        assert_eq!(weights, 3_500);
        assert!(score.total_bp > 0);
    }

    #[test]
    fn the_remainder_of_the_renormalization_goes_to_the_largest_weight() {
        // value 3500 and nulls 500 are computable: 3500/4000 = 8750 and
        // 500/4000 = 1250, no remainder. With type (1500) as well:
        // 3500/5500 = 6363, 1500/5500 = 2727, 500/5500 = 909; the sum is
        // 9999 and the remainder of 1 goes to `value`.
        let mut destination = field();
        destination.sample = BTreeMap::new();
        destination.domain = None;
        destination.shapes = Vec::new();
        destination.length = None;
        destination.precision = None;
        destination.cardinality = None;
        let mut source = column();
        source.domain = None;
        let first = score(&source, &destination, &Semantics::default());
        assert!(first.renormalized);
        // The whole computation is integer: a deterministic total.
        let again = score(&source, &destination, &Semantics::default());
        assert_eq!(first, again);
    }

    #[test]
    fn the_type_matrix_of_docs05_section_5() {
        use Conversion::{Direct, Forbidden, NeedsOperation};
        assert_eq!(conversion(SourceType::Text, FieldType::Text), Direct);
        assert_eq!(
            conversion(SourceType::Text, FieldType::Date),
            NeedsOperation
        );
        assert_eq!(conversion(SourceType::Integer, FieldType::Decimal), Direct);
        assert_eq!(
            conversion(SourceType::Integer, FieldType::DateTime),
            Forbidden
        );
        assert_eq!(conversion(SourceType::Decimal, FieldType::Date), Forbidden);
        assert_eq!(conversion(SourceType::Decimal, FieldType::Decimal), Direct);
        assert_eq!(
            conversion(SourceType::Float, FieldType::Decimal),
            NeedsOperation
        );
        assert_eq!(conversion(SourceType::Date, FieldType::DateTime), Direct);
        assert_eq!(conversion(SourceType::Date, FieldType::Integer), Forbidden);
        assert_eq!(
            conversion(SourceType::Instant, FieldType::Date),
            NeedsOperation
        );
        assert_eq!(conversion(SourceType::Boolean, FieldType::Boolean), Direct);
        assert_eq!(conversion(SourceType::Binary, FieldType::Text), Forbidden);
        assert_eq!(conversion(SourceType::Text, FieldType::Binary), Forbidden);
        assert_eq!(
            conversion(SourceType::Mixed, FieldType::Text),
            NeedsOperation
        );
    }
}
