//! Value-level reconciliation: the study data extract of the target read back
//! and compared item by item with B (docs/21 §2.4, docs/04 §5.13, H-230).
//!
//! | Step | What it does |
//! | --- | --- |
//! | [`readback_normalize`] | turns a value read from the extract into the INTERP value of the item's type |
//! | [`reconcile`] | places every extract row by its structural key, compares `interp_encode(B)` with `interp_encode(readback_normalize(read))` and counts the outcomes |
//!
//! **Classification (H-229).** A difference on an item a rule of the design
//! writes is a `RULE_EFFECT`, not a migration difference. Without an SDS every
//! other difference is `READBACK_MISMATCH` and blocks sign-off; it is never
//! accepted silently.
//!
//! **Only in V.** A casebook the migration did not write is listed, never
//! compared: it belongs to the target, not to B.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::canonical::{interp_encode, Value};
use crucible_core::contract::{ItemType, StudyDesign};

use crate::gate3::transform::BRow;
use crate::plan::contract::{ContractField, ContractView, FieldType};

/// A derivation rule of the design file (`rules[]`, `kind = derivation`):
/// its target, function and parameters. Only the functions CRUCIBLE can
/// recompute exactly are evaluated (`age_years`, `bmi`).
#[derive(Debug, Clone, PartialEq)]
pub struct DerivationRule {
    /// Rule id (`R01`).
    pub id: String,
    /// Target form.
    pub form: String,
    /// Target item.
    pub item: String,
    /// Function name.
    pub function: String,
    /// Parameters.
    pub params: BTreeMap<String, serde_json::Value>,
}

/// The derivation rules and target items the design file declares.
#[derive(Debug, Clone, Default)]
pub struct RuleCatalog {
    /// Targets of every derivation, as `(form, item_group, item)`.
    pub targets: BTreeSet<(String, String, String)>,
    /// The rules by `<form>.<item>`.
    pub by_item: BTreeMap<String, DerivationRule>,
    /// The rules by id.
    pub by_id: BTreeMap<String, DerivationRule>,
}

impl RuleCatalog {
    /// The rule that writes `form.item`, if any.
    pub fn rule_of(&self, form: &str, item: &str) -> Option<&DerivationRule> {
        self.by_item.get(&format!("{form}.{item}"))
    }
    /// The rule with an id.
    pub fn by_name(&self, id: &str) -> Option<&DerivationRule> {
        self.by_id.get(id)
    }
    /// The target set as the older callers expect.
    pub fn targets(&self) -> BTreeSet<(String, String, String)> {
        self.targets.clone()
    }
}

/// Reads the derivation rules of a CDE-like design file.
pub fn catalog_of_cde(bytes: &[u8]) -> Result<RuleCatalog, String> {
    let root: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "design: not JSON".to_string())?;
    let mut out = RuleCatalog::default();
    let Some(rules) = root.get("rules").and_then(serde_json::Value::as_array) else {
        return Ok(out);
    };
    for rule in rules {
        if rule.get("kind").and_then(serde_json::Value::as_str) != Some("derivation") {
            continue;
        }
        let Some(target) = rule.get("target") else {
            continue;
        };
        let text = |value: Option<&serde_json::Value>| {
            value
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let id = text(rule.get("id"));
        let form = text(target.get("form"));
        let item_group = text(target.get("item_group"));
        let item = text(target.get("item"));
        let function = text(rule.get("function"));
        let params = rule
            .get("params")
            .and_then(serde_json::Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if id.is_empty() || form.is_empty() || item.is_empty() {
            continue;
        }
        out.targets.insert((form.clone(), item_group, item.clone()));
        let parsed = DerivationRule {
            id: id.clone(),
            form: form.clone(),
            item: item.clone(),
            function,
            params,
        };
        out.by_item.insert(format!("{form}.{item}"), parsed.clone());
        out.by_id.insert(id, parsed);
    }
    Ok(out)
}

/// What a value read from the extract normalises to.
#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    /// The INTERP value of the item's type.
    Value(Value),
    /// The value cannot be verified; it is a mismatch, never assumed equal.
    Unverifiable,
    /// The read value is not a value of the item's type at all.
    Malformed,
}

/// The columns that place a row of the extract.
pub const KEY_COLUMNS: [&str; 9] = [
    "site",
    "subject",
    "event_group",
    "event_group_seq",
    "event",
    "form",
    "form_seq",
    "item_group",
    "item_group_seq",
];

/// The outcome of one comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// The value of B and the value read back encode identically.
    Equal,
    /// The values differ and no rule of the design writes the item.
    Mismatch,
    /// The values differ and a rule of the design writes the item (H-229).
    RuleEffect,
}

impl Outcome {
    /// The name of the outcome, as the report writes it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Outcome::Equal => "equal",
            Outcome::Mismatch => "READBACK_MISMATCH",
            Outcome::RuleEffect => "RULE_EFFECT",
        }
    }
}

/// One difference, with the address that produced it and **no cell value**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The structural key of the row, as `<site>|<subject>|…`.
    pub key: String,
    /// The item.
    pub item: String,
    /// The outcome.
    pub outcome: Outcome,
    /// Why the value could not be verified, when it could not.
    pub detail: &'static str,
}

/// One cell of the closure A -> B -> V (docs/04 section 5.13): what V holds
/// at the structural key its lineage names, and how it compares.
///
/// The leaf of the closure carries only the **digest** of `read_text`; the
/// text itself travels in the evidence file, like the cells of A and of B.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VCell {
    /// The structural key of the row, `<site>|<subject>|...`.
    pub key: String,
    /// The column of the extract: the item, or `<ITEM>__UNIT`.
    pub column: String,
    /// The identity of the row of B it comes from.
    pub b_id: String,
    /// The item of B it comes from.
    pub item: String,
    /// The outcome of the comparison.
    pub outcome: Outcome,
    /// The text read from the extract.
    pub read_text: String,
}

impl VCell {
    /// The digest of the text read; a leaf never carries a value.
    pub fn read_digest(&self) -> String {
        crucible_core::hash::Hash::of(self.read_text.as_bytes()).to_b3()
    }
}

/// The cells of the closure A → B → V, stored **row-major and compact**
/// (block 20b).
///
/// The key and the identity of a row are held once for all its cells and the
/// column names are interned, so a run of ten million cells holds about 35
/// bytes per cell instead of the ~230 a `VCell` costs. The cells come out in
/// `(key, column)` order, which is the order the closure and `verifier-py`
/// walk them in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellStore {
    /// The column names, by id: `(column, item)`.
    names: Vec<(String, String)>,
    /// The rows, each with its cells: `(key, b_id, cells)`.
    rows: Vec<RowCells>,
}

/// One row of the store with its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RowCells {
    key: String,
    b_id: String,
    cells: Vec<(u32, Outcome, Box<str>)>,
}

impl CellStore {
    /// The id of a `(column, item)` pair.
    fn name_id(&mut self, column: &str, item: &str) -> u32 {
        if let Some(index) = self
            .names
            .iter()
            .position(|(name, other)| name == column && other == item)
        {
            return index as u32;
        }
        self.names.push((column.to_string(), item.to_string()));
        (self.names.len() - 1) as u32
    }

    /// One cell of the row `key`; the cells of a row are added one after the
    /// other.
    pub fn push(
        &mut self,
        key: &str,
        b_id: &str,
        column: &str,
        item: &str,
        outcome: Outcome,
        read_text: &str,
    ) {
        let name = self.name_id(column, item);
        match self.rows.last_mut() {
            Some(row) if row.key == key && row.b_id == b_id => {
                row.cells.push((name, outcome, read_text.into()));
            }
            _ => self.rows.push(RowCells {
                key: key.to_string(),
                b_id: b_id.to_string(),
                cells: vec![(name, outcome, read_text.into())],
            }),
        }
    }

    /// The number of cells.
    pub fn len(&self) -> usize {
        self.rows.iter().map(|row| row.cells.len()).sum()
    }

    /// `true` when no cell was stored.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Orders the rows by key and the cells of a row by column.
    pub fn sort(&mut self) {
        self.rows.sort_by(|left, right| left.key.cmp(&right.key));
        let names = &self.names;
        for row in &mut self.rows {
            row.cells
                .sort_by(|left, right| names[left.0 as usize].0.cmp(&names[right.0 as usize].0));
        }
    }

    /// Every cell, in `(key, column)` order.
    pub fn iter(&self) -> impl Iterator<Item = VCell> + '_ {
        self.rows.iter().flat_map(move |row| {
            row.cells.iter().map(move |(name, outcome, text)| {
                let (column, item) = &self.names[*name as usize];
                VCell {
                    key: row.key.clone(),
                    column: column.clone(),
                    b_id: row.b_id.clone(),
                    item: item.clone(),
                    outcome: *outcome,
                    read_text: text.to_string(),
                }
            })
        })
    }

    /// The cells of the rows whose identity starts with `prefix`, in
    /// `(key, column)` order.
    pub fn iter_of<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = VCell> + 'a {
        self.rows
            .iter()
            .filter(move |row| row.b_id.starts_with(prefix))
            .flat_map(move |row| {
                row.cells.iter().map(move |(name, outcome, text)| {
                    let (column, item) = &self.names[*name as usize];
                    VCell {
                        key: row.key.clone(),
                        column: column.clone(),
                        b_id: row.b_id.clone(),
                        item: item.clone(),
                        outcome: *outcome,
                        read_text: text.to_string(),
                    }
                })
            })
    }
}

/// The differences a reconciliation keeps in memory; the counters are
/// complete, the list is a sample (a run of ten million values must not
/// accumulate ten million sentences).
pub const MAX_DIFFERENCES: usize = 10_000;

/// The result of the reconciliation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reconciliation {
    /// Values compared and equal. A **unit** cell is not a value: it is
    /// counted in `units_equal` (the vendor's item count and `EXPECTED.json`
    /// count item values only).
    pub equal: u64,
    /// Unit cells compared and equal.
    pub units_equal: u64,
    /// `READBACK_MISMATCH` values.
    pub mismatches: u64,
    /// `RULE_EFFECT` values: a value of B the target's rule changed.
    pub rule_effects: u64,
    /// Values the extract holds and B does not send, written by a rule of the
    /// design: the migration did not write them and the target computed them
    /// (`only_in_v` of `EXPECTED.json`, H-229).
    pub derived_only_in_v: u64,
    /// Rows of B that the extract does not hold.
    pub missing_in_v: u64,
    /// The values of the casebooks the load did not write.
    pub only_in_v_values: u64,
    /// Rows of the extract that B does not hold and that the migration wrote;
    /// a row of a casebook the migration did not write is `only_in_v` instead.
    pub unexpected_in_v: u64,
    /// Casebooks the migration did not write, listed and never compared.
    pub only_in_v: BTreeSet<String>,
    /// Rows of the extract whose casebook the migration did not write.
    pub only_in_v_rows: u64,
    /// Every difference, in `(key, item)` order.
    pub differences: Vec<Difference>,
    /// Every cell compared, in `(key, column)` order: the input of the
    /// closure A -> B -> V (docs/04 section 5.13).
    pub cells: CellStore,
    /// Rows compared per form.
    pub rows_by_form: BTreeMap<String, u64>,
    /// Values compared per form.
    pub cells_by_form: BTreeMap<String, u64>,
}

impl Reconciliation {
    /// `true` when nothing blocks the reconciliation.
    pub fn clean(&self) -> bool {
        self.mismatches == 0 && self.missing_in_v == 0 && self.unexpected_in_v == 0
    }
}

/// Which component of an item a value belongs to. A unit item holds a
/// **value** (a number at the item's scale) and a **unit** (a code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    /// The value of the item.
    Value,
    /// The unit code of a unit item.
    Unit,
}

/// The column of the extract that holds a component of an item: the item name,
/// or `<ITEM>__UNIT` for the unit (the layout the package writes).
pub fn column_of(item: &str, component: Component) -> String {
    match component {
        Component::Value => item.to_string(),
        Component::Unit => format!("{item}{}", crate::gate4::package::UNIT_SUFFIX),
    }
}

/// `readback_normalize` (docs/21 §2.4): the INTERP value of a text read from
/// the extract, for the type of its item.
///
/// An empty cell is `NULL`: the extract does not distinguish an absent value
/// from an empty one, and B never sends an empty value (docs/23 §4.1).
pub fn readback_normalize(text: &str, field: Option<&ContractField>, component: Component) -> Read {
    let Some(field) = field else {
        // No contract field: the value is compared as text, NFC.
        return Read::Value(Value::Text(crucible_core::canonical::nfc(text)));
    };
    if text.is_empty() {
        return Read::Value(Value::Null);
    }
    if component == Component::Unit {
        // Compared as the code; the extract exports codes (declared in the
        // readback adapter). No hyphen normalisation: a Unicode hyphen read
        // back is a real difference.
        return Read::Value(Value::Text(crucible_core::canonical::nfc(text)));
    }
    match field.data_type {
        FieldType::Text | FieldType::Codelist => {
            Read::Value(Value::Text(crucible_core::canonical::nfc(text)))
        }
        FieldType::UnitCodelist => {
            // The value of a unit item is a number at the item's scale; the
            // unit code is the `Unit` component.
            let scale = field.precision.unwrap_or(0);
            match parse_decimal_at_scale(text, scale) {
                Some((scale, value)) => Read::Value(Value::Decimal { scale, value }),
                None => Read::Malformed,
            }
        }
        FieldType::Boolean => match text {
            "true" => Read::Value(Value::Boolean(true)),
            "false" => Read::Value(Value::Boolean(false)),
            _ => Read::Malformed,
        },
        FieldType::Date => {
            if field.unknown_parts {
                // A date with unknown parts is read as text and validated
                // against the partial-date grammar; an imputed or numeric value
                // is not normalised away (docs/21 §2.4).
                return match parse_partial_date(text) {
                    Some(text) => Read::Value(Value::Text(text)),
                    None => Read::Malformed,
                };
            }
            match parse_date(text) {
                Some(days) => Read::Value(Value::Date(days)),
                None => Read::Malformed,
            }
        }
        FieldType::DateTime => match parse_instant(text) {
            Some((secs, nanos, offset_min)) => Read::Value(Value::Instant {
                secs,
                nanos,
                offset_min,
            }),
            None => Read::Malformed,
        },
        FieldType::Time => {
            // `HH:mm` or `HH:mm:ss`; the seconds must be zero (docs/21 §2.4).
            let parts: Vec<&str> = text.split(':').collect();
            if parts.len() < 2 || parts.len() > 3 {
                return Read::Malformed;
            }
            if parts[0].len() != 2 || parts[1].len() != 2 {
                return Read::Malformed;
            }
            if parts
                .iter()
                .any(|part| !part.bytes().all(|b| b.is_ascii_digit()))
            {
                return Read::Malformed;
            }
            if parts.len() == 3 && parts[2] != "00" {
                return Read::Malformed;
            }
            Read::Value(Value::Text(text.to_string()))
        }
        FieldType::Integer | FieldType::Decimal => {
            let scale = field.precision.unwrap_or(0);
            match parse_decimal_at_scale(text, scale) {
                Some((scale, value)) => Read::Value(Value::Decimal { scale, value }),
                None => Read::Malformed,
            }
        }
        FieldType::Binary | FieldType::Reference | FieldType::Json => Read::Unverifiable,
    }
}

/// The partial-date grammar of docs/21 §4.1: `yyyy-MM-dd`, `yyyy-MM-UN` or
/// `yyyy-UN-UN`. An unknown month with a known day is not a partial date.
fn parse_partial_date(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || !parts[0].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = parts[0].parse().ok()?;
    if !(1..=9999).contains(&year) {
        return None;
    }
    // The parts are two characters each, or the literal `UN`.
    for part in &parts[1..] {
        if *part != "UN" && (part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
    }
    match (parts[1], parts[2]) {
        ("UN", "UN") => Some(format!("{year:04}-UN-UN")),
        (month, "UN") => {
            let month: u32 = month.parse().ok()?;
            if !(1..=12).contains(&month) {
                return None;
            }
            Some(format!("{year:04}-{month:02}-UN"))
        }
        (month, day) => {
            let month: u32 = month.parse().ok()?;
            let day: u32 = day.parse().ok()?;
            if !(1..=12).contains(&month) || day < 1 {
                return None;
            }
            let days = crucible_core::timefmt::days_from_civil(year, month, day);
            if crucible_core::timefmt::civil_from_days(days) != (year, month, day) {
                return None;
            }
            Some(format!("{year:04}-{month:02}-{day:02}"))
        }
    }
}

/// `yyyy-MM-dd` → days since 1970-01-01; the proleptic Gregorian calendar
/// rejects a day that does not exist.
fn parse_date(text: &str) -> Option<i32> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return None;
    }
    let year: i64 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let day: u32 = parts[2].parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let days = crucible_core::timefmt::days_from_civil(year, month, day);
    if crucible_core::timefmt::civil_from_days(days) != (year, month, day) {
        return None;
    }
    i32::try_from(days).ok()
}

/// `yyyy-MM-ddTHH:mm[:ss]` at offset 0 → the instant.
fn parse_instant(text: &str) -> Option<(i64, u32, i16)> {
    let (date, time) = text.split_once('T')?;
    let days = parse_date(date)? as i64;
    // The zone of an instant at offset 0 may be written or not.
    let time = time.strip_suffix('Z').unwrap_or(time);
    let (time, nanos) = match time.split_once('.') {
        Some((time, fraction)) => {
            if fraction.is_empty()
                || fraction.len() > 9
                || !fraction.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            (time, format!("{fraction:0<9}").parse::<u32>().ok()?)
        }
        None => (time, 0),
    };
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let hour: i64 = parts[0].parse().ok()?;
    let minute: i64 = parts[1].parse().ok()?;
    let second: i64 = if parts.len() == 3 {
        parts[2].parse().ok()?
    } else {
        0
    };
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=59).contains(&second) {
        return None;
    }
    Some((
        days * 86_400 + hour * 3_600 + minute * 60 + second,
        nanos,
        0,
    ))
}

#[cfg(test)]
mod instant_tests {
    use super::parse_instant;

    #[test]
    fn an_instant_reads_the_same_with_and_without_its_zone() {
        let plain = parse_instant("2025-01-31T10:00:00").unwrap();
        assert_eq!(parse_instant("2025-01-31T10:00:00Z"), Some(plain));
        assert_eq!(
            parse_instant("2025-01-31T10:00:00.25Z"),
            Some((plain.0, 250_000_000, 0))
        );
        assert_eq!(parse_instant("2025-01-31T10:00:00."), None);
        assert_eq!(parse_instant("2025-01-31T10:00:00+02:00"), None);
    }
}

/// A decimal text at the item's scale; trailing zeros disappear because the
/// scale is the item's (docs/02 §A.4.1 rule 6b).
fn parse_decimal_at_scale(text: &str, scale: u8) -> Option<(u8, i128)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if rest.is_empty() {
        return None;
    }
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
    // The value is read at the item's scale, so trailing zeros disappear. A
    // fraction longer than the scale must have only zeros beyond it, otherwise
    // the read value is not the value of B and is never rounded away.
    let scale = scale as usize;
    if fraction.len() > scale && !fraction[scale..].bytes().all(|b| b == b'0') {
        return None;
    }
    let mut digits = String::from(integer);
    digits.push_str(&fraction[..fraction.len().min(scale)]);
    for _ in fraction.len()..scale {
        digits.push('0');
    }
    let mut value: i128 = digits.parse().ok()?;
    if negative {
        value = -value;
    }
    Some((scale as u8, value))
}

/// The identity of a row of B in the extract's key layout.
fn key_of(row: &BRow) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        row.key.site,
        row.key.subject,
        row.key.event_group,
        row.key.event_group_seq,
        row.key.event,
        row.key.form,
        row.key.form_seq,
        row.key.item_group,
        row.key.item_group_seq
    )
}

/// The key of an extract row, in the same layout.
fn key_of_cells(cells: &BTreeMap<String, String>) -> Option<String> {
    let mut parts = Vec::with_capacity(KEY_COLUMNS.len());
    for column in KEY_COLUMNS {
        let value = cells.get(column)?;
        if value.is_empty() {
            return None;
        }
        parts.push(value.clone());
    }
    Some(parts.join("|"))
}

/// The items a rule of the design writes, by `<form>.<item>` (H-229). The
/// event group and the event of an `ItemPath` are `*` for a rule, which
/// applies within a subject's casebook.
pub fn rule_written_items(design: &StudyDesign) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for rule in &design.rules {
        for path in &rule.writes {
            out.insert(format!("{}.{}", path.0[2], path.0[4]));
        }
    }
    out
}

/// Reconciles the study data extract with B.
///
/// * `extract` maps a file name (`DM.csv`) to its rows, each row a map from
///   column to the text read;
/// * `written_casebooks` are the `<site>|<subject>` the migration wrote; every
///   other casebook of the extract is `only_in_v` and is never compared;
/// * `rows` are the rows of B the package carried.
pub fn reconcile(
    design: &StudyDesign,
    contract: &ContractView,
    rows: &[BRow],
    extract: &BTreeMap<String, Vec<BTreeMap<String, String>>>,
    written_casebooks: &BTreeSet<String>,
    catalog: &RuleCatalog,
) -> Reconciliation {
    let references: Vec<&BRow> = rows.iter().collect();
    let extract_rows = extract.iter().flat_map(|(file, rows)| {
        let form = file.trim_end_matches(".csv").to_string();
        rows.iter().map(move |cells| (form.clone(), cells.clone()))
    });
    reconcile_rows(
        design,
        contract,
        &references,
        extract_rows,
        written_casebooks,
        &BTreeSet::new(),
        catalog,
        true,
    )
}

/// The reconciliation over a **stream** of rows of the extract: one row of one
/// form at a time, so a vault of ten million values never has to be in memory
/// (C_massive). `keep_cells` keeps the cells of the closure A -> B -> V; the
/// engine reads the counters and does not keep them.
#[allow(clippy::too_many_arguments)]
pub fn reconcile_rows<I>(
    design: &StudyDesign,
    contract: &ContractView,
    rows: &[&BRow],
    extract_rows: I,
    written_casebooks: &BTreeSet<String>,
    topup_casebooks: &BTreeSet<String>,
    catalog: &RuleCatalog,
    keep_cells: bool,
) -> Reconciliation
where
    I: Iterator<Item = (String, BTreeMap<String, String>)>,
{
    // An item a rule writes is known from two places: the SDS rules of the
    // design and the targets the design file itself declares. Either makes a
    // difference a `RULE_EFFECT` (H-229).
    let mut rule_written = rule_written_items(design);
    let targets = catalog.targets();
    for (form, _item_group, item) in &targets {
        rule_written.insert(format!("{form}.{item}"));
    }
    let mut out = Reconciliation::default();

    // The rows of B by key, and the keys already compared.
    let mut b_by_key: BTreeMap<String, &BRow> = BTreeMap::new();
    for row in rows {
        b_by_key.insert(key_of(row), *row);
    }

    // 1. Every row of the extract.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (form, cells) in extract_rows {
        let cells = &cells;
        {
            let Some(key) = key_of_cells(cells) else {
                continue;
            };
            let casebook = format!(
                "{}|{}",
                cells.get("site").cloned().unwrap_or_default(),
                cells.get("subject").cloned().unwrap_or_default()
            );
            if !written_casebooks.contains(&casebook)
                || (topup_casebooks.contains(&casebook) && !form.ends_with("SUPP"))
            {
                // The casebook belongs to the target, not to B — or the run
                // added only supplemental forms beside the site's casebook
                // (H-266): the forms the site entered were written by another
                // load (docs/23 §8.4).
                out.only_in_v.insert(casebook);
                out.only_in_v_rows += 1;
                out.only_in_v_values += cells
                    .iter()
                    .filter(|(column, text)| {
                        !KEY_COLUMNS.contains(&column.as_str())
                            && !column.ends_with("__UNIT")
                            && !text.is_empty()
                    })
                    .count() as u64;
                continue;
            }
            let Some(row) = b_by_key.get(&key) else {
                // Data the migration did not write inside a casebook it wrote.
                out.unexpected_in_v += 1;
                if out.differences.len() < MAX_DIFFERENCES {
                    out.differences.push(Difference {
                        key: key.clone(),
                        item: String::new(),
                        outcome: Outcome::Mismatch,
                        detail: "a row of the extract that B does not hold",
                    });
                }
                continue;
            };
            if !seen.insert(key.clone()) {
                // The extract holds the same instance twice.
                out.unexpected_in_v += 1;
                if out.differences.len() < MAX_DIFFERENCES {
                    out.differences.push(Difference {
                        key: key.clone(),
                        item: String::new(),
                        outcome: Outcome::Mismatch,
                        detail: "the extract holds the instance twice",
                    });
                }
                continue;
            }
            *out.rows_by_form.entry(form.clone()).or_insert(0) += 1;
            let object = contract.object(&row.key.form);
            // The items of the form, in design order: a unit item contributes
            // its unit column too.
            for (item, value) in &row.items {
                let component = if item.ends_with(":unit") {
                    Component::Unit
                } else {
                    Component::Value
                };
                let name = item.strip_suffix(":unit").unwrap_or(item);
                let field = object.and_then(|object| object.fields.get(name));
                let column = column_of(name, component);
                *out.cells_by_form.entry(form.clone()).or_insert(0) += 1;
                let read_text = cells.get(&column).cloned().unwrap_or_default();
                let read = match cells.get(&column) {
                    Some(text) => readback_normalize(text, field, component),
                    None => Read::Malformed,
                };
                let expected = match &read {
                    Read::Value(read) => {
                        // B holds the wire text of the item; the comparison is
                        // between INTERP encodings (docs/21 §2).
                        match wire_to_interp(value, field, component) {
                            Some(expected) => {
                                if interp_encode(&expected) == interp_encode(read) {
                                    if component == Component::Unit {
                                        out.units_equal += 1;
                                    } else {
                                        out.equal += 1;
                                    }
                                    None
                                } else {
                                    Some("the values differ")
                                }
                            }
                            None => Some("the value of B is not a value of the item's type"),
                        }
                    }
                    Read::Unverifiable => Some("the value cannot be verified"),
                    Read::Malformed => Some("the value read is not a value of the item's type"),
                };
                let mut cell_outcome = Outcome::Equal;
                if let Some(detail) = expected {
                    let written_by_rule = rule_written.contains(&format!("{form}.{name}"))
                        || field.is_some_and(|field| field.derived);
                    // A rule explains a difference only when its recomputed
                    // value equals what V holds (second audit item 3).
                    let rule = catalog.rule_of(&form, name);
                    let explained = written_by_rule
                        && rule.is_some_and(|rule| rule_explains(rule, cells, &read, field));
                    cell_outcome = if explained {
                        out.rule_effects += 1;
                        Outcome::RuleEffect
                    } else {
                        out.mismatches += 1;
                        Outcome::Mismatch
                    };
                    let detail = if written_by_rule && !explained {
                        "a rule-written item whose value the rule does not explain"
                    } else {
                        detail
                    };
                    if out.differences.len() < MAX_DIFFERENCES {
                        out.differences.push(Difference {
                            key: key.clone(),
                            item: column.clone(),
                            outcome: cell_outcome,
                            detail,
                        });
                    }
                }
                if keep_cells {
                    out.cells
                        .push(&key, &row.b_id, &column, name, cell_outcome, &read_text);
                }
            }
            // A value the extract holds and B does not send. When the design
            // says the item is derived, or a rule of the design writes it, the
            // target computed it: that is a `RULE_EFFECT`, not a migration
            // difference (H-229). Anything else is a mismatch.
            if let Some(object) = object {
                for (column, text) in cells {
                    if KEY_COLUMNS.contains(&column.as_str()) {
                        continue;
                    }
                    let Some(field) = object.fields.get(column) else {
                        continue;
                    };
                    if row.items.contains_key(column) || text.is_empty() {
                        continue;
                    }
                    let written_by_rule =
                        field.derived || rule_written.contains(&format!("{form}.{column}"));
                    let rule = catalog.rule_of(&form, column);
                    let read = readback_normalize(text, Some(field), Component::Value);
                    let explained = written_by_rule
                        && rule.is_some_and(|rule| rule_explains(rule, cells, &read, Some(field)));
                    let outcome = if explained {
                        out.derived_only_in_v += 1;
                        Outcome::RuleEffect
                    } else {
                        out.mismatches += 1;
                        Outcome::Mismatch
                    };
                    *out.cells_by_form.entry(form.clone()).or_insert(0) += 1;
                    if out.differences.len() < MAX_DIFFERENCES {
                        out.differences.push(Difference {
                            key: key.clone(),
                            item: column.clone(),
                            outcome,
                            detail: if explained {
                                "a value the target's rule computed, recomputed equal"
                            } else if written_by_rule {
                                "a rule-written item whose value the rule does not explain"
                            } else {
                                "the target holds a value B did not send"
                            },
                        });
                    }
                    if keep_cells {
                        out.cells
                            .push(&key, &row.b_id, column, column, outcome, text);
                    }
                }
            }
        }
    }

    // 2. Every row of B the extract does not hold.
    for key in b_by_key.keys() {
        if seen.contains(key) {
            continue;
        }
        out.missing_in_v += 1;
        if out.differences.len() < MAX_DIFFERENCES {
            out.differences.push(Difference {
                key: key.clone(),
                item: String::new(),
                outcome: Outcome::Mismatch,
                detail: "a row of B that the extract does not hold",
            });
        }
    }
    out.differences.sort_by(|left, right| {
        left.key
            .cmp(&right.key)
            .then_with(|| left.item.cmp(&right.item))
            .then_with(|| left.outcome.cmp(&right.outcome))
    });
    out.cells.sort();
    out
}

/// `true` when `rule` recomputes exactly the value V holds for this row.
fn rule_explains(
    rule: &DerivationRule,
    cells: &BTreeMap<String, String>,
    read: &Read,
    field: Option<&ContractField>,
) -> bool {
    let Read::Value(value) = read else {
        return false;
    };
    let Some(expected) = rule_expected_text(rule, cells) else {
        return false;
    };
    match readback_normalize(&expected, field, Component::Value) {
        Read::Value(normalized) => {
            crucible_core::canonical::interp_encode(&normalized)
                == crucible_core::canonical::interp_encode(value)
        }
        _ => false,
    }
}

/// The value a derivation rule computes from the cells of a row, as the text
/// the extract would hold. Only `age_years` and `bmi` are evaluated.
fn rule_expected_text(rule: &DerivationRule, cells: &BTreeMap<String, String>) -> Option<String> {
    let param = |name: &str| {
        rule.params
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    match rule.function.as_str() {
        "age_years" => {
            let from = param("from")?;
            let to = param("to")?;
            let birth = parse_iso_day(cells.get(&from)?)?;
            let reference = parse_iso_day(cells.get(&to)?)?;
            let age = reference.0
                - birth.0
                - if (reference.1, reference.2) < (birth.1, birth.2) {
                    1
                } else {
                    0
                };
            Some(age.to_string())
        }
        "bmi" => {
            let weight_item = param("weight")?;
            let height_item = param("height")?;
            let weight_unit = cells
                .get(&format!("{weight_item}__UNIT"))
                .map(String::as_str)
                .unwrap_or("");
            let height_unit = cells
                .get(&format!("{height_item}__UNIT"))
                .map(String::as_str)
                .unwrap_or("");
            if !weight_unit.is_empty() && weight_unit != "KG" {
                return None;
            }
            if !height_unit.is_empty() && height_unit != "CM" {
                return None;
            }
            let scale = rule
                .params
                .get("scale")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1) as i128;
            let rounding = param("rounding").unwrap_or_else(|| "HALF_UP".to_string());
            if rounding != "HALF_UP" {
                return None;
            }
            let (weight_value, weight_scale) = parse_decimal_exact(cells.get(&weight_item)?)?;
            let (height_value, height_scale) = parse_decimal_exact(cells.get(&height_item)?)?;
            if height_value <= 0 {
                return None;
            }
            // bmi = weight / (height / 100)^2 = weight * 10000 / height^2,
            // exact rational in i128.
            let mut numerator = weight_value
                .checked_mul(10_000)?
                .checked_mul(pow10(2 * height_scale)?)?;
            let mut denominator = height_value.checked_mul(height_value)?;
            if weight_scale > 0 {
                denominator = denominator.checked_mul(pow10(weight_scale)?)?;
            }
            // Round to `scale` decimals, HALF_UP (non-negative values).
            let factor = pow10(scale)?;
            numerator = numerator.checked_mul(factor)?;
            let rounded =
                numerator.checked_mul(2)?.checked_add(denominator)? / denominator.checked_mul(2)?;
            Some(format_scaled(rounded, scale as u32))
        }
        _ => None,
    }
}

fn pow10(exponent: i128) -> Option<i128> {
    let mut out: i128 = 1;
    for _ in 0..exponent {
        out = out.checked_mul(10)?;
    }
    Some(out)
}

fn parse_decimal_exact(text: &str) -> Option<(i128, i128)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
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
    let digits = format!("{integer}{fraction}");
    let value: i128 = digits.parse().ok()?;
    Some((
        if negative { -value } else { value },
        fraction.len() as i128,
    ))
}

fn format_scaled(value: i128, scale: u32) -> String {
    if scale == 0 {
        return value.to_string();
    }
    let factor = 10i128.pow(scale);
    let whole = value / factor;
    let fraction = (value % factor).abs();
    format!("{whole}.{fraction:0width$}", width = scale as usize)
}

fn parse_iso_day(text: &str) -> Option<(i64, u32, u32)> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    if !parts
        .iter()
        .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let year: i64 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let day: u32 = parts[2].parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = crucible_core::timefmt::days_from_civil(year, month, day);
    if crucible_core::timefmt::civil_from_days(days) != (year, month, day) {
        return None;
    }
    Some((year, month, day))
}

/// The INTERP value of a wire text of B, for the type of its item.
fn wire_to_interp(
    text: &str,
    field: Option<&ContractField>,
    component: Component,
) -> Option<Value> {
    let Some(field) = field else {
        return Some(Value::Text(text.to_string()));
    };
    if text.is_empty() {
        return Some(Value::Null);
    }
    if component == Component::Unit {
        return Some(Value::Text(text.to_string()));
    }
    match field.data_type {
        FieldType::Text | FieldType::Codelist | FieldType::Time => {
            Some(Value::Text(text.to_string()))
        }
        FieldType::UnitCodelist => {
            let scale = field.precision.unwrap_or(0);
            parse_decimal_at_scale(text, scale)
                .map(|(scale, value)| Value::Decimal { scale, value })
        }
        FieldType::Boolean => match text {
            "true" => Some(Value::Boolean(true)),
            "false" => Some(Value::Boolean(false)),
            _ => None,
        },
        FieldType::Date => {
            if field.unknown_parts {
                return parse_partial_date(text).map(Value::Text);
            }
            parse_date(text).map(Value::Date)
        }
        FieldType::DateTime => {
            parse_instant(text).map(|(secs, nanos, offset_min)| Value::Instant {
                secs,
                nanos,
                offset_min,
            })
        }
        FieldType::Integer | FieldType::Decimal => {
            let scale = field.precision.unwrap_or(0);
            parse_decimal_at_scale(text, scale)
                .map(|(scale, value)| Value::Decimal { scale, value })
        }
        FieldType::Binary | FieldType::Reference | FieldType::Json => None,
    }
}

/// The rows of one CSV file of the study data extract, read **one at a time**
/// (RFC 4180, UTF-8, `\n` or `\r\n`, no BOM).
///
/// A vault of ten million values cannot be read into a `Vec` of rows; the
/// iterator keeps one field and one record in memory (C_massive).
#[derive(Debug)]
pub struct CsvRows {
    reader: std::io::BufReader<std::fs::File>,
    chunk: Vec<u8>,
    position: usize,
    filled: usize,
    finished: bool,
    header: Option<Vec<String>>,
    record: Vec<String>,
    field: Vec<u8>,
    quoted: bool,
    pending_quote: bool,
    skip_lf: bool,
}

impl CsvRows {
    /// Opens a file of the extract; the header is read with the first record.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
        Ok(CsvRows {
            reader: std::io::BufReader::with_capacity(1 << 16, file),
            chunk: vec![0u8; 1 << 16],
            position: 0,
            filled: 0,
            finished: false,
            header: None,
            record: Vec::new(),
            field: Vec::new(),
            quoted: false,
            pending_quote: false,
            skip_lf: false,
        })
    }

    /// Reads the next record, or `None` at the end of the file.
    fn next_record(&mut self) -> Result<Option<Vec<String>>, String> {
        loop {
            if self.position == self.filled {
                if self.finished {
                    if !self.field.is_empty() || !self.record.is_empty() {
                        self.record.push(take_field(&mut self.field)?);
                        return Ok(Some(std::mem::take(&mut self.record)));
                    }
                    return Ok(None);
                }
                let read = std::io::Read::read(&mut self.reader, &mut self.chunk)
                    .map_err(|error| error.to_string())?;
                if read == 0 {
                    self.finished = true;
                    continue;
                }
                self.position = 0;
                self.filled = read;
            }
            let byte = self.chunk[self.position];
            self.position += 1;
            if self.pending_quote {
                self.pending_quote = false;
                if byte == b'"' {
                    self.field.push(b'"');
                    continue;
                }
                self.quoted = false;
            }
            if self.quoted {
                if byte == b'"' {
                    self.pending_quote = true;
                } else {
                    self.field.push(byte);
                }
                continue;
            }
            match byte {
                b'"' => self.quoted = true,
                b',' => self.record.push(take_field(&mut self.field)?),
                b'\r' => {
                    self.skip_lf = true;
                    self.record.push(take_field(&mut self.field)?);
                    return Ok(Some(std::mem::take(&mut self.record)));
                }
                b'\n' => {
                    if self.skip_lf {
                        self.skip_lf = false;
                        continue;
                    }
                    self.record.push(take_field(&mut self.field)?);
                    return Ok(Some(std::mem::take(&mut self.record)));
                }
                other => self.field.push(other),
            }
        }
    }
}

/// The field read so far, as text.
fn take_field(field: &mut Vec<u8>) -> Result<String, String> {
    let bytes = std::mem::take(field);
    String::from_utf8(bytes).map_err(|_| "a field of the file is not UTF-8".to_string())
}

impl Iterator for CsvRows {
    type Item = Result<BTreeMap<String, String>, String>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let record = match self.next_record() {
                Ok(Some(record)) => record,
                Ok(None) => return None,
                Err(error) => return Some(Err(error)),
            };
            if self.header.is_none() {
                if record.len() == 1 && record[0].is_empty() {
                    return None;
                }
                self.header = Some(record);
                continue;
            }
            if record.len() == 1 && record[0].is_empty() {
                continue;
            }
            let header = self.header.as_ref().cloned().unwrap_or_default();
            let mut cells = BTreeMap::new();
            for (index, name) in header.iter().enumerate() {
                cells.insert(name.clone(), record.get(index).cloned().unwrap_or_default());
            }
            return Some(Ok(cells));
        }
    }
}

/// Reads one CSV file of the study data extract (RFC 4180, UTF-8, `\n` or
/// `\r\n`, no BOM) into rows of column → text.
///
/// The layout of the extract is declared by the readback adapter: the first
/// record is the header, and the hierarchy columns are the ones of
/// [`KEY_COLUMNS`]. A file whose header is empty yields no row.
pub fn read_csv(bytes: &[u8]) -> Result<Vec<BTreeMap<String, String>>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is not UTF-8".to_string())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' => quoted = true,
            ',' => {
                record.push(std::mem::take(&mut field));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            '\n' => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            other => field.push(other),
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    let mut iter = records.into_iter();
    let Some(header) = iter.next() else {
        return Ok(Vec::new());
    };
    if header.len() == 1 && header[0].is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for row in iter {
        if row.len() == 1 && row[0].is_empty() {
            continue;
        }
        let mut cells = BTreeMap::new();
        for (index, name) in header.iter().enumerate() {
            cells.insert(name.clone(), row.get(index).cloned().unwrap_or_default());
        }
        out.push(cells);
    }
    Ok(out)
}

/// The item type of a design item, for the callers that need it.
pub fn item_type_of(design: &StudyDesign, form: &str, item: &str) -> Option<ItemType> {
    design
        .forms
        .iter()
        .find(|entry| entry.name == form)?
        .item_groups
        .iter()
        .flat_map(|group| group.items.iter())
        .find(|entry| entry.name == item)
        .map(|entry| entry.item_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The compact store yields the cells in `(key, column)` order, with the
    /// key and the identity of a row shared by its cells (block 20b).
    #[test]
    fn the_cell_store_keeps_the_cells_in_key_then_column_order() {
        let mut store = CellStore::default();
        // Two rows, added out of order, with two columns each.
        store.push(
            "s1|S2",
            "VS#VS:1.0",
            "WEIGHT",
            "WEIGHT",
            Outcome::Equal,
            "72.4",
        );
        store.push(
            "s1|S2",
            "VS#VS:1.0",
            "VSTIM",
            "VSTIM",
            Outcome::Equal,
            "2024-01-01",
        );
        store.push(
            "s1|S1",
            "VS#VS:0.0",
            "WEIGHT",
            "WEIGHT",
            Outcome::RuleEffect,
            "70",
        );
        store.push(
            "s1|S1",
            "VS#VS:0.0",
            "VSTIM",
            "VSTIM",
            Outcome::Equal,
            "2024-01-02",
        );
        assert_eq!(store.len(), 4);
        store.sort();
        let cells: Vec<(String, String, String, String)> = store
            .iter()
            .map(|cell| (cell.key, cell.column, cell.b_id, cell.read_text))
            .collect();
        assert_eq!(
            cells,
            vec![
                (
                    "s1|S1".to_string(),
                    "VSTIM".to_string(),
                    "VS#VS:0.0".to_string(),
                    "2024-01-02".to_string()
                ),
                (
                    "s1|S1".to_string(),
                    "WEIGHT".to_string(),
                    "VS#VS:0.0".to_string(),
                    "70".to_string()
                ),
                (
                    "s1|S2".to_string(),
                    "VSTIM".to_string(),
                    "VS#VS:1.0".to_string(),
                    "2024-01-01".to_string()
                ),
                (
                    "s1|S2".to_string(),
                    "WEIGHT".to_string(),
                    "VS#VS:1.0".to_string(),
                    "72.4".to_string()
                ),
            ]
        );
        // The cells of one pair, by the prefix of the identity of B.
        let of_pair: Vec<String> = store
            .iter_of("VS#VS:1")
            .map(|cell| cell.read_text)
            .collect();
        assert_eq!(of_pair, vec!["2024-01-01".to_string(), "72.4".to_string()]);
        assert!(store.iter_of("DM#DM:").next().is_none());
    }

    fn field(data_type: FieldType, precision: Option<u8>) -> ContractField {
        ContractField {
            name: "X".to_string(),
            data_type,
            length: None,
            precision,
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
    fn a_rule_explains_only_the_value_it_recomputes() {
        let mut params = BTreeMap::new();
        params.insert("from".to_string(), serde_json::json!("BRTHDAT"));
        params.insert("to".to_string(), serde_json::json!("RFICDAT"));
        let age = DerivationRule {
            id: "R01".to_string(),
            form: "DM".to_string(),
            item: "AGE".to_string(),
            function: "age_years".to_string(),
            params,
        };
        let cells: BTreeMap<String, String> = [
            ("BRTHDAT".to_string(), "1980-05-10".to_string()),
            ("RFICDAT".to_string(), "2024-05-09".to_string()),
        ]
        .into_iter()
        .collect();
        let field = field(FieldType::Integer, Some(0));
        let good = readback_normalize("43", Some(&field), Component::Value);
        let wrong = readback_normalize("99", Some(&field), Component::Value);
        assert!(rule_explains(&age, &cells, &good, Some(&field)));
        assert!(!rule_explains(&age, &cells, &wrong, Some(&field)));
        // A malformed value is not explained either.
        assert!(!rule_explains(&age, &cells, &Read::Malformed, Some(&field)));
    }

    #[test]
    fn a_bmi_rule_recomputes_the_rounded_value() {
        let mut params = BTreeMap::new();
        params.insert("weight".to_string(), serde_json::json!("WEIGHT"));
        params.insert("height".to_string(), serde_json::json!("HEIGHT"));
        params.insert("scale".to_string(), serde_json::json!(1));
        params.insert("rounding".to_string(), serde_json::json!("HALF_UP"));
        let bmi = DerivationRule {
            id: "R02".to_string(),
            form: "VS".to_string(),
            item: "BMI".to_string(),
            function: "bmi".to_string(),
            params,
        };
        let cells: BTreeMap<String, String> = [
            ("WEIGHT".to_string(), "70.0".to_string()),
            ("HEIGHT".to_string(), "175.0".to_string()),
        ]
        .into_iter()
        .collect();
        let field = field(FieldType::Decimal, Some(1));
        let good = readback_normalize("22.9", Some(&field), Component::Value);
        let wrong = readback_normalize("99.0", Some(&field), Component::Value);
        assert!(rule_explains(&bmi, &cells, &good, Some(&field)));
        assert!(!rule_explains(&bmi, &cells, &wrong, Some(&field)));
    }

    #[test]
    fn an_empty_cell_reads_as_null() {
        assert_eq!(
            readback_normalize("", Some(&field(FieldType::Text, None)), Component::Value),
            Read::Value(Value::Null)
        );
    }

    #[test]
    fn a_number_is_read_at_the_scale_of_the_item() {
        let field = field(FieldType::Decimal, Some(1));
        assert_eq!(
            readback_normalize("4.30", Some(&field), Component::Value),
            Read::Value(Value::Decimal {
                scale: 1,
                value: 43
            })
        );
        // A fraction longer than the scale with a non-zero tail is not the
        // value of B: it is malformed, never rounded away.
        assert_eq!(
            readback_normalize("4.35", Some(&field), Component::Value),
            Read::Malformed
        );
    }

    #[test]
    fn an_impossible_date_is_malformed() {
        let field = field(FieldType::Date, None);
        assert_eq!(
            readback_normalize("2025-02-31", Some(&field), Component::Value),
            Read::Malformed
        );
        assert!(matches!(
            readback_normalize("2025-02-28", Some(&field), Component::Value),
            Read::Value(Value::Date(_))
        ));
    }

    #[test]
    fn a_time_with_seconds_is_malformed() {
        let field = field(FieldType::Time, None);
        assert_eq!(
            readback_normalize("11:52", Some(&field), Component::Value),
            Read::Value(Value::Text("11:52".to_string()))
        );
        assert_eq!(
            readback_normalize("11:52:30", Some(&field), Component::Value),
            Read::Malformed
        );
        assert_eq!(
            readback_normalize("11:52:00", Some(&field), Component::Value),
            Read::Value(Value::Text("11:52:00".to_string()))
        );
    }

    #[test]
    fn a_checkbox_is_a_boolean() {
        let field = field(FieldType::Boolean, None);
        assert_eq!(
            readback_normalize("true", Some(&field), Component::Value),
            Read::Value(Value::Boolean(true))
        );
        assert_eq!(
            readback_normalize("1", Some(&field), Component::Value),
            Read::Malformed
        );
    }
}
