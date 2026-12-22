//! The proposal of the operation chain of a (column, field) pair
//! (docs/04 §2.3-§2.5, docs/21 §0-§1, docs/13 §3-§5).
//!
//! A chain is **proposed, never guessed silently**: this module builds an
//! ordered, closed list of candidate chains from the destination field's type,
//! the column's profile and the rulepack, measures each one **exactly** over
//! the distinct values of the column with their cell counts (docs/04 §8.2), and
//! returns them all. The caller decides: GATE 2 refuses a chain whose coverage
//! is below `rule_coverage_min_bp` (docs/15 §4 test 11), refuses to auto-approve
//! a column with two candidate rules that both cover something (docs/04 §2.13,
//! docs/08 §6.1 barrier 2), and reports every ambiguity instead of resolving it
//! (docs/04 §2.4).
//!
//! Nothing here reads a cell of V and nothing here decides that an item exists:
//! the chain maps onto a field the contract already declares.

use std::collections::BTreeMap;

use crucible_core::canonical::{RawValue, Value};
use crucible_core::taxonomy::ReasonCode;

use crate::gate2::read::ColumnSummary;
use crate::gate2::scoring::SourceType;
use crate::plan::contract::{ContractField, FieldType};
use crate::plan::model::LossyOp;
use crate::transform::decimal::Rounding;
use crate::transform::ops::{
    apply, apply_first, CastTo, Context, EmptyAs, EnumTarget, GroupSep, Hyphens, Loss, NullTo,
    OnMissing, Op, Partial, SpaceAs, TimeUnit,
};
use crate::transform::rulepack::{Detect, RuleClass, Rulepack};
use crate::transform::text::Side;

/// What one chain does to the distinct values of a column, in cells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChainMeasure {
    /// Cells of the column (`n`).
    pub cells: u64,
    /// Cells whose final value is not `ERROR`.
    pub covered_cells: u64,
    /// Cells whose final value is `ERROR`.
    pub uncovered_cells: u64,
    /// Cells that failed with `AMBIGUOUS_FORMAT`: a shape with more than one
    /// candidate rule that read differently (docs/04 §2.4, H-158).
    pub ambiguous_cells: u64,
    /// Why the uncovered cells failed, by reason code.
    pub reasons: BTreeMap<ReasonCode, u64>,
}

impl ChainMeasure {
    /// The coverage of the chain in basis points, rounded **down**: a chain
    /// that covers 94.999 % is not a chain that covers 95 % (docs/04 §8.2).
    pub fn coverage_bp(&self) -> u32 {
        if self.cells == 0 {
            return 10_000;
        }
        let bp = self.covered_cells.saturating_mul(10_000) / self.cells;
        u32::try_from(bp).unwrap_or(u32::MAX)
    }

    /// `true` when the chain left an ambiguity that no policy covers.
    pub fn has_ambiguity(&self) -> bool {
        self.ambiguous_cells > 0
    }
}

/// One candidate chain, measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    /// The operations, in order.
    pub ops: Vec<Op>,
    /// The declared losses of the operations that lose something (P1).
    pub lossy: Vec<LossyOp>,
    /// What it does to the column.
    pub measure: ChainMeasure,
    /// The rulepack rules the chain uses, in order; empty for a chain that
    /// uses none. This is what the ambiguity census of docs/08 §6.1 reads.
    pub rule_ids: Vec<String>,
}

impl Chain {
    /// A short, value-free description of the chain.
    pub fn describe(&self) -> String {
        self.ops
            .iter()
            .map(|op| op.name())
            .collect::<Vec<_>>()
            .join(" -> ")
    }
}

/// The proposal for one (column, field) pair.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Proposal {
    /// Every candidate that was measured, in the deterministic order they
    /// were generated.
    pub candidates: Vec<Chain>,
}

impl Proposal {
    /// The best candidate: the highest coverage, then the fewest operations,
    /// then the first in generation order. Never a value of A decides.
    pub fn best(&self) -> Option<&Chain> {
        self.candidates
            .iter()
            .enumerate()
            .max_by(|(left_index, left), (right_index, right)| {
                left.measure
                    .coverage_bp()
                    .cmp(&right.measure.coverage_bp())
                    // Fewer operations wins a tie: the simplest chain that
                    // reaches the format is the one a human can review.
                    .then_with(|| right.ops.len().cmp(&left.ops.len()))
                    .then_with(|| right_index.cmp(left_index))
            })
            .map(|(_, chain)| chain)
    }

    /// The rules that cover something in at least one candidate: the
    /// **ambiguity census** of docs/08 §6.1 barrier 2.
    ///
    /// A column with two candidate rules that both cover something is never
    /// auto-approved (docs/04 §2.13 condition 4).
    pub fn rules_in_conflict(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for chain in &self.candidates {
            if chain.measure.covered_cells == 0 {
                continue;
            }
            for id in &chain.rule_ids {
                if !out.contains(id) {
                    out.push(id.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// `true` when the census found more than one rule that covers something.
    pub fn is_ambiguous(&self) -> bool {
        self.rules_in_conflict().len() > 1
    }
}

/// Applies a chain to one RAW value (docs/21 §0.2: the first operation
/// receives the RAW value converted by `initial_value`).
pub fn run_chain(ops: &[Op], raw: &RawValue, ctx: &Context<'_>) -> (Value, Vec<ReasonCode>) {
    run_chain_inputs(ops, std::slice::from_ref(raw), ctx)
}

/// Applies a chain to the **ordered list of source values** of a mapping.
///
/// A chain consumes the sources in order: each operation takes as many of the
/// queued values as its arity allows (docs/04 §2.11, docs/21 §1). That is what
/// makes a two-input operation such as `normalize_unit` (value and unit,
/// docs/21 §12) expressible as a chain over `source[]` of several columns: the
/// operations before it consume the value, and it consumes what is left.
///
/// A `RAW_FLOAT` has no initial value (docs/21 §0.2): the entry stays in the
/// queue as a raw value and the operation that consumes it must accept a float,
/// which `apply_first` checks.
pub fn run_chain_inputs(
    ops: &[Op],
    raws: &[RawValue],
    ctx: &Context<'_>,
) -> (Value, Vec<ReasonCode>) {
    let (values, reasons) = run_chain_outputs(ops, raws, ctx);
    // Several outputs left: the parts of a `split`. A caller that wants one
    // value must use `run_chain_outputs`; here the single value is the first
    // and the parts are the caller's business.
    (values.into_iter().next().unwrap_or(Value::Error), reasons)
}

/// Runs a chain over the ordered source values of a mapping and returns **every**
/// output the chain leaves: one, or the N parts of a `split` in output order
/// (docs/21 section 10).
pub fn run_chain_outputs(
    ops: &[Op],
    raws: &[RawValue],
    ctx: &Context<'_>,
) -> (Vec<Value>, Vec<ReasonCode>) {
    if ops.is_empty() {
        return match raws.first().map(crate::transform::initial::initial_value) {
            Some(crate::transform::initial::Initial::Value(value)) => (vec![value], Vec::new()),
            Some(crate::transform::initial::Initial::NeedsConversion) => {
                (vec![Value::Error], vec![ReasonCode::TypeMismatch])
            }
            Some(crate::transform::initial::Initial::Error(reason)) => {
                (vec![Value::Error], vec![reason])
            }
            None => (vec![Value::Error], vec![ReasonCode::PlanInadequate]),
        };
    }
    // The queue: an INTERP value, or a RAW value that still needs conversion.
    enum Queued {
        Value(Value),
        Raw(RawValue),
    }
    let mut queue: Vec<Queued> = raws.iter().cloned().map(Queued::Raw).collect();
    let mut reasons: Vec<ReasonCode> = Vec::new();

    for op in ops {
        let (min, max) = op.arity();
        if queue.is_empty() {
            reasons.push(ReasonCode::PlanInadequate);
            return (vec![Value::Error], reasons);
        }
        // A `constant` consumes nothing (docs/21 section 15); every other
        // operation takes as many queued values as its arity allows.
        let take = if max == 0 { 0 } else { queue.len().min(max) };
        if take < min {
            reasons.push(ReasonCode::PlanInadequate);
            return (vec![Value::Error], reasons);
        }
        let taken: Vec<Queued> = queue.drain(..take).collect();
        // Convert the taken entries for this operation.
        let mut values: Vec<Value> = Vec::with_capacity(taken.len());
        let mut float: Option<RawValue> = None;
        for entry in taken {
            match entry {
                Queued::Value(value) => values.push(value),
                Queued::Raw(raw) => match crate::transform::initial::initial_value(&raw) {
                    crate::transform::initial::Initial::Value(value) => values.push(value),
                    crate::transform::initial::Initial::Error(reason) => {
                        reasons.push(reason);
                        values.push(Value::Error);
                    }
                    crate::transform::initial::Initial::NeedsConversion => {
                        if float.is_none() && op.accepts_float() {
                            float = Some(raw);
                        } else {
                            reasons.push(ReasonCode::TypeMismatch);
                            values.push(Value::Error);
                        }
                    }
                },
            }
        }
        let outcome = match float {
            Some(raw) if values.is_empty() => apply_first(op, &raw, ctx),
            _ => apply(op, &values, ctx),
        };
        reasons.extend(outcome.defects.iter().map(|defect| defect.reason));
        let produced = outcome.values;
        if produced.is_empty() {
            reasons.push(ReasonCode::PlanInadequate);
            return (vec![Value::Error], reasons);
        }
        // The outputs go back at the front, in order.
        for (index, value) in produced.into_iter().enumerate() {
            queue.insert(index, Queued::Value(value));
        }
    }

    // What is left is the output of the chain: one value, or the parts of a
    // `split` in output order. A RAW value that no operation consumed is **not**
    // an output: it is a source column this chain does not read (docs/04
    // section 2.11: "each operation takes as many of the queued values as its
    // arity allows"), and it is never turned into an ERROR.
    let mut out = Vec::with_capacity(queue.len());
    for entry in queue {
        if let Queued::Value(value) = entry {
            out.push(value);
        }
    }
    if out.is_empty() {
        out.push(Value::Error);
    }
    (out, reasons)
}

/// How many of the `sources` a chain **consumes**, in order (docs/04 section
/// 2.11, docs/21 section 1).
///
/// The queue starts with every source as a RAW value; each operation takes as
/// many entries from the front as its arity allows, and what it produces goes
/// back to the front. A chain that leaves a source in the queue does not read
/// that column, so it must not be declared as a source of the mapping: the
/// builder uses this to keep `source[]` truthful.
///
/// A chain that cannot run at all keeps every source, so that the compile
/// reports the plan as inadequate instead of silently dropping a column.
pub fn sources_consumed(ops: &[Op], sources: usize) -> usize {
    let mut values = 0usize;
    let mut raws = sources;
    let mut consumed = 0usize;
    for op in ops {
        let (min, max) = op.arity();
        let available = values + raws;
        let take = if max == 0 { 0 } else { available.min(max) };
        if take < min {
            return sources;
        }
        let from_values = values.min(take);
        let from_raws = take - from_values;
        values -= from_values;
        raws -= from_raws;
        consumed += from_raws;
        values += op.outputs().unwrap_or(1);
    }
    consumed
}

#[cfg(test)]
mod tests_queue {
    use super::*;
    use crate::transform::ops::{Context, Op, Tables};
    use crate::transform::rulepack::Rulepack;

    fn ctx_of<'a>(rulepack: &'a Rulepack, tables: &'a Tables) -> Context<'a> {
        Context {
            rulepack,
            tables,
            source_zone: "UTC",
            site_zones: None,
            row_site: None,
        }
    }

    fn trim() -> Op {
        Op::Trim {
            side: crate::transform::text::Side::Both,
        }
    }

    fn cast_decimal(scale: u8) -> Op {
        Op::Cast {
            to: crate::transform::ops::CastTo::Decimal,
            scale: Some(scale),
            time_unit: None,
            rounding: None,
            decimal_sep: Some('.'),
            group_sep: Some(crate::transform::ops::GroupSep::None),
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        }
    }

    fn normalize_unit() -> Op {
        Op::NormalizeUnit {
            units: "units.toml".to_string(),
            analyte: crate::transform::ops::Analyte::Fixed("body_weight".to_string()),
            scale: 1,
            rounding: crate::transform::decimal::Rounding::HalfEven,
            from: None,
            to: None,
            factor: None,
            when_unit: None,
        }
    }

    /// A chain that leaves a source in the queue does **not** read it, and the
    /// leftover is never an output (docs/04 section 2.11). This is the defect
    /// that held the A_control vital signs: the entry declares the value column
    /// and the unit column, and the value chain consumes only the first.
    #[test]
    fn a_source_the_chain_does_not_consume_is_not_an_output() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        let ops = vec![trim(), cast_decimal(0)];
        let raws = vec![
            RawValue::Text("120".to_string()),
            RawValue::Text("MMHG".to_string()),
        ];
        let (values, reasons) = run_chain_outputs(&ops, &raws, &ctx);
        assert!(reasons.is_empty(), "{reasons:?}");
        assert_eq!(
            values,
            vec![Value::Decimal {
                scale: 0,
                value: 120
            }],
            "only the produced value is an output"
        );
    }

    #[test]
    fn sources_consumed_counts_what_the_chain_reads() {
        assert_eq!(sources_consumed(&[trim(), cast_decimal(0)], 2), 1);
        assert_eq!(
            sources_consumed(&[trim(), cast_decimal(1), normalize_unit()], 2),
            2
        );
        assert_eq!(sources_consumed(&[trim()], 1), 1);
        // A `constant` consumes nothing.
        let constant = Op::Constant {
            value: crate::transform::ops::ConstValue::Text {
                v: "KG".to_string(),
            },
        };
        assert_eq!(sources_consumed(&[constant], 1), 0);
    }

    /// A `constant` takes no input (docs/21 section 15): with a source in the
    /// queue it must not consume it.
    #[test]
    fn a_constant_consumes_no_source() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        let ops = vec![Op::Constant {
            value: crate::transform::ops::ConstValue::Text {
                v: "KG".to_string(),
            },
        }];
        let (values, reasons) = run_chain_outputs(&ops, &[RawValue::Text("LB".to_string())], &ctx);
        assert!(reasons.is_empty(), "{reasons:?}");
        assert_eq!(values, vec![Value::Text("KG".to_string())]);
    }
}

/// Measures a chain over the distinct values of a column with their counts.
///
/// `values` is `(RAW value, cells that carry it)`; the caller walks the extract
/// once (see [`crate::gate2::read::walk_distinct`]) and feeds this.
pub fn measure<I>(ops: &[Op], values: I, ctx: &Context<'_>) -> ChainMeasure
where
    I: IntoIterator<Item = (RawValue, u64)>,
{
    let mut measure = ChainMeasure::default();
    for (raw, count) in values {
        measure.cells += count;
        let (value, reasons) = run_chain(ops, &raw, ctx);
        if value == Value::Error {
            measure.uncovered_cells += count;
            if reasons.is_empty() {
                *measure
                    .reasons
                    .entry(ReasonCode::PlanInadequate)
                    .or_insert(0) += count;
            }
            for reason in reasons {
                if reason == ReasonCode::AmbiguousFormat {
                    measure.ambiguous_cells += count;
                }
                *measure.reasons.entry(reason).or_insert(0) += count;
            }
        } else {
            measure.covered_cells += count;
        }
    }
    measure
}

/// The declared losses of a chain (docs/04 §2.11, P1): every operation that is
/// not reversible must say what it loses, or the plan does not compile.
pub fn losses_of(ops: &[Op]) -> Vec<LossyOp> {
    ops.iter()
        .filter_map(|op| match op.loss() {
            Loss::None => None,
            Loss::Declared(loses) => Some(LossyOp {
                op: op.name().to_string(),
                loses: loses.to_string(),
            }),
        })
        .collect()
}

/// The rulepack rules a chain uses, in order.
fn rules_of(ops: &[Op], rulepack: &Rulepack) -> Vec<String> {
    let mut out = Vec::new();
    for op in ops {
        match op {
            Op::ParseDate { rules, .. } | Op::ParseTimestamp { rules, .. } => {
                for id in rules {
                    if rulepack.rule(id).is_some() && !out.contains(id) {
                        out.push(id.clone());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// What the destination field asks of a chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    field_type: FieldType,
    scale: u8,
    time_unit: TimeUnit,
    unknown_parts: bool,
    case_sensitive: bool,
    length: Option<u32>,
}

impl Target {
    fn of(field: &ContractField) -> Target {
        Target {
            field_type: field.data_type,
            scale: field.precision.unwrap_or(0),
            time_unit: TimeUnit::S,
            unknown_parts: field.unknown_parts,
            case_sensitive: field.case_sensitive,
            length: field.length,
        }
    }
}

/// The rulepack's date rules, in `(priority, id)` order.
fn date_rules(rulepack: &Rulepack) -> Vec<&crate::transform::rulepack::Rule> {
    rulepack
        .rules
        .iter()
        .filter(|rule| rule.class == RuleClass::Date)
        .collect()
}

/// The rulepack's timestamp rules, in `(priority, id)` order.
fn timestamp_rules(rulepack: &Rulepack) -> Vec<&crate::transform::rulepack::Rule> {
    rulepack
        .rules
        .iter()
        .filter(|rule| rule.class == RuleClass::Timestamp)
        .collect()
}

/// The serial rules of `parse_date` (docs/21 §4): the ones that read a number.
fn serial_date_rules() -> Vec<String> {
    vec![
        "excel_serial_1900".to_string(),
        "excel_serial_1904".to_string(),
        "sas_date_1960".to_string(),
    ]
}

/// The text rules of the rulepack, in `(priority, id)` order: the ones a chain
/// may apply before a parse.
fn text_rules(rulepack: &Rulepack) -> Vec<&crate::transform::rulepack::Rule> {
    rulepack
        .rules
        .iter()
        .filter(|rule| rule.class == RuleClass::Text)
        .collect()
}

/// Builds the candidate chains of a (column, field) pair, in a deterministic
/// order.
///
/// The list is **closed**: it is built from the destination type, the column's
/// RAW type, the rulepack and the field's declared shape, and nothing else. A
/// candidate that cannot reach the field's format is not generated.
pub fn candidates(
    column: &ColumnSummary,
    field: &ContractField,
    rulepack: &Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
) -> Vec<Vec<Op>> {
    let target = Target::of(field);
    let source = column.source_type();
    let mut out: Vec<Vec<Op>> = Vec::new();

    // The hygiene prelude: a column whose text carries edge whitespace or a
    // sentinel list gets `trim` and/or `null_map` first. Both variants are
    // generated; the measurement decides (docs/04 §2.4).
    let preludes: Vec<Vec<Op>> = preludes(column, field, rulepack);

    for prelude in &preludes {
        for core in cores(source, &target, column, field, rulepack, enums) {
            let mut ops = prelude.clone();
            ops.extend(core);
            if !out.contains(&ops) {
                out.push(ops);
            }
        }
    }
    // A destination that does not distinguish an empty string from null must
    // not receive `EMPTY` (docs/21 section 8); without a `null_map` the plan
    // does not compile. The `null_map` goes **after** the operations that can
    // open `EMPTY` and before the operation that produces a non-text format.
    //
    // `EMPTY` can only appear when the source is text or when an operation of
    // the chain can produce it (`trim`, `split`, `regex_extract`, `concat` and
    // `cast` to text); a numeric, date or boolean source that never passes
    // through one of them needs no `null_map` at all.
    let opens_empty = column.has_text()
        || out.iter().any(|chain| {
            chain.iter().any(|op| {
                matches!(
                    op,
                    Op::Trim { .. }
                        | Op::Split { .. }
                        | Op::RegexExtract { .. }
                        | Op::Concat { .. }
                        | Op::Cast {
                            to: CastTo::Text,
                            ..
                        }
                )
            })
        });
    if !field.distinguishes_empty && opens_empty {
        let sentinels = if rulepack.sentinels.per_column.contains_key(&column.name) {
            column.name.clone()
        } else {
            "global".to_string()
        };
        let null_map = Op::NullMap {
            sentinels,
            to: Some(NullTo::Null),
            empty_as: Some(EmptyAs::Null),
            space_as: Some(SpaceAs::Null),
        };
        for ops in out.iter_mut() {
            if matches!(ops.last(), Some(Op::NullMap { .. })) {
                continue;
            }
            // A `RAW_FLOAT` has no initial value: its first operation must stay
            // the one that accepts it (docs/21 section 0.2).
            let float_head = column.source_type() == SourceType::Float;
            let append = matches!(field.data_type, FieldType::Text)
                && ops
                    .last()
                    .map(|op| {
                        matches!(
                            op,
                            Op::Identity
                                | Op::Trim { .. }
                                | Op::NormalizeCase { .. }
                                | Op::RegexExtract { .. }
                                | Op::Split { .. }
                                | Op::Concat { .. }
                                | Op::Coalesce { .. }
                                | Op::Constant { .. }
                                | Op::Cast {
                                    to: CastTo::Text,
                                    ..
                                }
                        )
                    })
                    .unwrap_or(false);
            if append {
                ops.push(null_map.clone());
            } else if ops.len() > 1 {
                let at = ops.len() - 1;
                ops.insert(at, null_map.clone());
            } else if !float_head && !ops.is_empty() {
                ops.insert(0, null_map.clone());
            }
        }
    }
    out
}

/// The hygiene preludes of a column, in order.
fn preludes(column: &ColumnSummary, field: &ContractField, rulepack: &Rulepack) -> Vec<Vec<Op>> {
    let mut out: Vec<Vec<Op>> = vec![Vec::new()];
    let column_key = column.name.clone();

    // A `null_map` is proposed when the rulepack approves a sentinel list for
    // the column and the destination cannot hold a sentinel (docs/13 §4,
    // docs/21 §8).
    let sentinels = rulepack.sentinels.of(&column_key);
    if !sentinels.is_empty() {
        let mut ops = vec![Op::NullMap {
            sentinels: "global".to_string(),
            to: Some(NullTo::Null),
            empty_as: Some(if field.distinguishes_empty {
                EmptyAs::Keep
            } else {
                EmptyAs::Null
            }),
            space_as: Some(SpaceAs::Null),
        }];
        if !out.contains(&ops) {
            out.push(ops.clone());
        }
        // With a trim first, so that `"  NA  "` is a sentinel.
        ops.insert(0, Op::Trim { side: Side::Both });
        if !out.contains(&ops) {
            out.push(ops);
        }
    }

    // A trim alone, for a text column: the measurement decides whether it
    // changes anything.
    let trim = vec![Op::Trim { side: Side::Both }];
    if !out.contains(&trim) {
        out.push(trim);
    }
    out
}

/// The core of a chain: what converts the column into the field's format.
fn cores(
    source: crate::gate2::scoring::SourceType,
    target: &Target,
    column: &ColumnSummary,
    field: &ContractField,
    rulepack: &Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
) -> Vec<Vec<Op>> {
    use crate::gate2::scoring::SourceType as S;
    let mut out: Vec<Vec<Op>> = Vec::new();

    match (source, target.field_type) {
        // ---- text destinations -------------------------------------------
        (S::Text, FieldType::Text) => {
            out.push(vec![Op::Identity]);
            if !target.case_sensitive {
                out.push(vec![Op::NormalizeCase {
                    to: crate::transform::ops::CaseTo::Upper,
                    mode: crate::transform::ops::CaseMode::Ascii,
                }]);
            }
            // The hyphens of an EDC text item (docs/21 §3).
            if column.char_classes.contains_key("hyphen_unicode") {
                out.push(vec![Op::Cast {
                    to: CastTo::Text,
                    scale: None,
                    time_unit: None,
                    rounding: None,
                    decimal_sep: None,
                    group_sep: None,
                    true_values: None,
                    false_values: None,
                    hyphens: Some(Hyphens::ToHyphenMinus),
                    utc: None,
                    format: None,
                    seconds: None,
                }]);
            }
        }
        (S::Integer, FieldType::Text) | (S::Decimal, FieldType::Text) => {
            out.push(vec![Op::Cast {
                to: CastTo::Text,
                scale: None,
                time_unit: None,
                rounding: None,
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            }]);
        }
        (S::Date, FieldType::Text) => {
            out.push(vec![Op::Cast {
                to: CastTo::Text,
                scale: None,
                time_unit: None,
                rounding: None,
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            }]);
        }

        // ---- numeric destinations ----------------------------------------
        (S::Text, FieldType::Decimal) => {
            for (sep, group) in [
                ('.', GroupSep::None),
                (',', GroupSep::None),
                ('.', GroupSep::Char(',')),
                (',', GroupSep::Char('.')),
            ] {
                out.push(vec![Op::Cast {
                    to: CastTo::Decimal,
                    scale: Some(target.scale),
                    time_unit: None,
                    rounding: Some(Rounding::HalfEven),
                    decimal_sep: Some(sep),
                    group_sep: Some(group),
                    true_values: None,
                    false_values: None,
                    hyphens: None,
                    utc: None,
                    format: None,
                    seconds: None,
                }]);
            }
        }
        (S::Integer, FieldType::Decimal) => {
            out.push(vec![Op::Cast {
                to: CastTo::Decimal,
                scale: Some(target.scale),
                time_unit: None,
                rounding: Some(Rounding::HalfEven),
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            }]);
        }
        (S::Decimal, FieldType::Decimal) => {
            if target.scale != 0 {
                out.push(vec![Op::Cast {
                    to: CastTo::Decimal,
                    scale: Some(target.scale),
                    time_unit: None,
                    rounding: Some(Rounding::HalfEven),
                    decimal_sep: None,
                    group_sep: None,
                    true_values: None,
                    false_values: None,
                    hyphens: None,
                    utc: None,
                    format: None,
                    seconds: None,
                }]);
            }
            out.push(vec![Op::Identity]);
        }
        (S::Text, FieldType::Integer) => {
            for sep in ['.', ','] {
                out.push(vec![Op::Cast {
                    to: CastTo::Int,
                    scale: None,
                    time_unit: None,
                    rounding: Some(Rounding::HalfEven),
                    decimal_sep: Some(sep),
                    group_sep: Some(GroupSep::None),
                    true_values: None,
                    false_values: None,
                    hyphens: None,
                    utc: None,
                    format: None,
                    seconds: None,
                }]);
            }
        }
        (S::Integer, FieldType::Integer) => out.push(vec![Op::Identity]),
        (S::Decimal, FieldType::Integer) => {
            out.push(vec![Op::Cast {
                to: CastTo::Int,
                scale: None,
                time_unit: None,
                rounding: Some(Rounding::HalfEven),
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            }]);
        }

        // ---- boolean ------------------------------------------------------
        (S::Text, FieldType::Boolean) => {
            for (truthy, falsy) in [
                (vec!["Y", "YES", "TRUE", "1"], vec!["N", "NO", "FALSE", "0"]),
                (vec!["y", "yes", "true", "1"], vec!["n", "no", "false", "0"]),
                (vec!["S", "SI", "TRUE", "1"], vec!["N", "NO", "FALSE", "0"]),
            ] {
                out.push(vec![Op::Cast {
                    to: CastTo::Bool,
                    scale: None,
                    time_unit: None,
                    rounding: None,
                    decimal_sep: None,
                    group_sep: None,
                    true_values: Some(truthy.iter().map(|v| v.to_string()).collect()),
                    false_values: Some(falsy.iter().map(|v| v.to_string()).collect()),
                    hyphens: None,
                    utc: None,
                    format: None,
                    seconds: None,
                }]);
            }
        }
        (S::Boolean, FieldType::Boolean) => out.push(vec![Op::Identity]),
        (S::Integer, FieldType::Boolean) => {
            out.push(vec![Op::Cast {
                to: CastTo::Bool,
                scale: None,
                time_unit: None,
                rounding: None,
                decimal_sep: None,
                group_sep: None,
                true_values: Some(vec!["1".to_string()]),
                false_values: Some(vec!["0".to_string()]),
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            }]);
        }

        // ---- dates --------------------------------------------------------
        (S::Text, FieldType::Date) => {
            let rules = date_rules(rulepack);
            // One chain per single rule: the measurement shows which rule
            // covers what, and the census shows the conflicts (docs/04 §2.4).
            for rule in &rules {
                out.push(vec![Op::ParseDate {
                    rules: vec![rule.id.clone()],
                    century_pivot: None,
                    partial: partial_for(target),
                }]);
            }
            // The ordered list: first match per value (docs/04 §2.4).
            if rules.len() > 1 {
                out.push(vec![Op::ParseDate {
                    rules: rules.iter().map(|rule| rule.id.clone()).collect(),
                    century_pivot: None,
                    partial: partial_for(target),
                }]);
            }
            // The serial rules, for a numeric text column.
            out.push(vec![Op::ParseDate {
                rules: serial_date_rules(),
                century_pivot: None,
                partial: partial_for(target),
            }]);
        }
        (S::Integer, FieldType::Date) | (S::Decimal, FieldType::Date) => {
            out.push(vec![Op::ParseDate {
                rules: serial_date_rules(),
                century_pivot: None,
                partial: partial_for(target),
            }]);
        }
        (S::Date, FieldType::Date) => out.push(vec![Op::Identity]),
        (S::Date, FieldType::DateTime) => {
            out.push(vec![Op::Cast {
                to: CastTo::Instant,
                scale: None,
                time_unit: Some(target.time_unit),
                rounding: None,
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: Some(field.tz_semantics.as_deref() == Some("UTC")),
                format: None,
                seconds: None,
            }]);
        }
        (S::Text, FieldType::DateTime) => {
            let rules = timestamp_rules(rulepack);
            for rule in &rules {
                out.push(vec![Op::ParseTimestamp {
                    rules: vec![rule.id.clone()],
                    zone: None,
                    on_gap: None,
                    on_fold: None,
                }]);
            }
            if rules.len() > 1 {
                out.push(vec![Op::ParseTimestamp {
                    rules: rules.iter().map(|rule| rule.id.clone()).collect(),
                    zone: None,
                    on_gap: None,
                    on_fold: None,
                }]);
            }
            out.push(vec![Op::ParseTimestamp {
                rules: vec!["iso8601".to_string(), "sas_datetime_1960".to_string()],
                zone: None,
                on_gap: None,
                on_fold: None,
            }]);
        }
        (S::Instant, FieldType::DateTime) => out.push(vec![Op::Identity]),
        (S::Instant, FieldType::Date) => {
            // An instant to a date is a cast to text then a parse: the closed
            // vocabulary has no direct operation (docs/21 §3).
            out.push(vec![
                Op::Cast {
                    to: CastTo::Text,
                    scale: None,
                    time_unit: None,
                    rounding: None,
                    decimal_sep: None,
                    group_sep: None,
                    true_values: None,
                    false_values: None,
                    hyphens: None,
                    utc: None,
                    format: None,
                    seconds: None,
                },
                Op::ParseDate {
                    rules: vec!["iso-date".to_string()],
                    century_pivot: None,
                    partial: partial_for(target),
                },
            ]);
        }

        // ---- codelists ----------------------------------------------------
        (S::Text, FieldType::Codelist) | (S::Text, FieldType::UnitCodelist) => {
            // A codelist item is written with the **code** (docs/21 §7), so a
            // chain must end with `map_enum` or a text constant: a bare
            // identity is not a chain that produces the field's format. Without
            // a declared table that maps every value to a code of the codelist
            // there is no candidate, and the column goes to the triage.
            let allowed = field.allowed_names();
            for (name, table) in enums {
                let all_codes = table
                    .values()
                    .all(|destination| allowed.contains(&destination.as_str()));
                if all_codes && !table.is_empty() {
                    out.push(vec![Op::MapEnum {
                        table: name.clone(),
                        on_missing: Some(OnMissing::Error),
                        target: Some(EnumTarget::Codelist),
                    }]);
                }
            }
        }

        // ---- everything else is not proposed ------------------------------
        _ => {}
    }
    out
}

/// `partial` of `parse_date`: only a destination that admits unknown parts may
/// declare it (docs/21 §4.1).
fn partial_for(target: &Target) -> Option<Partial> {
    if target.unknown_parts {
        Some(Partial::Un)
    } else {
        None
    }
}

/// Proposes and measures every candidate chain of a (column, field) pair.
///
/// `values` yields `(RAW value, cells)` for the distinct values of the column;
/// the walk is done once by the caller and the closure is called per candidate,
/// so the extract is read a single time for the whole pair.
pub fn propose<F>(
    column: &ColumnSummary,
    field: &ContractField,
    rulepack: &Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
    source_zone: &str,
    mut values: F,
) -> Proposal
where
    F: FnMut() -> Vec<(RawValue, u64)>,
{
    let tables = crate::transform::ops::Tables {
        enums: enums.clone(),
        parents_in_b: BTreeMap::new(),
        v_lookup: BTreeMap::new(),
    };
    let ctx = Context {
        rulepack,
        tables: &tables,
        source_zone,
        site_zones: None,
        row_site: None,
    };
    let distinct = values();
    let mut candidates = Vec::new();
    for ops in candidates_of(column, field, rulepack, enums) {
        let measure = measure(&ops, distinct.iter().cloned(), &ctx);
        candidates.push(Chain {
            lossy: losses_of(&ops),
            rule_ids: rules_of(&ops, rulepack),
            ops,
            measure,
        });
    }
    Proposal { candidates }
}

/// The candidate chains, without measuring them.
pub fn candidates_of(
    column: &ColumnSummary,
    field: &ContractField,
    rulepack: &Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
) -> Vec<Vec<Op>> {
    candidates(column, field, rulepack, enums)
}

/// The rules of a class the rulepack declares, in `(priority, id)` order.
pub fn rules_of_class(
    rulepack: &Rulepack,
    class: RuleClass,
) -> Vec<&crate::transform::rulepack::Rule> {
    rulepack
        .rules
        .iter()
        .filter(|rule| rule.class == class)
        .collect()
}

/// `true` when the rule detects a number (an Excel or SAS serial).
pub fn is_numeric_rule(rule: &crate::transform::rulepack::Rule) -> bool {
    matches!(rule.detect, Detect::Numeric)
}

/// The text rules of the rulepack, exposed for the template's `ops` check.
pub fn text_rule_ids(rulepack: &Rulepack) -> Vec<String> {
    text_rules(rulepack)
        .into_iter()
        .map(|rule| rule.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::rulepack::Sentinels;

    fn rulepack() -> Rulepack {
        Rulepack {
            name: "test".to_string(),
            version: 1,
            rules: Vec::new(),
            sentinels: Sentinels::default(),
            units: Vec::new(),
            ranges: Vec::new(),
            enums: BTreeMap::new(),
            required: Vec::new(),
            subject_shapes: Vec::new(),
        }
    }

    fn column(raw_type: &str, classes: &[&str]) -> ColumnSummary {
        let mut raw_types = BTreeMap::new();
        raw_types.insert(raw_type.to_string(), 10);
        let mut char_classes = BTreeMap::new();
        for class in classes {
            char_classes.insert((*class).to_string(), 10);
        }
        ColumnSummary {
            name: "DM.BRTHDTC".to_string(),
            n: 10,
            raw_types,
            char_classes,
            ..ColumnSummary::default()
        }
    }

    fn field(data_type: FieldType) -> ContractField {
        ContractField {
            name: "BRTHDTC".to_string(),
            data_type,
            length: None,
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
        }
    }

    #[test]
    fn a_text_column_onto_a_text_field_proposes_identity() {
        let pack = rulepack();
        let chains = candidates(
            &column("RAW_TEXT", &[]),
            &field(FieldType::Text),
            &pack,
            &BTreeMap::new(),
        );
        assert!(chains
            .iter()
            .any(|ops| ops.first() == Some(&Op::Identity) && ops.len() == 2));
        assert!(chains
            .iter()
            .all(|ops| matches!(ops.last(), Some(Op::NullMap { .. }))));
    }

    #[test]
    fn a_text_column_onto_a_date_field_proposes_the_serial_rules_too() {
        let pack = rulepack();
        let chains = candidates(
            &column("RAW_TEXT", &[]),
            &field(FieldType::Date),
            &pack,
            &BTreeMap::new(),
        );
        assert!(chains.iter().any(|ops| ops.iter().any(|op| matches!(
            op,
            Op::ParseDate { rules, .. } if rules.contains(&"sas_date_1960".to_string())
        ))));
    }

    #[test]
    fn a_binary_column_is_never_proposed() {
        let pack = rulepack();
        let chains = candidates(
            &column("RAW_BYTES", &[]),
            &field(FieldType::Text),
            &pack,
            &BTreeMap::new(),
        );
        assert!(chains.is_empty());
    }

    #[test]
    fn coverage_is_rounded_down() {
        let measure = ChainMeasure {
            cells: 10_000,
            covered_cells: 9_499,
            ..ChainMeasure::default()
        };
        assert_eq!(measure.coverage_bp(), 9_499);
        let exact = ChainMeasure {
            cells: 10_000,
            covered_cells: 9_500,
            ..ChainMeasure::default()
        };
        assert_eq!(exact.coverage_bp(), 9_500);
    }

    #[test]
    fn an_empty_column_is_fully_covered() {
        assert_eq!(ChainMeasure::default().coverage_bp(), 10_000);
    }

    #[test]
    fn a_chain_that_loses_declares_it() {
        let ops = vec![Op::Trim { side: Side::Both }];
        let losses = losses_of(&ops);
        assert_eq!(losses.len(), 1);
        assert_eq!(losses[0].op, "trim");
    }

    #[test]
    fn an_identity_chain_loses_nothing() {
        assert!(losses_of(&[Op::Identity]).is_empty());
    }
}
