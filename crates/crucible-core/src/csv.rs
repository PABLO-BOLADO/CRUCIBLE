//! RFC 4180 CSV reading with a declared dialect (docs/04 §1.8, docs/15 test 38).
//!
//! The dialect is **declared**, never sniffed: separator, quote character,
//! line ending and whether the first record is a header. A reader that guesses
//! is not deterministic across machines.
//!
//! The single implementation works on **bytes** ([`parse_bytes`]): a source
//! adapter must decode each field with the declared encoding on its own, so
//! that one field that does not decode becomes `RAW_BYTES` with
//! `ENCODING_INVALID` while the rest of the file is read (docs/02 §A.3.1
//! rule 5). [`parse`] is the `String` view of the same parser, for callers
//! that already hold text (the SDS rules sheet of `load`).
//!
//! The escape is the RFC 4180 doubling of the quote character; it is not a
//! free parameter. [`CsvDialect::trim_fields`] trims the ASCII space and the
//! tab at both ends of a field — never Unicode whitespace, which belongs to
//! the plan's `trim` operation (docs/21 §0.3) — see
//! IMPLEMENTATION_NOTES.md D-24.
//!
//! Errors carry the record and field **position** only, never the text
//! (docs/14 §5.1).
//!
//! It lives in `core` because two crates that must not know each other read
//! CSV: the SDS rules sheet (`load`) and the CSV source adapter (`pipeline`).
//! `docs/01` §3.1 does not list it; see IMPLEMENTATION_NOTES.md D-14.

use crate::error::{CrucibleError, ErrorCode, Result};
use serde::{Deserialize, Serialize};

/// Line ending of a CSV source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnding {
    /// `\n`.
    #[serde(rename = "LF")]
    Lf,
    /// `\r\n`.
    #[serde(rename = "CRLF")]
    CrLf,
    /// Either, accepted on input.
    #[serde(rename = "ANY")]
    Any,
}

/// The declared dialect of a CSV source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CsvDialect {
    /// Field separator; `,` by default, `;` for the European export.
    pub separator: char,
    /// Quote character; `"` by default.
    pub quote: char,
    /// Line ending.
    pub line_ending: LineEnding,
    /// Does the first record hold the column names?
    pub has_header: bool,
    /// Encoding is declared by the source declaration, not sniffed; this
    /// reader takes text that has already been decoded.
    pub trim_fields: bool,
}

impl Default for CsvDialect {
    fn default() -> Self {
        CsvDialect {
            separator: ',',
            quote: '"',
            line_ending: LineEnding::Any,
            has_header: true,
            trim_fields: false,
        }
    }
}

impl CsvDialect {
    /// The dialect of a semicolon-separated export with CRLF line endings
    /// (docs/15 test 38).
    pub fn semicolon_crlf() -> CsvDialect {
        CsvDialect {
            separator: ';',
            line_ending: LineEnding::CrLf,
            ..CsvDialect::default()
        }
    }

    /// The dialect of the side streams of a `generic_odm` package: comma,
    /// RFC 4180 quoting, LF, header (docs/25 §6.2; IMPLEMENTATION_NOTES.md
    /// D-33).
    pub fn package_side_stream() -> CsvDialect {
        CsvDialect {
            separator: ',',
            quote: '"',
            line_ending: LineEnding::Lf,
            has_header: true,
            trim_fields: false,
        }
    }
}

fn malformed(record: usize, field: usize, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_address(format!("csv record {record} field {field}: {what}"))
}

fn ascii_byte(ch: char, what: &str) -> Result<u8> {
    if !ch.is_ascii() {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address(format!("csv dialect: the {what} must be ASCII")));
    }
    Ok(ch as u8)
}

/// One record of a CSV source, with the line it starts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRecord {
    /// The fields, as bytes, without decoding them.
    pub fields: Vec<Vec<u8>>,
    /// 1-based line of the file where the record starts. A quoted field may
    /// span several lines; the record's line is the first one.
    pub line: u64,
}

/// Splits CSV **bytes** into records of fields, without decoding them.
///
/// A quoted field may contain the separator, the quote character (doubled)
/// and line breaks. A record ends at a line ending that is **outside** a
/// quoted field. The final record may be terminated or not; a trailing line
/// ending does not produce an empty record.
pub fn parse_records(bytes: &[u8], dialect: &CsvDialect) -> Result<Vec<ParsedRecord>> {
    let separator = ascii_byte(dialect.separator, "separator")?;
    let quote = ascii_byte(dialect.quote, "quote")?;
    let mut records: Vec<ParsedRecord> = Vec::new();
    let mut record: Vec<Vec<u8>> = Vec::new();
    let mut field: Vec<u8> = Vec::new();
    let mut in_quotes = false;
    let mut field_started_quoted = false;
    let mut field_index = 0usize;
    let mut index = 0usize;
    let mut line = 1u64;
    let mut record_line = 1u64;

    while index < bytes.len() {
        let byte = bytes[index];
        index += 1;
        if in_quotes {
            if byte == quote {
                if bytes.get(index) == Some(&quote) {
                    // A doubled quote inside a quoted field is one quote.
                    index += 1;
                    field.push(quote);
                } else {
                    in_quotes = false;
                }
            } else {
                if byte == b'\n' {
                    line += 1;
                    field.push(byte);
                } else if byte == b'\r' {
                    line += 1;
                    field.push(byte);
                    if bytes.get(index) == Some(&b'\n') {
                        field.push(b'\n');
                        index += 1;
                    }
                } else {
                    field.push(byte);
                }
            }
            continue;
        }
        if byte == quote && field.is_empty() && !field_started_quoted {
            in_quotes = true;
            field_started_quoted = true;
        } else if byte == separator {
            record.push(finish_field(&mut field, dialect));
            field_started_quoted = false;
            field_index += 1;
        } else if byte == b'\r' || byte == b'\n' {
            if byte == b'\r' {
                if dialect.line_ending == LineEnding::Lf {
                    return Err(malformed(records.len(), field_index, "CR in an LF source"));
                }
                if bytes.get(index) == Some(&b'\n') {
                    index += 1;
                } else if dialect.line_ending == LineEnding::CrLf {
                    return Err(malformed(records.len(), field_index, "bare CR"));
                }
            } else if dialect.line_ending == LineEnding::CrLf {
                return Err(malformed(records.len(), field_index, "LF in a CRLF source"));
            }
            record.push(finish_field(&mut field, dialect));
            records.push(ParsedRecord {
                fields: std::mem::take(&mut record),
                line: record_line,
            });
            field_started_quoted = false;
            field_index = 0;
            line += 1;
            record_line = line;
        } else {
            if field_started_quoted {
                // Text after the closing quote of a quoted field.
                return Err(malformed(
                    records.len(),
                    field_index,
                    "text after a closing quote",
                ));
            }
            field.push(byte);
        }
    }
    if in_quotes {
        return Err(malformed(records.len(), field_index, "unterminated quote"));
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(finish_field(&mut field, dialect));
        records.push(ParsedRecord {
            fields: record,
            line: record_line,
        });
    }
    Ok(records)
}

/// Splits CSV **bytes** into records of fields, without decoding them and
/// without their line numbers.
pub fn parse_bytes(bytes: &[u8], dialect: &CsvDialect) -> Result<Vec<Vec<Vec<u8>>>> {
    Ok(parse_records(bytes, dialect)?
        .into_iter()
        .map(|record| record.fields)
        .collect())
}

fn finish_field(field: &mut Vec<u8>, dialect: &CsvDialect) -> Vec<u8> {
    let mut bytes = std::mem::take(field);
    if dialect.trim_fields {
        let start = bytes
            .iter()
            .position(|byte| *byte != b' ' && *byte != b'\t')
            .unwrap_or(bytes.len());
        let end = bytes
            .iter()
            .rposition(|byte| *byte != b' ' && *byte != b'\t')
            .map(|index| index + 1)
            .unwrap_or(start);
        bytes = bytes[start..end].to_vec();
    }
    bytes
}

/// Splits CSV text into records of fields.
///
/// The `String` view of [`parse_bytes`]; every field of a `&str` is valid
/// UTF-8, so the conversion cannot fail for text that came from a `String`.
pub fn parse(text: &str, dialect: &CsvDialect) -> Result<Vec<Vec<String>>> {
    let records = parse_bytes(text.as_bytes(), dialect)?;
    let mut out = Vec::with_capacity(records.len());
    for (record_index, record) in records.into_iter().enumerate() {
        let mut fields = Vec::with_capacity(record.len());
        for (field_index, field) in record.into_iter().enumerate() {
            let text = String::from_utf8(field)
                .map_err(|_| malformed(record_index, field_index, "not valid UTF-8"))?;
            fields.push(text);
        }
        out.push(fields);
    }
    Ok(out)
}

/// The header record, when the dialect declares one.
pub fn parse_header(text: &str, dialect: &CsvDialect) -> Result<Vec<String>> {
    let records = parse(text, dialect)?;
    if !dialect.has_header {
        return Ok(Vec::new());
    }
    match records.into_iter().next() {
        Some(header) => Ok(header),
        None => Err(CrucibleError::new(ErrorCode::SchemaViolation).with_address("csv: no header")),
    }
}

/// The data records, without the header.
pub fn parse_rows(text: &str, dialect: &CsvDialect) -> Result<Vec<Vec<String>>> {
    let mut records = parse(text, dialect)?;
    if dialect.has_header && !records.is_empty() {
        records.remove(0);
    }
    Ok(records)
}

/// A record whose fields are addressed by header name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvRow {
    /// The fields, in header order.
    pub fields: Vec<String>,
}

impl CsvRow {
    /// The field of a column, or `None` when the column is not in the header.
    pub fn get(&self, header: &[String], column: &str) -> Option<&str> {
        let index = header.iter().position(|name| name == column)?;
        self.fields.get(index).map(String::as_str)
    }
}

/// Rows with their header, so that a column can be addressed by name.
pub fn parse_table(text: &str, dialect: &CsvDialect) -> Result<(Vec<String>, Vec<CsvRow>)> {
    let mut records = parse(text, dialect)?;
    let header = if dialect.has_header && !records.is_empty() {
        records.remove(0)
    } else {
        Vec::new()
    };
    let rows = records
        .into_iter()
        .map(|fields| CsvRow { fields })
        .collect();
    Ok((header, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_records_with_lf() {
        let rows = parse("a,b\n1,2\n", &CsvDialect::default()).unwrap();
        assert_eq!(rows, vec![vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn a_trailing_line_ending_does_not_add_a_record() {
        let rows = parse("a\nb\n", &CsvDialect::default()).unwrap();
        assert_eq!(rows.len(), 2);
        let rows = parse("a\nb", &CsvDialect::default()).unwrap();
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn quoted_fields_carry_separators_quotes_and_newlines() {
        let text = "id,text\r\n1,\"a,b\"\r\n2,\"say \"\"hi\"\"\"\r\n3,\"two\nlines\"\r\n";
        let rows = parse(text, &CsvDialect::default()).unwrap();
        assert_eq!(rows[1], vec!["1", "a,b"]);
        assert_eq!(rows[2], vec!["2", "say \"hi\""]);
        assert_eq!(rows[3], vec!["3", "two\nlines"]);
    }

    #[test]
    fn a_semicolon_export_with_crlf() {
        let dialect = CsvDialect::semicolon_crlf();
        let rows = parse("id;text\r\n1;\"x;y\"\r\n", &dialect).unwrap();
        assert_eq!(rows, vec![vec!["id", "text"], vec!["1", "x;y"]]);
        // An LF in a CRLF source is a declared-dialect violation.
        assert!(parse("id;text\n1;x\n", &dialect).is_err());
    }

    #[test]
    fn an_empty_field_is_an_empty_string_not_a_missing_one() {
        let rows = parse("a,,c\n", &CsvDialect::default()).unwrap();
        assert_eq!(rows[0], vec!["a", "", "c"]);
    }

    #[test]
    fn malformed_quotes_are_refused_with_a_position() {
        let err = parse("a,\"CANARIO-7f3a\n", &CsvDialect::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::SchemaViolation);
        let address = err.address.unwrap();
        assert!(address.contains("record 0"), "{address}");
        // The address never carries the text of the field.
        assert!(!address.contains("CANARIO"), "{address}");

        let err = parse("a,\"x\"y\n", &CsvDialect::default()).unwrap_err();
        assert!(err.address.unwrap().contains("closing quote"));
    }

    #[test]
    fn a_row_is_addressed_by_header_name() {
        let (header, rows) = parse_table(
            "rule_id,kind,params\nR01,derivation,\"{\"\"a\"\": 1}\"\n",
            &CsvDialect::default(),
        )
        .unwrap();
        assert_eq!(header, vec!["rule_id", "kind", "params"]);
        assert_eq!(rows[0].get(&header, "kind"), Some("derivation"));
        assert_eq!(rows[0].get(&header, "params"), Some("{\"a\": 1}"));
        assert_eq!(rows[0].get(&header, "nope"), None);
    }

    #[test]
    fn rows_can_be_read_without_a_header() {
        let dialect = CsvDialect {
            has_header: false,
            ..CsvDialect::default()
        };
        let rows = parse_rows("1,2\n3,4\n", &dialect).unwrap();
        assert_eq!(rows, vec![vec!["1", "2"], vec!["3", "4"]]);
        assert!(parse_header("1,2\n", &dialect).unwrap().is_empty());
    }

    #[test]
    fn trimming_is_declared_not_guessed() {
        let strict = CsvDialect::default();
        assert_eq!(parse(" a , b \n", &strict).unwrap()[0][0], " a ");
        let trimming = CsvDialect {
            trim_fields: true,
            ..CsvDialect::default()
        };
        assert_eq!(parse(" a , b \n", &trimming).unwrap()[0][0], "a");
    }

    #[test]
    fn the_byte_view_keeps_bytes_that_do_not_decode() {
        // 0xE9 is `é` in windows-1252 and invalid in UTF-8: the parser must
        // not touch it (docs/02 §A.3.1 rule 5).
        let bytes = b"id,text\n1,Parac\xE9tamol\n";
        let records = parse_bytes(bytes, &CsvDialect::default()).unwrap();
        assert_eq!(records[1][1], b"Parac\xE9tamol".to_vec());
    }

    #[test]
    fn every_record_carries_the_line_it_starts_on() {
        let text = "id,text\r\n1,\"a\r\nb\"\r\n2,x\r\n";
        let records = parse_records(text.as_bytes(), &CsvDialect::default()).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].line, 1);
        assert_eq!(records[1].line, 2);
        assert_eq!(records[1].fields[1], b"a\r\nb".to_vec());
        // The quoted field spans two lines, so the next record starts on 4.
        assert_eq!(records[2].line, 4);
    }

    #[test]
    fn the_dialect_serialises_with_the_declared_names() {
        let dialect = CsvDialect::semicolon_crlf();
        let value = serde_json::to_value(&dialect).unwrap();
        assert_eq!(value["separator"], ";");
        assert_eq!(value["quote"], "\"");
        assert_eq!(value["line_ending"], "CRLF");
        assert_eq!(value["has_header"], true);
        assert_eq!(value["trim_fields"], false);
        let back: CsvDialect = serde_json::from_value(value).unwrap();
        assert_eq!(back, dialect);
        // An unknown component is refused: the dialect is declared, never
        // guessed.
        let mut object = serde_json::to_value(&dialect).unwrap();
        object["escape"] = serde_json::json!("\\");
        assert!(serde_json::from_value::<CsvDialect>(object).is_err());
    }

    #[test]
    fn a_non_ascii_separator_is_refused() {
        let dialect = CsvDialect {
            separator: '\u{00A0}',
            ..CsvDialect::default()
        };
        assert_eq!(
            parse_bytes("a\u{00A0}b\n".as_bytes(), &dialect)
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
    }
}
