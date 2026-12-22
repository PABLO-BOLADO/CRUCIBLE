//! CSV export adapter with a declared dialect (`generic_csv`, docs/01 §3.3).
//!
//! One source object per file; the columns are the header's, in header order
//! (docs/02 §B.11). The dialect is **declared** (docs/04 §1.0.1) and the
//! encoding too: nothing is sniffed. A field that does not decode with the
//! declared encoding is `RAW_BYTES` with `ENCODING_INVALID`; an empty field is
//! a text of length 0, never a null (docs/02 §A.3.1 rule 4e).
//!
//! `__phys` is the line the record starts on, as `line 40 113 of vs.csv`
//! (docs/02 §B.11); `read_seq` is the 0-based delivery index.
//!
//! **Limitation (IMPLEMENTATION_NOTES.md G-08):** the file is parsed whole, so
//! a CSV source is bounded by memory. The MVP source is `generic_odm`; a
//! streaming CSV reader is required before a CSV source at the scale of the
//! SLOs of docs/15 §5.

use std::path::Path;

use crucible_core::canonical::RawValue;
use crucible_core::csv::{parse_records, CsvDialect, ParsedRecord};
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::ids::col_to_letters;
use crucible_core::source::{CellFinding, RowStream, SourceColumn, SourceRow};
use crucible_core::taxonomy::ReasonCode;

use super::group_digits;
use super::mapping::{decode, Connector, SourceType, SourceValue};

fn refused(file: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("csv {file}: {what}"))
}

/// A CSV file opened as one source object.
#[derive(Debug)]
pub struct CsvSource {
    file_name: String,
    encoding: Encoding,
    header: Vec<String>,
    records: Vec<ParsedRecord>,
}

impl CsvSource {
    /// Opens the file with the declared dialect and encoding.
    pub fn open(path: &Path, dialect: &CsvDialect, encoding: Encoding) -> Result<CsvSource> {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown".to_string());
        let bytes =
            std::fs::read(path).map_err(|_| refused(&file_name, "the file cannot be read"))?;
        let mut records = parse_records(&bytes, dialect)
            .map_err(|_| refused(&file_name, "the file is not CSV with the declared dialect"))?;
        let header = if dialect.has_header {
            let first = records
                .first()
                .ok_or_else(|| refused(&file_name, "the file has no header record"))?;
            let mut names = Vec::with_capacity(first.fields.len());
            for field in &first.fields {
                let name = encoding.decode(field).map_err(|_| {
                    refused(
                        &file_name,
                        "a column name does not decode with the declared encoding",
                    )
                })?;
                names.push(name);
            }
            records.remove(0);
            names
        } else {
            let width = records
                .first()
                .map(|record| record.fields.len())
                .unwrap_or(0);
            (0..width)
                .map(|ordinal| col_to_letters(ordinal as u16))
                .collect()
        };
        if header.is_empty() {
            return Err(refused(&file_name, "the file has no columns"));
        }
        for record in &records {
            if record.fields.len() != header.len() {
                return Err(refused(
                    &file_name,
                    &format!(
                        "the record at line {} has {} fields and the header has {}",
                        record.line,
                        record.fields.len(),
                        header.len()
                    ),
                ));
            }
        }
        Ok(CsvSource {
            file_name,
            encoding,
            header,
            records,
        })
    }

    /// The name of the file.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The columns, in header order.
    pub fn columns(&self) -> Vec<SourceColumn> {
        self.header
            .iter()
            .enumerate()
            .map(|(ordinal, name)| SourceColumn {
                ordinal: ordinal as u16,
                name: name.clone(),
            })
            .collect()
    }

    /// Number of data records.
    pub fn rows(&self) -> usize {
        self.records.len()
    }

    /// The records as a stream in delivery order.
    pub fn stream(&self) -> CsvRowStream<'_> {
        CsvRowStream {
            source: self,
            index: 0,
        }
    }
}

/// A stream of CSV records in delivery order.
#[derive(Debug)]
pub struct CsvRowStream<'a> {
    source: &'a CsvSource,
    index: usize,
}

impl RowStream for CsvRowStream<'_> {
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        let Some(record) = self.source.records.get(self.index) else {
            return Ok(None);
        };
        let read_seq = self.index as u64;
        let mut cells: Vec<RawValue> = Vec::with_capacity(record.fields.len());
        for (ordinal, field) in record.fields.iter().enumerate() {
            let decoded = decode(
                Connector::CsvRfc4180,
                SourceType::CsvField,
                SourceValue::Bytes(field),
                self.source.encoding,
            )?;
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
            "line {} of {}",
            group_digits(record.line),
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
    use crucible_core::csv::LineEnding;

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-csv-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vs.csv");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_semicolon_export_with_quotes_and_crlf_is_read_with_the_declared_dialect() {
        // docs/15 test 38.
        let text = "id;text\r\n1;\"a;b\"\r\n2;\"say \"\"hi\"\"\"\r\n3;\"two\r\nlines\"\r\n";
        let path = write("dialect", text.as_bytes());
        let source = CsvSource::open(
            &path,
            &CsvDialect {
                separator: ';',
                quote: '"',
                line_ending: LineEnding::CrLf,
                has_header: true,
                trim_fields: false,
            },
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(source.columns()[1].name, "text");
        let mut stream = source.stream();
        let mut findings = Vec::new();
        let first = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(first.read_seq, 0);
        assert_eq!(first.phys, "line 2 of vs.csv");
        assert_eq!(
            first.cells,
            vec![
                RawValue::Text("1".to_string()),
                RawValue::Text("a;b".to_string())
            ]
        );
        let second = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(second.cells[1], RawValue::Text("say \"hi\"".to_string()));
        let third = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(third.cells[1], RawValue::Text("two\r\nlines".to_string()));
        // The quoted field spans two lines: the record starts on line 4 and
        // the next line is the second line of the field.
        assert_eq!(third.phys, "line 4 of vs.csv");
        assert!(stream.next_row(&mut findings).unwrap().is_none());
        assert!(findings.is_empty());
    }

    #[test]
    fn a_field_that_does_not_decode_is_bytes_with_encoding_invalid() {
        let path = write("encoding", b"id,text\n1,Parac\xE9tamol\n");
        let source = CsvSource::open(&path, &CsvDialect::default(), Encoding::Utf8).unwrap();
        let mut stream = source.stream();
        let mut findings = Vec::new();
        let row = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(row.cells[1], RawValue::Bytes(b"Parac\xE9tamol".to_vec()));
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
    fn an_empty_field_is_a_text_of_length_zero() {
        let path = write("empty", b"a,b,c\n1,,3\n");
        let source = CsvSource::open(&path, &CsvDialect::default(), Encoding::Utf8).unwrap();
        let mut stream = source.stream();
        let mut findings = Vec::new();
        let row = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(row.cells[1], RawValue::Text(String::new()));
    }

    #[test]
    fn a_ragged_record_is_refused() {
        let path = write("ragged", b"a,b,c\n1,2\n");
        let err = CsvSource::open(&path, &CsvDialect::default(), Encoding::Utf8).unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
        assert!(err.address.unwrap().contains("line 2"));
    }

    #[test]
    fn a_file_without_a_header_names_its_columns_by_letter() {
        let dialect = CsvDialect {
            has_header: false,
            ..CsvDialect::default()
        };
        let path = write("noheader", b"1,2\n3,4\n");
        let source = CsvSource::open(&path, &dialect, Encoding::Utf8).unwrap();
        assert_eq!(source.columns()[0].name, "A");
        assert_eq!(source.columns()[1].name, "B");
        assert_eq!(source.rows(), 2);
    }

    #[test]
    fn a_dialect_that_does_not_match_the_file_is_refused() {
        // The file is LF and comma-separated; the declaration says CRLF and
        // semicolon: a declared dialect is never adapted to the file.
        let path = write("mismatch", b"a,b\n1,2\n");
        let err =
            CsvSource::open(&path, &CsvDialect::semicolon_crlf(), Encoding::Utf8).unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
    }

    #[test]
    fn the_physical_position_groups_the_line_number() {
        let mut text = String::from("id\n");
        for index in 0..1500 {
            text.push_str(&format!("{index}\n"));
        }
        let path = write("lines", text.as_bytes());
        let source = CsvSource::open(&path, &CsvDialect::default(), Encoding::Utf8).unwrap();
        let mut stream = source.stream();
        let mut findings = Vec::new();
        let mut last = None;
        while let Some(row) = stream.next_row(&mut findings).unwrap() {
            last = Some(row.phys);
        }
        assert_eq!(last.unwrap(), "line 1 501 of vs.csv");
    }
}
