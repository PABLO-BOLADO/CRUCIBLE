//! The artifacts of one block: snapshot, cell index, pre-classification and
//! the packed coverage matrix (docs/04 §1.1-§1.6, §7.4; docs/20 §10.1).
//!
//! Blocks are cut **by rows only** (H-06): exactly `rows_per_block` rows, the
//! last one possibly shorter. There is no cut by bytes, so `block = (row − 1)
//! div rows_per_block` stays a pure function.
//!
//! | File | Columns |
//! | --- | --- |
//! | `snapshot/<object>/<block>.parquet` | `__row_ordinal` INT64, `__read_seq` INT64, `__phys` BINARY, one mandatory BINARY column per source column named by its letter, holding the bytes of `raw_encode` |
//! | `cellindex/<object>/<block>.parquet` | `row_ordinal` INT64, `col_ordinal` INT32, `raw_kind` INT32, `byte_len` INT64 — **no digest per cell** (docs/04 §1.3) |
//! | `preclass/<object>/<block>.parquet` | `__row_ordinal` INT64, `preclass` INT32 |
//! | `coverage/<object>/<block>.cov` | 4 bits per cell, column-major, run-length encoded |
//!
//! The coverage matrix stores **no address**: it is reconstructed as
//! `block × rows_per_block + ordinal` (docs/04 §7.4).

use std::path::Path;

use crucible_core::canonical::{payload_len, raw_encode, raw_kind, RawValue};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{DigestKeys, Hash, Layer};
use crucible_core::ids::{block_id, col_to_letters};
use crucible_core::merkle;
use crucible_core::parquet::{write as parquet_write, Column, ColumnType, Values, WriteOptions};
use crucible_core::taxonomy::{RawKind, ReasonCode};

use super::run::RunRow;

/// Magic of the packed coverage matrix.
pub const COVERAGE_MAGIC: &[u8; 7] = b"CRUCOV1";
/// The code GATE 1 writes for every cell: nothing is classified before the
/// plan exists (IMPLEMENTATION_NOTES.md D-41).
pub const CODE_NOT_CLASSIFIED: u8 = 0;

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("extract block: {what}"))
}

/// The `raw_kind` code of the cell index (docs/03 §3; IMPLEMENTATION_NOTES.md
/// D-42).
pub fn raw_kind_code(kind: RawKind) -> i32 {
    match kind {
        RawKind::Null => 0,
        RawKind::Empty => 1,
        RawKind::Whitespace => 2,
        RawKind::Text => 3,
        RawKind::Number => 4,
        RawKind::Date => 5,
        RawKind::Boolean => 6,
        RawKind::Binary => 7,
        RawKind::Error => 8,
    }
}

/// The pre-classification of a row (docs/03 §6.1; IMPLEMENTATION_NOTES.md
/// Q-32).
///
/// It is derived from the RAW layer only, it never forms a tranche (H-08) and
/// it never enters a digest.
pub fn preclass_code(cells: &[RawValue]) -> i32 {
    let mut empty = true;
    let mut shapes: std::collections::BTreeMap<i32, u64> = std::collections::BTreeMap::new();
    for cell in cells {
        let kind = raw_kind(cell);
        if !matches!(kind, RawKind::Null | RawKind::Empty) {
            empty = false;
            *shapes.entry(raw_kind_code(kind)).or_insert(0) += 1;
        }
    }
    if empty {
        3 // P_EMPTY_OR_NULL
    } else if shapes.len() == 1 {
        0 // P_SHAPE_RECOGNIZED
    } else if shapes.len() <= 3 {
        1 // P_SHAPE_AMBIGUOUS
    } else {
        2 // P_SHAPE_UNKNOWN
    }
}

/// The name of a pre-classification code.
pub fn preclass_name(code: i32) -> &'static str {
    match code {
        0 => "P_SHAPE_RECOGNIZED",
        1 => "P_SHAPE_AMBIGUOUS",
        2 => "P_SHAPE_UNKNOWN",
        _ => "P_EMPTY_OR_NULL",
    }
}

/// A file of the extract, with its size and the digest of its plaintext.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileRef {
    /// Path relative to the extract directory.
    pub path: String,
    /// Bytes of the plaintext file.
    pub bytes: u64,
    /// Plain BLAKE3 of the plaintext file (docs/20 §10.3).
    pub plain_b3: String,
}

/// One block of an object.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlockManifest {
    /// `<object>/b<base36>` (docs/02 §B.3).
    pub block_id: String,
    /// 0-based ordinal of the first row of the block.
    pub first_row: u64,
    /// Rows in the block.
    pub rows: u64,
    /// Cells in the block (`rows × columns`).
    pub cells: u64,
    /// The snapshot file.
    pub snapshot: FileRef,
    /// The cell index file.
    pub cellindex: FileRef,
    /// The pre-classification file.
    pub preclass: FileRef,
    /// The packed coverage matrix.
    pub coverage: FileRef,
    /// Keyed content digest per column (docs/04 §1.4).
    pub col_digests: std::collections::BTreeMap<String, String>,
    /// Plain digest of the block: a leaf of the extract's Merkle tree
    /// (docs/20 §1.2.1).
    pub block_digest: String,
}

/// One row of a block, as the snapshot holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotRow {
    /// 0-based ordinal of the row in its object.
    pub row_ordinal: u64,
    /// The delivery order of the row (docs/02 ?B.11).
    pub read_seq: u64,
    /// The physical position of the row.
    pub phys: String,
    /// The cells, in `col_ordinal` order.
    pub cells: Vec<RawValue>,
}

/// Reads the snapshot of a block: the rows with their RAW values (docs/04
/// ?1.1). GATE 2's dry run reads the extract, never A again.
pub fn read_snapshot(path: &Path, columns: usize) -> Result<Vec<SnapshotRow>> {
    let bytes =
        crate::atrest::read_plain(path).map_err(|_| broken("the snapshot cannot be read"))?;
    let file = crucible_core::parquet::read(&bytes)
        .map_err(|_| broken("the snapshot is not a Parquet file of the layout"))?;
    let column = |name: &str| -> Result<&Column> {
        file.columns
            .iter()
            .find(|column| column.name == name)
            .ok_or_else(|| broken("a column of the snapshot is missing"))
    };
    let ordinals = match &column("__row_ordinal")?.values {
        Values::Int64(values) => values.clone(),
        _ => return Err(broken("__row_ordinal is not INT64")),
    };
    let sequences = match &column("__read_seq")?.values {
        Values::Int64(values) => values.clone(),
        _ => return Err(broken("__read_seq is not INT64")),
    };
    let positions = match &column("__phys")?.values {
        Values::ByteArray(values) => values.clone(),
        _ => return Err(broken("__phys is not BINARY")),
    };
    let mut cells: Vec<Vec<Vec<u8>>> = Vec::with_capacity(columns);
    for index in 0..columns {
        let name = col_to_letters(index as u16);
        match &column(&name)?.values {
            Values::ByteArray(values) => cells.push(values.clone()),
            _ => return Err(broken("a source column is not BINARY")),
        }
    }
    if ordinals.len() != sequences.len() || ordinals.len() != positions.len() {
        return Err(broken("the snapshot columns have different lengths"));
    }
    let mut rows = Vec::with_capacity(ordinals.len());
    for index in 0..ordinals.len() {
        let mut row_cells = Vec::with_capacity(columns);
        for column in cells.iter() {
            let encoded = column
                .get(index)
                .ok_or_else(|| broken("a cell is missing"))?;
            let value = crucible_core::canonical::raw_decode(encoded)
                .ok_or_else(|| broken("a cell is not a canonical RAW encoding"))?;
            row_cells.push(value);
        }
        rows.push(SnapshotRow {
            row_ordinal: ordinals[index].max(0) as u64,
            read_seq: sequences[index].max(0) as u64,
            phys: String::from_utf8_lossy(&positions[index]).to_string(),
            cells: row_cells,
        });
    }
    Ok(rows)
}

/// The run-length encoder of the coverage matrix.
///
/// The matrix is written **column-major**: the dispositions that are decided
/// per column (consumed, dropped, deferred) then become one run per column and
/// block, and only the row-level exceptions (pending, rejected, quarantined,
/// exploded) add runs. Row-major would give one run per row for the same data
/// and would not fit the budget of docs/15 §4 test 26
/// (IMPLEMENTATION_NOTES.md D-43).
#[derive(Debug, Default)]
pub struct CoverageRle {
    current: Option<(u8, u64)>,
    out: Vec<u8>,
}

impl CoverageRle {
    /// A new encoder.
    pub fn new() -> CoverageRle {
        CoverageRle::default()
    }

    /// Appends `count` cells with the same code.
    pub fn push_run(&mut self, code: u8, count: u64) {
        if count == 0 {
            return;
        }
        let code = code & 0x0F;
        match self.current {
            Some((current, seen)) if current == code => {
                self.current = Some((code, seen + count));
            }
            Some((current, seen)) => {
                write_varint(&mut self.out, seen - 1);
                self.out.push(current);
                self.current = Some((code, count));
            }
            None => self.current = Some((code, count)),
        }
    }

    fn close(&mut self) {
        if let Some((code, seen)) = self.current.take() {
            write_varint(&mut self.out, seen - 1);
            self.out.push(code);
        }
    }

    /// Closes the encoder and returns the encoded runs.
    pub fn encode(mut self) -> Vec<u8> {
        self.close();
        self.out
    }

    /// The encoded length of everything pushed so far, once closed.
    pub fn encoded_len(mut self) -> u64 {
        self.close();
        self.out.len() as u64
    }
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

/// Writes the packed coverage matrix of a block.
///
/// `codes` are the dispositions in **column-major** order: column 0 rows
/// 0..n, then column 1, and so on.
pub fn coverage_bytes(rows: u64, columns: u32, codes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + codes.len() / 8);
    out.extend_from_slice(COVERAGE_MAGIC);
    out.extend_from_slice(&rows.to_le_bytes());
    out.extend_from_slice(&columns.to_le_bytes());
    let mut rle = CoverageRle::new();
    for code in codes {
        rle.push_run(*code, 1);
    }
    out.extend_from_slice(&rle.encode());
    out
}

/// Decodes a packed coverage matrix: `(rows, columns, codes in column-major
/// order)`.
pub fn read_coverage(bytes: &[u8]) -> Result<(u64, u32, Vec<u8>)> {
    if bytes.len() < 19 || &bytes[..7] != COVERAGE_MAGIC {
        return Err(broken("the coverage matrix is not CRUCOV1"));
    }
    let rows = u64::from_le_bytes(bytes[7..15].try_into().map_err(|_| broken("a header"))?);
    let columns = u32::from_le_bytes(bytes[15..19].try_into().map_err(|_| broken("a header"))?);
    let mut codes = Vec::with_capacity((rows * u64::from(columns)) as usize);
    let mut index = 19usize;
    while index < bytes.len() {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = *bytes.get(index).ok_or_else(|| broken("a run ends"))?;
            index += 1;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        let code = *bytes
            .get(index)
            .ok_or_else(|| broken("a run has no code"))?;
        index += 1;
        for _ in 0..=value {
            codes.push(code);
        }
    }
    Ok((rows, columns, codes))
}

fn write_parquet_plain(staging: &Path, relative: &str, columns: &[Column]) -> Result<FileRef> {
    let path = staging.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| broken("a directory cannot be created"))?;
    }
    let bytes = parquet_write(columns, &WriteOptions::default())
        .map_err(|_| broken("a Parquet file cannot be written"))?;
    crate::atomic::write_atomic(&path, &bytes).map_err(|_| broken("a file cannot be written"))?;
    Ok(FileRef {
        path: relative.to_string(),
        bytes: bytes.len() as u64,
        plain_b3: Hash::of(&bytes).to_b3(),
    })
}

/// Writes a Parquet file that carries cell values: encrypted with the project
/// data key when one is registered for `staging` (docs/14 §4.1, §4.2, W6).
fn write_parquet_atrest(staging: &Path, relative: &str, columns: &[Column]) -> Result<FileRef> {
    let path = staging.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| broken("a directory cannot be created"))?;
    }
    let bytes = parquet_write(columns, &WriteOptions::default())
        .map_err(|_| broken("a Parquet file cannot be written"))?;
    let stored = crate::atrest::write_atrest(&path, &bytes)
        .map_err(|_| broken("a file cannot be written"))?;
    let relative_stored = stored
        .strip_prefix(staging)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| relative.to_string());
    Ok(FileRef {
        path: relative_stored,
        bytes: bytes.len() as u64,
        plain_b3: Hash::of(&bytes).to_b3(),
    })
}

/// Writes every artifact of one block.
pub fn write_block(
    staging: &Path,
    object: &str,
    block_index: u64,
    first_row: u64,
    rows: &[RunRow],
    keys: &DigestKeys,
    coverage_codes: Option<&[u8]>,
) -> Result<BlockManifest> {
    let width = rows.first().map(|row| row.cells.len()).unwrap_or(0);
    let count = rows.len() as u64;
    let id = block_id(object, block_index);
    let relative = id.replace('/', std::path::MAIN_SEPARATOR_STR);

    let mut snapshot_columns = vec![
        Column {
            name: "__row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(
                (first_row..first_row + count)
                    .map(|row| row as i64)
                    .collect(),
            ),
        },
        Column {
            name: "__read_seq".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(rows.iter().map(|row| row.read_seq as i64).collect()),
        },
        Column {
            name: "__phys".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                rows.iter()
                    .map(|row| row.phys.as_bytes().to_vec())
                    .collect(),
            ),
        },
    ];
    for column in 0..width {
        snapshot_columns.push(Column {
            name: col_to_letters(column as u16),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                rows.iter()
                    .map(|row| raw_encode(&row.cells[column]))
                    .collect(),
            ),
        });
    }

    let mut index_rows = Vec::with_capacity(rows.len() * width);
    let mut index_cols = Vec::with_capacity(rows.len() * width);
    let mut index_kinds = Vec::with_capacity(rows.len() * width);
    let mut index_lens = Vec::with_capacity(rows.len() * width);
    let mut preclass = Vec::with_capacity(rows.len());
    let mut digests: Vec<Vec<Hash>> = vec![Vec::with_capacity(rows.len()); width];
    for (position, row) in rows.iter().enumerate() {
        let ordinal = first_row + position as u64;
        preclass.push(preclass_code(&row.cells));
        for (column, cell) in row.cells.iter().enumerate() {
            index_rows.push(ordinal as i64);
            index_cols.push(column as i32);
            index_kinds.push(raw_kind_code(raw_kind(cell)));
            index_lens.push(payload_len(cell) as i64);
            digests[column].push(keys.cell_digest_raw(&raw_encode(cell)));
        }
    }
    let cellindex_columns = vec![
        Column {
            name: "row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(index_rows),
        },
        Column {
            name: "col_ordinal".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(index_cols),
        },
        Column {
            name: "raw_kind".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(index_kinds),
        },
        Column {
            name: "byte_len".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(index_lens),
        },
    ];
    let preclass_columns = vec![
        Column {
            name: "__row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(
                (first_row..first_row + count)
                    .map(|row| row as i64)
                    .collect(),
            ),
        },
        Column {
            name: "preclass".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(preclass),
        },
    ];

    let snapshot = write_parquet_atrest(
        staging,
        &format!("snapshot/{relative}.parquet"),
        &snapshot_columns,
    )?;
    let cellindex = write_parquet_plain(
        staging,
        &format!("cellindex/{relative}.parquet"),
        &cellindex_columns,
    )?;
    let preclass_file = write_parquet_plain(
        staging,
        &format!("preclass/{relative}.parquet"),
        &preclass_columns,
    )?;

    // The coverage matrix: column-major, one run per column when the column
    // is uniform.
    let mut rle = CoverageRle::new();
    match coverage_codes {
        Some(codes) => {
            for code in codes {
                rle.push_run(*code, 1);
            }
        }
        None => {
            for _ in 0..width {
                rle.push_run(CODE_NOT_CLASSIFIED, count);
            }
        }
    }
    let mut matrix = Vec::new();
    matrix.extend_from_slice(COVERAGE_MAGIC);
    matrix.extend_from_slice(&count.to_le_bytes());
    matrix.extend_from_slice(&(width as u32).to_le_bytes());
    matrix.extend_from_slice(&rle.encode());
    let coverage_path = staging.join(format!("coverage/{relative}.cov"));
    if let Some(parent) = coverage_path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| broken("a directory cannot be created"))?;
    }
    crate::atomic::write_atomic(&coverage_path, &matrix)
        .map_err(|_| broken("a file cannot be written"))?;
    let coverage = FileRef {
        path: format!("coverage/{relative}.cov"),
        bytes: matrix.len() as u64,
        plain_b3: Hash::of(&matrix).to_b3(),
    };

    let mut col_digests = std::collections::BTreeMap::new();
    for (column, column_digests) in digests.iter().enumerate() {
        col_digests.insert(
            col_to_letters(column as u16),
            keys.col_block_digest(Layer::Raw, column_digests).to_b3(),
        );
    }
    let leaf = serde_json::json!({
        "object": object,
        "block": block_index,
        "first_row": first_row,
        "rows": count,
        "col_digests": col_digests,
    });
    let leaf_bytes =
        crucible_core::jcs::jcs(&leaf).map_err(|_| broken("a leaf cannot be canonicalised"))?;
    Ok(BlockManifest {
        block_id: id,
        first_row,
        rows: count,
        cells: count * width as u64,
        snapshot,
        cellindex,
        preclass: preclass_file,
        coverage,
        col_digests,
        block_digest: merkle::leaf(&leaf_bytes).to_b3(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::canonical::RawValue;
    use crucible_core::hash::TEST_KEY;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-block-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn rows() -> Vec<RunRow> {
        vec![
            RunRow::new(
                Vec::new(),
                0,
                "observation 1 of DM.xpt".to_string(),
                vec![RawValue::Text("S1".to_string()), RawValue::Null],
            ),
            RunRow::new(
                Vec::new(),
                1,
                "observation 2 of DM.xpt".to_string(),
                vec![RawValue::Text(String::new()), RawValue::Int(7)],
            ),
        ]
    }

    #[test]
    fn a_block_writes_its_four_artifacts() {
        let dir = scratch("write");
        let keys = DigestKeys::from_project_key(&TEST_KEY);
        let manifest = write_block(&dir, "DM", 0, 0, &rows(), &keys, None).unwrap();
        assert_eq!(manifest.block_id, "DM/b0");
        assert_eq!(manifest.rows, 2);
        assert_eq!(manifest.cells, 4);
        assert_eq!(manifest.first_row, 0);
        assert_eq!(manifest.col_digests.len(), 2);
        assert!(manifest.col_digests.contains_key("A"));
        assert!(manifest.col_digests.contains_key("B"));
        for file in [
            &manifest.snapshot,
            &manifest.cellindex,
            &manifest.preclass,
            &manifest.coverage,
        ] {
            let path = dir.join(&file.path);
            assert!(path.exists(), "{} must exist", file.path);
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes.len() as u64, file.bytes);
            assert_eq!(Hash::of(&bytes).to_b3(), file.plain_b3);
        }
        // The snapshot is readable Parquet with the layout of docs/20 §10.1.
        let bytes = std::fs::read(dir.join(&manifest.snapshot.path)).unwrap();
        let file = crucible_core::parquet::read(&bytes).unwrap();
        let names: Vec<&str> = file.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["__row_ordinal", "__read_seq", "__phys", "A", "B"]
        );
        assert_eq!(file.num_rows, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cell_index_has_no_digest_and_carries_the_kind_and_the_length() {
        let dir = scratch("index");
        let keys = DigestKeys::from_project_key(&TEST_KEY);
        let manifest = write_block(&dir, "DM", 0, 10, &rows(), &keys, None).unwrap();
        let bytes = std::fs::read(dir.join(&manifest.cellindex.path)).unwrap();
        let file = crucible_core::parquet::read(&bytes).unwrap();
        let names: Vec<&str> = file.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["row_ordinal", "col_ordinal", "raw_kind", "byte_len"]
        );
        match &file.column("row_ordinal").unwrap().values {
            Values::Int64(values) => assert_eq!(values, &vec![10, 10, 11, 11]),
            other => panic!("unexpected {other:?}"),
        }
        match &file.column("raw_kind").unwrap().values {
            // TEXT, NULL, EMPTY, NUMBER
            Values::Int32(values) => assert_eq!(values, &vec![3, 0, 1, 4]),
            other => panic!("unexpected {other:?}"),
        }
        match &file.column("byte_len").unwrap().values {
            Values::Int64(values) => assert_eq!(values, &vec![2, 0, 0, 8]),
            other => panic!("unexpected {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pre_classification_is_derived_from_the_raw_layer_only() {
        assert_eq!(
            preclass_code(&[RawValue::Text("a".into()), RawValue::Text("b".into())]),
            0
        );
        assert_eq!(
            preclass_code(&[RawValue::Text("a".into()), RawValue::Int(1)]),
            1
        );
        assert_eq!(
            preclass_code(&[
                RawValue::Text("a".into()),
                RawValue::Int(1),
                RawValue::Bytes(vec![1]),
                RawValue::Bool(true)
            ]),
            2
        );
        assert_eq!(
            preclass_code(&[RawValue::Null, RawValue::Text(String::new())]),
            3
        );
        assert_eq!(preclass_name(3), "P_EMPTY_OR_NULL");
    }

    #[test]
    fn the_coverage_matrix_round_trips() {
        let codes = vec![1u8, 1, 1, 4, 4, 9];
        let bytes = coverage_bytes(3, 2, &codes);
        let (rows, columns, back) = read_coverage(&bytes).unwrap();
        assert_eq!(rows, 3);
        assert_eq!(columns, 2);
        assert_eq!(back, codes);
    }

    #[test]
    fn a_uniform_matrix_is_a_few_bytes() {
        let mut rle = CoverageRle::new();
        for _ in 0..50 {
            rle.push_run(CODE_NOT_CLASSIFIED, 1_000_000);
        }
        let len = rle.encoded_len();
        assert!(len < 400, "{len} bytes for 50 000 000 cells");
    }

    #[test]
    fn every_run_of_the_matrix_is_encoded() {
        let mut rle = CoverageRle::new();
        for code in [1u8, 1, 4, 4, 9, 1] {
            rle.push_run(code, 1);
        }
        // (count − 1 as a varint, code): three 1s, two 4s, one 9, one 1.
        assert_eq!(rle.encode(), vec![1, 1, 1, 4, 0, 9, 0, 1]);
    }

    #[test]
    fn the_packed_matrix_of_ten_to_the_nine_cells_fits_the_budget() {
        // docs/15 §4 test 26: 10⁹ cells → matrix < 150 MB.
        //
        // The pattern is the one a real coverage has: the disposition of a
        // column is decided per column (consumed, dropped, deferred) and a
        // small share of the rows carries a row-level exception (pending,
        // rejected, quarantined, exploded). 20 blocks of 1 000 000 rows × 50
        // columns = 10⁹ cells.
        let rows_per_block = 1_000_000u64;
        let columns = 50u32;
        let blocks = 20u64;
        let exceptions_per_column = 10_000u64; // 1 % of the rows
        let mut total = 0u64;
        for _ in 0..blocks {
            let mut rle = CoverageRle::new();
            for column in 0..columns {
                let base = match column % 10 {
                    0 => 4u8, // dropped
                    5 => 5,   // deferred
                    _ => 1,   // consumed
                };
                let mut row = 0u64;
                while row < rows_per_block {
                    let exception_at = row + (rows_per_block - row).min(100);
                    rle.push_run(base, exception_at - row);
                    let exception = match (row / 100) % 4 {
                        0 => 9u8, // pending_decision
                        1 => 7,   // rejected
                        2 => 6,   // quarantined
                        _ => 8,   // exploded_empty
                    };
                    rle.push_run(exception, 1);
                    row = exception_at + 1;
                }
                let _ = exceptions_per_column;
            }
            total += rle.encoded_len() + 19;
        }
        assert_eq!(blocks * rows_per_block * u64::from(columns), 1_000_000_000);
        assert!(
            total < 150 * 1024 * 1024,
            "the packed matrix is {total} bytes, over the 150 MB budget"
        );
    }
}
