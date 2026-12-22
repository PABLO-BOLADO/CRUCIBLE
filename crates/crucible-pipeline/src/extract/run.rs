//! The sorted runs of phase a and the k-way merge of phase b (docs/04 §1.0.2,
//! H-126).
//!
//! **Phase a** reads the object once and spills *sorted runs* into
//! `tmp\<job_id>\runs\<object>\`; **phase b** merges them with a k-way merge,
//! which is what assigns the `row_ordinal`.
//!
//! The total order is the one of docs/04 §1.0.2:
//!
//! 1. the **declared key**, when there is one and it is unique;
//! 2. otherwise the **canonical RAW bytes of the whole row**, compared in byte
//!    order;
//! 3. a tie — rows identical byte for byte — is broken by `read_seq`, and the
//!    group is a `DUPLICATE_ROW` for a human to decide on.
//!
//! **The run format is in-house** (IMPLEMENTATION_NOTES.md D-37): a length-
//! prefixed binary stream that can be read **row by row**, which is what the
//! merge needs. `core::parquet::read` holds a whole file in memory, so a
//! Parquet run could not bound the memory of the merge. No document specifies
//! the format of the runs (docs/20 §8 says only `tmp\<job_id>\*.age`).

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::fmt;
use std::io::{BufReader, Cursor as IoCursor, Read, Write};
use std::path::{Path, PathBuf};

use crucible_core::canonical::{raw_encode, RawValue};
use crucible_core::error::{CrucibleError, ErrorCode, Result};

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(crucible_core::taxonomy::ReasonCode::ExtractAborted)
        .with_address(format!("extract run: {what}"))
}

/// One row of a run or of the merge.
#[derive(Debug, Clone, PartialEq)]
pub struct RunRow {
    /// The declared key's bytes; empty when no key is declared.
    pub declared_key: Vec<u8>,
    /// The canonical bytes of the whole row, cells in column order.
    pub row_bytes: Vec<u8>,
    /// The order in which the engine delivered the row.
    pub read_seq: u64,
    /// The physical position.
    pub phys: String,
    /// The cells.
    pub cells: Vec<RawValue>,
}

impl RunRow {
    /// Builds a row from its cells.
    pub fn new(declared_key: Vec<u8>, read_seq: u64, phys: String, cells: Vec<RawValue>) -> RunRow {
        let mut row_bytes = Vec::with_capacity(cells.len() * 16);
        for cell in &cells {
            row_bytes.extend_from_slice(&raw_encode(cell));
        }
        RunRow {
            declared_key,
            row_bytes,
            read_seq,
            phys,
            cells,
        }
    }

    /// Bytes this row occupies in memory, approximately.
    pub fn estimated_bytes(&self) -> u64 {
        self.row_bytes.len() as u64 + self.declared_key.len() as u64 + self.phys.len() as u64 + 96
    }
}

/// The total order of docs/04 §1.0.2.
pub fn compare_rows(left: &RunRow, right: &RunRow, use_declared_key: bool) -> Ordering {
    if use_declared_key {
        match left.declared_key.cmp(&right.declared_key) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    match left.row_bytes.cmp(&right.row_bytes) {
        Ordering::Equal => left.read_seq.cmp(&right.read_seq),
        other => other,
    }
}

fn write_u32<W: Write>(writer: &mut W, value: u32) -> Result<()> {
    writer
        .write_all(&value.to_le_bytes())
        .map_err(|_| broken("a run cannot be written"))
}

fn write_bytes<W: Write>(writer: &mut W, bytes: &[u8]) -> Result<()> {
    write_u32(writer, bytes.len() as u32)?;
    writer
        .write_all(bytes)
        .map_err(|_| broken("a run cannot be written"))
}

fn read_u32<R: Read>(reader: &mut R) -> Result<u32> {
    let mut buffer = [0u8; 4];
    reader
        .read_exact(&mut buffer)
        .map_err(|_| broken("a run ends inside a field"))?;
    Ok(u32::from_le_bytes(buffer))
}

fn read_bytes<R: Read>(reader: &mut R) -> Result<Vec<u8>> {
    let length = read_u32(reader)? as usize;
    let mut buffer = vec![0u8; length];
    reader
        .read_exact(&mut buffer)
        .map_err(|_| broken("a run ends inside a field"))?;
    Ok(buffer)
}

/// Writes one sorted run.
pub fn write_run(path: &Path, rows: &[RunRow]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| broken("a run directory cannot be created"))?;
    }
    let mut buffer: Vec<u8> = Vec::new();
    for row in rows {
        buffer.extend_from_slice(&row.read_seq.to_le_bytes());
        write_bytes(&mut buffer, &row.declared_key)?;
        write_bytes(&mut buffer, row.phys.as_bytes())?;
        write_u32(&mut buffer, row.cells.len() as u32)?;
        for cell in &row.cells {
            write_bytes(&mut buffer, &raw_encode(cell))?;
        }
    }
    // A sorted run carries values of A: encrypted at rest when the data key
    // is registered for the `tmp\` directory (docs/14 §4.1, W6).
    crate::atrest::write_atrest_in_place(path, &buffer)
        .map_err(|_| broken("a run cannot be written"))
}

/// Reads one run row by row.
pub struct RunReader {
    reader: BufReader<IoCursor<Vec<u8>>>,
}

impl fmt::Debug for RunReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RunReader")
    }
}

impl RunReader {
    /// Opens a run.
    pub fn open(path: &Path) -> Result<RunReader> {
        let bytes =
            crate::atrest::read_plain(path).map_err(|_| broken("a run cannot be opened"))?;
        Ok(RunReader {
            reader: BufReader::new(IoCursor::new(bytes)),
        })
    }

    /// The next row, or `None` at the end of the run.
    pub fn next_row(&mut self) -> Result<Option<RunRow>> {
        let mut seq = [0u8; 8];
        match self.reader.read_exact(&mut seq) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(_) => return Err(broken("a run cannot be read")),
        }
        let read_seq = u64::from_le_bytes(seq);
        let declared_key = read_bytes(&mut self.reader)?;
        let phys = read_bytes(&mut self.reader)?;
        let count = read_u32(&mut self.reader)? as usize;
        let mut cells = Vec::with_capacity(count);
        for _ in 0..count {
            let bytes = read_bytes(&mut self.reader)?;
            cells.push(decode_cell(&bytes)?);
        }
        Ok(Some(RunRow {
            declared_key,
            row_bytes: Vec::new(),
            read_seq,
            phys: String::from_utf8(phys)
                .map_err(|_| broken("a physical position is not UTF-8"))?,
            cells,
        }))
    }
}

/// Decodes a canonical RAW cell back into its value.
///
/// The exact inverse of `raw_encode` for every type the extract can hold; a
/// run stores the canonical bytes, and the merge needs the value again for the
/// profile and the index.
pub fn decode_cell(bytes: &[u8]) -> Result<RawValue> {
    let prefix = *bytes.first().ok_or_else(|| broken("an empty cell"))?;
    let body = &bytes[1..];
    let fixed = |len: usize| -> std::result::Result<&[u8], CrucibleError> {
        if body.len() < len {
            return Err(broken("a cell is shorter than its type"));
        }
        Ok(&body[..len])
    };
    let with_length = |offset: usize| -> std::result::Result<&[u8], CrucibleError> {
        let header = fixed(offset + 4)?;
        let length = u32::from_be_bytes(
            header[offset..offset + 4]
                .try_into()
                .map_err(|_| broken("a length prefix"))?,
        ) as usize;
        let start = offset + 4;
        if body.len() < start + length {
            return Err(broken("a cell is shorter than its length prefix"));
        }
        Ok(&body[start..start + length])
    };
    let value = match prefix {
        0x10 => RawValue::Null,
        0x11 => RawValue::Text(
            String::from_utf8(with_length(0)?.to_vec()).map_err(|_| broken("a text cell"))?,
        ),
        0x12 => RawValue::Int(i64::from_be_bytes(
            fixed(8)?.try_into().map_err(|_| broken("an INT cell"))?,
        )),
        0x13 => RawValue::Decimal {
            scale: *fixed(17)?.first().ok_or_else(|| broken("a DECIMAL cell"))?,
            value: i128::from_be_bytes(
                fixed(17)?[1..17]
                    .try_into()
                    .map_err(|_| broken("a DECIMAL cell"))?,
            ),
        },
        0x14 => RawValue::Float(f64::from_bits(u64::from_be_bytes(
            fixed(8)?.try_into().map_err(|_| broken("a FLOAT cell"))?,
        ))),
        0x15 => RawValue::Date(i32::from_be_bytes(
            fixed(4)?.try_into().map_err(|_| broken("a DATE cell"))?,
        )),
        0x16 => RawValue::Timestamp {
            secs: i64::from_be_bytes(
                fixed(14)?[..8]
                    .try_into()
                    .map_err(|_| broken("a TIMESTAMP cell"))?,
            ),
            nanos: u32::from_be_bytes(
                fixed(14)?[8..12]
                    .try_into()
                    .map_err(|_| broken("a TIMESTAMP cell"))?,
            ),
            offset_min: i16::from_be_bytes(
                fixed(14)?[12..14]
                    .try_into()
                    .map_err(|_| broken("a TIMESTAMP cell"))?,
            ),
        },
        0x17 => RawValue::Bool(*fixed(1)?.first().ok_or_else(|| broken("a BOOL cell"))? != 0),
        0x18 => RawValue::Bytes(with_length(0)?.to_vec()),
        0x19 => RawValue::Error {
            code: u16::from_be_bytes(fixed(2)?.try_into().map_err(|_| broken("an ERROR cell"))?),
            bytes: with_length(2)?.to_vec(),
        },
        0x1A => RawValue::Time(u64::from_be_bytes(
            fixed(8)?.try_into().map_err(|_| broken("a TIME cell"))?,
        )),
        0x1B => RawValue::BigDec(
            String::from_utf8(with_length(0)?.to_vec()).map_err(|_| broken("a BIGDEC cell"))?,
        ),
        _ => return Err(broken("a cell with an unknown prefix")),
    };
    Ok(value)
}

/// A cursor of the merge: one run and its position.
struct Cursor {
    reader: RunReader,
    current: Option<RunRow>,
    use_declared_key: bool,
}

impl Cursor {
    fn advance(&mut self) -> Result<()> {
        self.current = self.reader.next_row()?;
        if let Some(row) = self.current.as_mut() {
            if row.row_bytes.is_empty() {
                let mut row_bytes = Vec::with_capacity(row.cells.len() * 16);
                for cell in &row.cells {
                    row_bytes.extend_from_slice(&raw_encode(cell));
                }
                row.row_bytes = row_bytes;
            }
        }
        Ok(())
    }
}

impl PartialEq for Cursor {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Cursor {}

impl PartialOrd for Cursor {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Cursor {
    /// A min-heap: the smallest row must come out first, so the comparison is
    /// reversed with respect to [`compare_rows`].
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.current, &other.current) {
            (Some(left), Some(right)) => compare_rows(right, left, self.use_declared_key),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
}

/// The k-way merge of the runs of one object.
pub struct Merge {
    heap: BinaryHeap<Cursor>,
}

impl fmt::Debug for Merge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Merge")
            .field("runs", &self.heap.len())
            .finish()
    }
}

impl Merge {
    /// Opens every run and merges them.
    pub fn open(paths: &[PathBuf], use_declared_key: bool) -> Result<Merge> {
        let mut heap = BinaryHeap::new();
        for path in paths {
            let mut cursor = Cursor {
                reader: RunReader::open(path)?,
                current: None,
                use_declared_key,
            };
            cursor.advance()?;
            if cursor.current.is_some() {
                heap.push(cursor);
            }
        }
        Ok(Merge { heap })
    }

    /// The next row of the merge, or `None` when every run is exhausted.
    pub fn next_row(&mut self) -> Result<Option<RunRow>> {
        let Some(mut cursor) = self.heap.pop() else {
            return Ok(None);
        };
        let row = cursor.current.take();
        cursor.advance()?;
        if cursor.current.is_some() {
            self.heap.push(cursor);
        }
        Ok(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(seq: u64, text: &str) -> RunRow {
        RunRow::new(
            Vec::new(),
            seq,
            format!("observation {seq}"),
            vec![RawValue::Text(text.to_string())],
        )
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-run-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn every_raw_type_survives_a_run() {
        let cells = vec![
            RawValue::Null,
            RawValue::Text("José".to_string()),
            RawValue::Int(-7),
            RawValue::Decimal {
                scale: 2,
                value: -1234,
            },
            RawValue::Float(1.5),
            RawValue::Date(-1),
            RawValue::Timestamp {
                secs: 1,
                nanos: 2,
                offset_min: 0x7FFF,
            },
            RawValue::Bool(true),
            RawValue::Bytes(vec![0, 1, 255]),
            RawValue::Error {
                code: 4,
                bytes: b"x".to_vec(),
            },
            RawValue::Time(3),
            RawValue::BigDec("-1.5".to_string()),
        ];
        let dir = scratch("types");
        let path = dir.join("run-0.run");
        let rows = vec![RunRow::new(Vec::new(), 0, "p".to_string(), cells.clone())];
        write_run(&path, &rows).unwrap();
        let mut reader = RunReader::open(&path).unwrap();
        let back = reader.next_row().unwrap().unwrap();
        assert_eq!(back.cells, cells);
        assert!(reader.next_row().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_merge_returns_the_rows_in_the_total_order() {
        let dir = scratch("merge");
        let mut runs = Vec::new();
        for (index, texts) in [vec!["b", "d"], vec!["a", "e"], vec!["c"]]
            .iter()
            .enumerate()
        {
            let mut rows: Vec<RunRow> = texts
                .iter()
                .enumerate()
                .map(|(position, text)| row((index * 10 + position) as u64, text))
                .collect();
            rows.sort_by(|left, right| compare_rows(left, right, false));
            let path = dir.join(format!("run-{index}.run"));
            write_run(&path, &rows).unwrap();
            runs.push(path);
        }
        let mut merge = Merge::open(&runs, false).unwrap();
        let mut order = Vec::new();
        while let Some(row) = merge.next_row().unwrap() {
            match &row.cells[0] {
                RawValue::Text(text) => order.push(text.clone()),
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(order, vec!["a", "b", "c", "d", "e"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn identical_rows_are_broken_by_read_seq() {
        let dir = scratch("ties");
        let mut rows = vec![row(7, "x"), row(3, "x")];
        rows.sort_by(|left, right| compare_rows(left, right, false));
        let path = dir.join("run-0.run");
        write_run(&path, &rows).unwrap();
        let mut merge = Merge::open(&[path], false).unwrap();
        assert_eq!(merge.next_row().unwrap().unwrap().read_seq, 3);
        assert_eq!(merge.next_row().unwrap().unwrap().read_seq, 7);
        assert!(merge.next_row().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_declared_key_orders_before_the_row_bytes() {
        let left = RunRow::new(
            vec![2],
            0,
            "p".to_string(),
            vec![RawValue::Text("z".into())],
        );
        let right = RunRow::new(
            vec![1],
            1,
            "p".to_string(),
            vec![RawValue::Text("a".into())],
        );
        assert_eq!(compare_rows(&left, &right, true), Ordering::Greater);
        // Without the declared key the row bytes decide: "z" after "a".
        assert_eq!(compare_rows(&left, &right, false), Ordering::Greater);
        // With equal declared keys the row bytes decide again.
        let left = RunRow::new(
            vec![1],
            0,
            "p".to_string(),
            vec![RawValue::Text("z".into())],
        );
        assert_eq!(compare_rows(&left, &right, true), Ordering::Greater);
        let left = RunRow::new(
            vec![1],
            0,
            "p".to_string(),
            vec![RawValue::Text("0".into())],
        );
        assert_eq!(compare_rows(&left, &right, true), Ordering::Less);
    }

    #[test]
    fn an_empty_run_merges_to_nothing() {
        let dir = scratch("empty");
        let path = dir.join("run-0.run");
        write_run(&path, &[]).unwrap();
        let mut merge = Merge::open(&[path], false).unwrap();
        assert!(merge.next_row().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
