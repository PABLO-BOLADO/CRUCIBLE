//! The triage of a source column that no item of the design carries
//! (docs/04 §2.17.5, docs/23 §3.3-§3.5, docs/03 §2.3-§2.4, H-249).
//!
//! **D16: no source data is lost.** Every column of A that the plan does not
//! map ends in exactly one `SourceOutcome`, and `NO_INFORMATION` is only
//! reachable with a **proof over 100 % of the rows**:
//!
//! | Class | Proven when | Outcome |
//! | --- | --- | --- |
//! | `EMPTY` | every cell is null, empty or whitespace | `NO_INFORMATION` |
//! | `REDUNDANT` | on every row it equals a declared deterministic function of `MAPPED` columns | `NO_INFORMATION` |
//! | `TECHNICAL` | its name is in the source profile's closed list of system metadata | `NO_INFORMATION` |
//! | `CLINICAL` | none of the above | exhaustive search, then `MAPPED` or `NEW_ITEM` |
//!
//! **One counter-example and the column is not redundant** (docs/23 §3.5). A
//! declared function that this module cannot evaluate is **not provable**, so
//! the column stays `CLINICAL`: the conservative reading, which can only lead to
//! more protection (docs/03 §2.4).

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::canonical::RawValue;
use crucible_core::taxonomy::TriageClass;
use serde::{Deserialize, Serialize};

/// The closed list of system metadata of the `generic_odm` source profile
/// (H-255, `testdata/gen/crucible_testdata/profiles.py`).
pub const GENERIC_ODM_TECHNICAL: [&str; 7] = [
    "LSTCHGDT", "LSTCHGBY", "FRMSTAT", "SIGNFL", "LOCKFL", "RECORDID", "ACCSNUM",
];

/// A declared deterministic function of `MAPPED` columns (docs/23 §3.5).
///
/// The set is **closed**: a function of any other kind is not provable here, so
/// the column that declares it stays `CLINICAL`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeclaredFunction {
    /// The column holds one value on every row.
    Constant,
    /// The column equals another column of the **same row**.
    Copy {
        /// The column, `"<dataset>.<column>"`.
        of: String,
    },
    /// The column equals a table lookup of another column of the same row.
    Decode {
        /// The column, `"<dataset>.<column>"`.
        of: String,
        /// Source value → decoded text.
        table: BTreeMap<String, String>,
    },
    /// The column equals another column of **another dataset**, joined on the
    /// declared key.
    CopyJoined {
        /// The column of the other dataset, `"<dataset>.<column>"`.
        of: String,
        /// The join columns, in order; the same names in both datasets.
        join: Vec<String>,
    },
    /// The column is a flag that is set exactly when a row of another dataset
    /// matches.
    FlagIfExists {
        /// The column of the other dataset that is compared.
        of: String,
        /// The value it must hold.
        equals: String,
        /// The join columns, in order.
        join: Vec<String>,
        /// The text written when a row matches.
        true_value: String,
        /// The text written when no row matches.
        false_value: String,
    },
    /// The column is the 1-based rank of the row inside a group, in the order
    /// the extract gives the rows (`row_ordinal`).
    Rank {
        /// The columns that form the group.
        by: Vec<String>,
    },
    /// Anything else the template declares. **Not provable here.**
    #[serde(other)]
    Unsupported,
}

impl DeclaredFunction {
    /// `true` when this module can evaluate the function.
    pub fn is_provable(&self) -> bool {
        !matches!(self, DeclaredFunction::Unsupported)
    }

    /// The other columns of the same row the function reads, qualified
    /// (`<dataset>.<column>`). The rows a triage reads carry only these, so a
    /// table of millions of rows does not hold a copy of every column per cell
    /// (block 20b).
    ///
    /// `dataset` is the dataset of the **row**: the join columns of a
    /// `copy_joined` / `flag_if_exists` are declared bare ("the same names in
    /// both datasets") and the proof reads them as `<dataset>.<name>`, so they
    /// are qualified here. `of` and the `by` of a `rank` are declared qualified
    /// already and are returned as they are.
    pub fn columns_read_in(&self, dataset: &str) -> Vec<String> {
        match self {
            DeclaredFunction::Copy { of } => vec![of.clone()],
            DeclaredFunction::Decode { of, .. } => vec![of.clone()],
            DeclaredFunction::CopyJoined { of, join }
            | DeclaredFunction::FlagIfExists { of, join, .. } => {
                let mut out = vec![of.clone()];
                out.extend(join.iter().map(|name| format!("{dataset}.{name}")));
                out
            }
            DeclaredFunction::Rank { by } => by.clone(),
            DeclaredFunction::Constant | DeclaredFunction::Unsupported => Vec::new(),
        }
    }

    /// A value-free description for the loss register.
    pub fn describe(&self) -> String {
        match self {
            DeclaredFunction::Constant => "one value on every row".to_string(),
            DeclaredFunction::Copy { of } => format!("copy of {of}"),
            DeclaredFunction::Decode { of, .. } => format!("decode of {of}"),
            DeclaredFunction::CopyJoined { of, join } => {
                format!("copy of {of} joined on {}", join.join(", "))
            }
            DeclaredFunction::FlagIfExists { of, equals, .. } => {
                format!("flag set exactly when {of} = {equals} exists")
            }
            DeclaredFunction::Rank { by } => {
                format!(
                    "rank of the row within ({}) in source row order",
                    by.join(", ")
                )
            }
            DeclaredFunction::Unsupported => {
                "a declared function this engine cannot evaluate".to_string()
            }
        }
    }
}

/// The proof of a triage class (docs/23 §3.5, docs/20 §11.7 `triage.checks`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    /// The kind of proof.
    pub kind: String,
    /// Rows checked; always 100 % of the rows of the column.
    pub rows_checked: u64,
    /// Rows that contradict the claim. `0` for a proven class.
    pub counter_examples: u64,
    /// A value-free description of what was checked.
    pub function: Option<String>,
}

impl Proof {
    /// The digest of the proof, over its canonical form.
    pub fn hash(&self) -> String {
        let value = crucible_core::jcs::to_value(self).unwrap_or_default();
        let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
        crucible_core::hash::Hash::of(&bytes).to_b3()
    }
}

/// The triage of one column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Triage {
    /// The class.
    pub class: TriageClass,
    /// The proof; `None` for `CLINICAL`, which asserts nothing.
    pub proof: Option<Proof>,
}

impl Triage {
    /// The digest of the proof, or `None` for `CLINICAL`.
    pub fn proof_hash(&self) -> Option<String> {
        self.proof.as_ref().map(Proof::hash)
    }

    /// `true` when the class proves that the column carries no information.
    pub fn proves_no_information(&self) -> bool {
        self.class.proves_no_information()
    }
}

/// The rows a triage reads: the column's cells in `row_ordinal` order, with the
/// other columns of the same row.
#[derive(Debug, Clone, PartialEq)]
pub struct TriageRow {
    /// The ordinal of the row in its object.
    pub row_ordinal: u64,
    /// The value of the triaged column.
    pub value: RawValue,
    /// The other columns of the row, by `"<dataset>.<column>"`.
    pub others: BTreeMap<String, RawValue>,
    /// The triaged column, without the dataset prefix.
    pub column: String,
    /// The dataset of the row.
    pub dataset: String,
}

/// `true` when the cell carries nothing: null, empty or whitespace only
/// (docs/02 §A.4 INTERP classes).
pub fn is_empty_cell(value: &RawValue) -> bool {
    match value {
        RawValue::Null => true,
        RawValue::Text(text) => {
            text.is_empty() || crucible_core::canonical::is_whitespace_only(text)
        }
        _ => false,
    }
}

/// The comparison key of a value for an equality proof: the canonical bytes,
/// with the empty classes folded together.
fn same(left: &RawValue, right: &RawValue) -> bool {
    if is_empty_cell(left) && is_empty_cell(right) {
        return true;
    }
    crucible_core::canonical::raw_encode(left) == crucible_core::canonical::raw_encode(right)
}

fn text_of(value: &RawValue) -> Option<&str> {
    match value {
        RawValue::Text(text) => Some(text.as_str()),
        _ => None,
    }
}

/// Triages a column as `EMPTY`, over 100 % of its cells.
pub fn triage_empty<'a, I>(rows: I) -> Triage
where
    I: IntoIterator<Item = &'a TriageRow>,
{
    let mut checked = 0u64;
    let mut counter = 0u64;
    for row in rows {
        checked += 1;
        if !is_empty_cell(&row.value) {
            counter += 1;
        }
    }
    if counter > 0 {
        return Triage {
            class: TriageClass::Clinical,
            proof: None,
        };
    }
    Triage {
        class: TriageClass::Empty,
        proof: Some(Proof {
            kind: "all_empty".to_string(),
            rows_checked: checked,
            counter_examples: 0,
            function: None,
        }),
    }
}

/// Triages a column as `REDUNDANT` against a declared function, over 100 % of
/// its rows. One counter-example and the column is `CLINICAL`.
pub fn triage_redundant<'a, I>(
    rows: I,
    function: &DeclaredFunction,
    others: &BTreeMap<String, Vec<BTreeMap<String, RawValue>>>,
    ordinals: &BTreeMap<String, Vec<u64>>,
) -> Triage
where
    I: IntoIterator<Item = &'a TriageRow> + Clone,
{
    if !function.is_provable() {
        return Triage {
            class: TriageClass::Clinical,
            proof: None,
        };
    }
    let mut checked = 0u64;
    let mut counter = 0u64;

    match function {
        DeclaredFunction::Constant => {
            let mut first: Option<&RawValue> = None;
            for row in rows {
                checked += 1;
                match first {
                    None => first = Some(&row.value),
                    Some(value) => {
                        if !same(value, &row.value) {
                            counter += 1;
                        }
                    }
                }
            }
        }
        DeclaredFunction::Copy { of } => {
            for row in rows {
                checked += 1;
                match row.others.get(of) {
                    Some(other) => {
                        if !same(&row.value, other) {
                            counter += 1;
                        }
                    }
                    None => counter += 1,
                }
            }
        }
        DeclaredFunction::Decode { of, table } => {
            for row in rows {
                checked += 1;
                let expected = row
                    .others
                    .get(of)
                    .and_then(text_of)
                    .and_then(|text| table.get(text));
                match expected {
                    Some(expected) => {
                        if text_of(&row.value) != Some(expected.as_str()) {
                            counter += 1;
                        }
                    }
                    None => {
                        // A value the table does not decode is not a proof of
                        // anything; an empty cell decodes to nothing.
                        if !is_empty_cell(&row.value) {
                            counter += 1;
                        }
                    }
                }
            }
        }
        DeclaredFunction::CopyJoined { of, join }
        | DeclaredFunction::FlagIfExists { of, join, .. } => {
            let is_flag = matches!(function, DeclaredFunction::FlagIfExists { .. });
            let (dataset, column) = split_qualified(of);
            let index = match others.get(dataset) {
                Some(index) => index,
                None => {
                    return Triage {
                        class: TriageClass::Clinical,
                        proof: None,
                    }
                }
            };
            // The lookup: join key → the value of `of` (or its presence).
            let mut lookup: BTreeMap<Vec<u8>, Option<String>> = BTreeMap::new();
            for (position, row) in index.iter().enumerate() {
                let mut key = Vec::new();
                let mut complete = true;
                for name in join {
                    match row.get(&format!("{dataset}.{name}")) {
                        Some(value) => key.extend(crucible_core::canonical::raw_encode(value)),
                        None => {
                            complete = false;
                            break;
                        }
                    }
                }
                if !complete {
                    continue;
                }
                let value = row.get(&format!("{dataset}.{column}")).and_then(text_of);
                if is_flag {
                    let equals = match function {
                        DeclaredFunction::FlagIfExists { equals, .. } => equals.as_str(),
                        _ => "",
                    };
                    if value == Some(equals) {
                        lookup.insert(key, Some(String::new()));
                    } else {
                        lookup.entry(key).or_insert(None);
                    }
                } else {
                    lookup.insert(key, value.map(str::to_string));
                }
                let _ = ordinals.get(dataset).and_then(|list| list.get(position));
            }
            for row in rows {
                checked += 1;
                let mut key = Vec::new();
                let mut complete = true;
                for name in join {
                    match row.others.get(&format!("{}.{name}", row.dataset)) {
                        Some(value) => key.extend(crucible_core::canonical::raw_encode(value)),
                        None => {
                            complete = false;
                            break;
                        }
                    }
                }
                if !complete {
                    counter += 1;
                    continue;
                }
                let found = lookup.get(&key);
                if is_flag {
                    let (true_value, false_value) = match function {
                        DeclaredFunction::FlagIfExists {
                            true_value,
                            false_value,
                            ..
                        } => (true_value.as_str(), false_value.as_str()),
                        _ => ("", ""),
                    };
                    let expected = if found.is_some_and(Option::is_some) {
                        true_value
                    } else {
                        false_value
                    };
                    if text_of(&row.value).unwrap_or("") != expected {
                        counter += 1;
                    }
                } else {
                    match (found, text_of(&row.value)) {
                        (Some(Some(expected)), Some(actual)) => {
                            if expected != actual {
                                counter += 1;
                            }
                        }
                        (Some(None), None) => {}
                        (Some(None), Some(_)) => {
                            if !is_empty_cell(&row.value) {
                                counter += 1;
                            }
                        }
                        (Some(Some(_)), None) => counter += 1,
                        (None, _) => counter += 1,
                    }
                }
            }
        }
        DeclaredFunction::Rank { by } => {
            // The 1-based rank of the row inside its group, in `row_ordinal`
            // order: the walk is in that order by construction.
            let mut ranks: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
            for row in rows {
                checked += 1;
                let mut key = Vec::new();
                let mut complete = true;
                for name in by {
                    match row.others.get(name) {
                        Some(value) => key.extend(crucible_core::canonical::raw_encode(value)),
                        None => {
                            complete = false;
                            break;
                        }
                    }
                }
                if !complete {
                    counter += 1;
                    continue;
                }
                let next = ranks.entry(key).or_insert(0);
                *next += 1;
                let expected = RawValue::Int(*next as i64);
                if !same(&row.value, &expected) {
                    counter += 1;
                }
            }
        }
        DeclaredFunction::Unsupported => {}
    }

    if counter > 0 {
        return Triage {
            class: TriageClass::Clinical,
            proof: None,
        };
    }
    Triage {
        class: TriageClass::Redundant,
        proof: Some(Proof {
            kind: "function".to_string(),
            rows_checked: checked,
            counter_examples: 0,
            function: Some(function.describe()),
        }),
    }
}

impl TriageRow {
    /// A row of a column, with no other column.
    pub fn of(row_ordinal: u64, dataset: &str, column: &str, value: RawValue) -> TriageRow {
        TriageRow {
            row_ordinal,
            value,
            others: BTreeMap::new(),
            column: column.to_string(),
            dataset: dataset.to_string(),
        }
    }
}

fn split_qualified(name: &str) -> (&str, &str) {
    match name.split_once('.') {
        Some((dataset, column)) => (dataset, column),
        None => (name, name),
    }
}

/// Triages a column as `TECHNICAL`: its name is in the source profile's closed
/// list. A column that is not on the list is never technical by hand.
pub fn triage_technical(column: &str, closed_list: &[String]) -> Triage {
    let name = column
        .rsplit('.')
        .next()
        .unwrap_or(column)
        .to_ascii_uppercase();
    if closed_list
        .iter()
        .any(|entry| entry.to_ascii_uppercase() == name)
    {
        return Triage {
            class: TriageClass::Technical,
            proof: Some(Proof {
                kind: "closed_list".to_string(),
                rows_checked: 0,
                counter_examples: 0,
                function: None,
            }),
        };
    }
    Triage {
        class: TriageClass::Clinical,
        proof: None,
    }
}

/// Triages one column: the first check that holds decides (docs/23 §3.5).
///
/// The order is `EMPTY`, then `REDUNDANT` (only with a declared function),
/// then `TECHNICAL`, then `CLINICAL`. A column that is on the technical list
/// **and** has a declared redundancy function is `REDUNDANT`, which is the more
/// specific proof.
pub fn triage<'a, I>(
    column: &str,
    rows: I,
    function: Option<&DeclaredFunction>,
    closed_list: &[String],
    others: &BTreeMap<String, Vec<BTreeMap<String, RawValue>>>,
    ordinals: &BTreeMap<String, Vec<u64>>,
) -> Triage
where
    I: IntoIterator<Item = &'a TriageRow> + Clone,
{
    let empty = triage_empty(rows.clone());
    if empty.class == TriageClass::Empty {
        return empty;
    }
    if let Some(function) = function {
        let redundant = triage_redundant(rows.clone(), function, others, ordinals);
        if redundant.class == TriageClass::Redundant {
            return redundant;
        }
    }
    triage_technical(column, closed_list)
}

/// The closed technical list of a source profile, by name.
/// The columns of a `generic_odm` dataset that identify the **package**, not
/// the record: the study identifier and the ODM hierarchy. A column on this
/// closed list is never a candidate for an item (docs/23 §3.5); it is dropped
/// by the triage like any other column with no target item.
pub const GENERIC_ODM_STRUCTURAL: [&str; 10] = [
    "STUDYID", "SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ",
    "RECORDID",
];

/// The hierarchy column that names the visit of a row.
pub const EVENT_COLUMN: &str = "EVENTOID";

/// The label of the visit: a column that says on every row the same as the
/// legacy event of that row, and nothing else.
///
/// It is a label only when the two are **one to one** over every row and each
/// visit is seen at least twice on average: in a table where every row is its
/// own visit, any column would pass. The function it answers is the decode of
/// the event, which [`triage_redundant`] then proves on 100 % of the rows;
/// `None` means that the column says something of its own.
pub fn event_label_function<'a, I>(rows: I, event: &str) -> Option<DeclaredFunction>
where
    I: IntoIterator<Item = &'a TriageRow>,
{
    let mut table: BTreeMap<String, String> = BTreeMap::new();
    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    let mut checked = 0usize;
    for row in rows {
        checked += 1;
        let of = text_of(row.others.get(event)?)?;
        let label = text_of(&row.value)?;
        if is_empty_cell(&row.value) || of.is_empty() {
            return None;
        }
        if table
            .entry(of.to_string())
            .or_insert_with(|| label.to_string())
            != label
            || labels
                .entry(label.to_string())
                .or_insert_with(|| of.to_string())
                != of
        {
            return None;
        }
    }
    (checked > 0 && checked >= 2 * table.len()).then(|| DeclaredFunction::Decode {
        of: event.to_string(),
        table,
    })
}

/// The closed structural list of a source profile.
pub fn profile_structural_list_of(profile: &str) -> Vec<String> {
    match profile {
        "generic_odm" => GENERIC_ODM_STRUCTURAL
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        _ => Vec::new(),
    }
}

pub fn technical_list_of(profile: &str, declared: &[String]) -> Vec<String> {
    if !declared.is_empty() {
        return declared.to_vec();
    }
    match profile {
        "generic_odm" => GENERIC_ODM_TECHNICAL
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// The columns of a dataset that are **not** consumed by any mapping; the input
/// of the triage.
pub fn unmapped_columns(columns: &[String], mapped: &BTreeSet<String>) -> Vec<String> {
    columns
        .iter()
        .filter(|column| !mapped.contains(*column))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ordinal: u64, value: RawValue) -> TriageRow {
        TriageRow::of(ordinal, "DM", "COL", value)
    }

    fn text(value: &str) -> RawValue {
        RawValue::Text(value.to_string())
    }

    fn visit(ordinal: u64, event: &str, label: &str) -> TriageRow {
        let mut row = row(ordinal, text(label));
        row.others.insert("SV.EVENTOID".to_string(), text(event));
        row
    }

    #[test]
    fn the_label_of_the_visit_repeats_the_event_and_nothing_else_does() {
        let function = |rows: &[TriageRow]| event_label_function(rows.iter(), "SV.EVENTOID");
        let label = [
            visit(0, "WEEK_2", "WEEK 2"),
            visit(1, "WEEK_4", "WEEK 4"),
            visit(2, "WEEK_2", "WEEK 2"),
            visit(3, "WEEK_4", "WEEK 4"),
        ];
        let decode = function(&label).expect("a label of the visit");
        let triage = triage_redundant(label.iter(), &decode, &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(triage.class, TriageClass::Redundant);
        // One row that says something else, two visits with one label, and a
        // table where every row is its own visit: none of them proves it.
        let mut other = label.to_vec();
        other[3].value = text("WEEK 4 (late)");
        assert!(function(&other).is_none());
        let mut shared = label.to_vec();
        shared[1].value = text("WEEK 2");
        shared[3].value = text("WEEK 2");
        assert!(function(&shared).is_none());
        assert!(function(&label[..2]).is_none());
    }

    #[test]
    fn a_column_of_empty_cells_is_empty() {
        let rows = [row(0, RawValue::Null), row(1, text("")), row(2, text("  "))];
        let triage = triage_empty(rows.iter());
        assert_eq!(triage.class, TriageClass::Empty);
        let proof = triage.proof.expect("a proof");
        assert_eq!(proof.rows_checked, 3);
        assert_eq!(proof.counter_examples, 0);
    }

    #[test]
    fn one_non_empty_cell_makes_it_clinical() {
        let rows = [row(0, RawValue::Null), row(1, text("x"))];
        assert_eq!(triage_empty(rows.iter()).class, TriageClass::Clinical);
    }

    #[test]
    fn a_constant_column_is_redundant() {
        let rows = [row(0, text("XP-301")), row(1, text("XP-301"))];
        let triage = triage_redundant(
            rows.iter(),
            &DeclaredFunction::Constant,
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Redundant);
    }

    #[test]
    fn one_counter_example_makes_it_clinical() {
        let rows = [row(0, text("XP-301")), row(1, text("XP-302"))];
        let triage = triage_redundant(
            rows.iter(),
            &DeclaredFunction::Constant,
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Clinical);
    }

    #[test]
    fn a_decode_of_a_mapped_column_is_proven_on_every_row() {
        let mut table = BTreeMap::new();
        table.insert("Y".to_string(), "Yes".to_string());
        table.insert("N".to_string(), "No".to_string());
        let mut first = row(0, text("Yes"));
        first.others.insert("AE.AESER".to_string(), text("Y"));
        let mut second = row(1, text("No"));
        second.others.insert("AE.AESER".to_string(), text("N"));
        let rows = [first, second];
        let triage = triage_redundant(
            rows.iter(),
            &DeclaredFunction::Decode {
                of: "AE.AESER".to_string(),
                table,
            },
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Redundant);
        assert_eq!(triage.proof.expect("a proof").rows_checked, 2);
    }

    #[test]
    fn a_decode_that_does_not_hold_is_clinical() {
        let mut table = BTreeMap::new();
        table.insert("Y".to_string(), "Yes".to_string());
        let mut first = row(0, text("No"));
        first.others.insert("AE.AESER".to_string(), text("Y"));
        let rows = [first];
        let triage = triage_redundant(
            rows.iter(),
            &DeclaredFunction::Decode {
                of: "AE.AESER".to_string(),
                table,
            },
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Clinical);
    }

    #[test]
    fn an_unsupported_function_is_never_proven() {
        let rows = [row(0, text("x"))];
        let triage = triage_redundant(
            rows.iter(),
            &DeclaredFunction::Unsupported,
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Clinical);
    }

    #[test]
    fn a_column_on_the_closed_list_is_technical() {
        let list: Vec<String> = GENERIC_ODM_TECHNICAL
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        assert_eq!(
            triage_technical("DM.RECORDID", &list).class,
            TriageClass::Technical
        );
        assert_eq!(
            triage_technical("DM.AGE", &list).class,
            TriageClass::Clinical
        );
    }

    #[test]
    fn the_order_is_empty_then_redundant_then_technical() {
        let list: Vec<String> = vec!["RECORDID".to_string()];
        let rows = [row(0, text("1")), row(1, text("1"))];
        let triage = triage(
            "DM.RECORDID",
            rows.iter(),
            Some(&DeclaredFunction::Constant),
            &list,
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Redundant);
    }

    #[test]
    fn a_rank_inside_a_group_is_proven() {
        let mut first = row(0, RawValue::Int(1));
        first.others.insert("LBLOC.SUBJID".to_string(), text("S1"));
        first
            .others
            .insert("LBLOC.EVENTOID".to_string(), text("E1"));
        let mut second = row(1, RawValue::Int(2));
        second.others.insert("LBLOC.SUBJID".to_string(), text("S1"));
        second
            .others
            .insert("LBLOC.EVENTOID".to_string(), text("E1"));
        let mut third = row(2, RawValue::Int(1));
        third.others.insert("LBLOC.SUBJID".to_string(), text("S2"));
        third
            .others
            .insert("LBLOC.EVENTOID".to_string(), text("E1"));
        let rows = [first, second, third];
        let triage = triage_redundant(
            rows.iter(),
            &DeclaredFunction::Rank {
                by: vec!["LBLOC.SUBJID".to_string(), "LBLOC.EVENTOID".to_string()],
            },
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(triage.class, TriageClass::Redundant);
        assert_eq!(triage.proof.expect("a proof").rows_checked, 3);
    }

    #[test]
    fn the_proof_digest_is_stable() {
        let rows = [row(0, RawValue::Null)];
        let triage = triage_empty(rows.iter());
        let first = triage.proof_hash().expect("a digest");
        let second = triage_empty(rows.iter()).proof_hash().expect("a digest");
        assert_eq!(first, second);
    }

    #[test]
    fn a_function_names_the_columns_it_reads() {
        // The rows a triage reads carry only these (block 20b): a table of
        // millions of rows must not hold a copy of every column per cell.
        assert_eq!(
            DeclaredFunction::Copy { of: "AE.A".into() }.columns_read_in("AE"),
            vec!["AE.A".to_string()]
        );
        assert_eq!(
            DeclaredFunction::Decode {
                of: "AE.A".into(),
                table: BTreeMap::new()
            }
            .columns_read_in("AE"),
            vec!["AE.A".to_string()]
        );
        assert_eq!(
            DeclaredFunction::Rank {
                by: vec!["LBLOC.SUBJID".into(), "LBLOC.EVENTOID".into()]
            }
            .columns_read_in("LBLOC"),
            vec!["LBLOC.SUBJID".to_string(), "LBLOC.EVENTOID".to_string()]
        );
        // The join columns of a `copy_joined` are declared bare and read as
        // `<dataset>.<name>`: they are qualified with the dataset of the row,
        // or the proof could never find them and the column would stay
        // CLINICAL for a reason that is not the data's.
        assert_eq!(
            DeclaredFunction::CopyJoined {
                of: "DS.DSDECOD".into(),
                join: vec!["SUBJID".into(), "EVENTOID".into()],
            }
            .columns_read_in("QS"),
            vec![
                "DS.DSDECOD".to_string(),
                "QS.SUBJID".to_string(),
                "QS.EVENTOID".to_string()
            ]
        );
        assert!(DeclaredFunction::Constant.columns_read_in("AE").is_empty());
        assert!(DeclaredFunction::Unsupported
            .columns_read_in("AE")
            .is_empty());
    }
}
