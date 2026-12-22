//! The transformation of the extract into B, in the casebook model
//! (docs/04 §3.2, §3.3, §3.8; docs/21 §0.6).
//!
//! One row of B is **one item group occurrence of one form**, with its full
//! structural key and its items. The transformation is a pure function of the
//! extract, the compiled plan, the rulepack and the tables: both auditors
//! recompute it and must obtain the same bytes.
//!
//! | What | Rule |
//! | --- | --- |
//! | Structural key | site, subject, event group, event group sequence, event, form, form sequence, item group, item group sequence (docs/04 §2.17.3) |
//! | Sequences | `assign_sequence` inside the pair, from the extract order; a pure function, so two runs and two thread counts agree (docs/21 §0.6) |
//! | Values | the wire format of the item type (docs/23 §4.1): code, `yyyy-MM-dd`, `…Z`, `HH:mm`, `true`/`false`, value + unit code |
//! | Shadow columns | `__src_object`, `__src_row`, `__src_idx` and `__src_<letter>` per consumed column (docs/04 §3.3) |
//! | Held rows | `pending_decision`, `rejected`, `quarantined`, `exploded_empty` go to `B/held/` with their reason (docs/04 §3.2) |
//!
//! **No value of A reaches a log, an error or a panic**: a defect carries a
//! column, a target, a reason code and a sentence.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::canonical::{RawValue, Value};
use crucible_core::hash::{Hash, PlainHasher};
use crucible_core::taxonomy::ReasonCode;
use serde::{Deserialize, Serialize};

use crate::extract::{ExtractManifest, ObjectManifest};
use crate::gate2::read::RowWalk;
use crate::plan::compile::{CompiledColumn, CompiledPair, CompiledPlan};
use crate::plan::contract::{ContractField, ContractView, FieldType};
use crate::transform::ops::{Context, Op, Partial};
use crate::transform::rulepack::{RangeEntry, RuleClass};

/// The profile of a row of B (docs/06 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Profile {
    /// Everything maps without ambiguity.
    T1,
    /// A data defect resolved by an approved policy.
    T2,
    /// An ambiguity resolved by an approved policy.
    T3,
    /// Only a soft rulepack rule is broken.
    T4,
    /// Uninsertable: an `ERROR`, a hard contract constraint, an unresolved
    /// reference, an incomplete hierarchy or an unknown codelist code.
    T5,
}

impl Profile {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Profile::T1 => "T1",
            Profile::T2 => "T2",
            Profile::T3 => "T3",
            Profile::T4 => "T4",
            Profile::T5 => "T5",
        }
    }
}

/// Why a row of B was held instead of reaching B (docs/03 §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// T5 with no decision yet (H-100).
    PendingDecision,
    /// An explicit decision rejected it.
    Rejected,
    /// A policy or an intervention quarantined it.
    Quarantined,
    /// `explode` produced no row.
    ExplodedEmpty,
}

impl Held {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Held::PendingDecision => "pending_decision",
            Held::Rejected => "rejected",
            Held::Quarantined => "quarantined",
            Held::ExplodedEmpty => "exploded_empty",
        }
    }
}

/// One defect of a row: a column, a target, a reason code and a sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defect {
    /// The source column, `"<dataset>.<column>"`.
    pub column: String,
    /// The destination field.
    pub target: String,
    /// The reason code (docs/03 §5).
    pub reason: ReasonCode,
}

/// The structural key of a row of B (docs/04 §2.17.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralKey {
    /// Site.
    pub site: String,
    /// Subject.
    pub subject: String,
    /// Event group.
    pub event_group: String,
    /// Sequence of the event group.
    pub event_group_seq: u32,
    /// Event.
    pub event: String,
    /// Form.
    pub form: String,
    /// Sequence of the form.
    pub form_seq: u32,
    /// Item group.
    pub item_group: String,
    /// Sequence of the item group.
    pub item_group_seq: u32,
}

impl StructuralKey {
    /// The identity of the row in B (docs/02 §B.5): a pure function of the
    /// structural key, with no global counter.
    pub fn identity(&self) -> String {
        format!(
            "{}/{}/{}/{}/{}/{}/{}/{}/{}",
            self.site,
            self.subject,
            self.event_group,
            self.event_group_seq,
            self.event,
            self.form,
            self.form_seq,
            self.item_group,
            self.item_group_seq
        )
    }
}

/// One row of B.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BRow {
    /// The identity of the row in B (`<target>#<source>:<row>.<index>`,
    /// docs/02 §B.5).
    pub b_id: String,
    /// The structural key.
    pub key: StructuralKey,
    /// The items, by name, in the wire format of their type; a value that is
    /// not sent is absent.
    pub items: super::rowmap::RowMap,
    /// The profile of the row.
    pub profile: Profile,
    /// `true` when the row expands to several rows of B (`explode`).
    pub multiplexed: bool,
    /// The shadow columns: `__src_object`, `__src_row`, `__src_idx` and one
    /// `__src_<letter>` per consumed column (docs/04 §3.3).
    pub shadow: super::rowmap::RowMap,
    /// The defects that made the row T5.
    pub defects: Vec<Defect>,
}

/// One row that does not reach B.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldRow {
    /// The `row_ordinal` in A.
    pub row_ordinal: u64,
    /// Why it was held.
    pub held: Held,
    /// The defects, with their reason codes.
    pub defects: Vec<Defect>,
    /// The digest of the RAW cells of the row, so that the auditors can
    /// recompute it from the extract (docs/04 §3.2).
    pub raw_digest: String,
}

/// One row of A that a signed decision keeps out of B (docs/03 §2.5, H-250).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedRow {
    /// The pair the row belongs to.
    pub pair: String,
    /// The `row_ordinal` in A.
    pub row_ordinal: u64,
    /// `NO_INFORMATION` or `SPONSOR_DECLINED`.
    pub outcome: String,
    /// The reason code of the defect the decision resolves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The external sign-off, for `SPONSOR_DECLINED`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sponsor_signoff: Option<String>,
}

/// The outcome of transforming one pair.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PairOutcome {
    /// The pair, `<table>→<target>`.
    pub pair: String,
    /// The rows of B, in `row_ordinal` order.
    pub rows: Vec<BRow>,
    /// The rows that did not reach B.
    pub held: Vec<HeldRow>,
    /// The rows a signed decision keeps out of B (`SKIP`, `SPONSOR_DECLINED`).
    #[serde(default)]
    pub skipped: Vec<SkippedRow>,
    /// Rows per profile.
    pub by_profile: BTreeMap<String, u64>,
    /// The control totals (docs/04 §3.4).
    pub totals: ControlTotals,
    /// The digest of every row of B, in order.
    pub rows_digest: String,
}

/// The control totals of a pair (docs/04 §3.4). GATE 4 verifies them, it does
/// not recompute them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlTotals {
    /// Rows of A read.
    pub a_rows: u64,
    /// Cells of A read.
    pub a_cells: u64,
    /// Rows of B written.
    pub b_rows: u64,
    /// Cells of B written (the items).
    pub b_cells: u64,
    /// Rows held.
    pub held_rows: u64,
    /// Rows a signed decision keeps out of B.
    #[serde(default)]
    pub skipped_rows: u64,
    /// Rows per profile.
    pub profiles: BTreeMap<String, u64>,
    /// Rows that need a decision.
    pub manual_review_count: u64,
}

/// `true` when the control totals of a pair reconcile with its own rows: the
/// verdict Auditor 1 computes from its results (second audit item 13), never a
/// constant.
pub fn result_reconciles(outcome: &PairOutcome) -> bool {
    let b_rows = outcome.rows.len() as u64;
    let b_cells: u64 = outcome.rows.iter().map(|row| row.items.len() as u64).sum();
    let held = outcome.held.len() as u64;
    let skipped = outcome.skipped.len() as u64;
    let profiles: u64 = outcome.by_profile.values().sum();
    outcome.totals.b_rows == b_rows
        && outcome.totals.b_cells == b_cells
        && outcome.totals.held_rows == held
        && outcome.totals.skipped_rows == skipped
        && outcome.totals.a_rows == b_rows + held + skipped
        && profiles == b_rows + held
        && outcome.totals.profiles == outcome.by_profile
        && outcome.rows_digest.starts_with("b3:")
}

/// What the transformation needs besides the compiled plan.
#[derive(Debug)]
pub struct TransformRequest<'a> {
    /// The directory of the extract.
    pub directory: &'a std::path::Path,
    /// The manifest of the extract.
    pub manifest: &'a ExtractManifest,
    /// The compiled plan.
    pub plan: &'a CompiledPlan,
    /// The contract view.
    pub contract: &'a ContractView,
    /// The design: the sequences need the repeating flags and the codelist
    /// order of `design_order` (docs/21 section 0.6).
    pub design: &'a crucible_core::contract::StudyDesign,
    /// The rulepack and the tables.
    pub context: Context<'a>,
    /// The events of the run, when the plan declares event sources. A form
    /// row is placed in the instance this table declares (docs/04 §2.17.3).
    pub events: Option<&'a crate::gate3::events::EventTable>,
    /// The signed decisions of the run (docs/07 §3, docs/11, H-249, H-250).
    pub decisions: Option<&'a crate::decisions::Decisions>,
}

/// The accession number of a central laboratory transfer (docs/23 §6.4).
const ACCESSION_COLUMN: &str = "ACCSNUM";

/// One row of B before its sequences are assigned.
#[derive(Debug, Clone)]
struct Draft {
    row_ordinal: u64,
    items: super::rowmap::RowMap,
    shadow: super::rowmap::RowMap,
    defects: Vec<Defect>,
    /// Non-fatal defects of a row that still reaches B (soft rulepack ranges,
    /// T4, docs/06 §2): the row is loaded with them, never in silence.
    soft_defects: Vec<Defect>,
    /// Digest of the RAW cells of the row without the row ordinal: two rows
    /// with the same digest are exact duplicates.
    content_digest: Hash,
    /// The row carries a signed row decision.
    has_decision: bool,
    /// The RAW text of the sequence `order_by` columns of the pair: two rows
    /// with the same natural key and the same values here conflict if their
    /// content differs.
    raw_order_values: Vec<String>,
    /// The natural key without the accession number of the laboratory: a
    /// repeated sample has another number and claims the same place.
    conflict_key: Vec<u8>,
    multiplexed: bool,
    site: String,
    subject: String,
    event_group: String,
    event: String,
    item_group: String,
    key_complete: bool,
    natural_key: Vec<u8>,
    union_tag: std::sync::Arc<str>,
    raw_digest: Hash,
    /// The INTERP text of every source column, for `order_by` (docs/21 section
    /// 0.6: "source columns after their operations").
    order_values: BTreeMap<String, String>,
    /// `source column -> the item it writes`, for `order_by` (docs/21 section
    /// 0.6: the numeric fields sort numerically).
    /// Shared by every row of the pair: one copy per pair, not per row.
    order_items: std::sync::Arc<BTreeMap<String, String>>,
    /// The exact binary64 of a `RAW_FLOAT` column that no mapping consumes and
    /// that is used only as a structural key (docs/21 section 0.6 rule 3,
    /// H-257).
    order_floats: BTreeMap<String, f64>,
    /// `source column -> its initial value is numeric`, for a column no
    /// mapping consumes: an INTEGER or DECIMAL INTERP input sorts numerically
    /// (docs/21 section 0.6 rule 3).
    order_numeric: BTreeMap<String, bool>,
    /// The `assign_sequence` rules of the pair the row came from.
    /// Shared by every row of the pair: one copy per pair, not per row.
    sequences: std::sync::Arc<Vec<crate::plan::model::SequenceRule>>,
    /// The index of that pair in the object.
    pair_index: usize,
    event_group_seq: u32,
    form_seq: u32,
    item_group_seq: u32,
    /// The event instance the row was placed into; `None` when the plan has
    /// no event source, so the row creates its own instance.
    event_resolved: bool,
}

impl Default for Draft {
    /// A draft with no cells. Both digests are written before the draft is
    /// read (`collect_drafts`); the default is the digest of no bytes, never a
    /// digest of a row.
    fn default() -> Self {
        Draft {
            row_ordinal: 0,
            items: super::rowmap::RowMap::new(),
            shadow: super::rowmap::RowMap::new(),
            defects: Vec::new(),
            soft_defects: Vec::new(),
            content_digest: Hash::of(&[]),
            has_decision: false,
            raw_order_values: Vec::new(),
            conflict_key: Vec::new(),
            multiplexed: false,
            site: String::new(),
            subject: String::new(),
            event_group: String::new(),
            event: String::new(),
            item_group: String::new(),
            key_complete: false,
            natural_key: Vec::new(),
            union_tag: std::sync::Arc::from(""),
            raw_digest: Hash::of(&[]),
            order_values: BTreeMap::new(),
            order_items: std::sync::Arc::new(BTreeMap::new()),
            order_floats: BTreeMap::new(),
            order_numeric: BTreeMap::new(),
            sequences: std::sync::Arc::new(Vec::new()),
            pair_index: 0,
            event_group_seq: 0,
            form_seq: 0,
            item_group_seq: 0,
            event_resolved: false,
        }
    }
}

/// A comparable sort value of `order_by` (docs/21 section 0.6 rule 3): `NULL`
/// last, numbers numerically, everything else by UTF-8 bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SortValue {
    /// A value that is not null; the payload orders it.
    Value(Vec<u8>),
    /// `NULL` sorts last.
    Null,
}

impl SortValue {
    /// The sort value of a `RAW_FLOAT` used only as a structural key
    /// (docs/21 section 0.6 rule 3, H-257): the **exact binary64 value**, with
    /// no cast and no decimal conversion.
    pub(crate) fn of_float(value: f64) -> SortValue {
        if value.is_nan() {
            // A NaN has no order: it sorts with the nulls.
            return SortValue::Null;
        }
        let bits = value.to_bits();
        let mut out = Vec::with_capacity(9);
        if value.is_sign_negative() {
            // The magnitude's bits inverted, so that a larger magnitude sorts
            // first among the negatives.
            out.push(0u8);
            out.extend(bits.to_be_bytes().map(|byte| !byte));
        } else {
            out.push(1u8);
            out.extend(bits.to_be_bytes());
        }
        SortValue::Value(out)
    }

    /// The sort value of a wire text, numeric when the field is numeric.
    pub(crate) fn of(text: &str, numeric: bool) -> SortValue {
        if text.is_empty() {
            return SortValue::Null;
        }
        if numeric {
            if let Some((negative, digits)) = parse_decimal(text) {
                let (integer, fraction) = match digits.split_once('.') {
                    Some((integer, fraction)) => (integer.to_string(), fraction.to_string()),
                    None => (digits.clone(), String::new()),
                };
                let mut out = Vec::new();
                // The sign byte, then the integer part padded to 40 digits and
                // the fraction padded to 20, so that bytes order numerically.
                out.push(if negative { 0u8 } else { 1u8 });
                out.extend(format!("{integer:0>40}").bytes());
                out.extend(format!("{fraction:0<20}").bytes());
                if negative {
                    // The larger magnitude is the smaller number.
                    for byte in &mut out[1..] {
                        *byte = !*byte;
                    }
                }
                return SortValue::Value(out);
            }
        }
        SortValue::Value(text.as_bytes().to_vec())
    }
}

/// Parses an ISO date `YYYY-MM-DD` into days since 1970-01-01.
fn parse_iso_date_days(text: &str) -> Option<i64> {
    let text = text.trim();
    let mut parts = text.split('-');
    let year = parts.next()?.parse::<i64>().ok()?;
    let month = parts.next()?.parse::<u32>().ok()?;
    let day = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = crucible_core::timefmt::days_from_civil(year, month, day);
    let (y, m, d) = crucible_core::timefmt::civil_from_days(days);
    if (y, m, d) != (year, month, day) {
        return None;
    }
    Some(days)
}

/// Parses an exact decimal bound as `(scale, unscaled)`.
fn parse_bound_decimal(text: &str) -> Option<(u8, i128)> {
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

fn compare_decimal_values(
    left_scale: u8,
    left: i128,
    right_scale: u8,
    right: i128,
) -> std::cmp::Ordering {
    let scale = left_scale.max(right_scale);
    let l = left
        .checked_mul(10i128.saturating_pow(u32::from(scale - left_scale)))
        .unwrap_or(if left < 0 { i128::MIN } else { i128::MAX });
    let r = right
        .checked_mul(10i128.saturating_pow(u32::from(scale - right_scale)))
        .unwrap_or(if right < 0 { i128::MIN } else { i128::MAX });
    l.cmp(&r)
}

fn value_as_decimal(value: &Value) -> Option<(u8, i128)> {
    match value {
        Value::Integer(v) => Some((0, i128::from(*v))),
        Value::Decimal { scale, value } => Some((*scale, *value)),
        Value::Text(text) => crate::transform::decimal::parse_text(text.trim(), '.', None).ok(),
        _ => None,
    }
}

/// The bounds of a date range (`YYYY-MM-DD`), when both declared bounds are
/// dates or only one is present and it is a date.
fn date_bounds(range: &RangeEntry) -> Option<(Option<i64>, Option<i64>)> {
    let mut any = false;
    let mut low = None;
    let mut high = None;
    if let Some(min) = &range.min {
        let value = parse_iso_date_days(min)?;
        low = Some(value);
        any = true;
    }
    if let Some(max) = &range.max {
        let value = parse_iso_date_days(max)?;
        high = Some(value);
        any = true;
    }
    if any {
        Some((low, high))
    } else {
        None
    }
}

/// The reason a value breaks a declared range (docs/13 §5), if it does.
pub(crate) fn range_violation(
    ranges: &[RangeEntry],
    qualified: &str,
    bare: &str,
    value: &Value,
    unit_code: Option<&str>,
    row: Option<(&[String], &[RawValue])>,
) -> Option<ReasonCode> {
    for range in ranges {
        let column_matches = if range.column.contains('.') {
            range.column == qualified
        } else {
            range.column == bare
        };
        if !column_matches {
            continue;
        }
        if !range.when.is_empty() {
            let Some((names, cells)) = row else {
                continue;
            };
            let mut holds = true;
            for (column, expected) in &range.when {
                let Some(ordinal) = names.iter().position(|name| name == column) else {
                    holds = false;
                    break;
                };
                let Some(cell) = cells.get(ordinal) else {
                    holds = false;
                    break;
                };
                if crate::gate3::events::raw_text(cell) != *expected {
                    holds = false;
                    break;
                }
            }
            if !holds {
                continue;
            }
        }
        if let (Some(unit), Some(code)) = (range.unit.as_deref(), unit_code) {
            if !code.eq_ignore_ascii_case(unit) {
                continue;
            }
        }
        if let Some((low, high)) = date_bounds(range) {
            let days = match value {
                Value::Date(days) => Some(i64::from(*days)),
                Value::Text(text) => parse_iso_date_days(text),
                _ => None,
            };
            if let Some(days) = days {
                if low.is_some_and(|bound| days < bound) || high.is_some_and(|bound| days > bound) {
                    return Some(ReasonCode::OutOfRange);
                }
            }
            continue;
        }
        let low = range.min.as_deref().and_then(parse_bound_decimal);
        let high = range.max.as_deref().and_then(parse_bound_decimal);
        if low.is_none() && high.is_none() {
            continue;
        }
        let Some((scale, unscaled)) = value_as_decimal(value) else {
            continue;
        };
        if let Some((left_scale, left)) = low {
            if compare_decimal_values(scale, unscaled, left_scale, left) == std::cmp::Ordering::Less
            {
                return Some(ReasonCode::OutOfRange);
            }
        }
        if let Some((right_scale, right)) = high {
            if compare_decimal_values(scale, unscaled, right_scale, right)
                == std::cmp::Ordering::Greater
            {
                return Some(ReasonCode::OutOfRange);
            }
        }
    }
    None
}

/// `true` when a signed amendment `ACCEPT` covers that cell.
fn amendment_accepts(
    decisions: Option<&crate::decisions::Decisions>,
    dataset: &str,
    xpt_row: u64,
    column: &str,
) -> bool {
    let Some(decisions) = decisions else {
        return false;
    };
    for amendment in &decisions.amendments {
        if amendment.action.as_deref() != Some("ACCEPT") {
            continue;
        }
        let Some(cells) = amendment.cells.as_array() else {
            continue;
        };
        for cell in cells {
            if cell.get("dataset").and_then(serde_json::Value::as_str) != Some(dataset) {
                continue;
            }
            if cell.get("xpt_row").and_then(serde_json::Value::as_u64) != Some(xpt_row) {
                continue;
            }
            match cell.get("column").and_then(serde_json::Value::as_str) {
                None | Some("*") => return true,
                Some(name) if name == column => return true,
                _ => {}
            }
        }
    }
    false
}

/// `true` when a signed amendment `ACCEPT` covers the values of a column that
/// are out of its declared range, by its scope instead of a list of cells
/// (docs/07 §1.3, pattern P-025). The scope names the dataset and the column,
/// and the sites when it is not for all of them. It accepts nothing else: a
/// defect of the text itself is accepted cell by cell.
fn amendment_accepts_range(
    decisions: Option<&crate::decisions::Decisions>,
    dataset: &str,
    column: &str,
    site: &str,
) -> bool {
    decisions.is_some_and(|decisions| {
        decisions.amendments.iter().any(|amendment| {
            let Some(scope) = &amendment.scope else {
                return false;
            };
            amendment.action.as_deref() == Some("ACCEPT")
                && amendment.cells.is_null()
                && scope.dataset.as_deref() == Some(dataset)
                && (scope.column.as_deref() == Some(column)
                    || scope.columns.iter().any(|name| name == column))
                && ((scope.site.is_none() && scope.sites.is_empty())
                    || scope.site.as_deref() == Some(site)
                    || scope.sites.iter().any(|name| name == site))
        })
    })
}

fn is_decimal_comma(text: &str) -> bool {
    let body = text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('+'))
        .unwrap_or(text);
    let Some((integer, fraction)) = body.split_once(',') else {
        return false;
    };
    !integer.is_empty()
        && integer.bytes().all(|b| b.is_ascii_digit())
        && !fraction.is_empty()
        && fraction.bytes().all(|b| b.is_ascii_digit())
}

/// `true` when the text holds UTF-8 that was read as Windows-1252, or a
/// replacement character. `Ã` and `Â` are letters of real names ("SÃO PAULO"):
/// they are the mark of a wrong reading only before a character that is the
/// second byte of a UTF-8 pair (0x80..=0xBF).
fn is_mojibake(text: &str) -> bool {
    /// What Windows-1252 shows for the bytes 0x80..=0x9F.
    const HIGH: &str = "\u{20AC}\u{201A}\u{192}\u{201E}\u{2026}\u{2020}\u{2021}\u{2C6}\u{2030}\
                        \u{160}\u{2039}\u{152}\u{17D}\u{2018}\u{2019}\u{201C}\u{201D}\u{2022}\
                        \u{2013}\u{2014}\u{2DC}\u{2122}\u{161}\u{203A}\u{153}\u{17E}\u{178}";
    if text.contains('\u{FFFD}') || text.contains("â€") {
        return true;
    }
    let mut lead = false;
    for ch in text.chars() {
        if lead && (('\u{80}'..='\u{BF}').contains(&ch) || HIGH.contains(ch)) {
            return true;
        }
        lead = ch == 'Ã' || ch == 'Â';
    }
    false
}

/// Common syntactic defects of a text cell that have no mapping of their own
/// (whitespace, mojibake, decimal comma): the value is never loaded silently.
pub(crate) fn syntactic_reason(text: &str) -> Option<ReasonCode> {
    if text != text.trim()
        || text
            .chars()
            .any(|ch| ch == '\u{00A0}' || ch == '\t' || ch.is_control())
    {
        return Some(ReasonCode::TypeMismatch);
    }
    if is_mojibake(text) {
        return Some(ReasonCode::EncodingInvalid);
    }
    if is_decimal_comma(text) {
        return Some(ReasonCode::TypeMismatch);
    }
    None
}

/// The shape of a subject key: digits become `#`, everything else stays.
pub(crate) fn subject_shape(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_ascii_digit() { '#' } else { ch })
        .collect()
}

fn drafts_defect_subject(defects: &mut Vec<Defect>, table: &str) {
    defects.push(Defect {
        column: format!("{table}.SUBJID"),
        target: "subject".to_string(),
        reason: ReasonCode::TypeMismatch,
    });
}

pub(crate) fn content_digest_of(row: &crate::extract::blocks::SnapshotRow) -> String {
    content_digest_hash(row).to_b3()
}

/// The same digest as a hash: a draft of C_massive is one per row, and the
/// text of a digest is another allocation per row.
fn content_digest_hash(row: &crate::extract::blocks::SnapshotRow) -> Hash {
    let mut hasher = PlainHasher::new();
    for cell in &row.cells {
        hasher.update(&crucible_core::canonical::raw_encode(cell));
    }
    hasher.finish()
}

/// `true` when `text` is the canonical text of a number: an optional `-`, an
/// integer part without leading zeros (`0` or `[1-9][0-9]*`) and an optional
/// fraction with no trailing zero. `5.1`, `101`, `-7` and `0.5` are canonical;
/// `040`, `5.10`, `+5`, `5.` and `1e3` are not.
///
/// docs/21 §0.6 rule 3 compares TEXT by UTF-8 bytes. A text that already *is*
/// the canonical form of a number denotes that number, and the three test sets
/// order such an input numerically (`SV.VISITNUM`); the rest stays text
/// (IMPLEMENTATION_NOTES.md D-185).
pub(crate) fn is_canonical_number(text: &str) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    let (integer, fraction) = match body.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (body, None),
    };
    if integer.is_empty() || !integer.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    if integer.len() > 1 && integer.starts_with('0') {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
                && !fraction.ends_with('0')
        }
    }
}

/// Parses a decimal text into `(negative, digits)`.
fn parse_decimal(text: &str) -> Option<(bool, String)> {
    let trimmed = text.trim();
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if rest.is_empty() {
        return None;
    }
    let mut digits = String::new();
    let mut seen_point = false;
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if ch == '.' && !seen_point {
            seen_point = true;
            digits.push('.');
        } else {
            return None;
        }
    }
    Some((negative, digits))
}

/// Transforms one pair of the compiled plan.
///
/// The pair is transformed with **every** pair of its destination object: the
/// sequences are assigned over the union of the sources, so two sources that
/// write the same form never collide (docs/21 section 0.6).
pub fn transform_pair(
    request: &TransformRequest<'_>,
    pair_name: &str,
) -> crucible_core::error::Result<PairOutcome> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    let target = request
        .plan
        .pair(pair_name)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound)
                .with_address(format!("gate3: the pair {pair_name} is not in the plan"))
        })?
        .target
        .clone();
    transform_object(request, &target)?
        .into_iter()
        .find(|outcome| outcome.pair == pair_name)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound)
                .with_address(format!("gate3: the pair {pair_name} produced no outcome"))
        })
}

/// Transforms every pair of a destination object.
///
/// The rows of every source are read in `row_ordinal` order; the sequences are
/// then assigned by `assign_sequence` over the partitions of the structural key
/// **of the union**, so the result depends only on the data and the design,
/// never on the thread count or on the order of the pairs (docs/21 section
/// 0.6).
#[allow(clippy::needless_range_loop)]
pub fn transform_object(
    request: &TransformRequest<'_>,
    target: &str,
) -> crucible_core::error::Result<Vec<PairOutcome>> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    let pairs: Vec<CompiledPair> = request
        .plan
        .order
        .iter()
        .filter_map(|name| request.plan.pair(name))
        .filter(|pair| pair.target == target)
        .cloned()
        .collect();
    if pairs.is_empty() {
        return Err(CrucibleError::new(ErrorCode::NotFound)
            .with_address(format!("gate3: no pair of the plan writes {target}")));
    }
    let mut drafts: Vec<Draft> = Vec::new();
    let mut skipped: Vec<SkippedRow> = Vec::new();
    for (pair_index, pair) in pairs.iter().enumerate() {
        let (of_pair, skipped_of_pair) = collect_drafts(request, pair, pair_index)?;
        drafts.extend(of_pair);
        skipped.extend(skipped_of_pair);
    }
    // Exact duplicate rows: the second and later copies of the same RAW content
    // are DUPLICATE_ROW (a repeating container has no other duplicate check).
    for pair_index in 0..pairs.len() {
        let mut seen: BTreeMap<Hash, usize> = BTreeMap::new();
        for index in 0..drafts.len() {
            if drafts[index].pair_index != pair_index || !drafts[index].defects.is_empty() {
                continue;
            }
            let digest = drafts[index].content_digest;
            // A signed decision on the copy says what it is: a `CORRECT` row is
            // a record of its own.
            if seen.insert(digest, index).is_some() && !drafts[index].has_decision {
                let target = pairs[pair_index].target.clone();
                drafts[index].defects.push(Defect {
                    column: String::new(),
                    target,
                    reason: ReasonCode::DuplicateRow,
                });
            }
        }
    }
    // KEY_CONFLICT: two undecided rows of one pair share the natural key but
    // differ in content (docs/04 §3.5; B_poor BP-06, N_nhanes NN-06).
    for pair_index in 0..pairs.len() {
        let mut groups: BTreeMap<(Vec<u8>, Vec<String>), Vec<usize>> = BTreeMap::new();
        for index in 0..drafts.len() {
            let draft = &drafts[index];
            if draft.pair_index != pair_index
                || !draft.defects.is_empty()
                || draft.has_decision
                || !draft.key_complete
                || draft.conflict_key.is_empty()
            {
                continue;
            }
            groups
                .entry((draft.conflict_key.clone(), draft.raw_order_values.clone()))
                .or_default()
                .push(index);
        }
        for (_key, indices) in groups {
            if indices.len() < 2 {
                continue;
            }
            // Nothing says which of them is right: all of them wait, the first
            // one included. It never loads as if it had no rival.
            for index in indices {
                let target = pairs[pair_index].target.clone();
                drafts[index].defects.push(Defect {
                    column: String::new(),
                    target,
                    reason: ReasonCode::KeyConflict,
                });
            }
        }
    }
    // Subject-key format: a key whose shape differs from the dominant shape of
    // its pair is malformed (the consistent rename of subject_id_format). A
    // rulepack that declares the accepted shapes (`subject_shapes.toml`) decides
    // instead: a key whose shape is not one of them is malformed, and every
    // declared shape is accepted whatever its count (a hospital numbered with
    // two digits beside three-digit ones, R_ist).
    let declared_shapes = &request.context.rulepack.subject_shapes;
    for pair_index in 0..pairs.len() {
        if !declared_shapes.is_empty() {
            for draft in drafts.iter_mut().filter(|draft| {
                draft.pair_index == pair_index
                    && draft.key_complete
                    && draft.defects.is_empty()
                    && !draft.has_decision
                    && !draft.subject.is_empty()
            }) {
                if !declared_shapes.contains(&subject_shape(&draft.subject)) {
                    drafts_defect_subject(&mut draft.defects, &pairs[pair_index].table);
                }
            }
            continue;
        }
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for draft in drafts.iter().filter(|draft| {
            draft.pair_index == pair_index
                && draft.key_complete
                && draft.defects.is_empty()
                && !draft.has_decision
                && !draft.subject.is_empty()
        }) {
            *counts.entry(subject_shape(&draft.subject)).or_insert(0) += 1;
        }
        let Some((dominant, dominant_count)) = counts.iter().max_by_key(|(_, count)| **count)
        else {
            continue;
        };
        let total: usize = counts.values().sum();
        if *dominant_count < 3
            || *dominant_count * 2 < total
            || !dominant.chars().any(|ch| !ch.is_ascii_digit() && ch != '#')
        {
            continue;
        }
        for draft in drafts.iter_mut().filter(|draft| {
            draft.pair_index == pair_index
                && draft.key_complete
                && draft.defects.is_empty()
                && !draft.has_decision
                && !draft.subject.is_empty()
        }) {
            if subject_shape(&draft.subject) != *dominant {
                drafts_defect_subject(&mut draft.defects, &pairs[pair_index].table);
            }
        }
    }
    assign_sequences(&mut drafts, target, request);

    let mut outcomes: Vec<PairOutcome> = pairs
        .iter()
        .map(|pair| PairOutcome {
            pair: pair.pair.clone(),
            ..PairOutcome::default()
        })
        .collect();
    let mut hashers: Vec<PlainHasher> = pairs.iter().map(|_| PlainHasher::new()).collect();
    for draft in drafts {
        let pair = &pairs[draft.pair_index];
        let object = request
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::NotFound).with_address(format!(
                    "gate3: the object {} is not in the extract",
                    pair.table
                ))
            })?;
        let outcome = &mut outcomes[draft.pair_index];
        outcome.totals.a_rows += 1;
        outcome.totals.a_cells += object.columns.len() as u64;
        let profile = if !draft.defects.is_empty() {
            Profile::T5
        } else if !draft.soft_defects.is_empty() {
            Profile::T4
        } else {
            Profile::T1
        };
        if profile == Profile::T5 {
            outcome.totals.manual_review_count += 1;
        }
        *outcome
            .totals
            .profiles
            .entry(profile.as_str().to_string())
            .or_insert(0) += 1;
        *outcome
            .by_profile
            .entry(profile.as_str().to_string())
            .or_insert(0) += 1;

        if profile == Profile::T5 {
            outcome.totals.held_rows += 1;
            let mut defects = draft.defects;
            defects.extend(draft.soft_defects);
            outcome.held.push(HeldRow {
                row_ordinal: draft.row_ordinal,
                held: Held::PendingDecision,
                defects,
                raw_digest: draft.raw_digest.to_b3(),
            });
            continue;
        }
        let key = StructuralKey {
            site: draft.site,
            subject: draft.subject,
            event_group: draft.event_group,
            event_group_seq: draft.event_group_seq,
            event: draft.event,
            form: pair.target.clone(),
            form_seq: draft.form_seq,
            item_group: draft.item_group,
            item_group_seq: draft.item_group_seq,
        };
        let cells = draft.items.len() as u64;
        let mut items = draft.items;
        let mut shadow = draft.shadow;
        items.shrink_to_fit();
        shadow.shrink_to_fit();
        let b_row = BRow {
            b_id: format!("{}#{}:{}.0", pair.target, pair.table, draft.row_ordinal),
            key,
            items,
            profile,
            multiplexed: draft.multiplexed,
            shadow,
            defects: draft.soft_defects,
        };
        outcome.totals.b_rows += 1;
        outcome.totals.b_cells += cells;
        let hasher = &mut hashers[draft.pair_index];
        hasher.update(b_row.b_id.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(b_row_digest(&b_row).as_bytes());
        outcome.rows.push(b_row);
    }
    // A row a signed decision keeps out of B is still a row of A: it is
    // counted and its outcome is written (docs/04 §7.1).
    for row in skipped {
        let Some(outcome) = outcomes.iter_mut().find(|outcome| outcome.pair == row.pair) else {
            continue;
        };
        let width = pairs
            .iter()
            .find(|pair| pair.pair == row.pair)
            .and_then(|pair| {
                request
                    .manifest
                    .objects
                    .iter()
                    .find(|object| object.name == pair.table)
            })
            .map(|object| object.columns.len() as u64)
            .unwrap_or(0);
        outcome.totals.a_rows += 1;
        outcome.totals.a_cells += width;
        outcome.totals.skipped_rows += 1;
        outcome.skipped.push(row);
    }
    for (hasher, outcome) in hashers.into_iter().zip(outcomes.iter_mut()) {
        outcome.rows_digest = hasher.finish().to_b3();
        outcome.totals.profiles = outcome.by_profile.clone();
    }
    Ok(outcomes)
}

/// Proves every `SKIP` on the rows themselves (docs/04 §3.5, H-250).
///
/// A row is left out as `NO_INFORMATION` only when every cell of it is empty,
/// or when another row of the same object that is **not** left out, or that
/// another form of the dataset loads, holds the same value in every cell. The decision says what a person saw; it is not the
/// proof. A row with neither is refused: it carries information, and it is
/// corrected or declined by the sponsor.
fn prove_skips(
    directory: &std::path::Path,
    object: &ObjectManifest,
    rows: &[(u64, Vec<RawValue>)],
    kept_out: &BTreeSet<u64>,
) -> crucible_core::error::Result<()> {
    use crucible_core::error::{CrucibleError, ErrorCode};

    let encoded = |cells: &[RawValue]| -> Vec<Vec<u8>> {
        cells
            .iter()
            .map(crucible_core::canonical::raw_encode)
            .collect()
    };
    let mut unproven: BTreeMap<u64, Vec<Vec<u8>>> = rows
        .iter()
        .filter(|(_, cells)| !cells.iter().all(crate::gate2::triage::is_empty_cell))
        .map(|(ordinal, cells)| (*ordinal, encoded(cells)))
        .collect();
    if unproven.is_empty() {
        return Ok(());
    }
    let mut walk = RowWalk::new(directory, object);
    while let Some(row) = walk.next_row()? {
        if kept_out.contains(&row.row_ordinal) {
            continue;
        }
        let cells = encoded(&row.cells);
        unproven.retain(|_, skipped| *skipped != cells);
        if unproven.is_empty() {
            return Ok(());
        }
    }
    let ordinals: Vec<String> = unproven.keys().map(u64::to_string).collect();
    Err(CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(ReasonCode::PreconditionFailed)
        .with_address(format!(
            "gate3: SKIP refused on {}: the rows {} carry information that no loaded row repeats",
            object.name,
            ordinals.join(", ")
        )))
}

/// Proves a `SKIP` of a row in one form only: every cell this form would read is
/// empty, or another form of the same dataset reads it and loads the row. The
/// row then adds nothing here and loses nothing.
fn loaded_by_another_form(
    request: &TransformRequest<'_>,
    pair: &CompiledPair,
    names: &[String],
    row: &crate::extract::blocks::SnapshotRow,
) -> bool {
    let reads = |pair: &CompiledPair, name: &str| {
        pair.columns
            .iter()
            .flat_map(|column| &column.sources)
            .any(|source| source.rsplit('.').next().unwrap_or(source) == name)
    };
    let others: Vec<&CompiledPair> = request
        .plan
        .pairs
        .values()
        .filter(|other| other.table == pair.table && other.target != pair.target)
        .filter(|other| {
            !request
                .decisions
                .and_then(|decisions| {
                    decisions.row_in_form(&other.table, &other.target, row.read_seq)
                })
                .is_some_and(crate::decisions::RowDecision::is_not_sent)
        })
        .collect();
    !others.is_empty()
        && names.iter().zip(&row.cells).all(|(name, cell)| {
            !reads(pair, name)
                || crate::gate2::triage::is_empty_cell(cell)
                || others.iter().any(|other| reads(other, name))
        })
}

/// The source key of a row for `SUPPSRCKEY`: the RAW text of the columns of
/// the pair's natural key, joined with `|`; the `row_ordinal` when the dataset
/// declares no usable key column (H-266).
pub(crate) fn supplemental_source_key(
    pair: &CompiledPair,
    object: &ObjectManifest,
    row: &crate::extract::blocks::SnapshotRow,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in &pair.natural_key {
        let bare = key.rsplit('.').next().unwrap_or(key);
        if let Some(ordinal) = object.columns.iter().position(|column| column.name == bare) {
            let text = row
                .cells
                .get(ordinal)
                .map(crate::gate3::events::raw_text)
                .unwrap_or_default();
            parts.push(text);
        }
    }
    if parts.is_empty() {
        row.row_ordinal.to_string()
    } else {
        parts.join("|")
    }
}

/// Validates a `LOAD_SUPPLEMENTAL` decision: its mandatory reason code and
/// reference (H-266).
pub(crate) fn supplemental_reason_of(
    table: &str,
    decision: &crate::decisions::RowDecision,
) -> crucible_core::error::Result<String> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    decision.supplemental_reason().ok_or_else(|| {
        CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate3: LOAD_SUPPLEMENTAL on {table}.{} needs a reason_code and a reference",
                decision.xpt_row
            ))
    })
}

/// Reads the rows of one pair and evaluates every mapping, without numbering.
fn collect_drafts(
    request: &TransformRequest<'_>,
    pair: &CompiledPair,
    pair_index: usize,
) -> crucible_core::error::Result<(Vec<Draft>, Vec<SkippedRow>)> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    let object = request
        .manifest
        .objects
        .iter()
        .find(|object| object.name == pair.table)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound).with_address(format!(
                "gate3: the object {} is not in the extract",
                pair.table
            ))
        })?
        .clone();
    let contract_object = request.contract.object(&pair.target);

    let names: Vec<String> = object
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    let ordinal_of = |qualified: &str| -> Option<usize> {
        let bare = qualified.rsplit('.').next().unwrap_or(qualified);
        names.iter().position(|name| name == bare)
    };
    let prepared: Vec<(&CompiledColumn, Vec<usize>)> = pair
        .columns
        .iter()
        .map(|column| {
            (
                column,
                column
                    .sources
                    .iter()
                    .filter_map(|source| ordinal_of(source))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();

    // `source column -> the item it writes`, for `order_by` and `design_order`.
    let mut source_target: BTreeMap<String, String> = BTreeMap::new();
    for (column, _) in &prepared {
        for source in &column.sources {
            let bare = source.rsplit('.').next().unwrap_or(source).to_string();
            source_target
                .entry(bare)
                .or_insert_with(|| column.targets.first().cloned().unwrap_or_default());
        }
    }
    let natural_key_ordinals: Vec<usize> = pair
        .natural_key
        .iter()
        .filter_map(|source| ordinal_of(source))
        .collect();

    let mut conflict_ordinals: Vec<usize> = natural_key_ordinals
        .iter()
        .copied()
        .filter(|ordinal| object.columns[*ordinal].name != ACCESSION_COLUMN)
        .collect();
    if conflict_ordinals.is_empty() {
        conflict_ordinals.clone_from(&natural_key_ordinals);
    }

    let sequences = std::sync::Arc::new(
        pair.structure
            .as_ref()
            .map(|structure| structure.sequences.clone())
            .unwrap_or_default(),
    );
    // `order_by` names a source column or an item: an item is read through the
    // columns that feed it, so that two times of a day stay two records.
    let order_ordinals: Vec<Vec<usize>> = sequences
        .iter()
        .flat_map(|rule| rule.order_by.iter())
        .map(|entry| match ordinal_of(entry) {
            Some(ordinal) => vec![ordinal],
            None => pair
                .columns
                .iter()
                .filter(|column| column.targets.iter().any(|target| target == entry))
                .flat_map(|column| column.sources.iter())
                .filter_map(|source| ordinal_of(source))
                .collect(),
        })
        .collect();
    let supplemental_scope = pair.row_scope.as_deref() == Some("decided_supplemental");
    let has_explicit = pair.columns.iter().any(|column| column.explicit);
    let date_rule_ids: Vec<String> = request
        .context
        .rulepack
        .rules
        .iter()
        .filter(|rule| rule.class == RuleClass::Date)
        .map(|rule| rule.id.clone())
        .collect();
    // `source column -> item` for `order_by`, shared by every row of the pair.
    let order_items = std::sync::Arc::new(source_target.clone());
    // The only source columns a sequence rule of the pair orders by: the
    // `order_*` maps of a row hold these and no other column (they are read
    // only through `rule.order_by`), so a row does not carry a copy of every
    // column of the object.
    let order_columns: BTreeSet<String> = sequences
        .iter()
        .flat_map(|rule| rule.order_by.iter())
        .map(|source| source.rsplit('.').next().unwrap_or(source).to_string())
        .collect();
    let mut drafts: Vec<Draft> = Vec::new();
    let mut skipped: Vec<SkippedRow> = Vec::new();
    // A decision on a form the dataset does not feed decides nothing.
    for decision in request
        .decisions
        .iter()
        .flat_map(|decisions| &decisions.row_decisions)
        .filter(|decision| decision.dataset == pair.table)
    {
        if let Some(form) = &decision.form {
            if !request
                .plan
                .pairs
                .values()
                .any(|other| other.table == pair.table && other.target == *form)
            {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "gate3: the decision on {}.{} names the form {form}, which {} does not feed",
                        pair.table, decision.xpt_row, pair.table
                    )));
            }
        }
    }
    let mut to_prove: Vec<(u64, Vec<RawValue>)> = Vec::new();
    // The rows another form loads: a duplicate of one of them adds nothing here.
    let mut loaded_elsewhere: BTreeSet<u64> = BTreeSet::new();
    let mut walk = RowWalk::new(request.directory, &object);
    while let Some(row) = walk.next_row()? {
        // The decision addresses the row of the **source file** by its
        // delivery index (`xpt_row` is 1-based), which is not the
        // `row_ordinal` of the extract (IMPLEMENTATION_NOTES.md D-190).
        let decision = request
            .decisions
            .and_then(|decisions| decisions.row_in_form(&pair.table, &pair.target, row.read_seq));
        let mut raw_supplemental = false;
        if supplemental_scope {
            if decision.is_some_and(|decision| {
                decision.action == crate::decisions::RowAction::LoadSupplemental
            }) {
                let chosen = decision.expect("the decision is there");
                supplemental_reason_of(&pair.table, chosen)?;
                raw_supplemental = true;
            } else if !has_explicit {
                // A row outside the scope adds nothing to this pair (H-266).
                continue;
            }
        } else if let Some(chosen) = decision
            .filter(|decision| decision.action == crate::decisions::RowAction::LoadSupplemental)
            .or_else(|| {
                request
                    .decisions
                    .and_then(|decisions| decisions.load_supplemental_at(&pair.table, row.read_seq))
            })
        {
            supplemental_reason_of(&pair.table, chosen)?;
            skipped.push(SkippedRow {
                pair: pair.pair.clone(),
                row_ordinal: row.row_ordinal,
                outcome: "LOADED_SUPPLEMENTAL".to_string(),
                reason: chosen.reason_code.clone(),
                sponsor_signoff: chosen
                    .sponsor_signoff
                    .clone()
                    .or_else(|| chosen.reference.clone()),
            });
            continue;
        }
        if let Some(decision) = decision {
            // A decision that names a record must address that record: a
            // decision that lands on another row is refused, never applied.
            if let (Some(expected), Some(ordinal)) = (
                decision.record_id.as_ref(),
                object
                    .columns
                    .iter()
                    .position(|column| column.name == "RECORDID"),
            ) {
                let actual = row
                    .cells
                    .get(ordinal)
                    .map(crate::gate3::events::raw_text)
                    .unwrap_or_default();
                if &actual != expected {
                    return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                        .with_reason(ReasonCode::PreconditionFailed)
                        .with_address(format!(
                            "gate3: the decision on {}.{} names the record {expected}, and the row \
                             of that index carries {actual}",
                            pair.table, decision.xpt_row
                        )));
                }
            }
            if matches!(
                decision.action,
                crate::decisions::RowAction::Skip | crate::decisions::RowAction::SponsorDeclined
            ) {
                if decision.action == crate::decisions::RowAction::Skip {
                    if decision.form.is_some() && loaded_by_another_form(request, pair, &names, row)
                    {
                        loaded_elsewhere.insert(row.row_ordinal);
                    } else {
                        to_prove.push((row.row_ordinal, row.cells.clone()));
                    }
                }
                skipped.push(SkippedRow {
                    pair: pair.pair.clone(),
                    row_ordinal: row.row_ordinal,
                    outcome: match decision.action {
                        crate::decisions::RowAction::Skip => "NO_INFORMATION".to_string(),
                        _ => "SPONSOR_DECLINED".to_string(),
                    },
                    reason: decision.reason_code.clone(),
                    sponsor_signoff: decision.sponsor_signoff.clone(),
                });
                continue;
            }
        }
        // A signed CORRECT of a component of the structural key: the key is
        // derived from the corrected cells, the shadow columns keep the RAW
        // ones (the archive joins on the RAW identity, docs/23 §6.1).
        let mut corrected = row.clone();
        if let Some(decision) = decision {
            if !supplemental_scope {
                for (key, value) in &decision.value {
                    if let Some(ordinal) = structural_ordinal(pair, &object, key) {
                        if let Some(cell) = corrected.cells.get_mut(ordinal) {
                            *cell = RawValue::Text(value.clone());
                        }
                    }
                }
            }
        }
        let mut draft = Draft {
            row_ordinal: row.row_ordinal,
            union_tag: std::sync::Arc::from(pair.union_tag.as_str()),
            sequences: std::sync::Arc::clone(&sequences),
            pair_index,
            order_items: std::sync::Arc::clone(&order_items),
            content_digest: content_digest_hash(row),
            has_decision: decision.is_some(),
            ..Draft::default()
        };
        draft
            .shadow
            .insert("__src_object".to_string(), object.name.clone());
        draft
            .shadow
            .insert("__src_row".to_string(), row.row_ordinal.to_string());
        draft
            .shadow
            .insert("__src_idx".to_string(), "0".to_string());
        // The legacy identity of the row (docs/04 §3.3): the side streams
        // (queries, attributes, signatures) name their object by these values,
        // so B carries them and the gates never read A again.
        for (column, name) in [
            ("SITEID", "__legacy_site"),
            ("SUBJID", "__legacy_subject"),
            ("EVENTOID", "__legacy_event_oid"),
            ("EVENTSEQ", "__legacy_event_seq"),
            ("FORMOID", "__legacy_form_oid"),
            ("FORMSEQ", "__legacy_form_seq"),
            ("IGOID", "__legacy_ig_oid"),
            ("IGSEQ", "__legacy_ig_seq"),
            ("RECORDID", "__legacy_record_id"),
            // The accession number of a central-lab transfer: the Source ID of
            // a record that carries no record id (docs/23 §6.4, H-263).
            ("ACCSNUM", "__legacy_accession"),
        ] {
            if let Some(ordinal) = object
                .columns
                .iter()
                .position(|candidate| candidate.name == column)
            {
                if let Some(cell) = row.cells.get(ordinal) {
                    let text = crate::gate3::events::raw_text(cell);
                    if !text.is_empty() {
                        draft.shadow.insert(name.to_string(), text);
                    }
                }
            }
        }

        draft.raw_order_values = order_ordinals
            .iter()
            .flatten()
            .map(|ordinal| {
                row.cells
                    .get(*ordinal)
                    .map(crate::gate3::events::raw_text)
                    .unwrap_or_default()
            })
            .collect();
        draft.conflict_key = conflict_ordinals
            .iter()
            .filter_map(|ordinal| row.cells.get(*ordinal))
            .flat_map(|cell| {
                let bytes = crucible_core::canonical::raw_encode(cell);
                let mut framed = (bytes.len() as u64).to_be_bytes().to_vec();
                framed.extend(bytes);
                framed
            })
            .collect();
        // The site of the row, before its chains run: `parse_timestamp` with
        // `zone = site` resolves the IANA zone of the row's site (H-258), and
        // an item chain may need it.
        let site = row_site_of(pair, &corrected, &object, &request.context);
        let row_context = Context {
            rulepack: request.context.rulepack,
            tables: request.context.tables,
            source_zone: request.context.source_zone,
            site_zones: request.context.site_zones,
            row_site: site.as_deref(),
        };

        if raw_supplemental {
            // H-266: every source column as RAW-exact text, plus the reason and
            // the source key of the row.
            for (ordinal, column) in object.columns.iter().enumerate() {
                if let Some(cell) = row.cells.get(ordinal) {
                    let text = crate::gate3::events::raw_text(cell);
                    if !text.is_empty() {
                        draft.items.insert(column.name.clone(), text);
                    }
                    draft.shadow.insert(
                        format!("__src_{}", column.letter),
                        hex(&crucible_core::canonical::raw_encode(cell)),
                    );
                }
            }
            if let Some(decision) = decision {
                draft.items.insert(
                    "SUPPREASON".to_string(),
                    supplemental_reason_of(&pair.table, decision)?,
                );
            }
            draft.items.insert(
                "SUPPSRCKEY".to_string(),
                supplemental_source_key(pair, &object, row),
            );
        }
        let mut range_checks: Vec<(String, String, Value)> = Vec::new();
        for (column, ordinals) in &prepared {
            if raw_supplemental {
                continue;
            }
            if supplemental_scope && !column.explicit {
                continue;
            }
            let inputs: Vec<RawValue> = ordinals
                .iter()
                .filter_map(|ordinal| row.cells.get(*ordinal).cloned())
                .collect();
            for ordinal in ordinals {
                if let Some(cell) = row.cells.get(*ordinal) {
                    let letter = object
                        .columns
                        .get(*ordinal)
                        .map(|column| column.letter.clone())
                        .unwrap_or_else(|| ordinal.to_string());
                    draft.shadow.insert(
                        format!("__src_{letter}"),
                        hex(&crucible_core::canonical::raw_encode(cell)),
                    );
                }
            }
            // A date policy in force for the row's site replaces the rules of
            // its `parse_date` (docs/07 §9): the ambiguity is decided, not
            // guessed.
            let rule = request.decisions.and_then(|decisions| {
                column
                    .sources
                    .first()
                    .map(|source| source.rsplit('.').next().unwrap_or(source).to_string())
                    .and_then(|bare| {
                        decisions.date_rule(&pair.table, &bare, site.as_deref().unwrap_or_default())
                    })
            });
            let ops = ops_with_date_rule(&column.ops, rule);
            let (values, reasons) = run_mapping(&ops, &inputs, &row_context);
            if column.explodes {
                draft.multiplexed = true;
            }
            if column.sources.is_empty() {
                draft
                    .shadow
                    .insert("__src_constant".to_string(), "1".to_string());
            }
            // Every output of the chain is written to its own destination: a
            // `split` leaves N values for N destination fields, and dropping the
            // parts would lose source data (D16).
            if values.len() != column.targets.len() {
                draft.defects.push(Defect {
                    column: column.sources.first().cloned().unwrap_or_default(),
                    target: column.targets.first().cloned().unwrap_or_default(),
                    reason: ReasonCode::PlanInadequate,
                });
                continue;
            }
            for (target, value) in column.targets.iter().zip(values) {
                let unit = target.ends_with(":unit");
                let field_name = target.strip_suffix(":unit").unwrap_or(target).to_string();
                let base = contract_object.and_then(|object| object.fields.get(&field_name));
                // The unit component is validated against the field that carries
                // it (`LBORRESU` for `LBORRES`), not against the value field:
                // the unit codelist is the unit field's own.
                let field = if unit {
                    base.and_then(|field| field.unit_field.as_ref())
                        .and_then(|name| contract_object.and_then(|object| object.fields.get(name)))
                        .or(base)
                } else {
                    base
                };
                match value {
                    Value::Error => {
                        let mut reason = reasons
                            .first()
                            .copied()
                            .unwrap_or(ReasonCode::PlanInadequate);
                        if reason == ReasonCode::PicklistValueAbsent
                            && (unit
                                || field.is_some_and(|field| {
                                    field.data_type == FieldType::Codelist
                                        || field.data_type == FieldType::UnitCodelist
                                }))
                        {
                            reason = ReasonCode::CodelistCodeUnknown;
                        }
                        draft.defects.push(Defect {
                            column: column.sources.first().cloned().unwrap_or_default(),
                            target: target.clone(),
                            reason,
                        });
                    }
                    Value::Null => {}
                    other => {
                        if let Some(reason) = violates_contract(&other, field, unit) {
                            draft.defects.push(Defect {
                                column: column.sources.first().cloned().unwrap_or_default(),
                                target: target.clone(),
                                reason,
                            });
                            continue;
                        }
                        if let Some(source) = column.sources.first() {
                            range_checks.push((source.clone(), target.clone(), other.clone()));
                        }
                        // The text a `cast → decimal` leaves as it was entered
                        // (IMPLEMENTATION_NOTES.md D-184); the canonical form of
                        // the value otherwise.
                        let entered = if unit {
                            None
                        } else {
                            as_entered_text(&ops, &inputs, &row_context, &other)
                        };
                        let text = match entered {
                            Some(text) => Some(text),
                            None => wire_encode(&other, field, unit),
                        };
                        match text {
                            Some(text) => {
                                draft.items.insert(target.clone(), text);
                            }
                            None if unsupported_wire_value(&other) => {
                                // A Reference, List or Binary has no wire text:
                                // sending its Debug form would load a value
                                // nobody computed (second blind audit, item 9).
                                draft.defects.push(Defect {
                                    column: column.sources.first().cloned().unwrap_or_default(),
                                    target: target.clone(),
                                    reason: ReasonCode::TypeMismatch,
                                });
                            }
                            None => {}
                        }
                    }
                }
            }
        }

        // A unit cell accompanies its value (docs/05 §1.6.3): the `<item>:unit`
        // cell of an item that is not written is not written either. A
        // constant unit would otherwise write a unit for a row with no value.
        let orphans: Vec<String> = draft
            .items
            .keys()
            .filter_map(|key| key.strip_suffix(":unit"))
            .filter(|item| !draft.items.contains_key(item))
            .map(|item| format!("{item}:unit"))
            .collect();
        for key in orphans {
            draft.items.remove(&key);
        }

        // A signed CORRECT of an item: the value the decision carries is the
        // **target wire value** (docs/23 §4.1), so it replaces what the chain
        // produced and the defect of that target is resolved. A
        // `decided_supplemental` pair carries the RAW text of the row; the
        // casebook's correction belongs to its own pair (H-266).
        if let Some(decision) = decision {
            if !supplemental_scope {
                for (key, value) in &decision.value {
                    let Some(target) = item_target_of(pair, key) else {
                        continue;
                    };
                    draft.items.insert(target.clone(), value.clone());
                    draft.defects.retain(|defect| defect.target != target);
                }
            }
        }

        // The source columns whose value a person signed: a `CORRECT` of the
        // column, or of the item it feeds, resolves what its RAW text breaks.
        let corrected_columns: BTreeSet<String> = if supplemental_scope {
            BTreeSet::new()
        } else {
            corrected_columns_of(pair, decision)
        };

        // Declared ranges on the mapped values: soft rules (T4) that the row
        // carries in B, or resolved by a signed ACCEPT amendment.
        for (source, target, value) in range_checks {
            let bare = source.rsplit('.').next().unwrap_or(&source).to_string();
            if corrected_columns.contains(&bare) {
                continue;
            }
            let unit_code = draft
                .items
                .get(&format!("{target}:unit"))
                .map(str::to_string);
            if let Some(reason) = range_violation(
                &request.context.rulepack.ranges,
                &source,
                &bare,
                &value,
                unit_code.as_deref(),
                Some((&names, &row.cells)),
            ) {
                if !amendment_accepts(request.decisions, &pair.table, row.read_seq + 1, &bare)
                    && !amendment_accepts_range(
                        request.decisions,
                        &pair.table,
                        &bare,
                        site.as_deref().unwrap_or_default(),
                    )
                    && !draft.soft_defects.iter().any(|defect| {
                        defect.column == source
                            && defect.target == target
                            && defect.reason == reason
                    })
                {
                    draft.soft_defects.push(Defect {
                        column: source,
                        target,
                        reason,
                    });
                }
            }
        }
        // Syntactic defects of any text cell of the source row: no value is
        // loaded in silence (docs/25 §11).
        for (ordinal, column) in object.columns.iter().enumerate() {
            let Some(RawValue::Text(text)) = row.cells.get(ordinal) else {
                continue;
            };
            // A row sent whole to its supplemental form travels RAW by a signed
            // decision: its text is what the decision carries.
            if text.is_empty()
                || raw_supplemental
                || corrected_columns.contains(&column.name)
                || amendment_accepts(
                    request.decisions,
                    &pair.table,
                    row.read_seq + 1,
                    &column.name,
                )
            {
                continue;
            }
            if let Some(reason) = syntactic_reason(text) {
                let qualified = format!("{}.{}", pair.table, column.name);
                if !draft
                    .soft_defects
                    .iter()
                    .any(|defect| defect.column == qualified && defect.reason == reason)
                {
                    draft.soft_defects.push(Defect {
                        column: qualified,
                        target: column.name.clone(),
                        reason,
                    });
                }
            }
        }
        // Date columns with a declared date range that no mapping of this pair
        // carries are validated on their RAW text (e.g. a dropped column).
        if !date_rule_ids.is_empty() {
            for range in &request.context.rulepack.ranges {
                if !range.when.is_empty() || date_bounds(range).is_none() {
                    continue;
                }
                let (dataset, column) = match range.column.split_once('.') {
                    Some((dataset, column)) => (dataset, column),
                    None => (pair.table.as_str(), range.column.as_str()),
                };
                if dataset != pair.table || source_target.contains_key(column) {
                    continue;
                }
                let Some(ordinal) = names.iter().position(|name| name == column) else {
                    continue;
                };
                let Some(cell) = row.cells.get(ordinal) else {
                    continue;
                };
                let RawValue::Text(text) = cell else {
                    continue;
                };
                if text.is_empty() {
                    continue;
                }
                let policy_rule = request.decisions.and_then(|decisions| {
                    decisions.date_rule(&pair.table, column, site.as_deref().unwrap_or_default())
                });
                let op = Op::ParseDate {
                    rules: policy_rule
                        .map(|rule| vec![rule.to_string()])
                        .unwrap_or_else(|| date_rule_ids.clone()),
                    century_pivot: None,
                    partial: Some(Partial::Un),
                };
                let inputs = vec![cell.clone()];
                let (values, reasons) = run_mapping(&[op], &inputs, &row_context);
                let reason = if let Some(reason) = reasons.first().copied() {
                    Some(reason)
                } else {
                    let days = match values.first() {
                        Some(Value::Date(days)) => Some(i64::from(*days)),
                        Some(Value::Text(text)) => parse_iso_date_days(text),
                        _ => None,
                    };
                    days.and_then(|days| {
                        date_bounds(range)
                            .filter(|(low, high)| {
                                low.is_some_and(|bound| days < bound)
                                    || high.is_some_and(|bound| days > bound)
                            })
                            .map(|_| ReasonCode::OutOfRange)
                    })
                };
                if let Some(reason) = reason {
                    let qualified = format!("{}.{}", pair.table, column);
                    if !draft
                        .defects
                        .iter()
                        .any(|defect| defect.column == qualified && defect.reason == reason)
                    {
                        draft.defects.push(Defect {
                            column: qualified,
                            target: column.to_string(),
                            reason,
                        });
                    }
                }
            }
        }

        // Required source columns declared by the human (required.toml).
        for required in &request.context.rulepack.required {
            let (dataset, column) = match required.split_once('.') {
                Some((dataset, column)) => (dataset, column),
                None => (pair.table.as_str(), required.as_str()),
            };
            if dataset != pair.table {
                continue;
            }
            let Some(ordinal) = names.iter().position(|name| name == column) else {
                continue;
            };
            let Some(cell) = row.cells.get(ordinal) else {
                continue;
            };
            if corrected_columns.contains(column) {
                continue;
            }
            if crate::gate3::events::raw_text(cell).trim().is_empty() {
                let qualified = format!("{}.{}", pair.table, column);
                if !draft.defects.iter().any(|defect| {
                    defect.column == qualified && defect.reason == ReasonCode::RequiredMissing
                }) {
                    draft.defects.push(Defect {
                        column: qualified,
                        target: column.to_string(),
                        reason: ReasonCode::RequiredMissing,
                    });
                }
            }
        }

        // A required item with no value holds its row (docs/05 §1.6.2): the
        // destination would keep an empty required field. An item the target
        // computes is not the migration's to fill.
        if let Some(contract_object) = contract_object {
            for column in &pair.columns {
                for target in &column.targets {
                    let required = !target.ends_with(":unit")
                        && contract_object
                            .fields
                            .get(target)
                            .is_some_and(|field| field.required && !field.derived);
                    if required
                        && !draft.items.contains_key(target)
                        && !draft.defects.iter().any(|defect| defect.target == *target)
                    {
                        draft.defects.push(Defect {
                            column: column.sources.first().cloned().unwrap_or_default(),
                            target: target.clone(),
                            reason: ReasonCode::RequiredMissing,
                        });
                    }
                }
            }
        }

        // The structural key, without its sequences, and the components that
        // have no value.
        let (mut key, missing) = structural_components(pair, &corrected, &object, &row_context);
        let policy = request
            .decisions
            .and_then(|decisions| decisions.unscheduled());
        // A record whose event cannot be derived at all is placed by
        // `assign_unscheduled` when a policy declares it (docs/21 §0.7).
        let mut placed_by_policy = false;
        if !missing.is_empty()
            && missing
                .iter()
                .all(|(name, _, _)| *name == "event" || *name == "event_group")
            && !key.site.is_empty()
            && !key.subject.is_empty()
        {
            if let (Some(policy), Some(table)) = (policy, request.events) {
                if let Some(instance) = crate::gate3::events::unscheduled_member(
                    table,
                    policy,
                    &key.site,
                    &key.subject,
                    &pair.table,
                    row.read_seq,
                ) {
                    key.event_group = instance.event_group;
                    key.event = instance.event;
                    draft.event_group_seq = instance.event_group_seq;
                    placed_by_policy = true;
                }
            }
        }
        if !missing.is_empty() && !placed_by_policy {
            let (name, column, reason) = missing[0].clone();
            draft.defects.push(Defect {
                column,
                target: name.to_string(),
                reason,
            });
            draft.key_complete = false;
            draft.defects.push(Defect {
                column: String::new(),
                target: pair.target.clone(),
                reason: ReasonCode::HierarchyIncomplete,
            });
        } else {
            draft.site = key.site;
            draft.subject = key.subject;
            draft.event_group = key.event_group;
            draft.event = key.event;
            draft.item_group = key.item_group;
            draft.key_complete = true;
            if placed_by_policy {
                draft.event_resolved = true;
            }
        }
        // The event instance the row is placed into (docs/04 §2.17.3): a form
        // row of a group an event source feeds does not create its event.
        if draft.key_complete && !draft.event_resolved {
            if let Some(table) = request.events {
                let (repeating, _) = group_repeats_of(request, &draft.event_group);
                let legacy = crate::gate3::events::legacy_identity_of(
                    &legacy_identity_of_pair(pair),
                    &object,
                    &corrected.cells,
                    Some(request.context.tables),
                );
                let (placement, instance) = crate::gate3::events::resolve(
                    table,
                    &draft.site,
                    &draft.subject,
                    &draft.event_group,
                    &draft.event,
                    repeating,
                    legacy.as_ref(),
                );
                match placement {
                    crate::gate3::events::Placement::Found => {
                        let instance = instance.expect("an instance");
                        draft.event_group = instance.event_group;
                        draft.event = instance.event;
                        draft.event_group_seq = instance.event_group_seq;
                        draft.event_resolved = true;
                    }
                    crate::gate3::events::Placement::Missing
                    | crate::gate3::events::Placement::Ambiguous => {
                        // `assign_unscheduled` (docs/21 §0.7): a record whose
                        // event does not exist for its subject is placed in
                        // the instance the policy opened for it.
                        let placed = policy.and_then(|policy| {
                            crate::gate3::events::unscheduled_member(
                                table,
                                policy,
                                &draft.site,
                                &draft.subject,
                                &pair.table,
                                row.read_seq,
                            )
                        });
                        if let Some(instance) = placed {
                            draft.event_group = instance.event_group;
                            draft.event = instance.event;
                            draft.event_group_seq = instance.event_group_seq;
                            draft.event_resolved = true;
                        } else if table.fed_groups.contains(&draft.event_group)
                            // A log form has no scheduled visit to miss, but
                            // its subject must exist in some event source.
                            || (!table.fed_by_source.is_empty()
                                && table
                                    .instances_of(&draft.site, &draft.subject)
                                    .is_empty())
                            || !request
                                .design
                                .event_groups
                                .iter()
                                .any(|group| group.name == draft.event_group)
                        {
                            // A record that cannot be placed completely
                            // (visit absent from the event source) is
                            // HIERARCHY_INCOMPLETE (docs/21 §0.6). A group the
                            // design does not have cannot be created by the
                            // record either: the destination would answer
                            // `EVENT_NOT_IN_DESIGN`, so it is a defect of the
                            // hierarchy, never a silent pass.
                            let reason =
                                if table.instances_of(&draft.site, &draft.subject).is_empty() {
                                    ReasonCode::OrphanReference
                                } else {
                                    ReasonCode::HierarchyIncomplete
                                };
                            draft.defects.push(Defect {
                                column: String::new(),
                                target: pair.target.clone(),
                                reason,
                            });
                        }
                    }
                }
            }
        }
        // The natural key of A, as `composite_key` bytes (docs/02 section A.9):
        // the tie-break of `assign_sequence` (docs/21 section 0.6 rule 3).
        let key_cells: Vec<RawValue> = natural_key_ordinals
            .iter()
            .filter_map(|ordinal| row.cells.get(*ordinal).cloned())
            .collect();
        draft.natural_key =
            crucible_core::canonical::composite_key(&key_cells).unwrap_or_else(|_| {
                key_cells
                    .iter()
                    .flat_map(crucible_core::canonical::raw_encode)
                    .collect()
            });
        draft.raw_digest = raw_digest_of(row);
        // The INTERP value of every source column: the item a mapping writes
        // for it, or the initial value of the RAW cell when no mapping consumes
        // it (docs/21 section 0.6: `order_by` is an INTERP input).
        for (ordinal, column) in object.columns.iter().enumerate() {
            if !order_columns.contains(&column.name) {
                continue;
            }
            let Some(cell) = row.cells.get(ordinal) else {
                continue;
            };
            let text = match source_target.get(&column.name) {
                Some(item) => draft.items.get(item).unwrap_or_default().to_string(),
                None => match crate::transform::initial::initial_value(cell) {
                    crate::transform::initial::Initial::Value(value) => {
                        wire_encode(&value, None, false).unwrap_or_default()
                    }
                    _ => String::new(),
                },
            };
            draft.order_values.insert(column.name.clone(), text);
            if !source_target.contains_key(&column.name) {
                draft.order_numeric.insert(
                    column.name.clone(),
                    matches!(
                        crate::transform::initial::initial_value(cell),
                        crate::transform::initial::Initial::Value(
                            crucible_core::canonical::Value::Integer(_)
                                | crucible_core::canonical::Value::Decimal { .. }
                        )
                    ),
                );
            }
            // A `RAW_FLOAT` that no mapping consumes has no INTERP value: as a
            // structural key it sorts by its exact binary64 value (docs/21
            // section 0.6 rule 3, H-257).
            if !source_target.contains_key(&column.name) {
                if let crucible_core::canonical::RawValue::Float(value) = cell {
                    draft.order_floats.insert(column.name.clone(), *value);
                }
            }
        }
        drafts.push(draft);
    }
    let kept_out: BTreeSet<u64> = skipped
        .iter()
        .map(|row| row.row_ordinal)
        .filter(|ordinal| !loaded_elsewhere.contains(ordinal))
        .collect();
    prove_skips(request.directory, &object, &to_prove, &kept_out)?;

    Ok((drafts, skipped))
}

/// The operations of a column with the rule of a date policy in force: every
/// `parse_date` of the chain reads the date in the order the policy declares.
pub(crate) fn ops_with_date_rule(ops: &[Op], rule: Option<&str>) -> Vec<Op> {
    let Some(rule) = rule else {
        return ops.to_vec();
    };
    ops.iter()
        .map(|op| match op {
            Op::ParseDate {
                century_pivot,
                partial,
                ..
            } => Op::ParseDate {
                rules: vec![rule.to_string()],
                century_pivot: *century_pivot,
                partial: *partial,
            },
            other => other.clone(),
        })
        .collect()
}

/// The source columns of a pair whose value a signed `CORRECT` replaces: the
/// columns it names, and the columns that feed an item it names.
pub(crate) fn corrected_columns_of(
    pair: &CompiledPair,
    decision: Option<&crate::decisions::RowDecision>,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(decision) = decision else {
        return out;
    };
    let bare = |source: &str| source.rsplit('.').next().unwrap_or(source).to_string();
    for (key, value) in &decision.value {
        if value.trim().is_empty() {
            continue;
        }
        let Some(target) = item_target_of(pair, key) else {
            continue;
        };
        for column in &pair.columns {
            // A column that feeds several items is settled only for the item
            // the decision names, so it counts when it feeds that one alone or
            // when the decision names the column itself.
            let named = column.sources.iter().any(|source| bare(source) == *key);
            if named || column.targets.iter().all(|item| *item == target) {
                out.extend(column.sources.iter().map(|source| bare(source)));
            }
        }
    }
    out
}

/// The target of a pair a signed decision names: an item, a unit component
/// (`<ITEM>__UNIT`) or the source column that feeds one.
pub fn item_target_of(pair: &CompiledPair, key: &str) -> Option<String> {
    let unit = key
        .strip_suffix("__UNIT")
        .map(|base| format!("{base}:unit"));
    for column in &pair.columns {
        for target in &column.targets {
            if target == key || unit.as_deref() == Some(target.as_str()) {
                return Some(target.clone());
            }
        }
    }
    for column in &pair.columns {
        if column
            .sources
            .iter()
            .any(|source| source.rsplit('.').next().unwrap_or(source) == key)
        {
            return column.targets.first().cloned();
        }
    }
    None
}

/// The source column of a component of the structural key a signed decision
/// names (`site`, `subject`, `event_group`, `event`).
pub(crate) fn structural_ordinal(
    pair: &CompiledPair,
    object: &ObjectManifest,
    key: &str,
) -> Option<usize> {
    let structure = pair.structure.as_ref()?;
    let component = match key {
        "site" => &structure.site,
        "subject" => &structure.subject,
        "event_group" => &structure.event_group,
        "event" => &structure.event,
        _ => return None,
    };
    let bare = component.source.first()?.rsplit('.').next()?.to_string();
    object.columns.iter().position(|column| column.name == bare)
}

/// `assign_sequence` (docs/21 section 0.6): the sequences of the three
/// repeating levels, over the partitions of the structural key.
///
/// A **non-repeating** container gets `1`, and a second row in the same parent
/// instance is `DUPLICATE_ROW`. A **repeating** container is sorted by
/// `order_by`, then by `design_order`, then by the natural key and the
/// `union_tag`, and numbered `1..n`; a row beyond `max_repeats` is
/// `OUT_OF_RANGE`.
fn assign_sequences(drafts: &mut [Draft], target: &str, request: &TransformRequest<'_>) {
    let design = request.design;
    let numeric_item = |item: &str| -> bool {
        request
            .contract
            .object(target)
            .and_then(|object| object.fields.get(item))
            .map(|field| {
                matches!(
                    field.data_type,
                    crate::plan::contract::FieldType::Integer
                        | crate::plan::contract::FieldType::Decimal
                )
            })
            .unwrap_or(false)
    };
    let codelist_position = |item: &str, code: &str| -> usize {
        request
            .contract
            .object(target)
            .and_then(|object| object.fields.get(item))
            .and_then(|field| field.allowed_values.as_ref())
            .and_then(|values| values.iter().position(|value| value.name == code))
            .unwrap_or(usize::MAX)
    };

    // 1. The event group, inside (site, subject). A row already placed in an
    //    instance of the event table keeps the sequence of that instance.
    let event_group_repeats = |name: &str| -> (bool, Option<u32>) {
        design
            .event_groups
            .iter()
            .find(|group| group.name == name)
            .map(|group| (group.repeating, group.max_repeats))
            .unwrap_or((false, None))
    };
    if request.events.is_none() {
        number_level(
            drafts,
            "event_group",
            false,
            |draft| vec![draft.site.clone(), draft.subject.clone()],
            |draft| draft.event_group.clone(),
            event_group_repeats,
            &numeric_item,
            &codelist_position,
            &mut |draft, seq| draft.event_group_seq = seq,
        );
    } else {
        // The rows of a group no event source feeds create their instance:
        // they are numbered among themselves; a row placed in an instance
        // keeps it.
        let mut unresolved: Vec<usize> = (0..drafts.len())
            .filter(|index| !drafts[*index].event_resolved && drafts[*index].defects.is_empty())
            .collect();
        if !unresolved.is_empty() {
            let mut subset: Vec<Draft> = unresolved
                .iter()
                .map(|index| drafts[*index].clone())
                .collect();
            number_level(
                &mut subset,
                "event_group",
                false,
                |draft| vec![draft.site.clone(), draft.subject.clone()],
                |draft| draft.event_group.clone(),
                event_group_repeats,
                &numeric_item,
                &codelist_position,
                &mut |draft, seq| draft.event_group_seq = seq,
            );
            for (position, index) in unresolved.drain(..).enumerate() {
                drafts[index].event_group_seq = subset[position].event_group_seq;
                if !subset[position].defects.is_empty() {
                    drafts[index].defects = subset[position].defects.clone();
                }
            }
        }
    }

    // 2. The form, inside (site, subject, event group, its sequence, event).
    let form_repeats = {
        let form = design.forms.iter().find(|form| form.name == target);
        (
            form.map(|form| form.repeating).unwrap_or(false),
            form.and_then(|form| form.max_repeats),
        )
    };
    number_level(
        drafts,
        "form",
        false,
        |draft| {
            vec![
                draft.site.clone(),
                draft.subject.clone(),
                draft.event_group.clone(),
                draft.event_group_seq.to_string(),
                draft.event.clone(),
            ]
        },
        |_| target.to_string(),
        |_| form_repeats,
        &numeric_item,
        &codelist_position,
        &mut |draft, seq| draft.form_seq = seq,
    );

    // 3. The item group, inside (site, subject, event group, its sequence,
    //    event, form, its sequence) **and** the item group name, so that two
    //    item groups of one form each start at 1.
    let item_group_repeats = |name: &str| -> (bool, Option<u32>) {
        design
            .forms
            .iter()
            .find(|form| form.name == target)
            .and_then(|form| form.item_groups.iter().find(|group| group.name == name))
            .map(|group| (group.repeating, group.max_repeats))
            .unwrap_or((false, None))
    };
    number_level(
        drafts,
        "item_group",
        true,
        |draft| {
            vec![
                draft.site.clone(),
                draft.subject.clone(),
                draft.event_group.clone(),
                draft.event_group_seq.to_string(),
                draft.event.clone(),
                target.to_string(),
                draft.form_seq.to_string(),
                draft.item_group.clone(),
            ]
        },
        |draft| draft.item_group.clone(),
        item_group_repeats,
        &numeric_item,
        &codelist_position,
        &mut |draft, seq| draft.item_group_seq = seq,
    );
}

/// The sort key of a row of a partition: the declared `order_by`, the position
/// of the `design_order` code, the natural key of A and the `union_tag`.
type RowKey = (Vec<SortValue>, usize, Vec<u8>, std::sync::Arc<str>, usize);

/// Numbers one level of the structural key.
#[allow(clippy::too_many_arguments)]
fn number_level<P, L, R, N, C, S>(
    drafts: &mut [Draft],
    level: &str,
    rows_are_instances: bool,
    parent_of: P,
    level_of: L,
    repeats_of: R,
    numeric_item: &N,
    codelist_position: &C,
    set: &mut S,
) where
    P: Fn(&Draft) -> Vec<String>,
    L: Fn(&Draft) -> String,
    R: Fn(&str) -> (bool, Option<u32>),
    N: Fn(&str) -> bool,
    C: Fn(&str, &str) -> usize,
    S: FnMut(&mut Draft, u32),
{
    // A row whose inputs are in `ERROR` takes no sequence and does not shift the
    // numbers of the others: the numbering is computed over the rows that are
    // not `ERROR` (docs/21 section 0.6 rule 7).
    let mut groups: BTreeMap<(Vec<String>, String), Vec<usize>> = BTreeMap::new();
    for (index, draft) in drafts.iter().enumerate() {
        if !draft.defects.is_empty() {
            continue;
        }
        groups
            .entry((parent_of(draft), level_of(draft)))
            .or_default()
            .push(index);
    }

    for ((_parent, level_name), mut indices) in groups {
        let (repeating, max_repeats) = repeats_of(&level_name);
        if !repeating {
            if !rows_are_instances {
                // A container that does not repeat has exactly one instance, and
                // every row inside it shares the sequence 1.
                for index in &indices {
                    set(&mut drafts[*index], 1);
                }
                continue;
            }
            indices.sort_by(|left, right| {
                drafts[*left]
                    .natural_key
                    .cmp(&drafts[*right].natural_key)
                    .then_with(|| drafts[*left].union_tag.cmp(&drafts[*right].union_tag))
            });
            for (position, index) in indices.iter().enumerate() {
                if position == 0 {
                    set(&mut drafts[*index], 1);
                } else {
                    // A second occurrence of a container that does not repeat.
                    drafts[*index].defects.push(Defect {
                        column: String::new(),
                        target: level_name.clone(),
                        reason: ReasonCode::DuplicateRow,
                    });
                }
            }
            continue;
        }
        // A level the pair declares **no order** for holds one instance per
        // parent partition: the rows inside it are records of that instance
        // (docs/21 section 0.6: the derivation is declared per pair). The
        // engine used to fall back to the natural key, which numbered every
        // row as its own instance.
        let any_order = indices.iter().any(|index| {
            drafts[*index].sequences.iter().any(|rule| {
                rule.level == level && (!rule.order_by.is_empty() || rule.design_order.is_some())
            })
        });
        if !rows_are_instances && !any_order {
            for index in &indices {
                set(&mut drafts[*index], 1);
            }
            continue;
        }

        // A TEXT input whose **every** value in the partition is the canonical
        // text of a number is compared as that number
        // (IMPLEMENTATION_NOTES.md D-185). The decision is per column, so
        // every value of one input is compared the same way.
        let mut texts_by_column: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for index in &indices {
            let draft = &drafts[*index];
            let Some(rule) = draft.sequences.iter().find(|rule| rule.level == level) else {
                continue;
            };
            for source in &rule.order_by {
                let bare = source.rsplit('.').next().unwrap_or(source);
                let text = draft
                    .order_values
                    .get(bare)
                    .map(String::as_str)
                    .unwrap_or("");
                texts_by_column
                    .entry(bare.to_string())
                    .or_default()
                    .push(text);
            }
        }
        let column_is_numeric = |bare: &str| -> bool {
            texts_by_column.get(bare).is_some_and(|texts| {
                let mut any = false;
                for text in texts {
                    if text.is_empty() {
                        continue;
                    }
                    any = true;
                    if !is_canonical_number(text) {
                        return false;
                    }
                }
                any
            })
        };

        // The sort key of a row: the declared `order_by` (NULL last, numbers
        // numerically, everything else by UTF-8 bytes), then the position of
        // the `design_order` code in its codelist, then the natural key, then
        // the union tag (docs/21 section 0.6 rule 3).
        let mut rows: Vec<RowKey> = indices
            .iter()
            .map(|index| {
                let draft = &drafts[*index];
                // The rule of the pair the row came from (docs/21 section 0.6:
                // `assign_sequence` is declared per pair).
                let rule = draft.sequences.iter().find(|rule| rule.level == level);
                let mut base = Vec::new();
                if let Some(rule) = rule {
                    for source in &rule.order_by {
                        let bare = source.rsplit('.').next().unwrap_or(source);
                        // `order_by` names an INTERP input: a source column
                        // after its operations, or the item a mapping writes
                        // from it (docs/21 section 0.6). Its type decides the
                        // comparison: the item's field when a mapping consumes
                        // the column, the initial value's type otherwise.
                        let numeric = match draft.order_items.get(bare) {
                            Some(item) => numeric_item(item) || column_is_numeric(bare),
                            None => {
                                draft.order_numeric.get(bare).copied().unwrap_or(false)
                                    || column_is_numeric(bare)
                            }
                        };
                        let text = match draft.order_values.get(bare) {
                            Some(text) => text.clone(),
                            None => draft.items.get(bare).unwrap_or_default().to_string(),
                        };
                        base.push(match draft.order_floats.get(bare) {
                            Some(value) => SortValue::of_float(*value),
                            None => SortValue::of(&text, numeric),
                        });
                    }
                }
                let position = match rule.and_then(|rule| rule.design_order.as_ref()) {
                    Some(item) => {
                        let text = draft.items.get(item).unwrap_or_default().to_string();
                        codelist_position(item, &text)
                    }
                    None => 0,
                };
                (
                    base,
                    position,
                    draft.natural_key.clone(),
                    draft.union_tag.clone(),
                    *index,
                )
            })
            .collect();
        rows.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
                .then_with(|| left.3.cmp(&right.3))
        });
        // A repeating container with a declared order: the sorted rows are
        // numbered `1..n`, so every row is one occurrence of the container
        // (docs/21 section 0.6 rule 4). The tie-breaks of rule 3 make the order
        // total, so two rows with the same `order_by` value are still two
        // occurrences.
        let sequences: Vec<(usize, u32)> = rows
            .iter()
            .enumerate()
            .map(|(position, row)| (row.4, position as u32 + 1))
            .collect();
        for (index, seq) in sequences {
            set(&mut drafts[index], seq);
            if let Some(max) = max_repeats {
                if seq > max {
                    drafts[index].defects.push(Defect {
                        column: String::new(),
                        target: level_name.clone(),
                        reason: ReasonCode::OutOfRange,
                    });
                }
            }
        }
    }
}

/// The text a chain had when its **first** numeric cast received it, when that
/// text already denotes the number the whole chain produced
/// (IMPLEMENTATION_NOTES.md D-184).
///
/// The INTERP value is the canonical number either way; only the text the
/// package carries is the text as entered (`040`, `1` into a scale-3 item,
/// `0.625`, `070` into a scale-0 item), which the destination parses into the
/// same number. The plan build prepends a cast that gives the chain the format
/// of the field, so the text is the one the **first** cast receives: the raw
/// source text when that cast opens the chain, the text the operations before
/// it produced otherwise. A chain that changes the number afterwards (a unit
/// conversion, a rounding), a text with more decimals than the scale and a
/// source that is not text (a float, an integer) are sent in the canonical
/// form.
fn as_entered_text(
    ops: &[crate::transform::ops::Op],
    inputs: &[RawValue],
    ctx: &Context<'_>,
    value: &Value,
) -> Option<String> {
    use crate::transform::ops::{CastTo, GroupSep, Op};
    let Value::Decimal {
        scale: final_scale,
        value: final_unscaled,
    } = value
    else {
        return None;
    };
    // The first cast to a number of the chain.
    let cast_at = ops.iter().position(|op| {
        matches!(
            op,
            Op::Cast {
                to: CastTo::Decimal | CastTo::Int,
                ..
            }
        )
    })?;
    let (decimal_sep, group_sep) = match &ops[cast_at] {
        Op::Cast {
            decimal_sep,
            group_sep,
            ..
        } => (
            (*decimal_sep)?,
            match group_sep {
                Some(GroupSep::Char(ch)) => Some(*ch),
                Some(GroupSep::None) => None,
                None => return None,
            },
        ),
        _ => return None,
    };
    // The text that cast receives: the first queued cell when the cast opens
    // the chain (the queue may also hold the unit of a unit item), else the
    // first value the operations before it produced.
    let text: String = if cast_at == 0 {
        let Some(RawValue::Text(text)) = inputs.first() else {
            return None;
        };
        text.clone()
    } else {
        let (before, _) = run_mapping(&ops[..cast_at], inputs, ctx);
        let Some(Value::Text(text)) = before.first() else {
            return None;
        };
        text.clone()
    };
    // The number that cast produced, which the rest of the chain must not change.
    let (through, _) = run_mapping(&ops[..=cast_at], inputs, ctx);
    let Some(Value::Decimal {
        scale: cast_scale,
        value: cast_unscaled,
    }) = through.first()
    else {
        return None;
    };
    if !same_decimal(*cast_scale, *cast_unscaled, *final_scale, *final_unscaled) {
        return None;
    }
    // The text must already denote that number, with no more decimals than the
    // scale of the cast.
    let (text_scale, text_value) =
        crate::transform::decimal::parse_text(&text, decimal_sep, group_sep).ok()?;
    if text_scale > *cast_scale {
        return None;
    }
    let factor = 10i128.checked_pow(u32::from(*cast_scale - text_scale))?;
    if text_value.checked_mul(factor)? != *cast_unscaled {
        return None;
    }
    // The wire format of an item never carries a Unicode hyphen (docs/23 §4.1).
    if text.chars().any(|ch| {
        matches!(
            ch,
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
        )
    }) {
        return None;
    }
    Some(text)
}

/// `true` when two decimals are the same number at different scales.
fn same_decimal(scale_a: u8, value_a: i128, scale_b: u8, value_b: i128) -> bool {
    match scale_a.cmp(&scale_b) {
        std::cmp::Ordering::Equal => value_a == value_b,
        std::cmp::Ordering::Less => 10i128
            .checked_pow(u32::from(scale_b - scale_a))
            .is_some_and(|factor| value_a.checked_mul(factor) == Some(value_b)),
        std::cmp::Ordering::Greater => 10i128
            .checked_pow(u32::from(scale_a - scale_b))
            .is_some_and(|factor| value_b.checked_mul(factor) == Some(value_a)),
    }
}

/// Runs a chain over the ordered source values of a mapping and returns every
/// output it leaves.
///
/// A mapping with **no** source column is a `constant` (docs/21 section 15): its
/// chain takes no input, so the operations are applied to an empty input list
/// instead of the queue runner, which requires at least one value.
pub(crate) fn run_mapping(
    ops: &[Op],
    inputs: &[RawValue],
    ctx: &Context<'_>,
) -> (Vec<Value>, Vec<ReasonCode>) {
    if !inputs.is_empty() {
        return crate::gate2::propose::run_chain_outputs(ops, inputs, ctx);
    }
    let mut value = Value::Error;
    let mut reasons = Vec::new();
    for op in ops {
        // A `constant` takes no input (docs/21 section 15); every other
        // operation receives the value the previous one produced.
        let inputs: &[Value] = if op.arity().0 == 0 {
            &[]
        } else {
            std::slice::from_ref(&value)
        };
        let outcome = crate::transform::ops::apply(op, inputs, ctx);
        reasons.extend(outcome.defects.iter().map(|defect| defect.reason));
        match outcome.values.into_iter().next() {
            Some(next) => value = next,
            None => {
                reasons.push(ReasonCode::PlanInadequate);
                return (vec![Value::Error], reasons);
            }
        }
    }
    if ops.is_empty() {
        return (vec![Value::Error], vec![ReasonCode::PlanInadequate]);
    }
    (vec![value], reasons)
}

/// The digest of one row of B, over its canonical form.
pub fn b_row_digest(row: &BRow) -> String {
    let value = crucible_core::jcs::to_value(row).unwrap_or_default();
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes).to_b3()
}

/// The digest of the RAW cells of a row of A.
fn raw_digest_of(row: &crate::extract::blocks::SnapshotRow) -> Hash {
    let mut hasher = PlainHasher::new();
    hasher.update(&row.row_ordinal.to_be_bytes());
    for cell in &row.cells {
        hasher.update(&crucible_core::canonical::raw_encode(cell));
    }
    hasher.finish()
}

/// The digest of the RAW digests of the **held** rows of a pair, in order.
///
/// A held row does not reach B, but it is still evidence: Auditor 2 recomputes
/// this digest from the extract, so a held row that is not the one the extract
/// holds is a disagreement too (docs/04 §3.2).
pub fn held_digest_of(outcome: &PairOutcome) -> String {
    let mut hasher = PlainHasher::new();
    for row in &outcome.held {
        hasher.update(row.raw_digest.as_bytes());
    }
    hasher.finish().to_b3()
}

/// The components of the structural key of a row, and the ones that have no
/// value: `(name, the source column, the reason)`.
///
/// A component is evaluated on its own, so a row whose event cannot be
/// derived still resolves its site, its subject and its item group: that is
/// what `assign_unscheduled` needs to place it (docs/21 §0.7).
pub(crate) fn structural_components(
    pair: &CompiledPair,
    row: &crate::extract::blocks::SnapshotRow,
    object: &ObjectManifest,
    ctx: &Context<'_>,
) -> (StructuralKey, Vec<(&'static str, String, ReasonCode)>) {
    let mut key = StructuralKey::default();
    let mut missing: Vec<(&'static str, String, ReasonCode)> = Vec::new();
    let Some(structure) = pair.structure.as_ref() else {
        return (key, missing);
    };
    let names: Vec<String> = object
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    for (name, component, slot) in [
        ("site", &structure.site, 0usize),
        ("subject", &structure.subject, 1),
        ("event_group", &structure.event_group, 2),
        ("event", &structure.event, 3),
        ("item_group", &structure.item_group, 4),
    ] {
        let source = component.source.first().cloned().unwrap_or_default();
        let text = match component_value(component, row, &names, ctx) {
            Some(Value::Text(text)) => text,
            Some(Value::Integer(v)) => v.to_string(),
            Some(Value::Null) | None => {
                missing.push((name, source, ReasonCode::HierarchyIncomplete));
                continue;
            }
            Some(_) => {
                missing.push((name, source, ReasonCode::TypeMismatch));
                continue;
            }
        };
        match slot {
            0 => key.site = text,
            1 => key.subject = text,
            2 => key.event_group = text,
            3 => key.event = text,
            _ => key.item_group = text,
        }
    }
    (key, missing)
}

/// The event group an event of the design belongs to (docs/05 §1.6.2).
pub(crate) fn group_of_event(
    design: &crucible_core::contract::StudyDesign,
    event: &str,
) -> Option<String> {
    design
        .event_groups
        .iter()
        .find(|group| group.events.iter().any(|candidate| candidate.name == event))
        .map(|group| group.name.clone())
}

/// The site of a row, from the structural key's `site` component.
///
/// It is resolved **before** the item chains run, because `parse_timestamp`
/// with `zone = site` reads it (H-258). A row whose site does not resolve has
/// no site: the operations that need one report `OUT_OF_RANGE`.
fn row_site_of(
    pair: &CompiledPair,
    row: &crate::extract::blocks::SnapshotRow,
    object: &ObjectManifest,
    ctx: &Context<'_>,
) -> Option<String> {
    let structure = pair.structure.as_ref()?;
    let names: Vec<String> = object
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    match component_value(&structure.site, row, &names, ctx)? {
        Value::Text(text) => Some(text),
        Value::Integer(v) => Some(v.to_string()),
        _ => None,
    }
}

/// Does the event group repeat in the design, and how many times at most?
pub(crate) fn group_repeats_of(request: &TransformRequest<'_>, group: &str) -> (bool, Option<u32>) {
    request
        .design
        .event_groups
        .iter()
        .find(|candidate| candidate.name == group)
        .map(|group| (group.repeating, group.max_repeats))
        .unwrap_or((false, None))
}

/// The legacy identity of a form pair: the `generic_odm` visit key
/// `EVENTOID`/`EVENTSEQ`, when the dataset has those columns
/// (IMPLEMENTATION_NOTES.md D-164).
pub(crate) fn legacy_identity_of_pair(pair: &CompiledPair) -> crate::plan::model::EventSource {
    crate::plan::model::EventSource {
        pair: pair.pair.clone(),
        dataset: Some(pair.table.clone()),
        site: crate::plan::model::StructureComponent {
            source: Vec::new(),
            ops: Vec::new(),
        },
        subject: crate::plan::model::StructureComponent {
            source: Vec::new(),
            ops: Vec::new(),
        },
        event_group: crate::plan::model::StructureComponent {
            source: Vec::new(),
            ops: Vec::new(),
        },
        event: crate::plan::model::StructureComponent {
            source: Vec::new(),
            ops: Vec::new(),
        },
        event_date: None,
        when: None,
        legacy_identity: vec![
            format!("{}.EVENTOID", pair.table),
            format!("{}.EVENTSEQ", pair.table),
        ],
        sequences: Vec::new(),
    }
}

/// The value of one component of the structural key.
pub(crate) fn component_value(
    component: &crate::plan::model::StructureComponent,
    row: &crate::extract::blocks::SnapshotRow,
    names: &[String],
    ctx: &Context<'_>,
) -> Option<Value> {
    if component.ops.is_empty() {
        return None;
    }
    let inputs: Vec<RawValue> = component
        .source
        .iter()
        .filter_map(|source| {
            let bare = source.rsplit('.').next().unwrap_or(source);
            names.iter().position(|name| name == bare)
        })
        .filter_map(|ordinal| row.cells.get(ordinal).cloned())
        .collect();
    // A component of the structural key is one value; a chain that leaves
    // several outputs cannot be a component.
    let (values, _) = run_mapping(&component.ops, &inputs, ctx);
    let value = values.into_iter().next()?;
    if value == Value::Error {
        return None;
    }
    Some(value)
}

/// The reason a value violates the contract, if it does (docs/04 §3.5).
fn violates_contract(
    value: &Value,
    field: Option<&ContractField>,
    unit: bool,
) -> Option<ReasonCode> {
    // The wire format never carries a Unicode hyphen (docs/23 §4.1): a text
    // that still has one holds its row, it is never left out without a reason.
    if !unit && matches!(value, Value::Text(text) if text.chars().any(is_unicode_hyphen)) {
        return Some(ReasonCode::EncodingInvalid);
    }
    let field = field?;
    if unit || field.data_type == FieldType::Codelist {
        if let Value::Text(text) = value {
            if !field.allowed_names().is_empty() && !field.allows(text) {
                return Some(ReasonCode::CodelistCodeUnknown);
            }
        }
    }
    if let (Some(length), Value::Text(text)) = (field.length, value) {
        if text.chars().count() as u32 > length {
            return Some(ReasonCode::LengthExceeded);
        }
    }
    None
}

/// `true` for an INTERP value the wire format has no text for (a Reference,
/// List or Binary): it is a defect, never a Debug string in B.
pub fn unsupported_wire_value(value: &Value) -> bool {
    matches!(
        value,
        Value::Reference { .. } | Value::List(_) | Value::Binary(_)
    )
}

/// The wire format of a value for its item type (docs/23 §4.1).
///
/// Returns `None` when the value is not sent at all.
pub fn wire_encode(value: &Value, field: Option<&ContractField>, unit: bool) -> Option<String> {
    if unit {
        return match value {
            Value::Text(text) => Some(text.clone()),
            _ => None,
        };
    }
    let text = match value {
        Value::Text(text) => text.clone(),
        Value::Integer(v) => v.to_string(),
        Value::Decimal { scale, value } => crate::transform::decimal::decimal_text(*scale, *value),
        Value::Boolean(v) => {
            if *v {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        Value::Date(days) => crate::transform::text::date_text(*days),
        Value::Instant { secs, nanos, .. } => instant_text(*secs, *nanos),
        Value::Empty | Value::Whitespace(_) => return None,
        Value::Null | Value::Sentinel | Value::Error => return None,
        // A Reference, List or Binary has no wire text: it is never sent as
        // its Debug form; the transformation reports a defect instead.
        Value::Reference { .. } | Value::List(_) | Value::Binary(_) => return None,
    };
    // The wire format of an item type never carries a Unicode hyphen
    // (docs/23 §4.1): the plan must have converted it, and the transformation
    // refuses to send one.
    if text.chars().any(is_unicode_hyphen) {
        return None;
    }
    let _ = field;
    Some(text)
}

/// The Unicode hyphens the wire format of an item never carries (docs/23 §4.1).
fn is_unicode_hyphen(ch: char) -> bool {
    matches!(
        ch,
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
    )
}

#[cfg(test)]
mod hyphen_tests {
    use super::{violates_contract, ReasonCode, Value};

    #[test]
    fn a_text_with_a_unicode_hyphen_is_a_defect_and_never_vanishes() {
        let dash = Value::Text("10\u{2013}20 mg".to_string());
        assert_eq!(
            violates_contract(&dash, None, false),
            Some(ReasonCode::EncodingInvalid)
        );
        let plain = Value::Text("10-20 mg".to_string());
        assert_eq!(violates_contract(&plain, None, false), None);
    }
}

/// The wire text of an INSTANT: `yyyy-MM-ddTHH:mm:ssZ` at offset 0, with a
/// fraction only when it is non-zero (docs/23 §4.1).
///
/// The seconds of an INSTANT already are UTC and the offset only says which
/// local clock recorded it, so the offset never enters a text that ends in `Z`.
fn instant_text(secs: i64, nanos: u32) -> String {
    let days = secs.div_euclid(86_400);
    let second_of_day = secs.rem_euclid(86_400);
    let (year, month, day) = crucible_core::timefmt::civil_from_days(days);
    let hours = second_of_day / 3_600;
    let minutes = (second_of_day % 3_600) / 60;
    let seconds = second_of_day % 60;
    let fraction = if nanos == 0 {
        String::new()
    } else {
        let text = format!("{nanos:09}");
        let trimmed = text.trim_end_matches('0');
        format!(".{trimmed}")
    };
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}{fraction}Z")
}

/// The lowercase hexadecimal form of a byte string.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The operations of a pair that write an item, for the tests.
pub fn item_operations(pair: &CompiledPair) -> BTreeSet<String> {
    pair.columns
        .iter()
        .flat_map(|column| column.ops.iter().map(|op| op.name().to_string()))
        .collect()
}

/// The chain of a mapping, for the tests and the auditors.
pub fn chain_of(column: &CompiledColumn) -> &[Op] {
    &column.ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_acceptance_by_scope_covers_the_range_of_its_column_and_sites_only() {
        let signed = |amendment: serde_json::Value| -> crate::decisions::Decisions {
            serde_json::from_value(serde_json::json!({ "amendments": [amendment] })).unwrap()
        };
        let all = signed(serde_json::json!({ "id": "P-025", "action": "ACCEPT",
            "scope": { "dataset": "VS", "column": "WEIGHT" } }));
        assert!(amendment_accepts_range(Some(&all), "VS", "WEIGHT", "001"));
        assert!(!amendment_accepts_range(Some(&all), "VS", "HEIGHT", "001"));
        assert!(!amendment_accepts_range(Some(&all), "LB", "WEIGHT", "001"));
        assert!(!amendment_accepts_range(None, "VS", "WEIGHT", "001"));
        let one = signed(serde_json::json!({ "id": "A", "action": "ACCEPT",
            "scope": { "dataset": "VS", "columns": ["WEIGHT"], "sites": ["003"] } }));
        assert!(amendment_accepts_range(Some(&one), "VS", "WEIGHT", "003"));
        assert!(!amendment_accepts_range(Some(&one), "VS", "WEIGHT", "001"));
        // Another kind of amendment and a list of cells are not a scope.
        for amendment in [
            serde_json::json!({ "id": "B", "action": "CHANGE_OPS",
                "scope": { "dataset": "VS", "column": "WEIGHT" } }),
            serde_json::json!({ "id": "C", "action": "ACCEPT", "cells": [],
                "scope": { "dataset": "VS", "column": "WEIGHT" } }),
        ] {
            assert!(!amendment_accepts_range(
                Some(&signed(amendment)),
                "VS",
                "WEIGHT",
                "001"
            ));
        }
    }

    #[test]
    fn the_wire_form_of_an_instant_is_utc_with_z() {
        let secs =
            crucible_core::timefmt::days_from_civil(1987, 3, 14) * 86_400 + 8 * 3_600 + 30 * 60;
        assert_eq!(instant_text(secs, 0), "1987-03-14T08:30:00Z");
        assert_eq!(instant_text(secs, 500_000_000), "1987-03-14T08:30:00.5Z");
        // 08:30 UTC recorded by a clock one hour ahead is still 08:30Z.
        let recorded_ahead = Value::Instant {
            secs,
            nanos: 0,
            offset_min: 60,
        };
        assert_eq!(
            wire_encode(&recorded_ahead, None, false).as_deref(),
            Some("1987-03-14T08:30:00Z")
        );
    }

    #[test]
    fn a_letter_of_a_real_name_is_not_mojibake() {
        for text in ["SÃO PAULO", "GUIMARÃES", "Âmbar", "JOÃO"] {
            assert_eq!(syntactic_reason(text), None, "{text}");
        }
        for text in [
            "JosÃ©",
            "MuÃ±oz",
            "5 Â°C",
            "donâ€™t",
            "a\u{FFFD}b",
            "Ã\u{20AC}",
        ] {
            assert_eq!(
                syntactic_reason(text),
                Some(ReasonCode::EncodingInvalid),
                "{text}"
            );
        }
    }

    #[test]
    fn a_unicode_hyphen_is_never_sent() {
        let value = Value::Text("Co\u{2013}trimoxazole".to_string());
        assert_eq!(wire_encode(&value, None, false), None);
        let value = Value::Text("Co-trimoxazole".to_string());
        assert_eq!(
            wire_encode(&value, None, false),
            Some("Co-trimoxazole".to_string())
        );
    }

    #[test]
    fn a_reference_list_or_binary_is_never_sent_as_debug_text() {
        let values = [
            Value::Reference {
                parent_object: "DM".to_string(),
                lookup_field: "SUBJID".to_string(),
                key: Box::new(Value::Text("S1".to_string())),
            },
            Value::List(vec!["F".to_string(), "M".to_string()]),
            Value::Binary(vec![1, 2, 3]),
        ];
        for value in values {
            assert!(unsupported_wire_value(&value));
            assert_eq!(wire_encode(&value, None, false), None);
        }
    }

    #[test]
    fn the_empty_and_the_null_are_not_sent() {
        for value in [Value::Empty, Value::Null, Value::Sentinel, Value::Error] {
            assert_eq!(wire_encode(&value, None, false), None);
        }
        assert_eq!(
            wire_encode(&Value::Whitespace("  ".to_string()), None, false),
            None
        );
    }

    #[test]
    fn the_boolean_is_lowercase() {
        assert_eq!(
            wire_encode(&Value::Boolean(true), None, false),
            Some("true".to_string())
        );
        assert_eq!(
            wire_encode(&Value::Boolean(false), None, false),
            Some("false".to_string())
        );
    }

    #[test]
    fn a_text_that_is_a_canonical_number_is_a_number() {
        for text in ["5.1", "101", "-7", "0", "0.5", "201"] {
            assert!(is_canonical_number(text), "{text} is a canonical number");
        }
        for text in [
            "040",
            "5.10",
            "+5",
            "5.",
            "1e3",
            "",
            "-",
            ".5",
            "1,000",
            "2019-06-30",
        ] {
            assert!(
                !is_canonical_number(text),
                "{text} is not a canonical number"
            );
        }
        // `5.1` before `101` numerically, though bytes order `101` first.
        assert!(SortValue::of("5.1", true) < SortValue::of("101", true));
        assert!(SortValue::of("-10", true) < SortValue::of("-2.5", true));
        assert!(SortValue::of("-2.5", true) < SortValue::of("-2", true));
        assert!(SortValue::of("-2", true) < SortValue::of("0", true));
        // The NULL is last.
        assert!(SortValue::of("9", false) < SortValue::of("", false));
    }

    #[test]
    fn a_cast_to_decimal_keeps_the_text_as_entered() {
        use crate::transform::ops::{CastTo, GroupSep, Op, Tables};
        use crate::transform::rulepack::Rulepack;
        use crate::transform::text::Side;
        let ctx = Context {
            rulepack: &Rulepack::default(),
            tables: &Tables::default(),
            source_zone: "UTC",
            site_zones: None,
            row_site: None,
        };
        let ops = vec![
            Op::Trim { side: Side::Both },
            // A second cell in the queue (the unit of a unit item) must not
            // hide the text the cast receives.
            Op::Cast {
                to: CastTo::Decimal,
                scale: Some(3),
                time_unit: None,
                rounding: None,
                decimal_sep: Some('.'),
                group_sep: Some(GroupSep::None),
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            },
        ];
        let inputs = vec![
            RawValue::Text("1".to_string()),
            RawValue::Text("kg".to_string()),
        ];
        let value = Value::Decimal {
            scale: 3,
            value: 1000,
        };
        assert_eq!(
            as_entered_text(&ops, &inputs, &ctx, &value),
            Some("1".to_string())
        );
        // A text with more decimals than the scale is not the text of the
        // value: the canonical form is used.
        let inputs = vec![RawValue::Text("0.6250".to_string())];
        assert_eq!(
            as_entered_text(
                &ops,
                &inputs,
                &ctx,
                &Value::Decimal {
                    scale: 3,
                    value: 625
                }
            ),
            None
        );
        // A value a later operation changed is not the text as entered.
        assert_eq!(
            as_entered_text(
                &ops,
                &inputs,
                &ctx,
                &Value::Decimal {
                    scale: 3,
                    value: 626
                }
            ),
            None
        );
        // A chain whose last operation is not a cast keeps the canonical form.
        assert_eq!(
            as_entered_text(&[Op::Trim { side: Side::Both }], &inputs, &ctx, &value),
            None
        );
    }

    #[test]
    fn the_structural_key_identity_is_a_pure_function() {
        let key = StructuralKey {
            site: "001".to_string(),
            subject: "S1".to_string(),
            event_group: "SCR".to_string(),
            event_group_seq: 1,
            event: "SCR".to_string(),
            form: "DM".to_string(),
            form_seq: 1,
            item_group: "DM".to_string(),
            item_group_seq: 1,
        };
        assert_eq!(key.identity(), "001/S1/SCR/1/SCR/DM/1/DM/1");
        assert_eq!(key.identity(), key.clone().identity());
    }
}
