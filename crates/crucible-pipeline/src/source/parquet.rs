//! Parquet source adapter: the subset of `crucible.parquet_layout.v1` that
//! `crucible-core::parquet` reads (docs/01 §3.3, docs/20 §10).
//!
//! The layout declares no logical type for `BYTE_ARRAY`, so the bytes are kept
//! as `RAW_BYTES` (docs/02 §A.3.1 rule 4c); `INT64` and `INT32` are `RAW_INT`.
//! Nothing is interpreted.
//!
//! `__phys` is the row of the file, 1-based: `row 1 234 of extract.parquet`
//! (docs/02 §B.11 has no Parquet row; IMPLEMENTATION_NOTES.md D-34).
//!
//! **Limitation (IMPLEMENTATION_NOTES.md G-08):** `core::parquet::read` holds
//! the file in memory, so a Parquet source is bounded by memory.

use std::path::Path;

use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::parquet::{read, ColumnType, ParquetFile, Values};
use crucible_core::source::{CellFinding, RowStream, SourceColumn, SourceRow};
use crucible_core::taxonomy::ReasonCode;

use super::group_digits;
use super::mapping::{decode, Connector, SourceType, SourceValue};

fn refused(file: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("parquet {file}: {what}"))
}

/// A Parquet file opened as one source object.
#[derive(Debug)]
pub struct ParquetSource {
    file_name: String,
    file: ParquetFile,
}

impl ParquetSource {
    /// Opens and reads the file.
    pub fn open(path: &Path) -> Result<ParquetSource> {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown".to_string());
        let bytes =
            std::fs::read(path).map_err(|_| refused(&file_name, "the file cannot be read"))?;
        let file =
            read(&bytes).map_err(|_| refused(&file_name, "the file is not readable Parquet"))?;
        Ok(ParquetSource { file_name, file })
    }

    /// The columns, in file order.
    pub fn columns(&self) -> Vec<SourceColumn> {
        self.file
            .columns
            .iter()
            .enumerate()
            .map(|(ordinal, column)| SourceColumn {
                ordinal: ordinal as u16,
                name: column.name.clone(),
            })
            .collect()
    }

    /// Number of rows.
    pub fn rows(&self) -> u64 {
        self.file.num_rows as u64
    }

    /// The rows as a stream in file order.
    pub fn stream(&self) -> ParquetRowStream<'_> {
        ParquetRowStream {
            source: self,
            index: 0,
        }
    }
}

/// A stream of Parquet rows in file order.
#[derive(Debug)]
pub struct ParquetRowStream<'a> {
    source: &'a ParquetSource,
    index: usize,
}

impl RowStream for ParquetRowStream<'_> {
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        if self.index >= self.source.file.num_rows {
            return Ok(None);
        }
        let read_seq = self.index as u64;
        let mut cells = Vec::with_capacity(self.source.file.columns.len());
        for (ordinal, column) in self.source.file.columns.iter().enumerate() {
            let (source, input) = match (&column.ty, &column.values) {
                (ColumnType::Int64, Values::Int64(values)) => (
                    SourceType::ParquetInt64,
                    SourceValue::I64(values[self.index]),
                ),
                (ColumnType::Int32, Values::Int32(values)) => (
                    SourceType::ParquetInt32,
                    SourceValue::I64(i64::from(values[self.index])),
                ),
                (ColumnType::ByteArray, Values::ByteArray(values)) => (
                    SourceType::ParquetByteArray,
                    SourceValue::Bytes(&values[self.index]),
                ),
                _ => {
                    return Err(refused(
                        &self.source.file_name,
                        "a column's type does not match its values",
                    ))
                }
            };
            let decoded = decode(Connector::Parquet, source, input, Encoding::Utf8)?;
            if let Some(reason) = decoded.finding {
                findings.push(CellFinding {
                    read_seq,
                    col: ordinal as u16,
                    reason,
                });
            }
            cells.push(decoded.value);
        }
        let phys = format!(
            "row {} of {}",
            group_digits(read_seq + 1),
            self.source.file_name
        );
        self.index += 1;
        Ok(Some(SourceRow {
            read_seq,
            phys,
            cells,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::canonical::RawValue;
    use crucible_core::parquet::{write, Column, WriteOptions};

    fn sample() -> Vec<u8> {
        let columns = vec![
            Column {
                name: "__row_ordinal".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(vec![0, 1, 2]),
            },
            Column {
                name: "A".to_string(),
                ty: ColumnType::ByteArray,
                values: Values::ByteArray(vec![vec![0x11, 0, 0, 0, 1, b'a'], vec![0x10], vec![]]),
            },
            Column {
                name: "B".to_string(),
                ty: ColumnType::Int32,
                values: Values::Int32(vec![7, -1, 0]),
            },
        ];
        write(&columns, &WriteOptions::default()).unwrap()
    }

    fn write_temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-parquet-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("extract.parquet");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn rows_are_read_in_file_order_with_their_types() {
        let path = write_temp("rows", &sample());
        let source = ParquetSource::open(&path).unwrap();
        assert_eq!(source.columns().len(), 3);
        assert_eq!(source.rows(), 3);
        let mut stream = source.stream();
        let mut findings = Vec::new();
        let first = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(first.read_seq, 0);
        assert_eq!(first.phys, "row 1 of extract.parquet");
        assert_eq!(first.cells[0], RawValue::Int(0));
        assert_eq!(
            first.cells[1],
            RawValue::Bytes(vec![0x11, 0, 0, 0, 1, b'a'])
        );
        assert_eq!(first.cells[2], RawValue::Int(7));
        let second = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(second.cells[1], RawValue::Bytes(vec![0x10]));
        assert_eq!(second.cells[2], RawValue::Int(-1));
        let third = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(third.cells[1], RawValue::Bytes(Vec::new()));
        assert!(stream.next_row(&mut findings).unwrap().is_none());
        assert!(findings.is_empty());
    }

    #[test]
    fn a_file_that_is_not_parquet_is_refused() {
        let path = write_temp("bad", b"not parquet at all");
        let err = ParquetSource::open(&path).unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
    }
}
