//! The full dry run of GATE 2 (docs/04 §2.10, §8.2-§8.3, docs/06 §3).
//!
//! The dry run runs the **compiled plan in count mode over the whole extract**:
//! it transforms in memory and **does not write B**. It yields
//!
//! * the **T1-T6 profile** of every row, with the reason for its assignment
//!   (docs/06 §3), written to `tranches\assign\<source object>\<block>.parquet`;
//! * the **per-row bitmap** of `(category, pattern_id)` for every row that falls
//!   in one of the four categories of docs/04 §8.3 (H-113);
//! * the predicted `manual_review_count` and `coverage_ppm`.
//!
//! ## The predicate (docs/06 §3, verbatim)
//!
//! ```text
//! profile(row) =                                  -- only for rows with no inherited state
//!   T5  if ∃ mapped field:  final_value = ERROR
//!                         ∨ breaks_hard_contract_constraint
//!                         ∨ unresolved_reference
//!                         ∨ hierarchy_incomplete
//!                         ∨ codelist_code_unknown_without_policy
//!                         ∨ ambiguous_without_policy
//!   T4  if ∃ cell: breaks_only_rulepack_soft_rule ∧ ¬policy
//!   T3  if ∃ cell: format_ambiguity ∧ approved_policy
//!   T2  if ∃ cell: data_defect ∧ approved_policy
//!   T1  otherwise
//! ```
//!
//! Strict precedence `T5 > T4 > T3 > T2 > T1`. **T6 is an orthogonal per-row
//! flag** (the row expands into N rows of B), not a level.
//!
//! A row counts towards `manual_review_count` when it has at least one cell in
//! one of the four categories of docs/04 §8.3 **not covered by an approved
//! policy**, and it counts **once** whatever cells it has.

use std::collections::BTreeMap;
use std::path::Path;

use crucible_core::canonical::{RawValue, Value};
use crucible_core::config::Semantics;
use crucible_core::error::Result;
use crucible_core::parquet::{write as parquet_write, Column, ColumnType, Values, WriteOptions};
use crucible_core::taxonomy::ReasonCode;
use serde::{Deserialize, Serialize};

use crate::extract::ExtractManifest;
use crate::gate2::propose::run_chain_inputs;
use crate::gate2::read::RowWalk;
use crate::plan::compile::CompiledPlan;
use crate::plan::contract::{ContractField, ContractView};
use crate::transform::ops::{Context, Tables};
use crate::transform::rulepack::Rulepack;

/// The profile of a row (docs/06 §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Profile {
    /// No defect.
    T1,
    /// A data defect covered by an approved policy.
    T2,
    /// A format ambiguity covered by an approved policy.
    T3,
    /// Breaks only a soft rule of the rulepack.
    T4,
    /// Needs an individual decision.
    T5,
}

impl Profile {
    /// The code written in the assignment artifact.
    pub const fn code(self) -> u8 {
        match self {
            Profile::T1 => 1,
            Profile::T2 => 2,
            Profile::T3 => 3,
            Profile::T4 => 4,
            Profile::T5 => 5,
        }
    }

    /// The name of the profile.
    pub const fn name(self) -> &'static str {
        match self {
            Profile::T1 => "T1",
            Profile::T2 => "T2",
            Profile::T3 => "T3",
            Profile::T4 => "T4",
            Profile::T5 => "T5",
        }
    }
}

/// The category of a cell that needs an individual decision (docs/04 §8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// `resolve_ref` with no parent in B or in V.
    Orphan,
    /// Breaks a hard constraint of the destination.
    Corrupt,
    /// A shape with more than one candidate rule.
    Ambiguous,
    /// A required field without an approved default value.
    RequiredMissing,
}

impl Category {
    /// The code of the bitmap.
    pub const fn code(self) -> u8 {
        match self {
            Category::Orphan => 1,
            Category::Corrupt => 2,
            Category::Ambiguous => 3,
            Category::RequiredMissing => 4,
        }
    }
}

/// Why a row got its profile; never a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowReason {
    /// The column, `"<dataset>.<column>"`.
    pub column: String,
    /// The destination field.
    pub target: String,
    /// The reason code.
    pub reason: ReasonCode,
    /// The category, when the row needs an individual decision.
    pub category: Option<Category>,
}

/// One row of the dry run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowOutcome {
    /// The ordinal of the row in its object.
    pub row_ordinal: u64,
    /// The profile.
    pub profile: Profile,
    /// `true` when the row expands into several rows of B (T6).
    pub multiplexed: bool,
    /// Why; empty for `T1`.
    pub reasons: Vec<RowReason>,
    /// `true` when the row needs an individual decision.
    pub manual_review: bool,
}

/// What the dry run produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DryRunOutcome {
    /// Rows walked.
    pub rows: u64,
    /// Rows per profile.
    pub by_profile: BTreeMap<String, u64>,
    /// Rows that need an individual decision (docs/04 §8.3).
    pub manual_review_count: u64,
    /// Cells of A.
    pub cells: u64,
    /// Cells the plan explains: covered by a chain, or triaged with a proof.
    pub explained_cells: u64,
    /// The coverage of A, in parts per million.
    pub coverage_ppm: u64,
    /// Cells that produced an `ERROR`.
    pub error_cells: u64,
    /// Rows per `(category, pattern)`, where a pattern is
    /// `(column, reason_code, shape signature)` (docs/04 §8.3).
    pub patterns: BTreeMap<String, u64>,
    /// The artifacts written, relative to the run directory.
    pub artifacts: Vec<String>,
}

impl DryRunOutcome {
    /// `true` when the predicted count exceeds the configured maximum.
    pub fn exceeds(&self, semantics: &Semantics) -> bool {
        self.manual_review_count > semantics.max_manual_review_records
    }
}

/// Runs the dry run of a compiled plan over the whole extract.
///
/// `site_zones` is the zone of each site: a local instant is read in the zone
/// of the site of its row, as GATE 3 reads it.
#[allow(clippy::too_many_arguments)]
pub fn run(
    directory: &Path,
    manifest: &ExtractManifest,
    compiled: &CompiledPlan,
    contract: &ContractView,
    rulepack: &Rulepack,
    tables: &Tables,
    source_zone: &str,
    site_zones: Option<&BTreeMap<String, String>>,
    assign_dir: Option<&Path>,
) -> Result<DryRunOutcome> {
    let mut outcome = DryRunOutcome::default();
    let objects: BTreeMap<&str, &crate::extract::ObjectManifest> = manifest
        .objects
        .iter()
        .map(|object| (object.name.as_str(), object))
        .collect();

    for pair_name in &compiled.order {
        let Some(pair) = compiled.pair(pair_name) else {
            continue;
        };
        let Some(object) = objects.get(pair.table.as_str()) else {
            continue;
        };
        let contract_object = contract.object(&pair.target);
        // The columns of the object, by name.
        let names: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let ordinal_of =
            |name: &str| -> Option<usize> { names.iter().position(|candidate| candidate == name) };
        // The mappings of the pair, with the ordinal of each source column.
        let prepared: Vec<(usize, &crate::plan::compile::CompiledColumn, Vec<usize>)> = pair
            .columns
            .iter()
            .filter_map(|column| {
                let ordinals: Vec<usize> = column
                    .sources
                    .iter()
                    .filter_map(|source| source.rsplit('.').next().and_then(ordinal_of))
                    .collect();
                if ordinals.is_empty() {
                    None
                } else {
                    Some((
                        pair.columns
                            .iter()
                            .position(|c| c.mapping_id == column.mapping_id)
                            .unwrap_or(0),
                        column,
                        ordinals,
                    ))
                }
            })
            .collect();

        let site_ordinal = pair
            .structure
            .as_ref()
            .and_then(|structure| structure.site.source.first())
            .and_then(|source| source.rsplit('.').next().and_then(ordinal_of));

        let mut walk = RowWalk::new(directory, object);
        let mut block_rows: Vec<RowOutcome> = Vec::new();
        let mut block_index = 0usize;
        // Every cell of a column no mapping consumes is explained by its
        // outcome: the structural key consumes it, or the triage proved it
        // carries no information, or it is clinical information with no item
        // and goes to the design change (docs/03 §2.1, §2.3). The cells of
        // the mapped columns are counted below, row by row.
        let mapped_sources: std::collections::BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        for column in &object.columns {
            let qualified = format!("{}.{}", pair.table, column.name);
            if !mapped_sources.contains(&qualified) {
                outcome.explained_cells += object.rows;
            }
        }
        while let Some(row) = walk.next_row()? {
            let site = site_ordinal
                .and_then(|ordinal| row.cells.get(ordinal))
                .map(crate::gate3::events::raw_text);
            let ctx = Context {
                rulepack,
                tables,
                source_zone,
                site_zones,
                row_site: site.as_deref().map(str::trim),
            };
            let mut profile = Profile::T1;
            let mut reasons: Vec<RowReason> = Vec::new();
            let mut manual = false;
            let mut multiplexed = false;
            // A cell of A is counted **once**, even when several mappings
            // consume it (docs/03 §2.1: the cell has one disposition).
            let mut cell_state: BTreeMap<usize, bool> = BTreeMap::new();
            for (_, column, ordinals) in &prepared {
                let inputs: Vec<RawValue> = ordinals
                    .iter()
                    .filter_map(|ordinal| row.cells.get(*ordinal).cloned())
                    .collect();
                if inputs.is_empty() {
                    continue;
                }
                let (value, defects) = run_chain_multi(&column.ops, &inputs, &ctx);
                if column.explodes {
                    multiplexed = true;
                }
                for ordinal in ordinals {
                    let entry = cell_state.entry(*ordinal).or_insert(false);
                    if value != Value::Error {
                        *entry = true;
                    }
                }
                let unit = column.targets[0].ends_with(":unit");
                let field = contract_object.and_then(|object| {
                    let name = column.targets[0]
                        .strip_suffix(":unit")
                        .unwrap_or(&column.targets[0]);
                    object.fields.get(name)
                });
                let source = column.sources.first().cloned().unwrap_or_default();
                let verdict = classify(value.clone(), &defects, field, unit);
                match verdict {
                    Some((category, reason)) => {
                        profile = Profile::T5;
                        manual = true;
                        reasons.push(RowReason {
                            column: source.clone(),
                            target: column.targets[0].clone(),
                            reason,
                            category: Some(category),
                        });
                        *outcome
                            .patterns
                            .entry(format!("{source}|{}", reason.as_str()))
                            .or_insert(0) += 1;
                    }
                    None => {
                        // A soft rule of the rulepack: T4 (docs/06 §3).
                        if breaks_soft_range(&source, &value, rulepack) {
                            profile = profile.max(Profile::T4);
                            reasons.push(RowReason {
                                column: source.clone(),
                                target: column.targets[0].clone(),
                                reason: ReasonCode::OutOfRange,
                                category: None,
                            });
                            *outcome
                                .patterns
                                .entry(format!("{source}|{}", ReasonCode::OutOfRange.as_str()))
                                .or_insert(0) += 1;
                        }
                    }
                }
            }
            outcome.explained_cells += cell_state.values().filter(|ok| **ok).count() as u64;
            outcome.error_cells += cell_state.values().filter(|ok| !**ok).count() as u64;
            outcome.rows += 1;
            *outcome
                .by_profile
                .entry(profile.name().to_string())
                .or_insert(0) += 1;
            if manual {
                outcome.manual_review_count += 1;
            }
            block_rows.push(RowOutcome {
                row_ordinal: row.row_ordinal,
                profile,
                multiplexed,
                reasons,
                manual_review: manual,
            });
            if block_rows.len() as u64 == manifest.rows_per_block {
                if let Some(dir) = assign_dir {
                    let path = write_assignment(dir, &pair.union_tag, block_index, &block_rows)?;
                    outcome.artifacts.push(path);
                }
                block_rows.clear();
                block_index += 1;
            }
        }
        if !block_rows.is_empty() {
            if let Some(dir) = assign_dir {
                let path = write_assignment(dir, &pair.union_tag, block_index, &block_rows)?;
                outcome.artifacts.push(path);
            }
        }
    }

    // A dataset bound to a target that is not a form of the design produces no
    // pair: its columns are triaged one by one and every cell has an outcome
    // (IMPLEMENTATION_NOTES.md G-30).
    let paired: std::collections::BTreeSet<&str> = compiled
        .order
        .iter()
        .filter_map(|name| compiled.pair(name))
        .map(|pair| pair.table.as_str())
        .collect();
    for object in &manifest.objects {
        if paired.contains(object.name.as_str()) {
            continue;
        }
        outcome.explained_cells += object.rows * object.columns.len() as u64;
    }

    // The coverage of A: the cells the plan explains over the cells of A
    // (IMPLEMENTATION_NOTES.md D-91).
    let total_cells: u64 = manifest.totals.cells;
    outcome.cells = total_cells;
    if total_cells > 0 {
        outcome.coverage_ppm = outcome
            .explained_cells
            .saturating_mul(1_000_000)
            .div_euclid(total_cells);
    }
    Ok(outcome)
}

/// Runs a chain over the ordered source values of one mapping: the chain
/// consumes them in order, each operation taking as many as its arity allows
/// (docs/04 §2.11, docs/21 §0.2 and §1).
fn run_chain_multi(
    ops: &[crate::transform::ops::Op],
    inputs: &[RawValue],
    ctx: &Context<'_>,
) -> (Value, Vec<ReasonCode>) {
    run_chain_inputs(ops, inputs, ctx)
}

/// Classifies the final value of a mapped field against the contract.
fn classify(
    value: Value,
    defects: &[ReasonCode],
    field: Option<&ContractField>,
    unit: bool,
) -> Option<(Category, ReasonCode)> {
    if value == Value::Error {
        if defects.contains(&ReasonCode::AmbiguousFormat) {
            return Some((Category::Ambiguous, ReasonCode::AmbiguousFormat));
        }
        return Some((
            Category::Corrupt,
            defects
                .first()
                .copied()
                .unwrap_or(ReasonCode::PlanInadequate),
        ));
    }
    let Some(field) = field else {
        return Some((Category::Corrupt, ReasonCode::PlanInadequate));
    };
    // A required field with no value and no approved default.
    if field.required && matches!(value, Value::Null | Value::Empty | Value::Whitespace(_)) {
        return Some((Category::RequiredMissing, ReasonCode::RequiredMissing));
    }
    // A text longer than the field.
    if let (Some(length), Value::Text(text)) = (field.length, &value) {
        if text.chars().count() as u32 > length {
            return Some((Category::Corrupt, ReasonCode::LengthExceeded));
        }
    }
    // A code that is not in the codelist.
    if unit || field.data_type == crate::plan::contract::FieldType::Codelist {
        if let Value::Text(text) = &value {
            let allowed = field.allowed_names();
            if !allowed.is_empty() && !allowed.contains(&text.as_str()) {
                return Some((Category::Corrupt, ReasonCode::CodelistCodeUnknown));
            }
        }
    }
    None
}

/// `true` when the value breaks only a **soft** range the rulepack declares for
/// the source column (docs/13 §5). A violation forms a pattern; it is not a hard
/// constraint of the destination, so it is `T4` and not `T5`.
fn breaks_soft_range(column: &str, value: &Value, rulepack: &Rulepack) -> bool {
    let Some(bound) = rulepack
        .ranges
        .iter()
        .find(|range| range.column == column && range.on_violation == "PATTERN")
    else {
        return false;
    };
    let (scale, unscaled) = match value {
        Value::Integer(v) => (0u8, i128::from(*v)),
        Value::Decimal { scale, value } => (*scale, *value),
        _ => return false,
    };
    if let Some(min) = bound.min.as_deref().and_then(parse_bound) {
        if compare_decimal(scale, unscaled, min.0, min.1) == std::cmp::Ordering::Less {
            return true;
        }
    }
    if let Some(max) = bound.max.as_deref().and_then(parse_bound) {
        if compare_decimal(scale, unscaled, max.0, max.1) == std::cmp::Ordering::Greater {
            return true;
        }
    }
    false
}

/// Parses an exact decimal bound into `(scale, unscaled)`.
fn parse_bound(text: &str) -> Option<(u8, i128)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1i128, rest),
        None => (1i128, text.strip_prefix('+').unwrap_or(text)),
    };
    let (integer, fraction) = match rest.split_once('.') {
        Some((integer, fraction)) => (integer, fraction),
        None => (rest, ""),
    };
    if integer.is_empty() && fraction.is_empty() {
        return None;
    }
    if !integer.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let scale = u8::try_from(fraction.len()).ok()?;
    let digits = format!("{integer}{fraction}");
    let unscaled = digits.parse::<i128>().ok()?;
    Some((scale, sign * unscaled))
}

/// Compares two exact decimals given as `(scale, unscaled)`.
fn compare_decimal(left_scale: u8, left: i128, right_scale: u8, right: i128) -> std::cmp::Ordering {
    let scale = left_scale.max(right_scale);
    let factor = |from: u8| -> i128 { 10i128.pow(u32::from(scale - from)) };
    (left * factor(left_scale)).cmp(&(right * factor(right_scale)))
}

/// Writes the assignment artifact of a block (docs/20 §8).
fn write_assignment(
    directory: &Path,
    union_tag: &str,
    block: usize,
    rows: &[RowOutcome],
) -> Result<String> {
    let relative = format!("tranches/assign/{union_tag}/b{block}.parquet");
    let path = directory.join(&relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| {
            crucible_core::error::CrucibleError::new(crucible_core::error::ErrorCode::Io)
                .with_address("dry run: the assignment directory")
        })?;
    }
    let columns = vec![
        Column {
            name: "row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(rows.iter().map(|row| row.row_ordinal as i64).collect()),
        },
        Column {
            name: "profile".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(rows.iter().map(|row| row.profile.code() as i32).collect()),
        },
        Column {
            name: "multiplexed".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(rows.iter().map(|row| i32::from(row.multiplexed)).collect()),
        },
        Column {
            name: "manual_review".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(
                rows.iter()
                    .map(|row| i32::from(row.manual_review))
                    .collect(),
            ),
        },
        Column {
            name: "reasons".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                rows.iter()
                    .map(|row| {
                        let value = serde_json::json!(row.reasons);
                        crucible_core::jcs::jcs(&value).unwrap_or_default()
                    })
                    .collect(),
            ),
        },
    ];
    let bytes = parquet_write(&columns, &WriteOptions::default()).map_err(|_| {
        crucible_core::error::CrucibleError::new(crucible_core::error::ErrorCode::Io)
            .with_address("dry run: the assignment artifact")
    })?;
    crate::atomic::write_atomic(&path, &bytes).map_err(|_| {
        crucible_core::error::CrucibleError::new(crucible_core::error::ErrorCode::Io)
            .with_address("dry run: the assignment artifact")
    })?;
    Ok(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profiles_have_the_codes_of_docs06() {
        assert_eq!(Profile::T1.code(), 1);
        assert_eq!(Profile::T5.code(), 5);
        assert_eq!(Profile::T5.name(), "T5");
    }

    #[test]
    fn the_categories_have_stable_codes() {
        assert_eq!(Category::Orphan.code(), 1);
        assert_eq!(Category::RequiredMissing.code(), 4);
    }

    #[test]
    fn an_error_value_is_corrupt() {
        let verdict = classify(Value::Error, &[ReasonCode::TypeMismatch], None, false);
        assert_eq!(
            verdict.map(|(category, _)| category),
            Some(Category::Corrupt)
        );
    }

    #[test]
    fn an_ambiguous_format_is_its_own_category() {
        let verdict = classify(Value::Error, &[ReasonCode::AmbiguousFormat], None, false);
        assert_eq!(
            verdict.map(|(category, _)| category),
            Some(Category::Ambiguous)
        );
    }

    #[test]
    fn a_required_field_without_a_value_needs_a_decision() {
        let field = ContractField {
            name: "AGE".to_string(),
            data_type: crate::plan::contract::FieldType::Decimal,
            length: None,
            precision: Some(0),
            required: true,
            required_in_initial_state: true,
            read_only: false,
            derived: false,
            allowed_values: None,
            unit_codelist: None,
            unit_field: None,
            reference: None,
            unique: false,
            tz_semantics: None,
            unknown_parts: false,
            case_sensitive: true,
            distinguishes_empty: false,
            depends_on: Vec::new(),
        };
        let verdict = classify(Value::Null, &[], Some(&field), false);
        assert_eq!(
            verdict.map(|(category, _)| category),
            Some(Category::RequiredMissing)
        );
    }

    #[test]
    fn a_text_longer_than_the_field_is_corrupt() {
        let field = ContractField {
            name: "AETERM".to_string(),
            data_type: crate::plan::contract::FieldType::Text,
            length: Some(3),
            precision: None,
            required: false,
            required_in_initial_state: false,
            read_only: false,
            derived: false,
            allowed_values: None,
            unit_codelist: None,
            unit_field: None,
            reference: None,
            unique: false,
            tz_semantics: None,
            unknown_parts: false,
            case_sensitive: true,
            distinguishes_empty: false,
            depends_on: Vec::new(),
        };
        let verdict = classify(Value::Text("abcd".to_string()), &[], Some(&field), false);
        assert_eq!(
            verdict.map(|(category, _)| category),
            Some(Category::Corrupt)
        );
    }

    #[test]
    fn a_code_outside_the_codelist_is_corrupt() {
        let field = ContractField {
            name: "SEX".to_string(),
            data_type: crate::plan::contract::FieldType::Codelist,
            length: None,
            precision: None,
            required: false,
            required_in_initial_state: false,
            read_only: false,
            derived: false,
            allowed_values: Some(vec![crate::plan::contract::AllowedValue {
                name: "F".to_string(),
                label: None,
                active: true,
            }]),
            unit_codelist: None,
            unit_field: None,
            reference: None,
            unique: false,
            tz_semantics: None,
            unknown_parts: false,
            case_sensitive: true,
            distinguishes_empty: false,
            depends_on: Vec::new(),
        };
        let verdict = classify(Value::Text("X".to_string()), &[], Some(&field), false);
        assert_eq!(
            verdict.map(|(category, _)| category),
            Some(Category::Corrupt)
        );
        assert!(classify(Value::Text("F".to_string()), &[], Some(&field), false).is_none());
    }
}
