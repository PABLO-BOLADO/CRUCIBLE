//! Reading the extract from GATE 2 (docs/04 §2.0, §2.1, §2.10, §8.2).
//!
//! GATE 2 reads the **extract**, never A again: the profile summary, the exact
//! distributions of shapes and comparison forms, the table of distinct values
//! and the snapshot. Nothing in this module writes.
//!
//! The **distinct-value route** is the one docs/04 §8.2 prescribes for the
//! coverage of a chain: *"the rulepack is applied once per distinct value with
//! its count"*. The extract does not store the clear value of a distinct value
//! (only its keyed digest, its count and the ordinal of the first row that
//! carries it, docs/04 §1.5.1), so this module resolves each entry by reading
//! the snapshot at `first_row_ordinal`. That is exact by construction and needs
//! no digest key: the ordinal of the first row is unique per distinct value of
//! a column.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::canonical::{raw_decode, RawValue};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::parquet::{read as parquet_read, Values};

use crate::extract::blocks::{read_snapshot, SnapshotRow};
use crate::extract::{ExtractManifest, ObjectManifest};
use crate::gate2::scoring::SourceType;

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(crucible_core::taxonomy::ReasonCode::PlanInadequate)
        .with_address(format!("gate2 read: {what}"))
}

/// The per-column summary of the profile of an object (`profile/<object>.parquet`,
/// docs/04 §1.5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ColumnSummary {
    /// 0-based `col_ordinal`.
    pub ordinal: u32,
    /// The name the source declares; an annotation, never the identity.
    pub name: String,
    /// Cells.
    pub n: u64,
    /// Cells that are `RAW_NULL`.
    pub n_null: u64,
    /// Null rate, in basis points (rounded up, as the extract writes it).
    pub null_rate_bp: u32,
    /// Cells by RAW type name.
    pub raw_types: BTreeMap<String, u64>,
    /// The smallest value, by comparison form.
    pub min: Option<RawValue>,
    /// The largest value, by comparison form.
    pub max: Option<RawValue>,
    /// Smallest payload length.
    pub len_min: u64,
    /// Largest payload length.
    pub len_max: u64,
    /// Payload length → count.
    pub len_hist: BTreeMap<u64, u64>,
    /// Character class → count over the text cells.
    pub char_classes: BTreeMap<String, u64>,
    /// The most frequent shape and its cell count.
    pub shape_top: String,
    /// Cells of the most frequent shape.
    pub shape_top_count: u64,
    /// Total tokens of the text cells.
    pub tokens_total: u64,
    /// Distinct tokens.
    pub tokens_distinct: u64,
    /// Distinct values.
    pub distinct_count: u64,
    /// Whether the quantiles could be computed.
    pub quantiles_exact: bool,
    /// The quantiles at 25/50/75/95/99 %, over the comparison form.
    pub quantiles: Vec<Option<String>>,
}

impl ColumnSummary {
    /// The RAW type the profile found (docs/02 §A.3).
    ///
    /// A column whose cells are all `RAW_NULL` has no type of its own: it is
    /// reported as `Text`, because the score's type component has nothing to
    /// veto and the hard gate that matters for such a column is `required`
    /// (docs/04 §2.5). A column that mixes two RAW types is `Mixed`.
    pub fn source_type(&self) -> SourceType {
        // `RAW_NULL` is not a type: a text column with nulls is a text column.
        // Only two **non-null** RAW types make the column `Mixed`.
        let present: Vec<&str> = self
            .raw_types
            .iter()
            .filter(|(name, count)| **count > 0 && name.as_str() != "RAW_NULL")
            .map(|(name, _)| name.as_str())
            .collect();
        match present.as_slice() {
            [] => SourceType::Text,
            [only] => match *only {
                "RAW_NULL" => SourceType::Text,
                "RAW_TEXT" => SourceType::Text,
                "RAW_INT" => SourceType::Integer,
                "RAW_DECIMAL" | "RAW_BIGDEC" => SourceType::Decimal,
                "RAW_FLOAT" => SourceType::Float,
                "RAW_DATE" => SourceType::Date,
                "RAW_TIMESTAMP" => SourceType::Instant,
                "RAW_TIME" => SourceType::Text,
                "RAW_BOOL" => SourceType::Boolean,
                "RAW_BYTES" => SourceType::Binary,
                // A cell that did not decode is not a type the score can use.
                "RAW_ERROR" => SourceType::Mixed,
                _ => SourceType::Mixed,
            },
            _ => SourceType::Mixed,
        }
    }

    /// `true` when the column has at least one text cell.
    ///
    /// A column that mixes text with a few cells that did not decode is still a
    /// text column for the purpose of the chain: the text cells map and the
    /// others become `ERROR`, which is a row needing a decision.
    pub fn has_text(&self) -> bool {
        self.raw_types
            .get("RAW_TEXT")
            .is_some_and(|count| *count > 0)
    }

    /// `true` when every cell of the column is `RAW_NULL`.
    pub fn all_null(&self) -> bool {
        self.n > 0 && self.n_null == self.n
    }

    /// The longest text of the column, in characters, when it has one.
    pub fn max_length(&self) -> Option<u32> {
        if self.len_max == 0 {
            return None;
        }
        Some(u32::try_from(self.len_max).unwrap_or(u32::MAX))
    }
}

/// The profile summary of one object, by column name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectSummary {
    /// The object.
    pub name: String,
    /// Rows.
    pub rows: u64,
    /// One summary per column, in `col_ordinal` order.
    pub columns: Vec<ColumnSummary>,
}

impl ObjectSummary {
    /// The summary of a column by name.
    pub fn column(&self, name: &str) -> Option<&ColumnSummary> {
        self.columns.iter().find(|column| column.name == name)
    }

    /// The ordinal of a column by name.
    pub fn ordinal(&self, name: &str) -> Option<u32> {
        self.column(name).map(|column| column.ordinal)
    }
}

fn read_table(path: &Path) -> Result<Vec<crucible_core::parquet::Column>> {
    let bytes =
        crate::atrest::read_plain(path).map_err(|_| broken("a profile table cannot be read"))?;
    let file = parquet_read(&bytes).map_err(|_| broken("a profile table is not readable"))?;
    Ok(file.columns)
}

fn i32s(column: &crucible_core::parquet::Column) -> Result<&Vec<i32>> {
    match &column.values {
        Values::Int32(values) => Ok(values),
        _ => Err(broken("a profile column is not INT32")),
    }
}

fn i64s(column: &crucible_core::parquet::Column) -> Result<&Vec<i64>> {
    match &column.values {
        Values::Int64(values) => Ok(values),
        _ => Err(broken("a profile column is not INT64")),
    }
}

fn bytes(column: &crucible_core::parquet::Column) -> Result<&Vec<Vec<u8>>> {
    match &column.values {
        Values::ByteArray(values) => Ok(values),
        _ => Err(broken("a profile column is not BINARY")),
    }
}

fn column_of<'a>(
    columns: &'a [crucible_core::parquet::Column],
    name: &str,
) -> Result<&'a crucible_core::parquet::Column> {
    columns
        .iter()
        .find(|column| column.name == name)
        .ok_or_else(|| broken("a profile column is missing"))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json_map(bytes: &[u8]) -> BTreeMap<String, u64> {
    serde_json::from_slice(bytes).unwrap_or_default()
}

fn json_map_u64(bytes: &[u8]) -> BTreeMap<u64, u64> {
    serde_json::from_slice(bytes).unwrap_or_default()
}

/// Reads `profile/<object>.parquet`: the per-column summary of docs/04 §1.5.
pub fn read_summary(directory: &Path, object: &ObjectManifest) -> Result<ObjectSummary> {
    let path = directory.join(&object.profile.path);
    let columns = read_table(&path)?;
    let ordinals = i32s(column_of(&columns, "col_ordinal")?)?;
    let names = bytes(column_of(&columns, "column")?)?;
    let n = i64s(column_of(&columns, "n")?)?;
    let n_null = i64s(column_of(&columns, "n_null")?)?;
    let null_rate = i32s(column_of(&columns, "null_rate_bp")?)?;
    let raw_types = bytes(column_of(&columns, "raw_types")?)?;
    let min = bytes(column_of(&columns, "min")?)?;
    let max = bytes(column_of(&columns, "max")?)?;
    let len_min = i64s(column_of(&columns, "len_min")?)?;
    let len_max = i64s(column_of(&columns, "len_max")?)?;
    let len_hist = bytes(column_of(&columns, "len_hist")?)?;
    let char_classes = bytes(column_of(&columns, "char_classes")?)?;
    let shape = bytes(column_of(&columns, "shape_signature")?)?;
    let shape_count = i64s(column_of(&columns, "shape_signature_count")?)?;
    let tokens_total = i64s(column_of(&columns, "tokens_total")?)?;
    let tokens_distinct = i64s(column_of(&columns, "tokens_distinct")?)?;
    let distinct = i64s(column_of(&columns, "distinct_count")?)?;
    let quantiles_exact = i32s(column_of(&columns, "quantiles_exact")?)?;
    let quantiles = bytes(column_of(&columns, "quantiles")?)?;

    let mut summaries = Vec::with_capacity(ordinals.len());
    for (index, ordinal) in ordinals.iter().enumerate() {
        let at =
            |values: &Vec<i64>| -> u64 { values.get(index).copied().unwrap_or(0).max(0) as u64 };
        summaries.push(ColumnSummary {
            ordinal: (*ordinal).max(0) as u32,
            name: text(names.get(index).map(Vec::as_slice).unwrap_or_default()),
            n: at(n),
            n_null: at(n_null),
            null_rate_bp: null_rate.get(index).copied().unwrap_or(0).max(0) as u32,
            raw_types: json_map(raw_types.get(index).map(Vec::as_slice).unwrap_or_default()),
            min: min
                .get(index)
                .and_then(|bytes| raw_decode(bytes))
                .filter(|_| !min.get(index).map(Vec::is_empty).unwrap_or(true)),
            max: max
                .get(index)
                .and_then(|bytes| raw_decode(bytes))
                .filter(|_| !max.get(index).map(Vec::is_empty).unwrap_or(true)),
            len_min: at(len_min),
            len_max: at(len_max),
            len_hist: json_map_u64(len_hist.get(index).map(Vec::as_slice).unwrap_or_default()),
            char_classes: json_map(
                char_classes
                    .get(index)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            ),
            shape_top: text(shape.get(index).map(Vec::as_slice).unwrap_or_default()),
            shape_top_count: at(shape_count),
            tokens_total: at(tokens_total),
            tokens_distinct: at(tokens_distinct),
            distinct_count: at(distinct),
            quantiles_exact: quantiles_exact.get(index).copied().unwrap_or(0) != 0,
            quantiles: serde_json::from_slice(
                quantiles.get(index).map(Vec::as_slice).unwrap_or(b"[]"),
            )
            .unwrap_or_default(),
        });
    }
    Ok(ObjectSummary {
        name: object.name.clone(),
        rows: object.rows,
        columns: summaries,
    })
}

/// Reads a `(col_ordinal, key, count)` distribution: shapes or comparison
/// forms (`profile/<object>.{shapes,forms}-<n>.parquet`).
pub fn read_distribution(
    directory: &Path,
    files: &[crate::extract::FileRef],
) -> Result<BTreeMap<u32, BTreeMap<String, u64>>> {
    let mut out: BTreeMap<u32, BTreeMap<String, u64>> = BTreeMap::new();
    for file in files {
        let columns = read_table(&directory.join(&file.path))?;
        let ordinals = i32s(column_of(&columns, "col_ordinal")?)?;
        let keys = bytes(column_of(&columns, "key")?)?;
        let counts = i64s(column_of(&columns, "count")?)?;
        for ((ordinal, key), count) in ordinals.iter().zip(keys.iter()).zip(counts.iter()) {
            let ordinal = (*ordinal).max(0) as u32;
            let key = text(key.as_slice());
            let count = (*count).max(0) as u64;
            *out.entry(ordinal).or_default().entry(key).or_insert(0) += count;
        }
    }
    Ok(out)
}

/// One entry of the table of distinct values (docs/04 §1.5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistinctEntry {
    /// The column.
    pub col_ordinal: u32,
    /// Cells that carry the value.
    pub count: u64,
    /// The ordinal of the first row that carries it.
    pub first_row_ordinal: u64,
}

/// The table of distinct values of an object, indexed by column and by the
/// ordinal of the first row that carries each value.
///
/// The **clear value is never stored here**: it is resolved from the snapshot
/// at `first_row_ordinal`, which is exact and needs no digest key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DistinctIndex {
    by_column: BTreeMap<u32, BTreeMap<u64, u64>>,
    entries: usize,
}

impl DistinctIndex {
    /// Reads `profile/<object>.distinct-<n>.parquet`.
    pub fn load(directory: &Path, object: &ObjectManifest) -> Result<DistinctIndex> {
        let mut index = DistinctIndex::default();
        for file in &object.distinct {
            let columns = read_table(&directory.join(&file.path))?;
            let ordinals = i32s(column_of(&columns, "col_ordinal")?)?;
            let counts = i64s(column_of(&columns, "count")?)?;
            let first = i64s(column_of(&columns, "first_row_ordinal")?)?;
            for ((ordinal, count), row) in ordinals.iter().zip(counts.iter()).zip(first.iter()) {
                let ordinal = (*ordinal).max(0) as u32;
                let count = (*count).max(0) as u64;
                let row = (*row).max(0) as u64;
                let slot = index.by_column.entry(ordinal).or_default();
                if slot.insert(row, count).is_none() {
                    index.entries += 1;
                }
            }
        }
        Ok(index)
    }

    /// Number of distinct values over every column.
    pub fn len(&self) -> usize {
        self.entries
    }

    /// `true` when the object has no distinct value at all.
    pub fn is_empty(&self) -> bool {
        self.entries == 0
    }

    /// Number of distinct values of a column.
    pub fn distinct_of(&self, col_ordinal: u32) -> u64 {
        self.by_column
            .get(&col_ordinal)
            .map(|rows| rows.len() as u64)
            .unwrap_or(0)
    }

    /// The `(first_row_ordinal, count)` entries of a column, in row order.
    pub fn entries_of(&self, col_ordinal: u32) -> &BTreeMap<u64, u64> {
        static EMPTY: std::sync::OnceLock<BTreeMap<u64, u64>> = std::sync::OnceLock::new();
        self.by_column
            .get(&col_ordinal)
            .unwrap_or_else(|| EMPTY.get_or_init(BTreeMap::new))
    }
}

/// The rows of an object, block by block, in `row_ordinal` order.
///
/// The blocks of an object are contiguous and ordered (docs/04 §1.1), so the
/// walk yields every row exactly once and in order.
#[derive(Debug)]
pub struct RowWalk<'a> {
    directory: &'a Path,
    object: &'a ObjectManifest,
    block: usize,
    rows: Vec<SnapshotRow>,
    cursor: usize,
}

impl<'a> RowWalk<'a> {
    /// A walk over every block of an object.
    pub fn new(directory: &'a Path, object: &'a ObjectManifest) -> RowWalk<'a> {
        RowWalk {
            directory,
            object,
            block: 0,
            rows: Vec::new(),
            cursor: 0,
        }
    }

    /// The next row of the object, or `None` at the end.
    pub fn next_row(&mut self) -> Result<Option<&SnapshotRow>> {
        loop {
            if self.cursor < self.rows.len() {
                let row = &self.rows[self.cursor];
                self.cursor += 1;
                return Ok(Some(row));
            }
            let Some(block) = self.object.blocks.get(self.block) else {
                return Ok(None);
            };
            self.block += 1;
            self.rows = read_snapshot(
                &self.directory.join(&block.snapshot.path),
                self.object.columns.len(),
            )?;
            self.cursor = 0;
        }
    }
}

/// Walks the **distinct values** of an object with their cell counts, in
/// `(col_ordinal, first_row_ordinal)` order (docs/04 §8.2).
///
/// The closure receives the column, the RAW value and the number of cells that
/// carry it. It is called exactly once per distinct value.
pub fn walk_distinct<F>(directory: &Path, object: &ObjectManifest, mut visit: F) -> Result<()>
where
    F: FnMut(u32, &RawValue, u64) -> Result<()>,
{
    let index = DistinctIndex::load(directory, object)?;
    if index.is_empty() {
        return Ok(());
    }
    let width = object.columns.len();
    let mut walk = RowWalk::new(directory, object);
    while let Some(row) = walk.next_row()? {
        for column in 0..width {
            let ordinal = column as u32;
            if let Some(count) = index.entries_of(ordinal).get(&row.row_ordinal) {
                let cell = row
                    .cells
                    .get(column)
                    .ok_or_else(|| broken("a row of the snapshot is short"))?;
                visit(ordinal, cell, *count)?;
            }
        }
    }
    Ok(())
}

/// The directory of an extract, from its manifest's location.
pub fn directory_of(manifest_path: &Path) -> PathBuf {
    manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The objects of an extract, by name.
pub fn objects_by_name(manifest: &ExtractManifest) -> BTreeMap<&str, &ObjectManifest> {
    manifest
        .objects
        .iter()
        .map(|object| (object.name.as_str(), object))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_with_one_raw_type_is_not_mixed() {
        let mut raw_types = BTreeMap::new();
        raw_types.insert("RAW_TEXT".to_string(), 10);
        let summary = ColumnSummary {
            raw_types,
            ..ColumnSummary::default()
        };
        assert_eq!(summary.source_type(), SourceType::Text);
    }

    #[test]
    fn a_column_with_two_raw_types_is_mixed() {
        let mut raw_types = BTreeMap::new();
        raw_types.insert("RAW_TEXT".to_string(), 10);
        raw_types.insert("RAW_INT".to_string(), 1);
        let summary = ColumnSummary {
            raw_types,
            ..ColumnSummary::default()
        };
        assert_eq!(summary.source_type(), SourceType::Mixed);
    }

    #[test]
    fn a_column_with_only_nulls_has_no_type_of_its_own() {
        let mut raw_types = BTreeMap::new();
        raw_types.insert("RAW_NULL".to_string(), 7);
        let summary = ColumnSummary {
            n: 7,
            n_null: 7,
            raw_types,
            ..ColumnSummary::default()
        };
        assert_eq!(summary.source_type(), SourceType::Text);
        assert!(summary.all_null());
    }

    #[test]
    fn a_timestamp_column_is_an_instant() {
        let mut raw_types = BTreeMap::new();
        raw_types.insert("RAW_TIMESTAMP".to_string(), 3);
        let summary = ColumnSummary {
            raw_types,
            ..ColumnSummary::default()
        };
        assert_eq!(summary.source_type(), SourceType::Instant);
    }
}
