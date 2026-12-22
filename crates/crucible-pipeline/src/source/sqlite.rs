//! SQLite source adapter: one read-only transaction (docs/01 §3.3,
//! docs/04 §1.0.1).
//!
//! "The whole extraction happens inside **one read-only transaction** with
//! snapshot isolation" (docs/04 §1.0.1). The adapter opens the file read-only,
//! begins one transaction and reads inside it; the declared isolation
//! (`SNAPSHOT` or `REPEATABLE READ`) is recorded, and a SQLite read
//! transaction gives both (IMPLEMENTATION_NOTES.md D-35).
//!
//! SQLite is dynamically typed, so the source type of a cell is the **runtime**
//! type of the value, not the declared column type: `NULL`, `INTEGER`, `REAL`,
//! `TEXT`, `BLOB` (docs/02 §A.3.1 rule 4c). A `TEXT` value that does not decode
//! with the declared encoding is `RAW_BYTES` with `ENCODING_INVALID`.
//!
//! The rows are read in `rowid` order when the table has one, which makes the
//! delivery order — and therefore `read_seq` and the tie-break of the total
//! order — deterministic. A `WITHOUT ROWID` table has no such order: it is read
//! in scan order and the extract records the risk, as docs/04 §1.0.1 requires.
//!
//! `__phys` is the rowid: `rowid 4 471 of LB` (docs/02 §B.11 has no SQL row;
//! IMPLEMENTATION_NOTES.md D-34).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crucible_core::canonical::RawValue;
use crucible_core::config::SqlIsolation;
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::source::{CellFinding, RowStream, SourceColumn, SourceRow};
use crucible_core::taxonomy::ReasonCode;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use super::group_digits;
use super::mapping::{decode, Connector, SourceType, SourceValue};

/// Rows read per statement when the table has a rowid.
const CHUNK_ROWS: usize = 4096;

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("sqlite: {what}"))
}

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// A SQLite table opened as one source object.
#[derive(Debug)]
pub struct SqliteSource {
    path: PathBuf,
    table: String,
    columns: Vec<String>,
    has_rowid: bool,
    isolation: SqlIsolation,
}

impl SqliteSource {
    /// Opens the database read-only and inspects the table.
    pub fn open(path: &Path, table: &str, isolation: SqlIsolation) -> Result<SqliteSource> {
        let connection = open_read_only(path)?;
        let quoted = quote_identifier(table);
        let statement = connection
            .prepare(&format!("SELECT * FROM {quoted} LIMIT 0"))
            .map_err(|_| refused("the table does not exist or cannot be read"))?;
        let columns: Vec<String> = statement
            .column_names()
            .into_iter()
            .map(str::to_string)
            .collect();
        if columns.is_empty() {
            return Err(refused("the table has no columns"));
        }
        let has_rowid = connection
            .prepare(&format!("SELECT rowid FROM {quoted} LIMIT 0"))
            .is_ok();
        Ok(SqliteSource {
            path: path.to_path_buf(),
            table: table.to_string(),
            columns,
            has_rowid,
            isolation,
        })
    }

    /// The columns of the table, in table order.
    pub fn columns(&self) -> Vec<SourceColumn> {
        self.columns
            .iter()
            .enumerate()
            .map(|(ordinal, name)| SourceColumn {
                ordinal: ordinal as u16,
                name: name.clone(),
            })
            .collect()
    }

    /// `true` when the rows are read in `rowid` order.
    pub fn has_rowid(&self) -> bool {
        self.has_rowid
    }

    /// The declared isolation.
    pub fn isolation(&self) -> SqlIsolation {
        self.isolation
    }

    /// Opens the rows as a stream, inside one read-only transaction.
    pub fn stream(&self, encoding: Encoding) -> Result<SqliteRowStream> {
        let connection = open_read_only(&self.path)?;
        connection
            .execute_batch("BEGIN")
            .map_err(|_| refused("the read transaction cannot be started"))?;
        Ok(SqliteRowStream {
            connection,
            table: self.table.clone(),
            columns: self.columns.clone(),
            has_rowid: self.has_rowid,
            encoding,
            last_rowid: None,
            buffer: VecDeque::new(),
            read_seq: 0,
            exhausted: false,
        })
    }
}

fn open_read_only(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| refused("the database cannot be opened read-only"))
}

/// A stream of SQLite rows in delivery order.
#[derive(Debug)]
pub struct SqliteRowStream {
    connection: Connection,
    table: String,
    columns: Vec<String>,
    has_rowid: bool,
    encoding: Encoding,
    last_rowid: Option<i64>,
    buffer: VecDeque<(Option<i64>, Vec<RawValue>, Vec<CellFinding>)>,
    read_seq: u64,
    exhausted: bool,
}

impl SqliteRowStream {
    fn fill(&mut self) -> Result<()> {
        if self.exhausted {
            return Ok(());
        }
        let quoted = quote_identifier(&self.table);
        let (sql, with_rowid) = if self.has_rowid {
            (
                format!(
                    "SELECT rowid, * FROM {quoted} WHERE rowid > ?1 ORDER BY rowid LIMIT {CHUNK_ROWS}"
                ),
                true,
            )
        } else {
            (format!("SELECT * FROM {quoted}"), false)
        };
        let mut statement = self
            .connection
            .prepare(&sql)
            .map_err(|_| refused("the rows cannot be read"))?;
        let mut rows = if with_rowid {
            let last = self.last_rowid.unwrap_or(i64::MIN);
            statement
                .query([last])
                .map_err(|_| refused("the rows cannot be read"))?
        } else {
            statement
                .query([])
                .map_err(|_| refused("the rows cannot be read"))?
        };
        let mut read = 0usize;
        while let Some(row) = rows.next().map_err(|_| refused("a row cannot be read"))? {
            let read_seq = self.read_seq + read as u64;
            let offset = usize::from(with_rowid);
            let rowid = if with_rowid {
                let id: i64 = row
                    .get(0)
                    .map_err(|_| refused("the rowid cannot be read"))?;
                self.last_rowid = Some(id);
                Some(id)
            } else {
                None
            };
            let mut cells = Vec::with_capacity(self.columns.len());
            let mut findings = Vec::new();
            for ordinal in 0..self.columns.len() {
                let value = row
                    .get_ref(offset + ordinal)
                    .map_err(|_| refused("a value cannot be read"))?;
                let (source, input) = match value {
                    ValueRef::Null => (SourceType::SqlNull, SourceValue::Null),
                    ValueRef::Integer(v) => (SourceType::SqlInteger, SourceValue::I64(v)),
                    ValueRef::Real(v) => (SourceType::SqlReal, SourceValue::F64(v)),
                    ValueRef::Text(bytes) => (SourceType::SqlText, SourceValue::Bytes(bytes)),
                    ValueRef::Blob(bytes) => (SourceType::SqlBlob, SourceValue::Bytes(bytes)),
                };
                let decoded = decode(Connector::Sqlite, source, input, self.encoding)?;
                if let Some(reason) = decoded.finding {
                    findings.push(CellFinding {
                        read_seq,
                        col: ordinal as u16,
                        reason,
                    });
                }
                cells.push(decoded.value);
            }
            self.buffer.push_back((rowid, cells, findings));
            read += 1;
        }
        if !with_rowid || read < CHUNK_ROWS {
            self.exhausted = true;
        }
        Ok(())
    }
}

impl RowStream for SqliteRowStream {
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        if self.buffer.is_empty() {
            self.fill()?;
            if self.buffer.is_empty() {
                return Ok(None);
            }
        }
        let Some((rowid, cells, row_findings)) = self.buffer.pop_front() else {
            return Ok(None);
        };
        findings.extend(row_findings);
        let phys = match rowid {
            Some(id) => format!("rowid {} of {}", group_digits(id.max(0) as u64), self.table),
            None => format!("row {} of {}", group_digits(self.read_seq + 1), self.table),
        };
        let row = SourceRow {
            read_seq: self.read_seq,
            phys,
            cells,
        };
        self.read_seq += 1;
        Ok(Some(row))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("crucible-pipeline-sqlite-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { dir }
        }

        fn path(&self) -> PathBuf {
            self.dir.join("source.db")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn build(name: &str, rows: usize) -> Scratch {
        let scratch = Scratch::new(name);
        let connection = Connection::open(scratch.path()).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE LB (STUDYID TEXT, SUBJID TEXT, LBDTM REAL, N INTEGER, RAW BLOB);
                 CREATE TABLE NOWITHOUT (a TEXT, b INTEGER, PRIMARY KEY (a, b)) WITHOUT ROWID;",
            )
            .unwrap();
        let mut statement = connection
            .prepare("INSERT INTO LB VALUES (?1, ?2, ?3, ?4, ?5)")
            .unwrap();
        for index in 0..rows {
            statement
                .execute(rusqlite::params![
                    "XP-301",
                    format!("S-{index:04}"),
                    1_767_228_420.5f64,
                    index as i64,
                    vec![0u8, 1, 2]
                ])
                .unwrap();
        }
        connection
            .execute_batch("INSERT INTO NOWITHOUT VALUES ('a', 1), ('b', 2)")
            .unwrap();
        drop(statement);
        drop(connection);
        scratch
    }

    #[test]
    fn rows_are_read_in_rowid_order_with_their_runtime_types() {
        let scratch = build("types", 3);
        let source = SqliteSource::open(&scratch.path(), "LB", SqlIsolation::Snapshot).unwrap();
        assert_eq!(source.columns().len(), 5);
        assert!(source.has_rowid());
        let mut stream = source.stream(Encoding::Utf8).unwrap();
        let mut findings = Vec::new();
        let first = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(first.read_seq, 0);
        assert_eq!(first.phys, "rowid 1 of LB");
        assert_eq!(first.cells[0], RawValue::Text("XP-301".to_string()));
        assert_eq!(first.cells[1], RawValue::Text("S-0000".to_string()));
        assert_eq!(first.cells[2], RawValue::Float(1_767_228_420.5));
        assert_eq!(first.cells[3], RawValue::Int(0));
        assert_eq!(first.cells[4], RawValue::Bytes(vec![0, 1, 2]));
        let second = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(second.phys, "rowid 2 of LB");
        assert_eq!(second.cells[3], RawValue::Int(1));
        let third = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(third.cells[1], RawValue::Text("S-0002".to_string()));
        assert!(stream.next_row(&mut findings).unwrap().is_none());
        assert!(findings.is_empty());
    }

    #[test]
    fn a_null_is_a_null_and_a_text_that_does_not_decode_is_bytes() {
        let scratch = Scratch::new("nulls");
        let connection = Connection::open(scratch.path()).unwrap();
        connection
            .execute_batch("CREATE TABLE T (a TEXT, b TEXT, c INTEGER)")
            .unwrap();
        connection
            .execute(
                // A BLOB bound as TEXT: the bytes are not valid UTF-8.
                "INSERT INTO T VALUES (?1, CAST(?2 AS TEXT), ?3)",
                rusqlite::params!["ok", b"Parac\xE9tamol".to_vec(), rusqlite::types::Null],
            )
            .unwrap();
        drop(connection);
        let source = SqliteSource::open(&scratch.path(), "T", SqlIsolation::Snapshot).unwrap();
        let mut stream = source.stream(Encoding::Utf8).unwrap();
        let mut findings = Vec::new();
        let row = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(row.cells[0], RawValue::Text("ok".to_string()));
        assert_eq!(row.cells[1], RawValue::Bytes(b"Parac\xE9tamol".to_vec()));
        assert_eq!(row.cells[2], RawValue::Null);
        assert_eq!(
            findings,
            vec![CellFinding {
                read_seq: 0,
                col: 1,
                reason: ReasonCode::EncodingInvalid
            }]
        );
    }

    #[test]
    fn a_table_without_a_rowid_is_read_in_scan_order() {
        let scratch = build("nowitout", 0);
        let source =
            SqliteSource::open(&scratch.path(), "NOWITHOUT", SqlIsolation::RepeatableRead).unwrap();
        assert!(!source.has_rowid());
        let mut stream = source.stream(Encoding::Utf8).unwrap();
        let mut findings = Vec::new();
        let first = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(first.phys, "row 1 of NOWITHOUT");
        let second = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(second.phys, "row 2 of NOWITHOUT");
        assert!(stream.next_row(&mut findings).unwrap().is_none());
    }

    #[test]
    fn a_table_that_does_not_exist_is_refused() {
        let scratch = build("missing", 0);
        let err = SqliteSource::open(&scratch.path(), "NOPE", SqlIsolation::Snapshot).unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
    }

    #[test]
    fn a_chunked_read_returns_every_row_exactly_once() {
        let rows = CHUNK_ROWS + 10;
        let scratch = build("chunks", rows);
        let source = SqliteSource::open(&scratch.path(), "LB", SqlIsolation::Snapshot).unwrap();
        let mut stream = source.stream(Encoding::Utf8).unwrap();
        let mut findings = Vec::new();
        let mut count = 0u64;
        let mut previous = -1i64;
        while let Some(row) = stream.next_row(&mut findings).unwrap() {
            assert_eq!(row.read_seq, count);
            let id = match row.cells[3] {
                RawValue::Int(value) => value,
                ref other => panic!("unexpected cell {other:?}"),
            };
            assert!(id > previous, "the rowid order must be strictly increasing");
            previous = id;
            count += 1;
        }
        assert_eq!(count, rows as u64);
    }
}
