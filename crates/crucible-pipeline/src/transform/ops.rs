//! The 17 operations of docs/04 §2.11 with the semantics of docs/21 §1.
//!
//! Every operation receives and returns INTERP values, except the first one of
//! a column, which receives the RAW value converted by [`super::initial`]; a
//! `RAW_FLOAT` has no initial value and the first operation must be `cast` or
//! a serial rule of `parse_date`/`parse_timestamp` ([`apply_first`]).
//!
//! **Special values (docs/21 §0.1).** `NULL` is propagated as `NULL`, `EMPTY`
//! as `EMPTY`, `SENTINEL` as `SENTINEL` and `ERROR` as `ERROR` without
//! evaluating the operation, unless the operation says otherwise. An operation
//! that cannot produce a value returns `ERROR` and records a defect with a
//! `reason_code`: it never drops the row.

use super::decimal::{decimal_text, float_to_decimal, parse_text, rescale, Rounding};
use super::initial::{initial_value, Initial};
use super::regex_dialect::Pattern;
use super::rulepack::{DateOrder, DatePart, Detect, Parse, Rule, Rulepack};
use super::text::{date_text, is_whitespace_only, text_of, trim, NoText, Side};
use crucible_core::canonical::{nfc, RawValue, Value, NAIVE_OFFSET};
use crucible_core::taxonomy::ReasonCode;
use crucible_core::timefmt::{civil_from_days, days_from_civil};
use crucible_core::tz::{OnFold as TzFold, OnGap as TzGap};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A defect an operation records; it never carries a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Defect {
    /// Why the operation could not produce a value.
    pub reason: ReasonCode,
}

/// What one operation produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The output values; one per destination field, or one per element for
    /// `explode`.
    pub values: Vec<Value>,
    /// The defects recorded, with the reason code of docs/03 §5.
    pub defects: Vec<Defect>,
}

impl Outcome {
    fn one(value: Value) -> Outcome {
        Outcome {
            values: vec![value],
            defects: Vec::new(),
        }
    }

    fn many(values: Vec<Value>) -> Outcome {
        Outcome {
            values,
            defects: Vec::new(),
        }
    }

    fn error(reason: ReasonCode) -> Outcome {
        Outcome {
            values: vec![Value::Error],
            defects: vec![Defect { reason }],
        }
    }

    fn errors(count: usize, reason: ReasonCode) -> Outcome {
        Outcome {
            values: vec![Value::Error; count],
            defects: vec![Defect { reason }],
        }
    }
}

// ---------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------

/// The target type of `cast` (docs/21 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CastTo {
    /// Text.
    Text,
    /// Integer.
    Int,
    /// Exact decimal.
    Decimal,
    /// Boolean.
    Bool,
    /// Instant.
    Instant,
    /// The calendar date of an INSTANT (IMPLEMENTATION_NOTES.md D-98).
    Date,
    /// The time of day of an INSTANT, as `HH:mm` text (D-98).
    Time,
}

/// The precision of an instant (docs/21 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeUnit {
    /// Seconds.
    S,
    /// Milliseconds.
    Ms,
    /// Microseconds.
    Us,
    /// Nanoseconds.
    Ns,
}

impl TimeUnit {
    fn nanos(self) -> u32 {
        match self {
            TimeUnit::S => 1_000_000_000,
            TimeUnit::Ms => 1_000_000,
            TimeUnit::Us => 1_000,
            TimeUnit::Ns => 1,
        }
    }
}

/// `hyphens` of `cast` (docs/21 §3, H-226).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hyphens {
    /// Keep the Unicode hyphens.
    Keep,
    /// Replace them with U+002D.
    ToHyphenMinus,
}

/// `seconds` of `cast` to `time` (docs/21 §3, H-257).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seconds {
    /// Non-zero seconds or a fraction are an error; the default.
    Error,
    /// They are dropped; declared as lossy.
    Truncate,
}

/// `partial` of `parse_date` (docs/21 §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Partial {
    /// A value with an unknown token is an error.
    Error,
    /// The output is the partial-date text.
    Un,
}

/// `on_gap` of `parse_timestamp` (docs/21 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnGap {
    /// A non-existent local time is an error.
    Error,
    /// It is shifted forward.
    ShiftForward,
}

/// `on_fold` of `parse_timestamp` (docs/21 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnFold {
    /// An ambiguous local time is an error.
    Error,
    /// The earlier of the two instants.
    Earlier,
    /// The later of the two instants.
    Later,
}

/// `to` of `normalize_case` (docs/21 §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseTo {
    /// Upper case.
    Upper,
    /// Lower case.
    Lower,
}

/// `mode` of `normalize_case` (docs/21 §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseMode {
    /// `A–Z` ↔ `a–z` only.
    Ascii,
    /// Unicode simple case mapping.
    UnicodeSimple,
}

/// `on_missing` of `map_enum` (docs/21 §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnMissing {
    /// The value is not in the table: an error.
    Error,
    /// It becomes `NULL`.
    Null,
    /// It passes through unchanged.
    Passthrough,
}

/// What the destination of a `map_enum` is (docs/21 §7: the reason code of a
/// missing value depends on it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnumTarget {
    /// A picklist of an object contract.
    Picklist,
    /// An EDC codelist or unit codelist.
    Codelist,
}

/// `to` of `null_map` (docs/21 §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NullTo {
    /// The sentinel becomes `NULL`.
    Null,
    /// It becomes the intermediate `SENTINEL`.
    Sentinel,
}

/// `empty_as` of `null_map` (docs/21 §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmptyAs {
    /// `EMPTY` is kept.
    Keep,
    /// `EMPTY` becomes `NULL`.
    Null,
}

/// `space_as` of `null_map` (docs/21 §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceAs {
    /// `WHITESPACE` is kept.
    Keep,
    /// It becomes `EMPTY`.
    Empty,
    /// It becomes `NULL`.
    Null,
}

/// `on_no_match` of `regex_extract` (docs/21 §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnNoMatch {
    /// No match is an error.
    Error,
    /// No match becomes `NULL`.
    Null,
}

/// `on_fewer` of `split` (docs/21 §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnFewer {
    /// Fewer parts than declared is an error.
    Error,
    /// The missing parts are `NULL`.
    PadNull,
}

/// `on_more` of `split` (docs/21 §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnMore {
    /// More parts than declared is an error.
    Error,
    /// The rest, with its separators, stays in the last part.
    JoinLast,
}

/// `null_policy` of `concat` (docs/21 §11): mandatory, no default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NullPolicy {
    /// A `NULL`/`SENTINEL` input is omitted with its separator.
    Skip,
    /// It counts as an empty string.
    Empty,
    /// Any `NULL`/`SENTINEL` makes the output `NULL`.
    Propagate,
}

/// `null_policy` of `to_json` (docs/21 §13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JsonNull {
    /// The key is omitted.
    Omit,
    /// The key is written as `null`.
    Null,
}

/// A type `coalesce` skips (docs/21 §14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipKind {
    /// `NULL`.
    Null,
    /// `SENTINEL`.
    Sentinel,
    /// `EMPTY`.
    Empty,
    /// `WHITESPACE`.
    Space,
}

/// `match` of `resolve_ref` (docs/21 §16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefMatch {
    /// The parent's natural key in B.
    InB,
    /// A unique field of the parent in V.
    InV,
    /// B first, then V.
    BThenV,
}

/// `on_empty` of `explode` (docs/21 §17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnEmpty {
    /// One row with the field `NULL`.
    OneNullRow,
    /// No row; the row of A gets the disposition `exploded_empty`.
    NoRows,
}

/// The group separator of `cast`: `none` or one character (docs/21 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupSep {
    /// No grouping is allowed.
    None,
    /// The separator character.
    Char(char),
}

impl Serialize for GroupSep {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            GroupSep::None => serializer.serialize_str("none"),
            GroupSep::Char(ch) => serializer.serialize_str(&ch.to_string()),
        }
    }
}

impl<'de> Deserialize<'de> for GroupSep {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<GroupSep, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == "none" {
            return Ok(GroupSep::None);
        }
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => Ok(GroupSep::Char(ch)),
            _ => Err(serde::de::Error::custom(
                "group_sep is `none` or exactly one character",
            )),
        }
    }
}

/// The `analyte` of `normalize_unit` (docs/21 §12): a fixed name or a third
/// input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Analyte {
    /// A fixed analyte name.
    Fixed(String),
    /// The third input gives the analyte.
    Column,
}

/// A pattern of the dialect, compiled once and serialized as its text.
#[derive(Debug, Clone)]
pub struct CompiledPattern(pub Pattern);

impl PartialEq for CompiledPattern {
    fn eq(&self, other: &CompiledPattern) -> bool {
        self.0.source == other.0.source && self.0.whole_value == other.0.whole_value
    }
}

impl Serialize for CompiledPattern {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.source)
    }
}

impl<'de> Deserialize<'de> for CompiledPattern {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<CompiledPattern, D::Error> {
        let text = String::deserialize(deserializer)?;
        Pattern::compile(&text)
            .map(CompiledPattern)
            .map_err(serde::de::Error::custom)
    }
}

/// The constant of operation 15: an INTERP value with an explicit type
/// (docs/21 §15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConstValue {
    /// Text.
    Text {
        /// The text.
        v: String,
    },
    /// Integer.
    Integer {
        /// The value.
        v: i64,
    },
    /// Decimal. The unscaled value travels as **text**: an exact decimal of up
    /// to 38 digits must survive every JSON path, including a UI that parses
    /// numbers as binary64 (IMPLEMENTATION_NOTES.md D-72).
    Decimal {
        /// Scale.
        scale: u8,
        /// Unscaled value, as a decimal integer in text.
        #[serde(with = "i128_text")]
        v: i128,
    },
    /// Boolean.
    Boolean {
        /// The value.
        v: bool,
    },
    /// Date, as days since 1970-01-01.
    Date {
        /// Days.
        v: i32,
    },
}

/// An `i128` that travels as text.
mod i128_text {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(value: &i128, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<i128, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse::<i128>().map_err(serde::de::Error::custom)
    }
}

impl ConstValue {
    fn to_value(&self) -> Value {
        match self {
            ConstValue::Text { v } => {
                if v.is_empty() {
                    Value::Empty
                } else if is_whitespace_only(v) {
                    Value::Whitespace(v.clone())
                } else {
                    Value::Text(nfc(v))
                }
            }
            ConstValue::Integer { v } => Value::Integer(*v),
            ConstValue::Decimal { scale, v } => Value::Decimal {
                scale: *scale,
                value: *v,
            },
            ConstValue::Boolean { v } => Value::Boolean(*v),
            ConstValue::Date { v } => Value::Date(*v),
        }
    }
}

/// One operation with its parameters (docs/04 §2.11, docs/21 §1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// 1. `identity`.
    Identity,
    /// 2. `trim`.
    Trim {
        /// Which edge; `both` by default (docs/21 §2).
        #[serde(default = "both_edges")]
        side: Side,
    },
    /// 3. `cast`.
    Cast {
        /// Target type.
        to: CastTo,
        /// Scale, mandatory for `decimal`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<u8>,
        /// Precision, mandatory for `instant`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time_unit: Option<TimeUnit>,
        /// Rounding, mandatory when precision can be lost.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rounding: Option<Rounding>,
        /// Decimal separator, mandatory for text → number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decimal_sep: Option<char>,
        /// Group separator, mandatory for text → number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group_sep: Option<GroupSep>,
        /// The texts that are `true`, mandatory for text → bool.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        true_values: Option<Vec<String>>,
        /// The texts that are `false`, mandatory for text → bool.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        false_values: Option<Vec<String>>,
        /// Hyphen handling, only with `to = text`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hyphens: Option<Hyphens>,
        /// Move the instant to offset 0 (docs/21 §3: the field's
        /// `tz_semantics = UTC`). IMPLEMENTATION_NOTES.md Q-53.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        utc: Option<bool>,
        /// The wire format of `to = time`: `HH:mm`, mandatory for it (H-257).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
        /// What non-zero seconds do in `to = time` (H-257).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seconds: Option<Seconds>,
    },
    /// 4. `parse_date`.
    ParseDate {
        /// Ordered rule ids, or `excel_serial_1900`, `excel_serial_1904`,
        /// `sas_date_1960`.
        rules: Vec<String>,
        /// Pivot for two-digit years.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        century_pivot: Option<u8>,
        /// Dates with unknown parts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        partial: Option<Partial>,
    },
    /// 5. `parse_timestamp`.
    ParseTimestamp {
        /// Ordered rule ids, or `sas_datetime_1960`, `iso8601`.
        rules: Vec<String>,
        /// Zone for values without an offset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zone: Option<String>,
        /// A non-existent local time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_gap: Option<OnGap>,
        /// An ambiguous local time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_fold: Option<OnFold>,
    },
    /// 6. `normalize_case`.
    NormalizeCase {
        /// Upper or lower.
        to: CaseTo,
        /// ASCII or Unicode simple; `ascii` by default (docs/21 §6).
        #[serde(default = "ascii_case")]
        mode: CaseMode,
    },
    /// 7. `map_enum`.
    MapEnum {
        /// The table in `enums.toml` or in the mapping template.
        table: String,
        /// What a value outside the table becomes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_missing: Option<OnMissing>,
        /// What the destination is, for the reason code of a missing value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<EnumTarget>,
    },
    /// 8. `null_map`.
    NullMap {
        /// The sentinel list: `global` or `"<object>.<column>"`.
        sentinels: String,
        /// What a sentinel becomes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<NullTo>,
        /// What `EMPTY` becomes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_as: Option<EmptyAs>,
        /// What `WHITESPACE` becomes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space_as: Option<SpaceAs>,
    },
    /// 9. `regex_extract`.
    RegexExtract {
        /// The pattern of the dialect.
        pattern: CompiledPattern,
        /// Index of the capture group, ≥ 1.
        group: u32,
        /// What a value that does not match becomes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_no_match: Option<OnNoMatch>,
    },
    /// 10. `split`.
    Split {
        /// Literal separator, not a regex.
        separator: String,
        /// Exact number of destination fields.
        parts: u32,
        /// Fewer parts than declared.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_fewer: Option<OnFewer>,
        /// More parts than declared.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_more: Option<OnMore>,
    },
    /// 11. `concat`.
    Concat {
        /// Literal separator, may be empty.
        separator: String,
        /// What a `NULL`/`SENTINEL` input does; mandatory.
        null_policy: NullPolicy,
    },
    /// 12. `normalize_unit`.
    NormalizeUnit {
        /// The table in `units.toml`.
        units: String,
        /// The analyte.
        analyte: Analyte,
        /// Scale of the result.
        scale: u8,
        /// Rounding of the result.
        rounding: Rounding,
        /// The unit the conversion applies from, as the source writes it
        /// (`"lb"`), when the operation names it instead of a `units.toml`
        /// entry (IMPLEMENTATION_NOTES.md D-207).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// The canonical unit the conversion produces (`"kg"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        /// The exact factor of the conversion, when the operation carries it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        factor: Option<String>,
        /// The **only** unit that is converted: a row whose unit is another is
        /// written unchanged (`when_unit = "LB"`, D-207).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when_unit: Option<String>,
    },
    /// 13. `to_json`.
    ToJson {
        /// Key name for each input (ASCII).
        keys: Vec<String>,
        /// What a `NULL` key does.
        null_policy: JsonNull,
    },
    /// 14. `coalesce`.
    Coalesce {
        /// The types that are skipped.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skip: Option<BTreeSet<SkipKind>>,
    },
    /// 15. `constant`.
    Constant {
        /// The value, with its type.
        value: ConstValue,
    },
    /// 16. `resolve_ref`.
    ResolveRef {
        /// Destination object of the parent.
        parent_object: String,
        /// Where the parent is looked up.
        #[serde(rename = "match")]
        match_kind: RefMatch,
        /// The field of V used for the lookup.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_field: Option<String>,
        /// Prior operations on the FK.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        key_ops: Vec<Op>,
        /// Is the destination field required? (docs/21 §16)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        required: Option<bool>,
    },
    /// 17. `explode`.
    Explode {
        /// Literal separator.
        separator: String,
        /// What a `NULL`/`EMPTY` input produces.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_empty: Option<OnEmpty>,
        /// Remove duplicates, keeping the first occurrence.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dedupe: Option<bool>,
    },
}

/// The default edge of `trim` (docs/21 §2).
fn both_edges() -> Side {
    Side::Both
}

/// The default mode of `normalize_case` (docs/21 §6).
fn ascii_case() -> CaseMode {
    CaseMode::Ascii
}

impl Op {
    /// The name of the operation, as docs/04 §2.11 writes it.
    pub fn name(&self) -> &'static str {
        match self {
            Op::Identity => "identity",
            Op::Trim { .. } => "trim",
            Op::Cast { .. } => "cast",
            Op::ParseDate { .. } => "parse_date",
            Op::ParseTimestamp { .. } => "parse_timestamp",
            Op::NormalizeCase { .. } => "normalize_case",
            Op::MapEnum { .. } => "map_enum",
            Op::NullMap { .. } => "null_map",
            Op::RegexExtract { .. } => "regex_extract",
            Op::Split { .. } => "split",
            Op::Concat { .. } => "concat",
            Op::NormalizeUnit { .. } => "normalize_unit",
            Op::ToJson { .. } => "to_json",
            Op::Coalesce { .. } => "coalesce",
            Op::Constant { .. } => "constant",
            Op::ResolveRef { .. } => "resolve_ref",
            Op::Explode { .. } => "explode",
        }
    }

    /// The number of inputs the operation takes: `(minimum, maximum)`.
    pub fn arity(&self) -> (usize, usize) {
        match self {
            Op::Constant { .. } => (0, 0),
            Op::Concat { .. } | Op::ToJson { .. } | Op::Coalesce { .. } => (1, usize::MAX),
            Op::NormalizeUnit { analyte, .. } => match analyte {
                Analyte::Fixed(_) => (2, 2),
                Analyte::Column => (3, 3),
            },
            _ => (1, 1),
        }
    }

    /// The number of outputs, when it is fixed.
    pub fn outputs(&self) -> Option<usize> {
        match self {
            Op::Split { parts, .. } => Some(*parts as usize),
            Op::Explode { .. } => None,
            _ => Some(1),
        }
    }

    /// `true` when the operation may be the first one of a `RAW_FLOAT` column
    /// (docs/21 §0.2).
    pub fn accepts_float(&self) -> bool {
        match self {
            Op::Cast { to, .. } => matches!(to, CastTo::Decimal | CastTo::Int),
            // Only the serial rules read a `RAW_FLOAT` (docs/21 §0.2, H-257):
            // an Excel or SAS date, or a SAS date-time.
            Op::ParseDate { rules, .. } => {
                !rules.is_empty()
                    && rules.iter().all(|rule| {
                        matches!(
                            rule.as_str(),
                            "excel_serial_1900" | "excel_serial_1904" | "sas_date_1960"
                        )
                    })
            }
            Op::ParseTimestamp { rules, .. } => {
                !rules.is_empty() && rules.iter().all(|rule| rule == "sas_datetime_1960")
            }
            _ => false,
        }
    }

    /// Is the operation reversible, and what can it lose? (docs/04 §2.11)
    pub fn loss(&self) -> Loss {
        match self {
            Op::Identity => Loss::None,
            Op::Trim { .. } => Loss::Declared("edge whitespace (in shadow)"),
            Op::Cast { to, .. } => match to {
                CastTo::Text => Loss::None,
                CastTo::Date => Loss::Declared("the time of day of the instant (in shadow)"),
                CastTo::Time => {
                    Loss::Declared("the seconds and the fraction of the instant (in shadow)")
                }
                _ => Loss::Declared("precision if it reduces scale (declared)"),
            },
            Op::ParseDate { .. } | Op::ParseTimestamp { .. } => Loss::None,
            Op::NormalizeCase { .. } => Loss::Declared("original case"),
            Op::MapEnum { .. } => Loss::Declared("collapsed synonyms"),
            Op::NullMap { .. } => Loss::Declared("which sentinel it was (in shadow)"),
            Op::RegexExtract { .. } => Loss::Declared("what was not captured"),
            Op::Split { .. } => Loss::None,
            Op::Concat { .. } => Loss::None,
            Op::NormalizeUnit { .. } => {
                Loss::Declared("original unit (in shadow); declared rounding")
            }
            Op::ToJson { .. } => Loss::None,
            Op::Coalesce { .. } => Loss::Declared("which one supplied the value (in shadow)"),
            Op::Constant { .. } => Loss::None,
            Op::ResolveRef { .. } => Loss::None,
            Op::Explode { .. } => Loss::None,
        }
    }
}

/// What an operation can lose (docs/04 §2.11: "a lossy op without a
/// declaration does not compile").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    /// The operation is reversible: nothing is lost.
    None,
    /// The operation is lossy and the plan must declare it.
    Declared(&'static str),
}

// ---------------------------------------------------------------------------
// Context
// ---------------------------------------------------------------------------

/// The tables an operation may read, assembled by the plan.
#[derive(Debug, Clone, Default)]
pub struct Tables {
    /// `map_enum` tables: name → source value → destination value name.
    pub enums: BTreeMap<String, BTreeMap<String, String>>,
    /// The parents that exist in B: object → comparison forms of their keys.
    pub parents_in_b: BTreeMap<String, BTreeSet<String>>,
    /// The frozen lookup of GATE 2: `(object, field)` → comparison form →
    /// number of matches (docs/04 §2.7).
    pub v_lookup: BTreeMap<(String, String), BTreeMap<String, u64>>,
}

/// Everything an operation may read besides its inputs.
#[derive(Debug)]
pub struct Context<'a> {
    /// The rulepack of the run.
    pub rulepack: &'a Rulepack,
    /// The tables of the plan.
    pub tables: &'a Tables,
    /// The zone declared for the source (docs/04 §1.0.1).
    pub source_zone: &'a str,
    /// `site -> IANA zone` from the study's site table, for
    /// `parse_timestamp` with `zone = site` (H-258).
    pub site_zones: Option<&'a BTreeMap<String, String>>,
    /// The site of the row being transformed, when the caller knows it.
    pub row_site: Option<&'a str>,
}

// ---------------------------------------------------------------------------
// Application
// ---------------------------------------------------------------------------

/// Applies an operation to INTERP inputs.
pub fn apply(op: &Op, inputs: &[Value], ctx: &Context<'_>) -> Outcome {
    let (min, max) = op.arity();
    if inputs.len() < min || inputs.len() > max {
        return Outcome::error(ReasonCode::PlanInadequate);
    }
    match op {
        Op::Identity => Outcome::one(inputs[0].clone()),
        Op::Trim { side } => op_trim(inputs[0].clone(), *side),
        Op::Cast {
            to,
            scale,
            time_unit,
            rounding,
            decimal_sep,
            group_sep,
            true_values,
            false_values,
            hyphens,
            utc,
            format,
            seconds,
        } => op_cast(
            &inputs[0],
            *to,
            *scale,
            *time_unit,
            *rounding,
            *decimal_sep,
            *group_sep,
            true_values.as_deref(),
            false_values.as_deref(),
            *hyphens,
            *utc,
            format.as_deref(),
            *seconds,
        ),
        Op::ParseDate {
            rules,
            century_pivot,
            partial,
        } => op_parse_date(&inputs[0], rules, *century_pivot, *partial, ctx),
        Op::ParseTimestamp {
            rules,
            zone,
            on_gap,
            on_fold,
        } => op_parse_timestamp(
            &inputs[0],
            rules,
            zone.as_deref(),
            on_gap.map(gap_of).unwrap_or(TzGap::Error),
            on_fold.map(fold_of).unwrap_or(TzFold::Error),
            ctx,
        ),
        Op::NormalizeCase { to, mode } => op_normalize_case(&inputs[0], *to, *mode),
        Op::MapEnum {
            table,
            on_missing,
            target,
        } => op_map_enum(&inputs[0], table, *on_missing, *target, ctx),
        Op::NullMap {
            sentinels,
            to,
            empty_as,
            space_as,
        } => op_null_map(&inputs[0], sentinels, *to, *empty_as, *space_as, ctx),
        Op::RegexExtract {
            pattern,
            group,
            on_no_match,
        } => op_regex_extract(&inputs[0], pattern, *group, *on_no_match),
        Op::Split {
            separator,
            parts,
            on_fewer,
            on_more,
        } => op_split(&inputs[0], separator, *parts, *on_fewer, *on_more),
        Op::Concat {
            separator,
            null_policy,
        } => op_concat(inputs, separator, *null_policy),
        Op::NormalizeUnit {
            units,
            analyte,
            scale,
            rounding,
            from,
            to,
            factor,
            when_unit,
        } => op_normalize_unit(
            inputs,
            units,
            analyte,
            *scale,
            *rounding,
            from.as_deref(),
            to.as_deref(),
            factor.as_deref(),
            when_unit.as_deref(),
            ctx,
        ),
        Op::ToJson { keys, null_policy } => op_to_json(inputs, keys, *null_policy),
        Op::Coalesce { skip } => op_coalesce(inputs, skip.clone()),
        Op::Constant { value } => Outcome::one(value.to_value()),
        Op::ResolveRef {
            parent_object,
            match_kind,
            match_field,
            key_ops,
            required,
        } => op_resolve_ref(
            &inputs[0],
            parent_object,
            *match_kind,
            match_field.as_deref(),
            key_ops,
            *required,
            ctx,
        ),
        Op::Explode { .. } => {
            // `explode` produces rows, not fields: the batch level calls
            // [`explode_elements`].
            Outcome::error(ReasonCode::PlanInadequate)
        }
    }
}

/// Applies the **first** operation of a column to a RAW value (docs/21 §0.2).
pub fn apply_first(op: &Op, raw: &RawValue, ctx: &Context<'_>) -> Outcome {
    match initial_value(raw) {
        Initial::Value(value) => apply(op, &[value], ctx),
        Initial::Error(reason) => Outcome::error(reason),
        Initial::NeedsConversion => {
            if !op.accepts_float() {
                return Outcome::error(ReasonCode::TypeMismatch);
            }
            let RawValue::Float(x) = raw else {
                return Outcome::error(ReasonCode::TypeMismatch);
            };
            match op {
                Op::Cast {
                    to: CastTo::Decimal,
                    scale,
                    rounding,
                    ..
                } => {
                    // docs/21 §0.2: the first operation of a `RAW_FLOAT`
                    // column is a cast "with scale and rounding".
                    let (Some(scale), Some(rounding)) = (*scale, *rounding) else {
                        return Outcome::error(ReasonCode::PlanInadequate);
                    };
                    match float_to_decimal(*x, scale, rounding) {
                        Ok(decimal) => Outcome::one(Value::Decimal {
                            scale: decimal.scale,
                            value: decimal.value,
                        }),
                        Err(reason) => Outcome::error(reason),
                    }
                }
                Op::Cast {
                    to: CastTo::Int, ..
                } => {
                    // docs/21 §3 (H-257): the exact binary64 value must be
                    // integral; it is never truncated and no rounding is
                    // invented for it.
                    if !x.is_finite() {
                        return Outcome::error(ReasonCode::TypeMismatch);
                    }
                    if x.fract() != 0.0 {
                        return Outcome::error(ReasonCode::TypeMismatch);
                    }
                    if x.abs() >= 9_223_372_036_854_775_808.0 {
                        return Outcome::error(ReasonCode::OutOfRange);
                    }
                    Outcome::one(Value::Integer(*x as i64))
                }
                Op::ParseDate { .. } | Op::ParseTimestamp { .. } => {
                    // A serial: the exact value of the binary64, at nanosecond
                    // resolution, decides whether there is a fraction.
                    match float_to_decimal(*x, 9, Rounding::HalfEven) {
                        Ok(decimal) => apply(
                            op,
                            &[Value::Decimal {
                                scale: decimal.scale,
                                value: decimal.value,
                            }],
                            ctx,
                        ),
                        Err(reason) => Outcome::error(reason),
                    }
                }
                _ => Outcome::error(ReasonCode::TypeMismatch),
            }
        }
    }
}

/// The elements `explode` produces for one value (docs/21 §17). The caller
/// numbers them `0..n-1` in `__src_idx` and repeats the other fields.
pub fn explode_elements(op: &Op, input: &Value) -> (Vec<Value>, Option<ReasonCode>) {
    let Op::Explode {
        separator,
        on_empty,
        dedupe,
    } = op
    else {
        return (vec![Value::Error], Some(ReasonCode::PlanInadequate));
    };
    if separator.is_empty() {
        return (vec![Value::Error], Some(ReasonCode::PlanInadequate));
    }
    let policy = on_empty.unwrap_or(OnEmpty::OneNullRow);
    let elements = match input {
        Value::Null | Value::Empty => match policy {
            OnEmpty::OneNullRow => vec![Value::Null],
            OnEmpty::NoRows => Vec::new(),
        },
        Value::Sentinel => vec![Value::Sentinel],
        Value::Error => return (vec![Value::Error], None),
        Value::Text(text) | Value::Whitespace(text) => split_elements(text, separator),
        other => vec![other.clone()],
    };
    let mut out = elements;
    if dedupe.unwrap_or(false) {
        let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
        out.retain(|value| match value {
            Value::Text(text) => seen.insert(text.as_bytes().to_vec()),
            _ => true,
        });
    }
    (out, None)
}

fn split_elements(text: &str, separator: &str) -> Vec<Value> {
    text.split(separator)
        .map(|part| {
            if part.is_empty() {
                Value::Empty
            } else {
                Value::Text(part.to_string())
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 1-3: identity, trim, cast
// ---------------------------------------------------------------------------

fn op_trim(input: Value, side: Side) -> Outcome {
    match input {
        Value::Text(text) => {
            let trimmed = trim(&text, side).to_string();
            if trimmed.is_empty() {
                Outcome::one(Value::Empty)
            } else {
                Outcome::one(Value::Text(nfc(&trimmed)))
            }
        }
        Value::Whitespace(_) => Outcome::one(Value::Empty),
        other => Outcome::one(other),
    }
}

#[allow(clippy::too_many_arguments)]
fn op_cast(
    input: &Value,
    to: CastTo,
    scale: Option<u8>,
    time_unit: Option<TimeUnit>,
    rounding: Option<Rounding>,
    decimal_sep: Option<char>,
    group_sep: Option<GroupSep>,
    true_values: Option<&[String]>,
    false_values: Option<&[String]>,
    hyphens: Option<Hyphens>,
    utc: Option<bool>,
    format: Option<&str>,
    seconds: Option<Seconds>,
) -> Outcome {
    // The special values are propagated (docs/21 §0.1).
    match input {
        Value::Null | Value::Sentinel | Value::Error => return Outcome::one(input.clone()),
        Value::Empty => return Outcome::one(Value::Empty),
        _ => {}
    }
    let declared_rounding = rounding.is_some();
    let rounding = rounding.unwrap_or(Rounding::HalfEven);
    match to {
        CastTo::Text => {
            let text = match text_of(input) {
                Ok(text) => text,
                Err(NoText::NotConvertible) => return Outcome::error(ReasonCode::TypeMismatch),
                Err(_) => return Outcome::one(input.clone()),
            };
            let text = match hyphens {
                Some(Hyphens::ToHyphenMinus) => to_hyphen_minus(&text),
                _ => text,
            };
            let value = match input {
                Value::Whitespace(_) => Value::Whitespace(text),
                _ if text.is_empty() => Value::Empty,
                _ if is_whitespace_only(&text) => Value::Whitespace(text),
                _ => Value::Text(nfc(&text)),
            };
            Outcome::one(value)
        }
        CastTo::Int => match input {
            Value::Integer(v) => Outcome::one(Value::Integer(*v)),
            Value::Decimal { scale: s, value } => {
                if !exact_rescale(*value, *s, 0) && !declared_rounding {
                    // Precision would be lost and the plan declares no
                    // rounding: the engine never supplies one (docs/21 §3,
                    // H-257).
                    return Outcome::error(ReasonCode::OutOfRange);
                }
                let rescaled = match rescale(*value, *s, 0, rounding) {
                    Ok(value) => value,
                    Err(reason) => return Outcome::error(reason),
                };
                match i64::try_from(rescaled) {
                    Ok(v) => Outcome::one(Value::Integer(v)),
                    Err(_) => Outcome::error(ReasonCode::OutOfRange),
                }
            }
            Value::Boolean(v) => Outcome::one(Value::Integer(i64::from(*v))),
            Value::Text(text) => {
                let (Some(decimal_sep), Some(group_sep)) = (decimal_sep, group_sep) else {
                    return Outcome::error(ReasonCode::TypeMismatch);
                };
                let group = match group_sep {
                    GroupSep::None => None,
                    GroupSep::Char(ch) => Some(ch),
                };
                match parse_text(text, decimal_sep, group) {
                    Ok((s, value)) => {
                        if !exact_rescale(value, s, 0) && !declared_rounding {
                            // No declared rounding: the value is refused, never
                            // rounded silently (docs/21 §3, H-257).
                            return Outcome::error(ReasonCode::OutOfRange);
                        }
                        let rescaled = match rescale(value, s, 0, rounding) {
                            Ok(value) => value,
                            Err(reason) => return Outcome::error(reason),
                        };
                        match i64::try_from(rescaled) {
                            Ok(v) => Outcome::one(Value::Integer(v)),
                            Err(_) => Outcome::error(ReasonCode::OutOfRange),
                        }
                    }
                    Err(reason) => Outcome::error(reason),
                }
            }
            _ => Outcome::error(ReasonCode::TypeMismatch),
        },
        CastTo::Decimal => match input {
            Value::Decimal { scale: s, value } => match scale {
                None => Outcome::one(Value::Decimal {
                    scale: *s,
                    value: *value,
                }),
                Some(target) => {
                    if !exact_rescale(*value, *s, target) && !declared_rounding {
                        // No declared rounding: the value is refused, never
                        // rounded silently (docs/21 §3, H-257).
                        return Outcome::error(ReasonCode::OutOfRange);
                    }
                    match rescale(*value, *s, target, rounding) {
                        Ok(value) => Outcome::one(Value::Decimal {
                            scale: target,
                            value,
                        }),
                        Err(reason) => Outcome::error(reason),
                    }
                }
            },
            Value::Integer(v) => {
                let target = scale.unwrap_or(0);
                match rescale(i128::from(*v), 0, target, rounding) {
                    Ok(value) => Outcome::one(Value::Decimal {
                        scale: target,
                        value,
                    }),
                    Err(reason) => Outcome::error(reason),
                }
            }
            Value::Text(text) => {
                let (Some(decimal_sep), Some(group_sep)) = (decimal_sep, group_sep) else {
                    return Outcome::error(ReasonCode::TypeMismatch);
                };
                let group = match group_sep {
                    GroupSep::None => None,
                    GroupSep::Char(ch) => Some(ch),
                };
                match parse_text(text, decimal_sep, group) {
                    Ok((s, value)) => match scale {
                        None => Outcome::one(Value::Decimal { scale: s, value }),
                        Some(target) => {
                            if !exact_rescale(value, s, target) && !declared_rounding {
                                // B_poor BP-19: `37.25` into a scale-1 item is
                                // an error, never `37.3` (docs/21 §3, H-257).
                                return Outcome::error(ReasonCode::OutOfRange);
                            }
                            match rescale(value, s, target, rounding) {
                                Ok(value) => Outcome::one(Value::Decimal {
                                    scale: target,
                                    value,
                                }),
                                Err(reason) => Outcome::error(reason),
                            }
                        }
                    },
                    Err(reason) => Outcome::error(reason),
                }
            }
            _ => Outcome::error(ReasonCode::TypeMismatch),
        },
        CastTo::Bool => match input {
            Value::Boolean(v) => Outcome::one(Value::Boolean(*v)),
            Value::Integer(v) => match v {
                0 => Outcome::one(Value::Boolean(false)),
                1 => Outcome::one(Value::Boolean(true)),
                _ => Outcome::error(ReasonCode::TypeMismatch),
            },
            Value::Text(text) => {
                let (Some(trues), Some(falses)) = (true_values, false_values) else {
                    return Outcome::error(ReasonCode::TypeMismatch);
                };
                if trues.iter().any(|value| value == text) {
                    Outcome::one(Value::Boolean(true))
                } else if falses.iter().any(|value| value == text) {
                    Outcome::one(Value::Boolean(false))
                } else {
                    Outcome::error(ReasonCode::TypeMismatch)
                }
            }
            _ => Outcome::error(ReasonCode::TypeMismatch),
        },
        CastTo::Instant => {
            let Value::Instant {
                secs,
                nanos,
                offset_min,
            } = input
            else {
                return Outcome::error(ReasonCode::TypeMismatch);
            };
            let Some(unit) = time_unit else {
                return Outcome::error(ReasonCode::TypeMismatch);
            };
            let step = unit.nanos();
            let whole = nanos / step;
            let remainder = nanos % step;
            let mut rounded = whole;
            if remainder * 2 > step
                || (remainder * 2 == step && (rounding == Rounding::HalfUp || whole % 2 == 1))
            {
                rounded += 1;
            }
            let mut total_nanos = i128::from(*secs) * 1_000_000_000 + i128::from(rounded * step);
            // The carry can change the second, the day or the year.
            let mut new_secs = total_nanos.div_euclid(1_000_000_000) as i64;
            let mut new_nanos = total_nanos.rem_euclid(1_000_000_000) as u32;
            if new_nanos >= 1_000_000_000 {
                new_secs += 1;
                new_nanos -= 1_000_000_000;
                total_nanos = i128::from(new_secs) * 1_000_000_000;
                let _ = total_nanos;
            }
            let offset = if utc.unwrap_or(false) { 0 } else { *offset_min };
            // The instant is kept in its own offset; the seconds are UTC.
            let (year, _, _) = civil_from_days(new_secs.div_euclid(86_400));
            if !(1..=9999).contains(&year) {
                return Outcome::error(ReasonCode::OutOfRange);
            }
            Outcome::one(Value::Instant {
                secs: new_secs,
                nanos: new_nanos,
                offset_min: offset,
            })
        }
        CastTo::Date => {
            let Value::Instant {
                secs, offset_min, ..
            } = input
            else {
                return Outcome::error(ReasonCode::TypeMismatch);
            };
            let local = local_secs(*secs, *offset_min);
            let days = local.div_euclid(86_400);
            if days < days_from_civil(1, 1, 1) || days > days_from_civil(9999, 12, 31) {
                return Outcome::error(ReasonCode::OutOfRange);
            }
            match i32::try_from(days) {
                Ok(value) => Outcome::one(Value::Date(value)),
                Err(_) => Outcome::error(ReasonCode::OutOfRange),
            }
        }
        CastTo::Time => {
            // docs/21 §3 (H-257): `format` is mandatory for `to = time` and the
            // only wire form is `HH:mm`.
            if format != Some("HH:mm") {
                return Outcome::error(ReasonCode::PlanInadequate);
            }
            match input {
                Value::Instant {
                    secs,
                    nanos,
                    offset_min,
                } => {
                    let local = local_secs(*secs, *offset_min);
                    let second_of_day = local.rem_euclid(86_400);
                    let whole_seconds = second_of_day % 60;
                    if (whole_seconds != 0 || *nanos != 0) && seconds != Some(Seconds::Truncate) {
                        // Non-zero seconds or a fraction are an error unless
                        // `seconds = truncate` is declared (lossy).
                        return Outcome::error(ReasonCode::OutOfRange);
                    }
                    let hours = second_of_day / 3_600;
                    let minutes = (second_of_day % 3_600) / 60;
                    Outcome::one(Value::Text(format!("{hours:02}:{minutes:02}")))
                }
                // A text that already holds the wire form of a `Time` item
                // (docs/21 §2.3) is validated, not converted: `HH:mm`, 24-hour.
                Value::Text(text) => {
                    if is_hh_mm(text) {
                        Outcome::one(Value::Text(text.clone()))
                    } else {
                        Outcome::error(ReasonCode::TypeMismatch)
                    }
                }
                _ => Outcome::error(ReasonCode::TypeMismatch),
            }
        }
    }
}

/// `true` when the text is exactly `HH:mm` on a 24-hour clock.
fn is_hh_mm(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && (bytes[0] == b'0' || bytes[0] == b'1' || (bytes[0] == b'2' && bytes[1] <= b'3'))
        && bytes[3] <= b'5'
}

/// The wall-clock seconds of an INSTANT in its own offset; a zoneless instant
/// keeps the seconds as written (`NAIVE_OFFSET`, docs/02 §A.4).
fn local_secs(secs: i64, offset_min: i16) -> i64 {
    if offset_min == NAIVE_OFFSET {
        secs
    } else {
        secs + i64::from(offset_min) * 60
    }
}

/// Is the conversion of `value` from `from_scale` to `to_scale` exact?
fn exact_rescale(value: i128, from_scale: u8, to_scale: u8) -> bool {
    if to_scale >= from_scale {
        return true;
    }
    let divisor = 10i128.pow(u32::from(from_scale - to_scale));
    value % divisor == 0
}

/// The Unicode hyphens replaced by U+002D (docs/21 §3, H-226).
fn to_hyphen_minus(text: &str) -> String {
    const HYPHENS: [char; 10] = [
        '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}', '\u{2212}',
        '\u{FE58}', '\u{FE63}', '\u{FF0D}',
    ];
    text.chars()
        .map(|ch| if HYPHENS.contains(&ch) { '-' } else { ch })
        .collect()
}

// ---------------------------------------------------------------------------
// 4-5: parse_date, parse_timestamp
// ---------------------------------------------------------------------------

/// The month-name tables a rule may name (docs/13 §3).
///
/// A rule names its table by locale (`en-upper-3`, `en-lower-3`) or by the
/// month **format** token of the source (`MON` is a three-letter upper-case
/// month name, `Month` a capitalised full name). The test sets use both
/// spellings: the seeded rulepacks write `en-upper-3`, C_massive's hand-written
/// rule writes `month = "MON"`, and both must name the same table
/// (IMPLEMENTATION_NOTES.md D-208).
fn month_of(name: &str, table: &str) -> Option<u32> {
    const EN_UPPER_3: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    const EN_LOWER_3: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    const EN_UPPER_FULL: [&str; 12] = [
        "JANUARY",
        "FEBRUARY",
        "MARCH",
        "APRIL",
        "MAY",
        "JUNE",
        "JULY",
        "AUGUST",
        "SEPTEMBER",
        "OCTOBER",
        "NOVEMBER",
        "DECEMBER",
    ];
    const EN_TITLE_FULL: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let table: &[&str; 12] = match table {
        "en-upper-3" | "MON" => &EN_UPPER_3,
        "en-lower-3" | "mon" => &EN_LOWER_3,
        "MONTH" => &EN_UPPER_FULL,
        "Month" => &EN_TITLE_FULL,
        _ => return None,
    };
    table
        .iter()
        .position(|candidate| *candidate == name)
        .map(|index| index as u32 + 1)
}

/// A date parsed from a rule's captured parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ParsedDate {
    year: Option<i64>,
    month: Option<u32>,
    day: Option<u32>,
}

impl ParsedDate {
    fn is_complete(&self) -> bool {
        self.year.is_some() && self.month.is_some() && self.day.is_some()
    }

    /// The INTERP date, when every part is known.
    fn to_value(self) -> Option<Value> {
        if !self.is_complete() {
            return None;
        }
        let (year, month, day) = (self.year?, self.month?, self.day?);
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 {
            return None;
        }
        let days = days_from_civil(year, month, day);
        // The proleptic Gregorian calendar rejects 31/02 and 29/02/1900.
        let (check_year, check_month, check_day) = civil_from_days(days);
        if (check_year, check_month, check_day) != (year, month, day) {
            return None;
        }
        i32::try_from(days).ok().map(Value::Date)
    }

    /// The partial-date text of docs/21 section 4.1: unknown parts must be
    /// trailing. A **known** part that does not exist in the proleptic
    /// Gregorian calendar is not a partial date: `31/02` is an impossible date,
    /// so the operation returns `ERROR` and never writes it to a date item.
    fn to_partial_text(self) -> Option<String> {
        let year = self.year?;
        match (self.month, self.day) {
            (Some(month), Some(day)) => {
                if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 {
                    return None;
                }
                let days = days_from_civil(year, month, day);
                if civil_from_days(days) != (year, month, day) {
                    return None;
                }
                Some(format!("{year:04}-{month:02}-{day:02}"))
            }
            (Some(month), None) => {
                if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
                    return None;
                }
                Some(format!("{year:04}-{month:02}-UN"))
            }
            (None, None) => {
                if !(1..=9999).contains(&year) {
                    return None;
                }
                Some(format!("{year:04}-UN-UN"))
            }
            // An unknown month with a known day is an error.
            (None, Some(_)) => None,
        }
    }
}

fn op_parse_date(
    input: &Value,
    rules: &[String],
    century_pivot: Option<u8>,
    partial: Option<Partial>,
    ctx: &Context<'_>,
) -> Outcome {
    match input {
        Value::Null | Value::Empty | Value::Sentinel | Value::Error => {
            return Outcome::one(input.clone())
        }
        _ => {}
    }
    let partial = partial.unwrap_or(Partial::Error);

    // Every rule of the plan that applies produces a candidate; the first one
    // wins unless a conflicting rule gives another value (docs/21 §4, H-158).
    let mut candidates: Vec<(&str, DateCandidate)> = Vec::new();
    for id in rules {
        let candidate = match ctx.rulepack.rule(id) {
            Some(rule) => date_candidate_of_rule(rule, input, century_pivot),
            None => match id.as_str() {
                "excel_serial_1900" => serial_candidate(input, SerialKind::Excel1900),
                "excel_serial_1904" => serial_candidate(input, SerialKind::Excel1904),
                "sas_date_1960" => serial_candidate(
                    input,
                    SerialKind::Epoch {
                        epoch_days: days_from_civil(1960, 1, 1),
                    },
                ),
                _ => return Outcome::error(ReasonCode::PlanInadequate),
            },
        };
        match candidate {
            Ok(Some(candidate)) => candidates.push((id.as_str(), candidate)),
            Ok(None) => {}
            Err(reason) => return Outcome::error(reason),
        }
    }

    let Some((winner_id, winner)) = candidates.first() else {
        return Outcome::error(ReasonCode::TypeMismatch);
    };
    let winner_value = winner.value(partial);
    for (id, other) in candidates.iter().skip(1) {
        let other_value = other.value(partial);
        if rules_conflict(ctx, winner_id, id) && other_value != winner_value {
            return Outcome::error(ReasonCode::AmbiguousFormat);
        }
    }
    match winner_value {
        Ok(value) => Outcome::one(value),
        Err(reason) => Outcome::error(reason),
    }
}

/// Do two rules of the rulepack declare a conflict (docs/13 §3.1)?
fn rules_conflict(ctx: &Context<'_>, a: &str, b: &str) -> bool {
    ctx.rulepack
        .rule(a)
        .is_some_and(|rule| rule.conflicts_with.iter().any(|other| other == b))
        || ctx
            .rulepack
            .rule(b)
            .is_some_and(|rule| rule.conflicts_with.iter().any(|other| other == a))
}

/// Does the detect of a rule accept this value?
fn detect_applies(detect: &Detect, input: &Value) -> bool {
    match detect {
        Detect::Numeric => matches!(input, Value::Integer(_) | Value::Decimal { .. }),
        Detect::Regex(pattern) => text_of(input).is_ok_and(|text| pattern.is_match(&text)),
    }
}

/// What a rule of the rulepack produces for `parse_date`, when it applies.
fn date_candidate_of_rule(
    rule: &Rule,
    input: &Value,
    century_pivot: Option<u8>,
) -> Result<Option<DateCandidate>, ReasonCode> {
    match &rule.parse {
        Some(Parse::Date {
            order,
            month_names,
            unknown_tokens,
            unknown_parts,
        }) => {
            let Detect::Regex(pattern) = &rule.detect else {
                return Ok(None);
            };
            let text = text_of(input).map_err(|_| ReasonCode::TypeMismatch)?;
            let Some(captures) = pattern.full_match(&text) else {
                return Ok(None);
            };
            let parsed = parsed_date(
                &captures,
                *order,
                month_names.as_deref(),
                unknown_tokens,
                unknown_parts,
                century_pivot,
            )?;
            Ok(Some(DateCandidate::Calendar(parsed)))
        }
        Some(Parse::SasDate { epoch }) => {
            if !detect_applies(&rule.detect, input) {
                return Ok(None);
            }
            let epoch_days = epoch_days_of(epoch)?;
            let (days, fraction) = serial_of(input)?;
            Ok(Some(DateCandidate::Serial {
                kind: SerialKind::Epoch { epoch_days },
                days,
                fraction,
            }))
        }
        // A timestamp rule, or a rule without a parse, is not a date rule.
        Some(Parse::SasDatetime { .. }) | None => Err(ReasonCode::PlanInadequate),
    }
}

/// The date a rule's captured parts describe.
fn parsed_date(
    captures: &[Option<String>],
    order: DateOrder,
    month_names: Option<&str>,
    unknown_tokens: &[String],
    unknown_parts: &[DatePart],
    century_pivot: Option<u8>,
) -> Result<ParsedDate, ReasonCode> {
    if captures.len() < 3 {
        return Err(ReasonCode::PlanInadequate);
    }
    let mut parsed = ParsedDate {
        year: None,
        month: None,
        day: None,
    };
    // The three captured groups, in the order of the rule.
    let mapping: [DatePart; 3] = match order {
        DateOrder::Dmy => [DatePart::Day, DatePart::Month, DatePart::Year],
        DateOrder::Mdy => [DatePart::Month, DatePart::Day, DatePart::Year],
        DateOrder::Ymd => [DatePart::Year, DatePart::Month, DatePart::Day],
    };
    for (index, part) in mapping.iter().enumerate() {
        let Some(Some(text)) = captures.get(index) else {
            return Err(ReasonCode::PlanInadequate);
        };
        if unknown_tokens.contains(text) && unknown_parts.contains(part) {
            continue; // the part stays unknown
        }
        let number = match part {
            DatePart::Month if month_names.is_some() => {
                month_of(text, month_names.unwrap_or_default())
            }
            _ => text.parse::<u32>().ok(),
        };
        let Some(number) = number else {
            return Err(ReasonCode::TypeMismatch);
        };
        match part {
            DatePart::Day => parsed.day = Some(number),
            DatePart::Month => parsed.month = Some(number),
            DatePart::Year => {
                let year = if text.len() == 2 {
                    // docs/21 §4: `century_pivot` is mandatory for a rule
                    // that accepts two-digit years; it is never assumed.
                    let pivot = century_pivot.ok_or(ReasonCode::PlanInadequate)?;
                    let two = u8::try_from(number).map_err(|_| ReasonCode::OutOfRange)?;
                    if two >= pivot {
                        1900 + i64::from(two)
                    } else {
                        2000 + i64::from(two)
                    }
                } else {
                    i64::from(number)
                };
                parsed.year = Some(year);
            }
        }
    }
    Ok(parsed)
}

/// A built-in serial rule applies to a number only.
fn serial_candidate(input: &Value, kind: SerialKind) -> Result<Option<DateCandidate>, ReasonCode> {
    match input {
        Value::Integer(_) | Value::Decimal { .. } => {
            let (days, fraction) = serial_of(input)?;
            Ok(Some(DateCandidate::Serial {
                kind,
                days,
                fraction,
            }))
        }
        _ => Ok(None),
    }
}

/// The days of an `YYYY-MM-DD` epoch.
fn epoch_days_of(text: &str) -> Result<i64, ReasonCode> {
    let (year, month, day) = parse_iso_date(text).ok_or(ReasonCode::PlanInadequate)?;
    Ok(days_from_civil(year, month, day))
}

/// What one rule of `parse_date` produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DateCandidate {
    /// A calendar date from the captured parts.
    Calendar(ParsedDate),
    /// A serial number.
    Serial {
        /// How the serial is counted.
        kind: SerialKind,
        /// The integer part.
        days: i64,
        /// Whether the value has a fraction.
        fraction: bool,
    },
}

impl DateCandidate {
    /// The INTERP value of the candidate.
    fn value(&self, partial: Partial) -> Result<Value, ReasonCode> {
        match self {
            DateCandidate::Calendar(parsed) => match partial {
                Partial::Error => {
                    if !parsed.is_complete() {
                        return Err(ReasonCode::TypeMismatch);
                    }
                    parsed.to_value().ok_or(ReasonCode::OutOfRange)
                }
                Partial::Un => parsed
                    .to_partial_text()
                    .map(Value::Text)
                    .ok_or(ReasonCode::OutOfRange),
            },
            DateCandidate::Serial {
                kind,
                days,
                fraction,
            } => {
                if *fraction {
                    return Err(ReasonCode::TypeMismatch);
                }
                serial_value(*kind, *days)
            }
        }
    }
}

/// How a serial number is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SerialKind {
    /// Days since an epoch.
    Epoch {
        /// Days of the epoch since 1970-01-01.
        epoch_days: i64,
    },
    /// The Excel 1900 system: serial 60 does not exist.
    Excel1900,
    /// The Excel 1904 system.
    Excel1904,
}

/// The date a serial number denotes.
fn serial_value(kind: SerialKind, days: i64) -> Result<Value, ReasonCode> {
    let total = match kind {
        // A SAS date may go back before its epoch (docs/21 §4).
        SerialKind::Epoch { epoch_days } => epoch_days.checked_add(days),
        SerialKind::Excel1900 => {
            if days < 0 {
                return Err(ReasonCode::OutOfRange);
            }
            if days == 60 {
                // The non-existent 29-02-1900.
                return Err(ReasonCode::OutOfRange);
            }
            let base = days_from_civil(1899, 12, 31);
            if days > 60 {
                base.checked_add(days)
                    .and_then(|value| value.checked_sub(1))
            } else {
                base.checked_add(days)
            }
        }
        SerialKind::Excel1904 => {
            if days < 0 {
                return Err(ReasonCode::OutOfRange);
            }
            days_from_civil(1904, 1, 1).checked_add(days)
        }
    }
    .ok_or(ReasonCode::OutOfRange)?;
    let (year, _, _) = civil_from_days(total);
    if !(1..=9999).contains(&year) {
        return Err(ReasonCode::OutOfRange);
    }
    i32::try_from(total)
        .map(Value::Date)
        .map_err(|_| ReasonCode::OutOfRange)
}

/// The exact integer part of a serial and whether it has a fraction.
fn serial_of(input: &Value) -> Result<(i64, bool), ReasonCode> {
    match input {
        Value::Integer(v) => Ok((*v, false)),
        Value::Decimal { scale, value } => {
            if *scale == 0 {
                let whole = i64::try_from(*value).map_err(|_| ReasonCode::OutOfRange)?;
                return Ok((whole, false));
            }
            let divisor = 10i128.pow(u32::from(*scale));
            let whole = i64::try_from(*value / divisor).map_err(|_| ReasonCode::OutOfRange)?;
            Ok((whole, *value % divisor != 0))
        }
        _ => Err(ReasonCode::TypeMismatch),
    }
}

fn op_parse_timestamp(
    input: &Value,
    rules: &[String],
    zone: Option<&str>,
    on_gap: TzGap,
    on_fold: TzFold,
    ctx: &Context<'_>,
) -> Outcome {
    match input {
        Value::Null | Value::Empty | Value::Sentinel | Value::Error => {
            return Outcome::one(input.clone())
        }
        _ => {}
    }
    // Every rule of the plan that applies produces a candidate; the first one
    // wins unless a conflicting rule gives another instant (docs/21 §5).
    let mut candidates: Vec<(&str, InstantCandidate)> = Vec::new();
    for id in rules {
        let candidate = match ctx.rulepack.rule(id) {
            Some(rule) => instant_candidate_of_rule(rule, input, zone, on_gap, on_fold, ctx),
            None => match builtin_instant_candidate(id, zone, on_gap, on_fold, ctx) {
                Some(Ok(candidate)) => Ok(Some(candidate)),
                Some(Err(reason)) => Err(reason),
                None => return Outcome::error(ReasonCode::PlanInadequate),
            },
        };
        match candidate {
            Ok(Some(candidate)) => {
                if candidate.applies(input) {
                    candidates.push((id.as_str(), candidate));
                }
            }
            Ok(None) => {}
            Err(reason) => return Outcome::error(reason),
        }
    }

    let Some((winner_id, winner)) = candidates.first() else {
        return Outcome::error(ReasonCode::TypeMismatch);
    };
    let winner_value = winner.value(input);
    for (id, other) in candidates.iter().skip(1) {
        let other_value = other.value(input);
        if rules_conflict(ctx, winner_id, id) && other_value != winner_value {
            return Outcome::error(ReasonCode::AmbiguousFormat);
        }
    }
    match winner_value {
        Ok(value) => Outcome::one(value),
        Err(reason) => Outcome::error(reason),
    }
}

/// What one rule of `parse_timestamp` produced.
#[derive(Debug, Clone, PartialEq, Eq)]
enum InstantCandidate {
    /// A SAS datetime: `unit`s since the epoch, in `zone`.
    Sas {
        /// Seconds of the epoch since 1970-01-01T00:00:00 of the **local**
        /// clock of `zone`.
        epoch_secs: i64,
        /// The unit of the number.
        unit: TimeUnit,
        /// The resolved zone.
        zone: String,
        /// A local time that does not exist.
        on_gap: TzGap,
        /// A local time that happens twice.
        on_fold: TzFold,
    },
    /// The built-in ISO 8601 reader, in `zone`.
    Iso {
        /// The resolved zone.
        zone: String,
        /// A local time that does not exist.
        on_gap: TzGap,
        /// A local time that happens twice.
        on_fold: TzFold,
    },
}

impl InstantCandidate {
    /// Does the rule accept this kind of value?
    fn applies(&self, input: &Value) -> bool {
        match self {
            InstantCandidate::Sas { .. } => {
                matches!(input, Value::Integer(_) | Value::Decimal { .. })
            }
            InstantCandidate::Iso { .. } => {
                matches!(input, Value::Text(_) | Value::Whitespace(_))
            }
        }
    }

    /// The INTERP value of the candidate.
    fn value(&self, input: &Value) -> Result<Value, ReasonCode> {
        match self {
            InstantCandidate::Sas {
                epoch_secs,
                unit,
                zone,
                on_gap,
                on_fold,
            } => sas_instant(input, *epoch_secs, *unit, zone, *on_gap, *on_fold),
            InstantCandidate::Iso {
                zone,
                on_gap,
                on_fold,
            } => iso8601(input, zone, *on_gap, *on_fold),
        }
    }
}

/// The built-in timestamp rules, when the rulepack has no rule of that id.
fn builtin_instant_candidate(
    id: &str,
    zone: Option<&str>,
    on_gap: TzGap,
    on_fold: TzFold,
    ctx: &Context<'_>,
) -> Option<Result<InstantCandidate, ReasonCode>> {
    match id {
        "sas_datetime_1960" => Some(
            resolve_zone(zone.unwrap_or(ctx.source_zone), None, ctx).and_then(|zone| {
                epoch_secs_of("1960-01-01T00:00:00").map(|epoch_secs| InstantCandidate::Sas {
                    epoch_secs,
                    unit: TimeUnit::S,
                    zone,
                    on_gap,
                    on_fold,
                })
            }),
        ),
        "iso8601" => Some(
            resolve_zone(zone.unwrap_or(ctx.source_zone), None, ctx).map(|zone| {
                InstantCandidate::Iso {
                    zone,
                    on_gap,
                    on_fold,
                }
            }),
        ),
        _ => None,
    }
}

/// What a rule of the rulepack produces for `parse_timestamp`, when it
/// applies.
fn instant_candidate_of_rule(
    rule: &Rule,
    input: &Value,
    zone: Option<&str>,
    on_gap: TzGap,
    on_fold: TzFold,
    ctx: &Context<'_>,
) -> Result<Option<InstantCandidate>, ReasonCode> {
    let Some(Parse::SasDatetime {
        epoch,
        unit,
        zone: rule_zone,
    }) = &rule.parse
    else {
        return Err(ReasonCode::PlanInadequate);
    };
    if !detect_applies(&rule.detect, input) {
        return Ok(None);
    }
    let zone = resolve_zone(rule_zone, zone, ctx)?;
    Ok(Some(InstantCandidate::Sas {
        epoch_secs: epoch_secs_of(epoch)?,
        unit: time_unit_of(unit)?,
        zone,
        on_gap,
        on_fold,
    }))
}

/// The policy of the plan for a non-existent local time.
fn gap_of(value: OnGap) -> TzGap {
    match value {
        OnGap::Error => TzGap::Error,
        OnGap::ShiftForward => TzGap::ShiftForward,
    }
}

/// The policy of the plan for a local time that happens twice.
fn fold_of(value: OnFold) -> TzFold {
    match value {
        OnFold::Error => TzFold::Error,
        OnFold::Earlier => TzFold::Earlier,
        OnFold::Later => TzFold::Later,
    }
}

/// The zone of the row's site, from the study's site table (H-258).///
/// A row whose site is unknown, or whose site declares no zone, has no zone:
/// `ERROR` (`OUT_OF_RANGE`), never a silent fallback to the source zone.
fn site_zone_of(ctx: &Context<'_>) -> Result<String, ReasonCode> {
    let site = ctx.row_site.ok_or(ReasonCode::OutOfRange)?;
    ctx.site_zones
        .and_then(|zones| zones.get(site))
        .map(|zone| zone.trim().to_string())
        .filter(|zone| !zone.is_empty())
        .ok_or(ReasonCode::OutOfRange)
}

/// The zone a rule declares, resolved against the pinned database
/// (docs/21 §0.4.2, §5).
///
/// * `site` (H-258): the IANA zone of the row's site; a site without a zone
///   is `ERROR` (`OUT_OF_RANGE`).
/// * a zone of the plan or of the rule that the pinned table does not hold is
///   `PLAN_INADEQUATE`: the plan cannot be compiled against this engine.
/// * a site zone the pinned table does not hold is `OUT_OF_RANGE`: it comes
///   from the data, not from the plan.
fn resolve_zone(
    declared: &str,
    op_zone: Option<&str>,
    ctx: &Context<'_>,
) -> Result<String, ReasonCode> {
    let from_site = declared == "site";
    let effective = if from_site {
        site_zone_of(ctx)?
    } else {
        declared.to_string()
    };
    if let Some(op_zone) = op_zone {
        // The zone of the plan, resolved the same way: `site` in the plan is
        // the zone of the row's site too.
        let of_plan = if op_zone == "site" {
            site_zone_of(ctx)?
        } else {
            op_zone.to_string()
        };
        if of_plan != effective {
            // The plan and the rule declare two different zones.
            return Err(ReasonCode::PlanInadequate);
        }
    }
    if crucible_core::tz::is_known(&effective) {
        Ok(effective)
    } else if from_site {
        Err(ReasonCode::OutOfRange)
    } else {
        Err(ReasonCode::PlanInadequate)
    }
}

/// The seconds of an `YYYY-MM-DDTHH:MM:SS` epoch.
fn epoch_secs_of(text: &str) -> Result<i64, ReasonCode> {
    let (date_part, time_part) = text
        .split_once(['T', ' '])
        .ok_or(ReasonCode::PlanInadequate)?;
    let (year, month, day) = parse_iso_date(date_part).ok_or(ReasonCode::PlanInadequate)?;
    let mut parts = time_part.split(':');
    let hour: i64 = parts
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or(ReasonCode::PlanInadequate)?;
    let minute: i64 = parts
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or(ReasonCode::PlanInadequate)?;
    let second: i64 = parts
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or(ReasonCode::PlanInadequate)?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return Err(ReasonCode::PlanInadequate);
    }
    Ok(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// The unit a SAS datetime rule declares.
fn time_unit_of(text: &str) -> Result<TimeUnit, ReasonCode> {
    match text {
        "seconds" | "s" => Ok(TimeUnit::S),
        "milliseconds" | "ms" => Ok(TimeUnit::Ms),
        "microseconds" | "us" => Ok(TimeUnit::Us),
        "nanoseconds" | "ns" => Ok(TimeUnit::Ns),
        _ => Err(ReasonCode::PlanInadequate),
    }
}

/// A SAS datetime: `unit`s since the epoch, in `zone`; the fraction is kept to
/// nanoseconds by the exact algorithm of docs/21 §0.5.1.
fn sas_instant(
    input: &Value,
    epoch_secs: i64,
    unit: TimeUnit,
    zone: &str,
    on_gap: TzGap,
    on_fold: TzFold,
) -> Result<Value, ReasonCode> {
    let (unscaled, scale) = match input {
        Value::Integer(v) => (i128::from(*v), 0u32),
        Value::Decimal { scale, value } => (*value, u32::from(*scale)),
        _ => return Err(ReasonCode::TypeMismatch),
    };
    let unit_nanos = i128::from(unit.nanos());
    let divisor = 10i128.pow(scale);
    let total = unscaled
        .checked_mul(unit_nanos)
        .ok_or(ReasonCode::OutOfRange)?;
    if total % divisor != 0 {
        // Sub-nanosecond precision has no declared rounding: it is refused
        // (IMPLEMENTATION_NOTES.md D-71).
        return Err(ReasonCode::OutOfRange);
    }
    let total = total / divisor;
    let seconds = total.div_euclid(1_000_000_000);
    let nanos = total.rem_euclid(1_000_000_000) as u32;
    let local = i64::try_from(seconds)
        .ok()
        .and_then(|seconds| epoch_secs.checked_add(seconds))
        .ok_or(ReasonCode::OutOfRange)?;
    // The number counts seconds of the **local** clock of the zone
    // (docs/21 §5: "interpreted in `zone`"); the instant follows from the
    // pinned database.
    let (secs, offset_min) = local_to_instant(zone, local, on_gap, on_fold)?;
    let (year, _, _) = civil_from_days(secs.div_euclid(86_400));
    if !(1..=9999).contains(&year) {
        return Err(ReasonCode::OutOfRange);
    }
    Ok(Value::Instant {
        secs,
        nanos,
        offset_min,
    })
}

/// The instant and the offset of a local wall-clock time in a zone of the
/// pinned database.
fn local_to_instant(
    zone: &str,
    local: i64,
    on_gap: TzGap,
    on_fold: TzFold,
) -> Result<(i64, i16), ReasonCode> {
    use crucible_core::tz::{self, ZoneError};
    match tz::resolve_local(zone, local, on_gap, on_fold) {
        Ok((secs, offset)) => Ok((secs, offset)),
        Err(ZoneError::Unknown) => Err(ReasonCode::PlanInadequate),
        // A local time before the first year the pinned rule covers cannot be
        // placed in the database: it is out of range, not a plan defect.
        Err(ZoneError::BeforeRules) => Err(ReasonCode::OutOfRange),
        // A time the zone does not have, or has twice, is a pattern
        // (docs/21 §5).
        Err(ZoneError::Gap) | Err(ZoneError::Fold) => Err(ReasonCode::AmbiguousFormat),
    }
}

/// The built-in `iso8601` rule: `YYYY-MM-DD[T ]HH:MM:SS[.f…][Z|±HH:MM]`.
fn iso8601(input: &Value, zone: &str, on_gap: TzGap, on_fold: TzFold) -> Result<Value, ReasonCode> {
    let text = text_of(input).map_err(|_| ReasonCode::TypeMismatch)?;
    let (date_part, rest) = text
        .split_once(['T', ' '])
        .ok_or(ReasonCode::TypeMismatch)?;
    let date = parse_iso_date(date_part).ok_or(ReasonCode::TypeMismatch)?;
    // The offset, when there is one.
    let (time_part, offset_min) = if let Some(stripped) = rest.strip_suffix('Z') {
        (stripped, Some(0i16))
    } else if let Some(position) = rest.rfind(['+', '-']) {
        let (time, offset) = rest.split_at(position);
        match parse_offset(offset) {
            Some(offset) => (time, Some(offset)),
            None => return Err(ReasonCode::TypeMismatch),
        }
    } else {
        (rest, None)
    };
    let (hour, minute, second, nanos) =
        parse_iso_time(time_part).ok_or(ReasonCode::TypeMismatch)?;
    if second == 60 {
        // A leap second is an error (docs/21 §5).
        return Err(ReasonCode::OutOfRange);
    }
    let days = days_from_civil(date.0, date.1, date.2);
    let local = days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
    let (secs, offset_min) = match offset_min {
        // An explicit offset is kept as it is written (docs/21 §5).
        Some(offset) => (local - i64::from(offset) * 60, offset),
        None => local_to_instant(zone, local, on_gap, on_fold)?,
    };
    let (year, _, _) = civil_from_days(secs.div_euclid(86_400));
    if !(1..=9999).contains(&year) {
        return Err(ReasonCode::OutOfRange);
    }
    Ok(Value::Instant {
        secs,
        nanos,
        offset_min,
    })
}

fn parse_iso_date(text: &str) -> Option<(i64, u32, u32)> {
    let mut parts = text.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return None;
    }
    Some((year, month, day))
}

fn parse_iso_time(text: &str) -> Option<(u32, u32, u32, u32)> {
    let (clock, fraction) = match text.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (text, None),
    };
    let mut parts = clock.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    let second: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let nanos = match fraction {
        None => 0,
        Some(digits) => {
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // An instant holds nanoseconds: a finer fraction is refused, never
            // cut (a run of zeros says nothing and is not finer).
            if digits.bytes().skip(9).any(|b| b != b'0') {
                return None;
            }
            let mut value: u64 = 0;
            for index in 0..9 {
                let digit = digits
                    .as_bytes()
                    .get(index)
                    .map(|b| u64::from(b - b'0'))
                    .unwrap_or(0);
                value = value * 10 + digit;
            }
            value as u32
        }
    };
    Some((hour, minute, second, nanos))
}

fn parse_offset(text: &str) -> Option<i16> {
    let (sign, rest) = match text.strip_prefix('+') {
        Some(rest) => (1i16, rest),
        None => (-1i16, text.strip_prefix('-')?),
    };
    let (hours, minutes) = rest.split_once(':')?;
    let hours: i16 = hours.parse().ok()?;
    let minutes: i16 = minutes.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 60 + minutes))
}

// ---------------------------------------------------------------------------
// 6-9: normalize_case, map_enum, null_map, regex_extract
// ---------------------------------------------------------------------------

fn op_normalize_case(input: &Value, to: CaseTo, mode: CaseMode) -> Outcome {
    let text = match input {
        Value::Null | Value::Empty | Value::Sentinel | Value::Error => {
            return Outcome::one(input.clone())
        }
        Value::Text(text) | Value::Whitespace(text) => text.clone(),
        _ => return Outcome::error(ReasonCode::TypeMismatch),
    };
    let converted: String = match (mode, to) {
        (CaseMode::Ascii, CaseTo::Upper) => text
            .chars()
            .map(|ch| {
                if ch.is_ascii_lowercase() {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect(),
        (CaseMode::Ascii, CaseTo::Lower) => text
            .chars()
            .map(|ch| {
                if ch.is_ascii_uppercase() {
                    ch.to_ascii_lowercase()
                } else {
                    ch
                }
            })
            .collect(),
        (CaseMode::UnicodeSimple, CaseTo::Upper) => text
            .chars()
            .map(|ch| {
                let mut upper = ch.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(first), None) => first,
                    _ => ch,
                }
            })
            .collect(),
        (CaseMode::UnicodeSimple, CaseTo::Lower) => text
            .chars()
            .map(|ch| {
                let mut lower = ch.to_lowercase();
                match (lower.next(), lower.next()) {
                    (Some(first), None) => first,
                    _ => ch,
                }
            })
            .collect(),
    };
    let converted = nfc(&converted);
    let value = match input {
        Value::Whitespace(_) => Value::Whitespace(converted),
        _ if converted.is_empty() => Value::Empty,
        _ if is_whitespace_only(&converted) => Value::Whitespace(converted),
        _ => Value::Text(converted),
    };
    Outcome::one(value)
}

fn op_map_enum(
    input: &Value,
    table: &str,
    on_missing: Option<OnMissing>,
    target: Option<EnumTarget>,
    ctx: &Context<'_>,
) -> Outcome {
    match input {
        Value::Null | Value::Empty | Value::Sentinel | Value::Error => {
            return Outcome::one(input.clone())
        }
        _ => {}
    }
    let text = match text_of(input) {
        Ok(text) => nfc(&text),
        Err(_) => return Outcome::error(ReasonCode::TypeMismatch),
    };
    let found = ctx
        .tables
        .enums
        .get(table)
        .and_then(|entries| entries.get(&text))
        .or_else(|| {
            ctx.rulepack
                .enums
                .get(table)
                .and_then(|entries| entries.get(&text))
        });
    match found {
        Some(destination) => Outcome::one(Value::Text(nfc(destination))),
        None => match on_missing.unwrap_or(OnMissing::Error) {
            OnMissing::Null => Outcome::one(Value::Null),
            OnMissing::Passthrough => Outcome::one(Value::Text(text)),
            OnMissing::Error => Outcome::error(match target.unwrap_or(EnumTarget::Picklist) {
                EnumTarget::Picklist => ReasonCode::PicklistValueAbsent,
                EnumTarget::Codelist => ReasonCode::CodelistCodeUnknown,
            }),
        },
    }
}

fn op_null_map(
    input: &Value,
    sentinels: &str,
    to: Option<NullTo>,
    empty_as: Option<EmptyAs>,
    space_as: Option<SpaceAs>,
    ctx: &Context<'_>,
) -> Outcome {
    match input {
        Value::Null | Value::Sentinel | Value::Error => return Outcome::one(input.clone()),
        Value::Empty => {
            return Outcome::one(match empty_as.unwrap_or(EmptyAs::Keep) {
                EmptyAs::Keep => Value::Empty,
                EmptyAs::Null => Value::Null,
            })
        }
        Value::Whitespace(text) => {
            return Outcome::one(match space_as.unwrap_or(SpaceAs::Keep) {
                SpaceAs::Keep => Value::Whitespace(text.clone()),
                SpaceAs::Empty => Value::Empty,
                SpaceAs::Null => Value::Null,
            })
        }
        _ => {}
    }
    // The comparison form of docs/02 §A.9.
    let form = match input {
        Value::Text(text) => text.clone(),
        Value::Integer(v) => v.to_string(),
        Value::Decimal { scale, value } => decimal_text(*scale, *value),
        Value::Date(days) => date_text(*days),
        Value::Boolean(v) => {
            if *v {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        _ => return Outcome::error(ReasonCode::TypeMismatch),
    };
    let list = if sentinels == "global" {
        ctx.rulepack.sentinels.global.as_slice()
    } else {
        ctx.rulepack.sentinels.of(sentinels)
    };
    if list.contains(&form) {
        return Outcome::one(match to.unwrap_or(NullTo::Null) {
            NullTo::Null => Value::Null,
            NullTo::Sentinel => Value::Sentinel,
        });
    }
    Outcome::one(input.clone())
}

fn op_regex_extract(
    input: &Value,
    pattern: &CompiledPattern,
    group: u32,
    on_no_match: Option<OnNoMatch>,
) -> Outcome {
    match input {
        Value::Null | Value::Empty | Value::Sentinel | Value::Error => {
            return Outcome::one(input.clone())
        }
        _ => {}
    }
    if group == 0 {
        return Outcome::error(ReasonCode::PlanInadequate);
    }
    let text = match text_of(input) {
        Ok(text) => text,
        Err(_) => return Outcome::error(ReasonCode::TypeMismatch),
    };
    match pattern.0.full_match(&text) {
        None => match on_no_match.unwrap_or(OnNoMatch::Error) {
            OnNoMatch::Null => Outcome::one(Value::Null),
            OnNoMatch::Error => Outcome::error(ReasonCode::TypeMismatch),
        },
        Some(captures) => match captures.get(group as usize - 1) {
            Some(Some(value)) => Outcome::one(Value::Text(nfc(value))),
            // A group that did not participate is `EMPTY` (docs/21 §9).
            Some(None) => Outcome::one(Value::Empty),
            None => Outcome::error(ReasonCode::PlanInadequate),
        },
    }
}

// ---------------------------------------------------------------------------
// 10-14: split, concat, normalize_unit, to_json, coalesce
// ---------------------------------------------------------------------------

fn op_split(
    input: &Value,
    separator: &str,
    parts: u32,
    on_fewer: Option<OnFewer>,
    on_more: Option<OnMore>,
) -> Outcome {
    let count = parts as usize;
    if separator.is_empty() || count == 0 {
        return Outcome::error(ReasonCode::PlanInadequate);
    }
    match input {
        Value::Null => return Outcome::many(vec![Value::Null; count]),
        Value::Sentinel => return Outcome::many(vec![Value::Sentinel; count]),
        Value::Error => return Outcome::errors(count, ReasonCode::TypeMismatch),
        Value::Empty => {
            // One `EMPTY` part, and `on_fewer` applies.
            return match on_fewer.unwrap_or(OnFewer::Error) {
                OnFewer::Error => Outcome::errors(count, ReasonCode::TypeMismatch),
                OnFewer::PadNull => {
                    let mut values = vec![Value::Empty];
                    values.resize(count, Value::Null);
                    Outcome::many(values)
                }
            };
        }
        _ => {}
    }
    let text = match text_of(input) {
        Ok(text) => text,
        Err(_) => return Outcome::errors(count, ReasonCode::TypeMismatch),
    };
    let pieces: Vec<&str> = text.split(separator).collect();
    let mut values: Vec<Value> = Vec::with_capacity(count);
    if pieces.len() < count {
        match on_fewer.unwrap_or(OnFewer::Error) {
            OnFewer::Error => return Outcome::errors(count, ReasonCode::TypeMismatch),
            OnFewer::PadNull => {
                for piece in &pieces {
                    values.push(part_value(piece));
                }
                values.resize(count, Value::Null);
                return Outcome::many(values);
            }
        }
    }
    if pieces.len() > count {
        match on_more.unwrap_or(OnMore::Error) {
            OnMore::Error => return Outcome::errors(count, ReasonCode::TypeMismatch),
            OnMore::JoinLast => {
                for piece in &pieces[..count - 1] {
                    values.push(part_value(piece));
                }
                let rest = pieces[count - 1..].join(separator);
                values.push(part_value(&rest));
                return Outcome::many(values);
            }
        }
    }
    for piece in &pieces {
        values.push(part_value(piece));
    }
    Outcome::many(values)
}

fn part_value(piece: &str) -> Value {
    if piece.is_empty() {
        Value::Empty
    } else {
        Value::Text(piece.to_string())
    }
}

fn op_concat(inputs: &[Value], separator: &str, policy: NullPolicy) -> Outcome {
    if inputs.iter().any(|input| matches!(input, Value::Error)) {
        return Outcome::error(ReasonCode::TypeMismatch);
    }
    if policy == NullPolicy::Propagate
        && inputs
            .iter()
            .any(|input| matches!(input, Value::Null | Value::Sentinel))
    {
        return Outcome::one(Value::Null);
    }
    let mut pieces: Vec<String> = Vec::with_capacity(inputs.len());
    for input in inputs {
        match input {
            Value::Null | Value::Sentinel => match policy {
                NullPolicy::Skip | NullPolicy::Propagate => continue,
                NullPolicy::Empty => pieces.push(String::new()),
            },
            Value::Empty => pieces.push(String::new()),
            other => match text_of(other) {
                Ok(text) => pieces.push(text),
                Err(_) => return Outcome::error(ReasonCode::TypeMismatch),
            },
        }
    }
    if policy == NullPolicy::Skip && pieces.is_empty() {
        return Outcome::one(Value::Null);
    }
    let text = pieces.join(separator);
    Outcome::one(classify_text(text))
}

fn classify_text(text: String) -> Value {
    if text.is_empty() {
        Value::Empty
    } else if is_whitespace_only(&text) {
        Value::Whitespace(text)
    } else {
        Value::Text(nfc(&text))
    }
}

#[allow(clippy::too_many_arguments)]
fn op_normalize_unit(
    inputs: &[Value],
    units: &str,
    analyte: &Analyte,
    scale: u8,
    rounding: Rounding,
    from: Option<&str>,
    to: Option<&str>,
    factor: Option<&str>,
    when_unit: Option<&str>,
    ctx: &Context<'_>,
) -> Outcome {
    let _ = (units, to);
    let value = &inputs[0];
    let unit = &inputs[1];
    if matches!(value, Value::Null | Value::Sentinel | Value::Error) {
        return Outcome::one(value.clone());
    }
    let unit_text = match unit {
        Value::Text(text) => text.clone(),
        // A missing unit is an error and forms a pattern (docs/21 §12).
        Value::Null | Value::Empty | Value::Whitespace(_) => {
            return Outcome::error(ReasonCode::AmbiguousFormat)
        }
        Value::Sentinel | Value::Error => return Outcome::error(ReasonCode::TypeMismatch),
        other => match text_of(other) {
            Ok(text) => text,
            Err(_) => return Outcome::error(ReasonCode::TypeMismatch),
        },
    };
    // `when_unit` names the **only** unit that is converted: a row in another
    // unit is already canonical and is written unchanged (D-207).
    if let Some(only) = when_unit {
        if unit_text != only {
            return Outcome::one(value.clone());
        }
    }
    let analyte_name = match analyte {
        Analyte::Fixed(name) => name.clone(),
        Analyte::Column => match &inputs[2] {
            Value::Text(text) => text.clone(),
            _ => return Outcome::error(ReasonCode::AmbiguousFormat),
        },
    };
    let (value_scale, value_unscaled) = match value {
        Value::Integer(v) => (0u8, i128::from(*v)),
        Value::Decimal { scale, value } => (*scale, *value),
        _ => return Outcome::error(ReasonCode::TypeMismatch),
    };
    // The factor is an exact decimal text, never a float. It comes from the
    // operation when the template carries it (`factor`, D-207), else from the
    // `units.toml` entry of the unit or of `from`.
    let factor_text: String = match factor {
        Some(text) => text.to_string(),
        None => {
            let lookup = from.unwrap_or(&unit_text);
            match ctx.rulepack.unit(lookup, &analyte_name) {
                Some(entry) => entry.factor.clone(),
                None => return Outcome::error(ReasonCode::AmbiguousFormat),
            }
        }
    };
    let (factor_scale, factor_unscaled) = match parse_text(&factor_text, '.', None) {
        Ok(parts) => parts,
        Err(reason) => return Outcome::error(reason),
    };
    let product_scale = value_scale + factor_scale;
    let magnitude = match multiply_magnitudes(value_unscaled, factor_unscaled) {
        Some(product) => product,
        None => return Outcome::error(ReasonCode::LengthExceeded),
    };
    let _ = product_scale;
    // Rescale the exact product to the declared scale, rounding on the
    // magnitude, and refuse a result that does not fit in 38 digits.
    let negative = (value_unscaled < 0) != (factor_unscaled < 0);
    let out = match scale_product(magnitude, product_scale, scale, rounding) {
        Some(value) => value,
        None => return Outcome::error(ReasonCode::LengthExceeded),
    };
    let signed = if negative && out != 0 { -out } else { out };
    Outcome::one(Value::Decimal {
        scale,
        value: signed,
    })
}

/// The exact magnitude of a product of two unscaled values, as a `BigUint`.
fn multiply_magnitudes(left: i128, right: i128) -> Option<super::biguint::BigUint> {
    use super::biguint::BigUint;
    let a = BigUint::from_u128(left.unsigned_abs());
    let b = BigUint::from_u128(right.unsigned_abs());
    Some(a.mul(&b))
}

/// Divides the exact product by 10^(from - to), rounding on the magnitude, and
/// refuses a result of 38 digits or more.
fn scale_product(
    magnitude: super::biguint::BigUint,
    from_scale: u8,
    to_scale: u8,
    rounding: Rounding,
) -> Option<i128> {
    use super::biguint::BigUint;
    use std::cmp::Ordering;
    let limit = BigUint::pow10(38);
    let mut value = magnitude;
    if to_scale >= from_scale {
        value.shl_assign(0);
        for _ in 0..(to_scale - from_scale) {
            value.mul_small_assign(10);
        }
    } else {
        let divisor = BigUint::pow10(u32::from(from_scale - to_scale));
        let (quotient, remainder) = value.divmod(&divisor);
        let mut twice = remainder.clone();
        twice.shl_assign(1);
        let mut rounded = quotient;
        match twice.cmp(&divisor) {
            Ordering::Less => {}
            Ordering::Greater => rounded = rounded.add(&BigUint::one()),
            Ordering::Equal => {
                if rounding == Rounding::HalfUp || rounded.is_odd() {
                    rounded = rounded.add(&BigUint::one());
                }
            }
        }
        value = rounded;
    }
    if value >= limit {
        return None;
    }
    value.to_u128().map(|value| value as i128)
}

fn op_to_json(inputs: &[Value], keys: &[String], policy: JsonNull) -> Outcome {
    if keys.len() != inputs.len() {
        return Outcome::error(ReasonCode::PlanInadequate);
    }
    if inputs.iter().any(|input| matches!(input, Value::Error)) {
        return Outcome::error(ReasonCode::TypeMismatch);
    }
    // JCS: the keys are sorted by their UTF-8 bytes.
    let mut pairs: BTreeMap<&str, String> = BTreeMap::new();
    for (key, input) in keys.iter().zip(inputs.iter()) {
        if !key.is_ascii() || key.is_empty() {
            return Outcome::error(ReasonCode::PlanInadequate);
        }
        match input {
            Value::Null | Value::Sentinel => match policy {
                JsonNull::Omit => continue,
                JsonNull::Null => {
                    pairs.insert(key.as_str(), "null".to_string());
                }
            },
            Value::Empty => {
                pairs.insert(key.as_str(), "\"\"".to_string());
            }
            Value::Boolean(v) => {
                pairs.insert(
                    key.as_str(),
                    if *v { "true".into() } else { "false".into() },
                );
            }
            Value::Text(text) | Value::Whitespace(text) => {
                pairs.insert(key.as_str(), format!("\"{}\"", escape_json(text)));
            }
            Value::Integer(_) | Value::Decimal { .. } | Value::Date(_) | Value::Instant { .. } => {
                // Numbers as canonical strings, dates in ISO 8601.
                match text_of(input) {
                    Ok(text) => {
                        pairs.insert(key.as_str(), format!("\"{}\"", escape_json(&text)));
                    }
                    Err(_) => return Outcome::error(ReasonCode::TypeMismatch),
                }
            }
            Value::List(_) => match text_of(input) {
                Ok(text) => {
                    pairs.insert(key.as_str(), text);
                }
                Err(_) => return Outcome::error(ReasonCode::TypeMismatch),
            },
            Value::Binary(_) | Value::Reference { .. } | Value::Error => {
                return Outcome::error(ReasonCode::TypeMismatch)
            }
        }
    }
    let body: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("\"{}\":{}", escape_json(key), value))
        .collect();
    Outcome::one(classify_text(format!("{{{}}}", body.join(","))))
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out
}

fn op_coalesce(inputs: &[Value], skip: Option<BTreeSet<SkipKind>>) -> Outcome {
    let skip = skip.unwrap_or_else(|| [SkipKind::Null, SkipKind::Sentinel].into_iter().collect());
    for input in inputs {
        match input {
            // An error is never skipped to find a value (docs/21 §14).
            Value::Error => return Outcome::error(ReasonCode::TypeMismatch),
            Value::Null if skip.contains(&SkipKind::Null) => continue,
            Value::Sentinel if skip.contains(&SkipKind::Sentinel) => continue,
            Value::Empty if skip.contains(&SkipKind::Empty) => continue,
            Value::Whitespace(_) if skip.contains(&SkipKind::Space) => continue,
            other => return Outcome::one(other.clone()),
        }
    }
    Outcome::one(Value::Null)
}

// ---------------------------------------------------------------------------
// 16: resolve_ref
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn op_resolve_ref(
    input: &Value,
    parent_object: &str,
    match_kind: RefMatch,
    match_field: Option<&str>,
    key_ops: &[Op],
    required: Option<bool>,
    ctx: &Context<'_>,
) -> Outcome {
    match input {
        Value::Error => return Outcome::one(Value::Error),
        Value::Null => {
            return if required.unwrap_or(false) {
                Outcome::error(ReasonCode::RequiredMissing)
            } else {
                Outcome::one(Value::Null)
            }
        }
        Value::Sentinel => return Outcome::one(Value::Sentinel),
        _ => {}
    }
    // The prior operations on the FK make the forms equal (docs/21 §16).
    let mut key = input.clone();
    for op in key_ops {
        let outcome = apply(op, std::slice::from_ref(&key), ctx);
        if outcome.values.len() != 1 {
            return Outcome::error(ReasonCode::PlanInadequate);
        }
        key = outcome.values[0].clone();
        if matches!(key, Value::Error) {
            return Outcome::error(ReasonCode::TypeMismatch);
        }
    }
    let form = match comparison_form(&key) {
        Some(form) => form,
        None => return Outcome::error(ReasonCode::TypeMismatch),
    };
    let lookup_field = match_field.unwrap_or_default().to_string();
    let in_b = || {
        ctx.tables
            .parents_in_b
            .get(parent_object)
            .is_some_and(|keys| keys.contains(&form))
    };
    let in_v = || -> Option<u64> {
        let field = match_field?;
        ctx.tables
            .v_lookup
            .get(&(parent_object.to_string(), field.to_string()))
            .and_then(|entries| entries.get(&form))
            .copied()
    };
    let found = match match_kind {
        RefMatch::InB => in_b(),
        RefMatch::InV => match in_v() {
            Some(1) => true,
            Some(_) => return Outcome::error(ReasonCode::KeyConflict),
            None => false,
        },
        RefMatch::BThenV => {
            if in_b() {
                true
            } else {
                match in_v() {
                    Some(1) => true,
                    Some(_) => return Outcome::error(ReasonCode::KeyConflict),
                    None => false,
                }
            }
        }
    };
    if !found {
        return Outcome::error(ReasonCode::OrphanReference);
    }
    Outcome::one(Value::Reference {
        parent_object: parent_object.to_string(),
        lookup_field,
        key: Box::new(key),
    })
}

/// The comparison form of docs/02 §A.9.
fn comparison_form(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Integer(v) => Some(v.to_string()),
        Value::Decimal { scale, value } => Some(decimal_text(*scale, *value)),
        Value::Date(days) => Some(date_text(*days)),
        Value::Boolean(v) => Some(if *v { "true".into() } else { "false".into() }),
        Value::Empty => Some(String::new()),
        _ => None,
    }
}

/// The offset sentinel of a zoneless instant, for the callers that build one.
pub const NAIVE: i16 = NAIVE_OFFSET;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::rulepack::{Rule, RuleClass, Sentinels, UnitEntry};

    fn rulepack() -> Rulepack {
        Rulepack {
            name: "test".to_string(),
            version: 1,
            rules: vec![
                rule_rule_dd_mon(),
                rule_c_massive_dmon(),
                rule_date("date-dmy", DateOrder::Dmy, &["date-mdy"], false),
                rule_date("date-mdy", DateOrder::Mdy, &["date-dmy"], false),
                rule_date("date-dmy-un", DateOrder::Dmy, &[], true),
            ],
            sentinels: Sentinels {
                global: vec!["ND".to_string()],
                global_pending: Vec::new(),
                per_column: [("VS.WEIGHT".to_string(), vec!["-99".to_string()])]
                    .into_iter()
                    .collect(),
            },
            units: vec![
                UnitEntry {
                    canonical: "kg".to_string(),
                    from: "kg".to_string(),
                    analyte: "body_weight".to_string(),
                    factor: "1".to_string(),
                    scale: 1,
                    rounding: "HALF_EVEN".to_string(),
                },
                UnitEntry {
                    canonical: "kg".to_string(),
                    from: "LB".to_string(),
                    analyte: "body_weight".to_string(),
                    factor: "0.45359237".to_string(),
                    scale: 1,
                    rounding: "HALF_EVEN".to_string(),
                },
            ],
            ranges: Vec::new(),
            enums: BTreeMap::new(),
            required: Vec::new(),
            subject_shapes: Vec::new(),
        }
    }

    fn rule_date(id: &str, order: DateOrder, conflicts: &[&str], unknown: bool) -> Rule {
        Rule {
            id: id.to_string(),
            version: 1,
            class: RuleClass::Date,
            priority: 100,
            detect: Detect::Regex(
                Pattern::compile_detect(
                    "^(0[1-9]|[12][0-9]|3[01]|UN|UNK)[/.-](0[1-9]|1[0-2]|UN|UNK)[/.-](\\d{2}|\\d{4})$",
                )
                .unwrap(),
            ),
            parse: Some(Parse::Date {
                order,
                month_names: None,
                unknown_tokens: if unknown {
                    vec!["UN".to_string(), "UNK".to_string()]
                } else {
                    Vec::new()
                },
                unknown_parts: if unknown {
                    vec![DatePart::Day, DatePart::Month]
                } else {
                    Vec::new()
                },
            }),
            conflicts_with: conflicts.iter().map(|c| c.to_string()).collect(),
            replace: None,
            locale: None,
            shape_total: false,
        }
    }

    fn rule_rule_dd_mon() -> Rule {
        Rule {
            id: "date-dd-mon-yyyy".to_string(),
            version: 1,
            class: RuleClass::Date,
            priority: 50,
            detect: Detect::Regex(
                Pattern::compile_detect(
                    "^(0[1-9]|[12][0-9]|3[01]) (JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC) (\\d{4})$",
                )
                .unwrap(),
            ),
            parse: Some(Parse::Date {
                order: DateOrder::Dmy,
                month_names: Some("en-upper-3".to_string()),
                unknown_tokens: Vec::new(),
                unknown_parts: Vec::new(),
            }),
            conflicts_with: Vec::new(),
            replace: None,
            locale: None,
            shape_total: false,
        }
    }

    /// C_massive's `date-dmon-y-un`: the month table is named by the source's
    /// **format token** (`MON`), not by a locale (`en-upper-3`), and the day and
    /// month may be `UN`/`UNK` (docs/13 §3.2, IMPLEMENTATION_NOTES.md D-208).
    fn rule_c_massive_dmon() -> Rule {
        Rule {
            id: "date-dmon-y-un".to_string(),
            version: 1,
            class: RuleClass::Date,
            priority: 190,
            detect: Detect::Regex(
                Pattern::compile_detect(
                    "^(0[1-9]|[12][0-9]|3[01]|UN) (JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC|UNK) (\\d{4})$",
                )
                .unwrap(),
            ),
            parse: Some(Parse::Date {
                order: DateOrder::Dmy,
                month_names: Some("MON".to_string()),
                unknown_tokens: vec!["UN".to_string(), "UNK".to_string()],
                unknown_parts: vec![DatePart::Day, DatePart::Month],
            }),
            conflicts_with: Vec::new(),
            replace: None,
            locale: None,
            shape_total: false,
        }
    }

    fn tables() -> Tables {
        let mut tables = Tables::default();
        tables.enums.insert(
            "sex".to_string(),
            [
                ("Male".to_string(), "M".to_string()),
                ("Female".to_string(), "F".to_string()),
            ]
            .into_iter()
            .collect(),
        );
        tables.parents_in_b.insert(
            "study".to_string(),
            ["ST-01".to_string()].into_iter().collect(),
        );
        tables.v_lookup.insert(
            ("site".to_string(), "name__v".to_string()),
            [("701".to_string(), 1u64), ("702".to_string(), 2u64)]
                .into_iter()
                .collect(),
        );
        tables
    }

    fn ctx<'a>(rulepack: &'a Rulepack, tables: &'a Tables) -> Context<'a> {
        Context {
            rulepack,
            tables,
            source_zone: "UTC",
            site_zones: None,
            row_site: None,
        }
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_string())
    }

    /// A copy of an operation with one field changed.
    fn with(op: &Op, change: impl FnOnce(&mut Op)) -> Op {
        let mut copy = op.clone();
        change(&mut copy);
        copy
    }

    fn run(op: &Op, inputs: &[Value]) -> Outcome {
        let rulepack = rulepack();
        let tables = tables();
        apply(op, inputs, &ctx(&rulepack, &tables))
    }

    fn value(op: &Op, input: Value) -> Value {
        run(op, &[input]).values.remove(0)
    }

    #[test]
    fn the_special_values_are_propagated_by_every_operation() {
        for op in [
            Op::Identity,
            Op::Trim { side: Side::Both },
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
            Op::NormalizeCase {
                to: CaseTo::Upper,
                mode: CaseMode::Ascii,
            },
            Op::MapEnum {
                table: "sex".to_string(),
                on_missing: None,
                target: None,
            },
            Op::NullMap {
                sentinels: "global".to_string(),
                to: None,
                empty_as: None,
                space_as: None,
            },
            Op::RegexExtract {
                pattern: CompiledPattern(Pattern::compile("(a)").unwrap()),
                group: 1,
                on_no_match: None,
            },
        ] {
            assert_eq!(value(&op, Value::Null), Value::Null, "{}", op.name());
            assert_eq!(
                value(&op, Value::Sentinel),
                Value::Sentinel,
                "{}",
                op.name()
            );
            assert_eq!(value(&op, Value::Error), Value::Error, "{}", op.name());
        }
    }

    #[test]
    fn trim_removes_the_edges_and_whitespace_becomes_empty() {
        let op = Op::Trim { side: Side::Both };
        assert_eq!(value(&op, text("  a b  ")), text("a b"));
        assert_eq!(value(&op, Value::Whitespace("   ".into())), Value::Empty);
        assert_eq!(value(&op, text("   ")), Value::Empty);
        assert_eq!(value(&op, Value::Empty), Value::Empty);
        let left = Op::Trim { side: Side::Left };
        assert_eq!(value(&left, text("  a  ")), text("a  "));
    }

    #[test]
    fn cast_text_to_number_follows_the_grammar() {
        let op = Op::Cast {
            to: CastTo::Decimal,
            scale: None,
            time_unit: None,
            rounding: None,
            decimal_sep: Some('.'),
            group_sep: Some(GroupSep::Char(',')),
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        };
        assert_eq!(
            value(&op, text("1,234.50")),
            Value::Decimal {
                scale: 2,
                value: 123_450
            }
        );
        assert_eq!(
            value(&op, text("-0")),
            Value::Decimal { scale: 0, value: 0 }
        );
        let outcome = run(&op, &[text("1e3")]);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(outcome.defects[0].reason, ReasonCode::TypeMismatch);
        // A cast to int is exact when the fraction is zero; a fraction needs
        // the declared rounding (docs/21 §3).
        let int = with(&op, |op| {
            if let Op::Cast { to, .. } = op {
                *to = CastTo::Int;
            }
        });
        assert_eq!(value(&int, text("42")), Value::Integer(42));
        assert_eq!(value(&int, text("42.0")), Value::Integer(42));
        // No declared rounding: the engine never supplies one (docs/21 §3,
        // H-257), so a value that would lose digits is an error.
        assert_eq!(
            run(&int, &[text("42.5")]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        let rounding = with(&int, |op| {
            if let Op::Cast { rounding, .. } = op {
                *rounding = Some(Rounding::HalfEven);
            }
        });
        assert_eq!(value(&rounding, text("42.5")), Value::Integer(42));
        assert_eq!(value(&rounding, text("43.5")), Value::Integer(44));
    }

    #[test]
    fn cast_rescales_with_the_declared_rounding() {
        let op = Op::Cast {
            to: CastTo::Decimal,
            scale: Some(1),
            time_unit: None,
            rounding: Some(Rounding::HalfEven),
            decimal_sep: Some('.'),
            group_sep: Some(GroupSep::None),
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        };
        assert_eq!(
            value(&op, text("1.05")),
            Value::Decimal {
                scale: 1,
                value: 10
            }
        );
        let up = with(&op, |op| {
            if let Op::Cast { rounding, .. } = op {
                *rounding = Some(Rounding::HalfUp);
            }
        });
        assert_eq!(
            value(&up, text("1.05")),
            Value::Decimal {
                scale: 1,
                value: 11
            }
        );
    }

    #[test]
    fn cast_to_bool_and_text_and_instant() {
        let boolean = Op::Cast {
            to: CastTo::Bool,
            scale: None,
            time_unit: None,
            rounding: None,
            decimal_sep: None,
            group_sep: None,
            true_values: Some(vec!["Y".to_string(), "YES".to_string()]),
            false_values: Some(vec!["N".to_string()]),
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        };
        assert_eq!(value(&boolean, text("YES")), Value::Boolean(true));
        assert_eq!(value(&boolean, text("N")), Value::Boolean(false));
        assert_eq!(run(&boolean, &[text("yes")]).values, vec![Value::Error]);
        assert_eq!(value(&boolean, Value::Integer(1)), Value::Boolean(true));
        assert_eq!(
            run(&boolean, &[Value::Integer(2)]).values,
            vec![Value::Error]
        );

        let to_text = Op::Cast {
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
        };
        // The Unicode hyphens of H-226 become U+002D.
        assert_eq!(value(&to_text, text("a\u{2013}b\u{2212}c")), text("a-b-c"));
        assert_eq!(
            value(&to_text, Value::Whitespace("  ".into())),
            Value::Whitespace("  ".into())
        );

        // An instant reduced to milliseconds: the carry can change the day.
        let instant = Op::Cast {
            to: CastTo::Instant,
            scale: None,
            time_unit: Some(TimeUnit::Ms),
            rounding: Some(Rounding::HalfUp),
            decimal_sep: None,
            group_sep: None,
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        };
        let last = Value::Instant {
            secs: days_from_civil(2024, 12, 31) * 86_400 + 86_399,
            nanos: 999_500_000,
            offset_min: 0,
        };
        let out = value(&instant, last);
        match out {
            Value::Instant { secs, nanos, .. } => {
                assert_eq!(secs, days_from_civil(2025, 1, 1) * 86_400);
                assert_eq!(nanos, 0);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn a_float_column_starts_with_cast_or_a_serial_rule() {
        let rulepack = rulepack();
        let tables = tables();
        let context = ctx(&rulepack, &tables);
        let cast = Op::Cast {
            to: CastTo::Decimal,
            scale: Some(2),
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
        };
        let outcome = apply_first(&cast, &RawValue::Float(2.675), &context);
        assert_eq!(
            outcome.values,
            vec![Value::Decimal {
                scale: 2,
                value: 267
            }]
        );
        // An operation that does not accept a float is a plan error at
        // compile time and an error at run time.
        let trim = Op::Trim { side: Side::Both };
        let outcome = apply_first(&trim, &RawValue::Float(1.0), &context);
        assert_eq!(outcome.defects[0].reason, ReasonCode::TypeMismatch);
        // A SAS date serial: day 0 is 1960-01-01.
        let sas = Op::ParseDate {
            rules: vec!["sas_date_1960".to_string()],
            century_pivot: None,
            partial: None,
        };
        let outcome = apply_first(&sas, &RawValue::Float(0.0), &context);
        assert_eq!(
            outcome.values,
            vec![Value::Date(days_from_civil(1960, 1, 1) as i32)]
        );
    }

    #[test]
    fn parse_date_reads_the_rulepack_rules() {
        let dd_mon = Op::ParseDate {
            rules: vec!["date-dd-mon-yyyy".to_string()],
            century_pivot: None,
            partial: None,
        };
        assert_eq!(
            value(&dd_mon, text("03 OCT 2024")),
            Value::Date(days_from_civil(2024, 10, 3) as i32)
        );
        // A non-existent date is OUT_OF_RANGE.
        let dmy = Op::ParseDate {
            rules: vec!["date-dmy".to_string()],
            century_pivot: None,
            partial: None,
        };
        assert_eq!(
            run(&dmy, &[text("31/02/1990")]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        // Two-digit years use the pivot.
        let pivot = Op::ParseDate {
            rules: vec!["date-dmy".to_string()],
            century_pivot: Some(50),
            partial: None,
        };
        assert_eq!(
            value(&pivot, text("03/10/87")),
            Value::Date(days_from_civil(1987, 10, 3) as i32)
        );
        assert_eq!(
            value(&pivot, text("03/10/24")),
            Value::Date(days_from_civil(2024, 10, 3) as i32)
        );
    }

    #[test]
    fn a_month_named_by_its_format_token_reads_the_same_table() {
        // C_massive's rule names the month table `MON`, not `en-upper-3`; a
        // complete date reads, and an unknown day is a partial date
        // (docs/13 §3.2, IMPLEMENTATION_NOTES.md D-208).
        let dmon = Op::ParseDate {
            rules: vec!["date-dmon-y-un".to_string()],
            century_pivot: None,
            partial: None,
        };
        assert_eq!(
            value(&dmon, text("11 JAN 2025")),
            Value::Date(days_from_civil(2025, 1, 11) as i32)
        );
        assert_eq!(
            value(&dmon, text("31 DEC 1999")),
            Value::Date(days_from_civil(1999, 12, 31) as i32)
        );
        // `UN JUN 2024` with `partial = un`: the day is unknown.
        let partial = Op::ParseDate {
            rules: vec!["date-dmon-y-un".to_string()],
            century_pivot: None,
            partial: Some(Partial::Un),
        };
        assert_eq!(
            value(&partial, text("UN JUN 2024")),
            Value::Text("2024-06-UN".into())
        );
        // With `partial = error` the unknown day is a `TYPE_MISMATCH`.
        assert_eq!(
            run(&dmon, &[text("UN JUN 2024")]).defects[0].reason,
            ReasonCode::TypeMismatch
        );
    }

    #[test]
    fn a_conflicting_rule_is_an_ambiguity_unless_the_dates_agree() {
        let both = Op::ParseDate {
            rules: vec!["date-dmy".to_string(), "date-mdy".to_string()],
            century_pivot: None,
            partial: None,
        };
        // 03/04/1987: day 3 month 4, or month 3 day 4.
        let outcome = run(&both, &[text("03/04/1987")]);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(outcome.defects[0].reason, ReasonCode::AmbiguousFormat);
        // 03/03/1990 reads the same both ways: ambiguous without effect (H-158).
        let same = run(&both, &[text("03/03/1990")]);
        assert_eq!(
            same.values,
            vec![Value::Date(days_from_civil(1990, 3, 3) as i32)]
        );
        assert!(same.defects.is_empty());
    }

    #[test]
    fn a_two_digit_year_without_a_century_pivot_is_a_plan_error() {
        // docs/21 §4: the pivot is mandatory for a rule that accepts two-digit
        // years; it is never assumed to be 0 (second audit item 2).
        let no_pivot = Op::ParseDate {
            rules: vec!["date-dmy".to_string()],
            century_pivot: None,
            partial: None,
        };
        let outcome = run(&no_pivot, &[text("03/10/87")]);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(outcome.defects[0].reason, ReasonCode::PlanInadequate);
        let pivot = Op::ParseDate {
            rules: vec!["date-dmy".to_string()],
            century_pivot: Some(50),
            partial: None,
        };
        assert_eq!(
            value(&pivot, text("03/10/87")),
            Value::Date(days_from_civil(1987, 10, 3) as i32)
        );
    }

    #[test]
    fn partial_dates_check_the_range_of_known_parts() {
        // A known month outside 1..=12 or a year outside 1..=9999 is not a
        // partial date: the operation never writes it (second audit item 2).
        let bad_month = ParsedDate {
            year: Some(2019),
            month: Some(13),
            day: None,
        };
        assert_eq!(bad_month.to_partial_text(), None);
        let bad_year = ParsedDate {
            year: Some(10000),
            month: None,
            day: None,
        };
        assert_eq!(bad_year.to_partial_text(), None);
        let good = ParsedDate {
            year: Some(2019),
            month: Some(6),
            day: None,
        };
        assert_eq!(good.to_partial_text(), Some("2019-06-UN".to_string()));
    }

    #[test]
    fn partial_dates_follow_the_un_and_error_modes() {
        let un = Op::ParseDate {
            rules: vec!["date-dmy-un".to_string()],
            century_pivot: None,
            partial: Some(Partial::Un),
        };
        assert_eq!(value(&un, text("UN/06/2019")), text("2019-06-UN"));
        assert_eq!(value(&un, text("UNK/UNK/2019")), text("2019-UN-UN"));
        assert_eq!(value(&un, text("03/06/2019")), text("2019-06-03"));
        // An unknown month with a known day is an error.
        assert_eq!(
            run(&un, &[text("31/UN/2019")]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        let error = Op::ParseDate {
            rules: vec!["date-dmy-un".to_string()],
            century_pivot: None,
            partial: Some(Partial::Error),
        };
        assert_eq!(
            run(&error, &[text("UN/06/2019")]).defects[0].reason,
            ReasonCode::TypeMismatch
        );
        assert_eq!(
            value(&error, text("03/06/2019")),
            Value::Date(days_from_civil(2019, 6, 3) as i32)
        );
    }

    #[test]
    fn the_excel_and_sas_serials() {
        let excel = Op::ParseDate {
            rules: vec!["excel_serial_1900".to_string()],
            century_pivot: None,
            partial: None,
        };
        assert_eq!(
            value(&excel, Value::Integer(1)),
            Value::Date(days_from_civil(1900, 1, 1) as i32)
        );
        // Serial 60 is the non-existent 29-02-1900.
        assert_eq!(
            run(&excel, &[Value::Integer(60)]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        assert_eq!(
            value(&excel, Value::Integer(61)),
            Value::Date(days_from_civil(1900, 3, 1) as i32)
        );
        assert_eq!(
            run(&excel, &[Value::Integer(-1)]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        let excel1904 = Op::ParseDate {
            rules: vec!["excel_serial_1904".to_string()],
            century_pivot: None,
            partial: None,
        };
        assert_eq!(
            value(&excel1904, Value::Integer(0)),
            Value::Date(days_from_civil(1904, 1, 1) as i32)
        );
        let sas = Op::ParseDate {
            rules: vec!["sas_date_1960".to_string()],
            century_pivot: None,
            partial: None,
        };
        assert_eq!(
            value(&sas, Value::Integer(0)),
            Value::Date(days_from_civil(1960, 1, 1) as i32)
        );
        // A fraction is an error for a date.
        assert_eq!(
            run(
                &sas,
                &[Value::Decimal {
                    scale: 1,
                    value: 15
                }]
            )
            .defects[0]
                .reason,
            ReasonCode::TypeMismatch
        );
    }

    #[test]
    fn parse_timestamp_keeps_the_offset_and_resolves_utc() {
        let iso = Op::ParseTimestamp {
            rules: vec!["iso8601".to_string()],
            zone: Some("UTC".to_string()),
            on_gap: None,
            on_fold: None,
        };
        let with_offset = value(&iso, text("1987-03-14T08:30:00+01:00"));
        match with_offset {
            Value::Instant {
                secs,
                nanos,
                offset_min,
            } => {
                assert_eq!(
                    secs,
                    days_from_civil(1987, 3, 14) * 86_400 + 7 * 3600 + 30 * 60
                );
                assert_eq!(nanos, 0);
                assert_eq!(offset_min, 60);
            }
            other => panic!("unexpected: {other:?}"),
        }
        // A zoneless value in UTC.
        match value(&iso, text("1987-03-14T08:30:00.5")) {
            Value::Instant {
                secs,
                nanos,
                offset_min,
            } => {
                assert_eq!(
                    secs,
                    days_from_civil(1987, 3, 14) * 86_400 + 8 * 3600 + 30 * 60
                );
                assert_eq!(nanos, 500_000_000);
                assert_eq!(offset_min, 0);
            }
            other => panic!("unexpected: {other:?}"),
        }
        // A leap second is an error.
        assert_eq!(
            run(&iso, &[text("1987-03-14T08:30:60Z")]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        // A zone of the pinned database resolves (H-211); a local time before
        // the first year its rule covers is out of range.
        let madrid = Op::ParseTimestamp {
            rules: vec!["iso8601".to_string()],
            zone: Some("Europe/Madrid".to_string()),
            on_gap: None,
            on_fold: None,
        };
        assert_eq!(
            run(&madrid, &[text("1987-03-14T08:30:00")]).defects[0].reason,
            ReasonCode::OutOfRange
        );
        match value(&madrid, text("2024-07-01T12:00:00")) {
            Value::Instant {
                secs, offset_min, ..
            } => {
                // Madrid is UTC+2 in July.
                assert_eq!(offset_min, 120);
                assert_eq!(secs, days_from_civil(2024, 7, 1) * 86_400 + 10 * 3_600);
            }
            other => panic!("unexpected: {other:?}"),
        }
        // A zone the pinned table does not hold is a plan defect.
        let mars = Op::ParseTimestamp {
            rules: vec!["iso8601".to_string()],
            zone: Some("Mars/Olympus".to_string()),
            on_gap: None,
            on_fold: None,
        };
        assert_eq!(
            run(&mars, &[text("2024-07-01T12:00:00")]).defects[0].reason,
            ReasonCode::PlanInadequate
        );
        // A SAS datetime in UTC keeps its fraction to nanoseconds.
        let sas = Op::ParseTimestamp {
            rules: vec!["sas_datetime_1960".to_string()],
            zone: Some("UTC".to_string()),
            on_gap: None,
            on_fold: None,
        };
        match value(
            &sas,
            Value::Decimal {
                scale: 3,
                value: 1_500,
            },
        ) {
            Value::Instant { secs, nanos, .. } => {
                assert_eq!(secs, days_from_civil(1960, 1, 1) * 86_400 + 1);
                assert_eq!(nanos, 500_000_000);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parse_timestamp_resolves_the_zone_of_the_row_site() {
        // H-258: `zone = site` is the IANA zone of the row's site, from the
        // study's site table, with the pinned database.
        let rulepack = rulepack();
        let tables = tables();
        let zones: BTreeMap<String, String> = [
            ("002".to_string(), "Europe/Madrid".to_string()),
            ("001".to_string(), "America/New_York".to_string()),
            ("003".to_string(), "Mars/Olympus".to_string()),
        ]
        .into_iter()
        .collect();
        fn site_context<'a>(
            rulepack: &'a Rulepack,
            tables: &'a Tables,
            zones: &'a BTreeMap<String, String>,
            site: Option<&'a str>,
        ) -> Context<'a> {
            Context {
                rulepack,
                tables,
                source_zone: "UTC",
                site_zones: Some(zones),
                row_site: site,
            }
        }

        let op = Op::ParseTimestamp {
            rules: vec!["iso8601".to_string()],
            zone: Some("site".to_string()),
            on_gap: None,
            on_fold: None,
        };
        // Madrid, in July: UTC+2.
        match apply(
            &op,
            &[text("2024-07-01T12:00:00")],
            &site_context(&rulepack, &tables, &zones, Some("002")),
        )
        .values[0]
            .clone()
        {
            Value::Instant {
                secs, offset_min, ..
            } => {
                assert_eq!(offset_min, 120);
                assert_eq!(secs, days_from_civil(2024, 7, 1) * 86_400 + 10 * 3_600);
            }
            other => panic!("unexpected: {other:?}"),
        }
        // New York, in July: UTC-4.
        match apply(
            &op,
            &[text("2024-07-01T12:00:00")],
            &site_context(&rulepack, &tables, &zones, Some("001")),
        )
        .values[0]
            .clone()
        {
            Value::Instant {
                secs, offset_min, ..
            } => {
                assert_eq!(offset_min, -240);
                assert_eq!(secs, days_from_civil(2024, 7, 1) * 86_400 + 16 * 3_600);
            }
            other => panic!("unexpected: {other:?}"),
        }
        // A site the table does not list, a row without a site and a site
        // whose zone the pinned table does not hold are all `OUT_OF_RANGE`:
        // never a silent fallback to the source zone.
        for site in [Some("999"), None, Some("003")] {
            let outcome = apply(
                &op,
                &[text("2024-07-01T12:00:00")],
                &site_context(&rulepack, &tables, &zones, site),
            );
            assert_eq!(
                outcome.defects[0].reason,
                ReasonCode::OutOfRange,
                "site {site:?}"
            );
        }
        // Without a site table the zone cannot be resolved at all.
        let no_table = Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: None,
            row_site: Some("002"),
        };
        assert_eq!(
            apply(&op, &[text("2024-07-01T12:00:00")], &no_table).defects[0].reason,
            ReasonCode::OutOfRange
        );
    }

    #[test]
    fn a_sas_datetime_in_a_site_zone_is_local_time() {
        // The SAS number counts seconds of the **local** clock of the site
        // (docs/21 §5); 2024-07-01T12:00:00 in Madrid is 10:00:00Z.
        let rulepack = rulepack();
        let tables = tables();
        let zones: BTreeMap<String, String> = [("002".to_string(), "Europe/Madrid".to_string())]
            .into_iter()
            .collect();
        let ctx = Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: Some(&zones),
            row_site: Some("002"),
        };
        let op = Op::ParseTimestamp {
            rules: vec!["sas_datetime_1960".to_string()],
            zone: Some("site".to_string()),
            on_gap: None,
            on_fold: None,
        };
        let local = days_from_civil(2024, 7, 1) * 86_400 + 12 * 3_600;
        let seconds = local - days_from_civil(1960, 1, 1) * 86_400;
        match apply(&op, &[Value::Integer(seconds)], &ctx).values[0].clone() {
            Value::Instant {
                secs,
                nanos,
                offset_min,
            } => {
                assert_eq!(nanos, 0);
                assert_eq!(offset_min, 120);
                assert_eq!(secs, days_from_civil(2024, 7, 1) * 86_400 + 10 * 3_600);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn a_clock_change_follows_the_declared_policy() {
        let iso = |on_gap: Option<OnGap>, on_fold: Option<OnFold>| Op::ParseTimestamp {
            rules: vec!["iso8601".to_string()],
            zone: Some("America/New_York".to_string()),
            on_gap,
            on_fold,
        };
        // 2024-03-10 02:30 does not exist: `on_gap` decides.
        assert_eq!(
            run(&iso(None, None), &[text("2024-03-10T02:30:00")]).defects[0].reason,
            ReasonCode::AmbiguousFormat
        );
        match value(
            &iso(Some(OnGap::ShiftForward), None),
            text("2024-03-10T02:30:00"),
        ) {
            Value::Instant {
                secs, offset_min, ..
            } => {
                assert_eq!(offset_min, -240);
                assert_eq!(
                    secs,
                    days_from_civil(2024, 3, 10) * 86_400 + 7 * 3_600 + 30 * 60
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
        // 2024-11-03 01:30 happens twice: `on_fold` decides.
        assert_eq!(
            run(&iso(None, None), &[text("2024-11-03T01:30:00")]).defects[0].reason,
            ReasonCode::AmbiguousFormat
        );
        let earlier = value(
            &iso(None, Some(OnFold::Earlier)),
            text("2024-11-03T01:30:00"),
        );
        let later = value(&iso(None, Some(OnFold::Later)), text("2024-11-03T01:30:00"));
        match (earlier, later) {
            (Value::Instant { secs: first, .. }, Value::Instant { secs: second, .. }) => {
                assert_eq!(second - first, 3_600)
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn normalize_case_has_two_modes() {
        let ascii = Op::NormalizeCase {
            to: CaseTo::Upper,
            mode: CaseMode::Ascii,
        };
        assert_eq!(
            value(&ascii, text("Jos\u{00e9} 1a")),
            text("JOS\u{00e9} 1A")
        );
        let unicode = Op::NormalizeCase {
            to: CaseTo::Lower,
            mode: CaseMode::UnicodeSimple,
        };
        assert_eq!(value(&unicode, text("\u{00C9}COLE")), text("\u{00e9}cole"));
        // The simple mapping leaves a code point whose full mapping expands.
        assert_eq!(value(&unicode, text("\u{00DF}")), text("\u{00DF}"));
    }

    #[test]
    fn map_enum_is_exact_and_names_the_reason() {
        let op = Op::MapEnum {
            table: "sex".to_string(),
            on_missing: None,
            target: Some(EnumTarget::Codelist),
        };
        assert_eq!(value(&op, text("Male")), text("M"));
        let outcome = run(&op, &[text("male")]);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(outcome.defects[0].reason, ReasonCode::CodelistCodeUnknown);
        let picklist = with(&op, |op| {
            if let Op::MapEnum { target, .. } = op {
                *target = Some(EnumTarget::Picklist);
            }
        });
        assert_eq!(
            run(&picklist, &[text("Other")]).defects[0].reason,
            ReasonCode::PicklistValueAbsent
        );
        let passthrough = with(&op, |op| {
            if let Op::MapEnum { on_missing, .. } = op {
                *on_missing = Some(OnMissing::Passthrough);
            }
        });
        assert_eq!(value(&passthrough, text("Other")), text("Other"));
    }

    #[test]
    fn null_map_applies_the_approved_sentinels() {
        let global = Op::NullMap {
            sentinels: "global".to_string(),
            to: None,
            empty_as: None,
            space_as: None,
        };
        assert_eq!(value(&global, text("ND")), Value::Null);
        assert_eq!(value(&global, text("nd")), text("nd"));
        let per_column = Op::NullMap {
            sentinels: "VS.WEIGHT".to_string(),
            to: Some(NullTo::Sentinel),
            empty_as: Some(EmptyAs::Null),
            space_as: Some(SpaceAs::Empty),
        };
        assert_eq!(value(&per_column, Value::Integer(-99)), Value::Sentinel);
        assert_eq!(value(&per_column, Value::Empty), Value::Null);
        assert_eq!(
            value(&per_column, Value::Whitespace(" ".into())),
            Value::Empty
        );
    }

    #[test]
    fn regex_extract_handles_groups_that_do_not_participate() {
        let op = Op::RegexExtract {
            pattern: CompiledPattern(Pattern::compile("(\\d+)(?:/(\\d+))?").unwrap()),
            group: 2,
            on_no_match: None,
        };
        assert_eq!(value(&op, text("120/80")), text("80"));
        // The second group did not participate: EMPTY.
        assert_eq!(value(&op, text("120")), Value::Empty);
        assert_eq!(
            run(&op, &[text("abc")]).defects[0].reason,
            ReasonCode::TypeMismatch
        );
        let null = with(&op, |op| {
            if let Op::RegexExtract { on_no_match, .. } = op {
                *on_no_match = Some(OnNoMatch::Null);
            }
        });
        assert_eq!(value(&null, text("abc")), Value::Null);
    }

    #[test]
    fn split_produces_exactly_the_declared_parts() {
        let op = Op::Split {
            separator: "/".to_string(),
            parts: 2,
            on_fewer: None,
            on_more: None,
        };
        let outcome = run(&op, &[text("120/80")]);
        assert_eq!(outcome.values, vec![text("120"), text("80")]);
        assert_eq!(
            run(&op, &[text("120")]).defects[0].reason,
            ReasonCode::TypeMismatch
        );
        assert_eq!(
            run(&op, &[text("120/80/60")]).defects[0].reason,
            ReasonCode::TypeMismatch
        );
        let pad = with(&op, |op| {
            if let Op::Split { on_fewer, .. } = op {
                *on_fewer = Some(OnFewer::PadNull);
            }
        });
        assert_eq!(
            run(&pad, &[text("120")]).values,
            vec![text("120"), Value::Null]
        );
        let join = with(&op, |op| {
            if let Op::Split { on_more, .. } = op {
                *on_more = Some(OnMore::JoinLast);
            }
        });
        assert_eq!(
            run(&join, &[text("120/80/60")]).values,
            vec![text("120"), text("80/60")]
        );
        // NULL gives N NULLs; EMPTY is one EMPTY part.
        assert_eq!(
            run(&op, &[Value::Null]).values,
            vec![Value::Null, Value::Null]
        );
        assert_eq!(
            run(&pad, &[Value::Empty]).values,
            vec![Value::Empty, Value::Null]
        );
        // A part of length 0 is EMPTY.
        assert_eq!(
            run(&op, &[text("/80")]).values,
            vec![Value::Empty, text("80")]
        );
    }

    #[test]
    fn concat_follows_its_null_policy() {
        let inputs = [text("a"), Value::Null, text("c")];
        let skip = Op::Concat {
            separator: "-".to_string(),
            null_policy: NullPolicy::Skip,
        };
        assert_eq!(run(&skip, &inputs).values, vec![text("a-c")]);
        let empty = Op::Concat {
            separator: "-".to_string(),
            null_policy: NullPolicy::Empty,
        };
        assert_eq!(run(&empty, &inputs).values, vec![text("a--c")]);
        let propagate = Op::Concat {
            separator: "-".to_string(),
            null_policy: NullPolicy::Propagate,
        };
        assert_eq!(run(&propagate, &inputs).values, vec![Value::Null]);
        // EMPTY counts as an empty string and keeps its separator.
        assert_eq!(
            run(&skip, &[text("a"), Value::Empty, text("c")]).values,
            vec![text("a--c")]
        );
        // All omitted: NULL.
        assert_eq!(
            run(&skip, &[Value::Null, Value::Sentinel]).values,
            vec![Value::Null]
        );
    }

    #[test]
    fn normalize_unit_converts_with_an_exact_factor() {
        let op = Op::NormalizeUnit {
            units: "units.toml".to_string(),
            analyte: Analyte::Fixed("body_weight".to_string()),
            scale: 1,
            rounding: Rounding::HalfEven,
            from: None,
            to: None,
            factor: None,
            when_unit: None,
        };
        // 154 LB = 69.853... kg → 69.9 with HALF_EVEN at scale 1.
        let outcome = run(
            &op,
            &[
                Value::Decimal {
                    scale: 1,
                    value: 1540,
                },
                text("LB"),
            ],
        );
        assert_eq!(
            outcome.values,
            vec![Value::Decimal {
                scale: 1,
                value: 699
            }]
        );
        // The canonical unit is a factor of 1.
        assert_eq!(
            run(&op, &[Value::Integer(70), text("kg")]).values,
            vec![Value::Decimal {
                scale: 1,
                value: 700
            }]
        );
        // A missing unit forms a pattern.
        assert_eq!(
            run(&op, &[Value::Integer(70), Value::Null]).defects[0].reason,
            ReasonCode::AmbiguousFormat
        );
        // A unit that is not in the table.
        assert_eq!(
            run(&op, &[Value::Integer(70), text("st")]).defects[0].reason,
            ReasonCode::AmbiguousFormat
        );
    }

    #[test]
    fn normalize_unit_converts_only_the_named_unit_with_the_inline_factor() {
        // C_massive's `VS.WEIGHT`: only pounds are converted (`when_unit`), with
        // the factor the operation carries (D-207). 180.3 LB = 81.78... kg →
        // 81.8 with HALF_EVEN at scale 1.
        let op = Op::NormalizeUnit {
            units: "units".to_string(),
            analyte: Analyte::Fixed("body_weight".to_string()),
            scale: 1,
            rounding: Rounding::HalfEven,
            from: Some("lb".to_string()),
            to: Some("kg".to_string()),
            factor: Some("0.45359237".to_string()),
            when_unit: Some("LB".to_string()),
        };
        assert_eq!(
            run(
                &op,
                &[
                    Value::Decimal {
                        scale: 1,
                        value: 1803
                    },
                    text("LB")
                ]
            )
            .values,
            vec![Value::Decimal {
                scale: 1,
                value: 818
            }]
        );
        // A row already in kg is written unchanged (no lookup, no error).
        assert_eq!(
            run(
                &op,
                &[
                    Value::Decimal {
                        scale: 1,
                        value: 812
                    },
                    text("kg")
                ]
            )
            .values,
            vec![Value::Decimal {
                scale: 1,
                value: 812
            }]
        );
    }

    #[test]
    fn to_json_is_jcs_with_numbers_as_strings() {
        let op = Op::ToJson {
            keys: vec!["b".to_string(), "a".to_string()],
            null_policy: JsonNull::Omit,
        };
        let outcome = run(
            &op,
            &[
                Value::Integer(19),
                Value::Date(days_from_civil(1987, 3, 14) as i32),
            ],
        );
        assert_eq!(
            outcome.values,
            vec![text("{\"a\":\"1987-03-14\",\"b\":\"19\"}")]
        );
        let with_null = Op::ToJson {
            keys: vec!["a".to_string(), "b".to_string()],
            null_policy: JsonNull::Null,
        };
        assert_eq!(
            run(&with_null, &[Value::Null, Value::Boolean(true)]).values,
            vec![text("{\"a\":null,\"b\":true}")]
        );
        // EMPTY is an empty string.
        assert_eq!(
            run(&with_null, &[Value::Empty, Value::Boolean(false)]).values,
            vec![text("{\"a\":\"\",\"b\":false}")]
        );
    }

    #[test]
    fn coalesce_skips_the_declared_types_and_never_an_error() {
        let op = Op::Coalesce { skip: None };
        assert_eq!(
            run(&op, &[Value::Null, Value::Sentinel, text("x")]).values,
            vec![text("x")]
        );
        assert_eq!(
            run(&op, &[Value::Null, Value::Sentinel]).values,
            vec![Value::Null]
        );
        // An error before the chosen value is never skipped.
        assert_eq!(
            run(&op, &[Value::Error, text("x")]).defects[0].reason,
            ReasonCode::TypeMismatch
        );
        let skip_empty = Op::Coalesce {
            skip: Some([SkipKind::Null, SkipKind::Empty].into_iter().collect()),
        };
        assert_eq!(
            run(&skip_empty, &[Value::Empty, text("x")]).values,
            vec![text("x")]
        );
    }

    #[test]
    fn constant_emits_its_typed_value() {
        let op = Op::Constant {
            value: ConstValue::Text {
                v: "SCR".to_string(),
            },
        };
        assert_eq!(run(&op, &[]).values, vec![text("SCR")]);
        let numeric = Op::Constant {
            value: ConstValue::Integer { v: 1 },
        };
        assert_eq!(run(&numeric, &[]).values, vec![Value::Integer(1)]);
    }

    #[test]
    fn resolve_ref_looks_the_parent_up_and_never_stores_an_id() {
        let in_b = Op::ResolveRef {
            parent_object: "study".to_string(),
            match_kind: RefMatch::InB,
            match_field: None,
            key_ops: Vec::new(),
            required: None,
        };
        match value(&in_b, text("ST-01")) {
            Value::Reference {
                parent_object,
                lookup_field,
                key,
            } => {
                assert_eq!(parent_object, "study");
                assert_eq!(lookup_field, "");
                assert_eq!(*key, text("ST-01"));
            }
            other => panic!("unexpected: {other:?}"),
        }
        assert_eq!(
            run(&in_b, &[text("ST-99")]).defects[0].reason,
            ReasonCode::OrphanReference
        );
        let in_v = Op::ResolveRef {
            parent_object: "site".to_string(),
            match_kind: RefMatch::InV,
            match_field: Some("name__v".to_string()),
            key_ops: vec![Op::Trim { side: Side::Both }],
            required: Some(true),
        };
        assert!(matches!(
            value(&in_v, text(" 701 ")),
            Value::Reference { .. }
        ));
        // Two matches in V: KEY_CONFLICT.
        assert_eq!(
            run(&in_v, &[text("702")]).defects[0].reason,
            ReasonCode::KeyConflict
        );
        // A required field with a NULL key.
        assert_eq!(
            run(&in_v, &[Value::Null]).defects[0].reason,
            ReasonCode::RequiredMissing
        );
        let b_then_v = Op::ResolveRef {
            parent_object: "site".to_string(),
            match_kind: RefMatch::BThenV,
            match_field: Some("name__v".to_string()),
            key_ops: Vec::new(),
            required: None,
        };
        assert!(matches!(
            value(&b_then_v, text("701")),
            Value::Reference { .. }
        ));
    }

    #[test]
    fn explode_produces_the_elements_of_a_row() {
        let op = Op::Explode {
            separator: ",".to_string(),
            on_empty: None,
            dedupe: None,
        };
        let (elements, reason) = explode_elements(&op, &text("a,b,a"));
        assert_eq!(elements, vec![text("a"), text("b"), text("a")]);
        assert!(reason.is_none());
        let dedupe = with(&op, |op| {
            if let Op::Explode { dedupe, .. } = op {
                *dedupe = Some(true);
            }
        });
        let (elements, _) = explode_elements(&dedupe, &text("a,b,a"));
        assert_eq!(elements, vec![text("a"), text("b")]);
        let (elements, _) = explode_elements(&op, &Value::Null);
        assert_eq!(elements, vec![Value::Null]);
        let no_rows = with(&op, |op| {
            if let Op::Explode { on_empty, .. } = op {
                *on_empty = Some(OnEmpty::NoRows);
            }
        });
        let (elements, _) = explode_elements(&no_rows, &Value::Empty);
        assert!(elements.is_empty());
    }

    #[test]
    fn an_operation_round_trips_through_its_json_form() {
        let op = Op::Cast {
            to: CastTo::Decimal,
            scale: Some(2),
            time_unit: None,
            rounding: Some(Rounding::HalfUp),
            decimal_sep: Some(','),
            group_sep: Some(GroupSep::None),
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        };
        let json = serde_json::to_string(&op).unwrap();
        assert!(json.contains("\"op\":\"cast\""));
        assert!(json.contains("\"group_sep\":\"none\""));
        assert!(json.contains("\"rounding\":\"HALF_UP\""));
        let back: Op = serde_json::from_str(&json).unwrap();
        assert_eq!(back, op);
        let reference = Op::ResolveRef {
            parent_object: "site".to_string(),
            match_kind: RefMatch::InV,
            match_field: Some("name__v".to_string()),
            key_ops: Vec::new(),
            required: None,
        };
        let json = serde_json::to_string(&reference).unwrap();
        assert!(json.contains("\"match\":\"in_v\""));
        assert_eq!(serde_json::from_str::<Op>(&json).unwrap(), reference);
        let extract = Op::RegexExtract {
            pattern: CompiledPattern(Pattern::compile("(a)").unwrap()),
            group: 1,
            on_no_match: None,
        };
        let json = serde_json::to_string(&extract).unwrap();
        assert!(json.contains("\"pattern\":\"(a)\""));
        assert_eq!(serde_json::from_str::<Op>(&json).unwrap(), extract);
    }

    #[test]
    fn every_operation_declares_its_loss_and_arity() {
        let ops = [
            Op::Identity,
            Op::Trim { side: Side::Both },
            Op::Split {
                separator: "/".to_string(),
                parts: 3,
                on_fewer: None,
                on_more: None,
            },
            Op::Constant {
                value: ConstValue::Text { v: "x".to_string() },
            },
            Op::Explode {
                separator: ",".to_string(),
                on_empty: None,
                dedupe: None,
            },
        ];
        for op in &ops {
            assert!(!op.name().is_empty());
            let (min, max) = op.arity();
            assert!(min <= max);
            let _ = op.loss();
        }
        assert_eq!(ops[2].outputs(), Some(3));
        assert_eq!(ops[4].outputs(), None);
        assert!(!ops[0].accepts_float());
    }
}

#[cfg(test)]
mod tests_cast_date_time {
    use super::*;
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

    fn cast(to: CastTo) -> Op {
        cast_with(to, None)
    }

    /// `cast` with the `seconds` policy of `to = time` (docs/21 §3, H-257).
    fn cast_with(to: CastTo, seconds: Option<Seconds>) -> Op {
        Op::Cast {
            to,
            scale: None,
            time_unit: None,
            rounding: None,
            decimal_sep: None,
            group_sep: None,
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            // `format` is mandatory for `to = time` and the only wire form is
            // `HH:mm`.
            format: if to == CastTo::Time {
                Some("HH:mm".to_string())
            } else {
                None
            },
            seconds,
        }
    }

    fn instant(secs: i64, offset_min: i16) -> Value {
        Value::Instant {
            secs,
            nanos: 0,
            offset_min,
        }
    }

    #[test]
    fn a_text_with_more_decimals_than_the_scale_is_never_rounded_silently() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        // B_poor BP-19: `37.25` into a scale-1 item. Without a declared
        // rounding the engine refuses it (docs/21 §3, H-257).
        let op = Op::Cast {
            to: CastTo::Decimal,
            scale: Some(1),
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
        };
        let outcome = apply(&op, &[Value::Text("37.25".to_string())], &ctx);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(
            outcome.defects,
            vec![Defect {
                reason: ReasonCode::OutOfRange
            }]
        );
        // With the declared rounding it rounds, and the mode decides.
        let mut half_even = op.clone();
        if let Op::Cast { rounding, .. } = &mut half_even {
            *rounding = Some(Rounding::HalfEven);
        }
        assert_eq!(
            apply(&half_even, &[Value::Text("37.25".to_string())], &ctx).values,
            vec![Value::Decimal {
                scale: 1,
                value: 372
            }]
        );
        let mut half_up = op.clone();
        if let Op::Cast { rounding, .. } = &mut half_up {
            *rounding = Some(Rounding::HalfUp);
        }
        assert_eq!(
            apply(&half_up, &[Value::Text("37.25".to_string())], &ctx).values,
            vec![Value::Decimal {
                scale: 1,
                value: 373
            }]
        );
        // Trailing zeros beyond the scale are not extra precision: `72.40` at
        // scale 1 is exact and needs no rounding.
        assert_eq!(
            apply(&op, &[Value::Text("72.40".to_string())], &ctx).values,
            vec![Value::Decimal {
                scale: 1,
                value: 724
            }]
        );
        // A decimal that would lose digits is refused the same way.
        let outcome = apply(
            &op,
            &[Value::Decimal {
                scale: 2,
                value: 3725,
            }],
            &ctx,
        );
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(
            outcome.defects,
            vec![Defect {
                reason: ReasonCode::OutOfRange
            }]
        );
    }

    #[test]
    fn a_raw_float_to_int_must_be_integral() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        let op = Op::Cast {
            to: CastTo::Int,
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
        };
        // docs/21 §3 (H-257): never truncated, and no rounding is invented.
        let outcome = apply_first(&op, &RawValue::Float(1.5), &ctx);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(
            outcome.defects,
            vec![Defect {
                reason: ReasonCode::TypeMismatch
            }]
        );
        let outcome = apply_first(&op, &RawValue::Float(f64::NAN), &ctx);
        assert_eq!(outcome.values, vec![Value::Error]);
        let outcome = apply_first(&op, &RawValue::Float(7.0), &ctx);
        assert_eq!(outcome.values, vec![Value::Integer(7)]);
    }

    #[test]
    fn only_the_serial_rules_read_a_raw_float() {
        let date = |rules: &[&str]| Op::ParseDate {
            rules: rules.iter().map(|rule| rule.to_string()).collect(),
            century_pivot: None,
            partial: None,
        };
        let timestamp = |rules: &[&str]| Op::ParseTimestamp {
            rules: rules.iter().map(|rule| rule.to_string()).collect(),
            zone: None,
            on_gap: None,
            on_fold: None,
        };
        assert!(date(&["excel_serial_1900"]).accepts_float());
        assert!(date(&["excel_serial_1904"]).accepts_float());
        assert!(date(&["sas_date_1960"]).accepts_float());
        assert!(!date(&["date-dmy"]).accepts_float());
        assert!(!date(&[]).accepts_float());
        assert!(timestamp(&["sas_datetime_1960"]).accepts_float());
        assert!(!timestamp(&["iso8601"]).accepts_float());
    }

    #[test]
    fn cast_to_date_takes_the_date_in_the_offset_of_the_instant() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        // 1987-03-14T08:30:00Z.
        let secs = days_from_civil(1987, 3, 14) * 86_400 + 8 * 3_600 + 30 * 60;
        let outcome = apply(&cast(CastTo::Date), &[instant(secs, 0)], &ctx);
        assert_eq!(
            outcome.values,
            vec![Value::Date(days_from_civil(1987, 3, 14) as i32)]
        );
        // 1987-03-14T00:30:00+01:00 is 1987-03-13T23:30:00Z: the local date is
        // the 14th, the UTC date the 13th.
        let secs = days_from_civil(1987, 3, 14) * 86_400 + 30 * 60 - 3_600;
        let outcome = apply(&cast(CastTo::Date), &[instant(secs, 60)], &ctx);
        assert_eq!(
            outcome.values,
            vec![Value::Date(days_from_civil(1987, 3, 14) as i32)]
        );
        let outcome = apply(&cast(CastTo::Date), &[instant(secs, 0)], &ctx);
        assert_eq!(
            outcome.values,
            vec![Value::Date(days_from_civil(1987, 3, 13) as i32)]
        );
        // A zoneless instant keeps the seconds as written.
        let outcome = apply(&cast(CastTo::Date), &[instant(secs, NAIVE)], &ctx);
        assert_eq!(
            outcome.values,
            vec![Value::Date(days_from_civil(1987, 3, 13) as i32)]
        );
    }

    #[test]
    fn cast_to_time_writes_hh_mm_of_the_offset() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        let secs = days_from_civil(1987, 3, 14) * 86_400 + 8 * 3_600 + 30 * 60;
        let outcome = apply(&cast(CastTo::Time), &[instant(secs, 0)], &ctx);
        assert_eq!(outcome.values, vec![Value::Text("08:30".to_string())]);
        // Non-zero seconds are an error unless `seconds = truncate` is
        // declared (docs/21 §3, H-257).
        let with_seconds = days_from_civil(1987, 3, 14) * 86_400 + 8 * 3_600 + 30 * 60 + 45;
        let outcome = apply(&cast(CastTo::Time), &[instant(with_seconds, 0)], &ctx);
        assert_eq!(outcome.values, vec![Value::Error]);
        assert_eq!(
            outcome.defects,
            vec![Defect {
                reason: ReasonCode::OutOfRange
            }]
        );
        let outcome = apply(
            &cast_with(CastTo::Time, Some(Seconds::Truncate)),
            &[instant(with_seconds, 0)],
            &ctx,
        );
        assert_eq!(outcome.values, vec![Value::Text("08:30".to_string())]);
        // A fraction of a second is refused the same way.
        let fractional = Value::Instant {
            secs,
            nanos: 500_000_000,
            offset_min: 0,
        };
        let outcome = apply(&cast(CastTo::Time), std::slice::from_ref(&fractional), &ctx);
        assert_eq!(outcome.values, vec![Value::Error]);
        // `format` is mandatory: without it the operation is inadequate.
        let mut without_format = cast(CastTo::Time);
        if let Op::Cast { format, .. } = &mut without_format {
            *format = None;
        }
        let outcome = apply(&without_format, &[instant(secs, 0)], &ctx);
        assert_eq!(
            outcome.defects,
            vec![Defect {
                reason: ReasonCode::PlanInadequate
            }]
        );
        // A minute boundary of the previous day in UTC.
        let secs = days_from_civil(1987, 3, 14) * 86_400 - 60;
        let outcome = apply(&cast(CastTo::Time), &[instant(secs, 0)], &ctx);
        assert_eq!(outcome.values, vec![Value::Text("23:59".to_string())]);
        // The same instant at +01:00 is 00:59 of the next day.
        let outcome = apply(&cast(CastTo::Time), &[instant(secs, 60)], &ctx);
        assert_eq!(outcome.values, vec![Value::Text("00:59".to_string())]);
    }

    #[test]
    fn cast_to_time_validates_the_wire_form_of_a_text() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        for good in ["00:00", "08:30", "23:59"] {
            let outcome = apply(&cast(CastTo::Time), &[Value::Text(good.to_string())], &ctx);
            assert_eq!(outcome.values, vec![Value::Text(good.to_string())]);
        }
        for bad in ["8:30", "24:00", "08:60", "08:30:00", "0830", "", "08:3O"] {
            let outcome = apply(&cast(CastTo::Time), &[Value::Text(bad.to_string())], &ctx);
            assert_eq!(outcome.values, vec![Value::Error], "{bad}");
            assert_eq!(
                outcome.defects,
                vec![Defect {
                    reason: ReasonCode::TypeMismatch
                }]
            );
        }
    }

    #[test]
    fn cast_to_date_and_time_refuse_everything_but_an_instant() {
        let rulepack = Rulepack::default();
        let tables = Tables::default();
        let ctx = ctx_of(&rulepack, &tables);
        for input in [
            Value::Text("1987-03-14".to_string()),
            Value::Date(6281),
            Value::Integer(1),
        ] {
            for to in [CastTo::Date, CastTo::Time] {
                let outcome = apply(&cast(to), std::slice::from_ref(&input), &ctx);
                assert_eq!(outcome.values, vec![Value::Error]);
                assert_eq!(
                    outcome.defects,
                    vec![Defect {
                        reason: ReasonCode::TypeMismatch
                    }]
                );
            }
        }
        // The special values are propagated (docs/21 §0.1).
        for input in [Value::Null, Value::Empty, Value::Sentinel, Value::Error] {
            let outcome = apply(&cast(CastTo::Date), std::slice::from_ref(&input), &ctx);
            assert_eq!(outcome.values, vec![input]);
        }
    }

    #[test]
    fn cast_to_date_and_time_are_lossy_and_never_the_first_operation_of_a_float() {
        for to in [CastTo::Date, CastTo::Time] {
            let op = cast(to);
            assert!(matches!(op.loss(), Loss::Declared(_)));
            assert!(!op.accepts_float());
            assert_eq!(op.arity(), (1, 1));
        }
    }
}

#[cfg(test)]
mod iso_time_tests {
    use super::parse_iso_time;

    #[test]
    fn a_fraction_finer_than_a_nanosecond_is_refused_and_never_cut() {
        assert_eq!(
            parse_iso_time("10:20:30.123456789"),
            Some((10, 20, 30, 123_456_789))
        );
        assert_eq!(
            parse_iso_time("10:20:30.12300000000"),
            Some((10, 20, 30, 123_000_000))
        );
        assert_eq!(parse_iso_time("10:20:30.1234567891"), None);
    }
}
