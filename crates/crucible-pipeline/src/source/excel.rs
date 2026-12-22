//! Excel source adapter, read-only (docs/04 §1.0.1, docs/15 Phase 6).
//!
//! One source object per **sheet**; the declared range is
//! `<sheet>!<first cell>:<last column><last row | *>`, for example
//! `Hoja1!A1:AZ*` (docs/04 §1.0.1). Nothing is sniffed: the sheet, the range
//! and the date system are declarations.
//!
//! **What is captured** (docs/02 §A.3.1):
//!
//! * every number of the workbook — **dates included** — as the binary64 Excel
//!   stores, `RAW_FLOAT` (rule 4). Converting a serial into a date is a plan
//!   operation (`parse_date(excel_serial_1900)` / `…_1904`), which is why the
//!   declared date system is recorded here and never applied;
//! * the text of a cell, a boolean cell, an ISO-8601 date cell, and an **error
//!   cell** as `RAW_ERROR` with its literal: the cell exists with its address
//!   and is not omitted (rule 6);
//! * a cell that holds no value at all as `RAW_NULL`.
//!
//! **The declared encoding must be UTF-8.** The reader delivers the text of a
//! workbook already decoded, so rule 5 cannot apply to it; rather than guess,
//! the connector refuses any other declaration (IMPLEMENTATION_NOTES.md D-147).
//!
//! `__phys` is the address range of the row, `Hoja1!A12:AZ12` (docs/02 §B.11);
//! `read_seq` is the 0-based delivery index.

use std::path::Path;

use calamine::{open_workbook_auto, Data, Range, Reader};
use crucible_core::canonical::{RawErrorCode, RawValue};
use crucible_core::config::SourceDecl;
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::ids::{col_to_letters, letters_to_col};
use crucible_core::source::{CellFinding, RowStream, SourceColumn, SourceRow};
use crucible_core::taxonomy::ReasonCode;

use super::mapping::{decode, Connector, SourceType, SourceValue};

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("excel: {what}"))
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("excel: {what}"))
}

/// The date system the operator declares for the workbook (docs/04 §1.0.1).
///
/// It is **recorded, never applied**: the RAW layer keeps the serial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcelDateSystem {
    /// 1900, with the non-existent day 1900-02-29.
    Excel1900,
    /// 1904.
    Excel1904,
}

impl ExcelDateSystem {
    /// Stable identifier, as recorded in the extract manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            ExcelDateSystem::Excel1900 => "1900",
            ExcelDateSystem::Excel1904 => "1904",
        }
    }

    /// Parses a declared date system.
    pub fn parse(text: &str) -> Result<ExcelDateSystem> {
        match text {
            "1900" => Ok(ExcelDateSystem::Excel1900),
            "1904" => Ok(ExcelDateSystem::Excel1904),
            _ => Err(invalid("the date system is 1900 or 1904")),
        }
    }
}

/// The declared range of one sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcelRange {
    /// Name of the sheet.
    pub sheet: String,
    /// 0-based first column.
    pub first_col: u16,
    /// 0-based first row.
    pub first_row: u32,
    /// 0-based last column, inclusive.
    pub last_col: u16,
    /// 1-based last row, inclusive; `None` means "to the last used row".
    pub last_row: Option<u32>,
}

impl ExcelRange {
    /// Parses `<sheet>!<cell>:<column><row | *>`.
    pub fn parse(declaration: &str) -> Result<ExcelRange> {
        let (sheet, rest) = declaration
            .split_once('!')
            .ok_or_else(|| invalid("the range is <sheet>!<cell>:<column><row|*>"))?;
        if sheet.is_empty() {
            return Err(invalid("the range names no sheet"));
        }
        let (first, last) = rest
            .split_once(':')
            .ok_or_else(|| invalid("the range is <sheet>!<cell>:<column><row|*>"))?;
        let (first_col, first_row) = parse_cell(first)?;
        let last_col_text: String = last.chars().take_while(char::is_ascii_uppercase).collect();
        let last_col = letters_to_col(&last_col_text)
            .ok_or_else(|| invalid("the last column is not a name"))?;
        let tail = &last[last_col_text.len()..];
        let last_row = if tail == "*" {
            None
        } else {
            let row: u32 = tail
                .parse()
                .map_err(|_| invalid("the last row is a number or *"))?;
            if row == 0 {
                return Err(invalid("rows are 1-based"));
            }
            Some(row)
        };
        if last_col < first_col {
            return Err(invalid("the last column is before the first"));
        }
        if let Some(row) = last_row {
            // `row` is 1-based as declared and `first_row` is 0-based: the
            // range needs at least one row after the header.
            if row - 1 <= first_row {
                return Err(invalid("the range has no data row"));
            }
        }
        Ok(ExcelRange {
            sheet: sheet.to_string(),
            first_col,
            first_row,
            last_col,
            last_row,
        })
    }

    /// 0-based index of the last row, when the declaration pins it.
    fn last_row_index(&self) -> Option<u32> {
        self.last_row.map(|row| row - 1)
    }
}

/// Parses an `A1` cell reference into its 0-based column and row.
fn parse_cell(text: &str) -> Result<(u16, u32)> {
    let letters: String = text.chars().take_while(char::is_ascii_uppercase).collect();
    let col = letters_to_col(&letters).ok_or_else(|| invalid("the first cell is not A1"))?;
    let row: u32 = text[letters.len()..]
        .parse()
        .map_err(|_| invalid("the first cell is not A1"))?;
    if row == 0 {
        return Err(invalid("rows are 1-based"));
    }
    Ok((col, row - 1))
}

/// One sheet of a workbook, opened as one source object.
#[derive(Debug)]
pub struct ExcelSource {
    file_name: String,
    range_decl: ExcelRange,
    date_system: ExcelDateSystem,
    header: Vec<String>,
    cells: Range<Data>,
    /// 0-based index of the last row delivered.
    last_row: u32,
}

impl ExcelSource {
    /// Opens the source the declaration names (docs/04 §1.0.1).
    ///
    /// The range, the date system and the encoding come from the
    /// declaration; nothing is read from the file name or sniffed.
    pub fn open_declared(path: &Path, declaration: &SourceDecl) -> Result<ExcelSource> {
        let excel = declaration
            .excel
            .as_ref()
            .ok_or_else(|| invalid("the declaration has no source.excel"))?;
        let range = ExcelRange::parse(&excel.range)?;
        let date_system = ExcelDateSystem::parse(&excel.date_system)?;
        let encoding = Encoding::parse(&declaration.encoding)?;
        ExcelSource::open(path, &range, date_system, encoding)
    }

    /// Opens the declared sheet and range of a workbook.
    pub fn open(
        path: &Path,
        range_decl: &ExcelRange,
        date_system: ExcelDateSystem,
        encoding: Encoding,
    ) -> Result<ExcelSource> {
        if !matches!(encoding, Encoding::Utf8) {
            return Err(invalid(
                "the connector delivers the text of a workbook already decoded, so the declared \
                 encoding must be utf-8",
            ));
        }
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown".to_string());
        let mut workbook =
            open_workbook_auto(path).map_err(|_| refused("the workbook cannot be read"))?;
        if !workbook
            .sheet_names()
            .iter()
            .any(|name| name == &range_decl.sheet)
        {
            return Err(refused("the declared sheet is not in the workbook"));
        }
        let cells = workbook
            .worksheet_range(&range_decl.sheet)
            .map_err(|_| refused("the declared sheet cannot be read"))?;
        let used_last_row = cells
            .end()
            .map(|end| end.0)
            .ok_or_else(|| refused("the declared sheet has no cell at all"))?;
        let last_row = range_decl.last_row_index().unwrap_or(used_last_row);
        if last_row <= range_decl.first_row {
            return Err(refused("the declared range has no data row"));
        }
        let width = usize::from(range_decl.last_col - range_decl.first_col) + 1;
        let mut header = Vec::with_capacity(width);
        for col in range_decl.first_col..=range_decl.last_col {
            let name = match cells.get_value((range_decl.first_row, u32::from(col))) {
                Some(Data::String(text)) if !text.is_empty() => text.clone(),
                _ => {
                    return Err(refused(&format!(
                        "the header cell {}{} is not a non-empty text",
                        col_to_letters(col),
                        range_decl.first_row + 1
                    )))
                }
            };
            header.push(name);
        }
        Ok(ExcelSource {
            file_name,
            range_decl: range_decl.clone(),
            date_system,
            header,
            cells,
            last_row,
        })
    }

    /// The name of the workbook file.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The declared sheet.
    pub fn sheet(&self) -> &str {
        &self.range_decl.sheet
    }

    /// The declared date system, recorded and never applied.
    pub fn date_system(&self) -> ExcelDateSystem {
        self.date_system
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

    /// Number of data rows the declaration delivers.
    pub fn rows(&self) -> usize {
        (self.last_row - self.range_decl.first_row) as usize
    }

    /// The rows as a stream in delivery order.
    pub fn stream(&self) -> ExcelRowStream<'_> {
        ExcelRowStream {
            source: self,
            row: self.range_decl.first_row + 1,
        }
    }
}

/// A stream of workbook rows in delivery order.
#[derive(Debug)]
pub struct ExcelRowStream<'a> {
    source: &'a ExcelSource,
    row: u32,
}

impl RowStream for ExcelRowStream<'_> {
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        if self.row > self.source.last_row {
            return Ok(None);
        }
        let read_seq = u64::from(self.row - self.source.range_decl.first_row - 1);
        let mut cells: Vec<RawValue> = Vec::with_capacity(self.source.header.len());
        for col in self.source.range_decl.first_col..=self.source.range_decl.last_col {
            let ordinal = col - self.source.range_decl.first_col;
            // The literal of an error cell lives until the end of the
            // iteration, so the value can borrow it.
            let mut literal = String::new();
            let (source_type, source_value) =
                match self.source.cells.get_value((self.row, u32::from(col))) {
                    None | Some(Data::Empty) => (SourceType::ExcelEmpty, SourceValue::Null),
                    Some(Data::String(text)) => {
                        (SourceType::ExcelText, SourceValue::Bytes(text.as_bytes()))
                    }
                    // Excel stores every number as a binary64, dates included
                    // (docs/02 §A.3.1 rule 4).
                    Some(Data::Int(value)) => {
                        (SourceType::ExcelNumber, SourceValue::F64(*value as f64))
                    }
                    Some(Data::Float(value)) => (SourceType::ExcelNumber, SourceValue::F64(*value)),
                    Some(Data::DateTime(value)) => {
                        (SourceType::ExcelNumber, SourceValue::F64(value.as_f64()))
                    }
                    Some(Data::Bool(value)) => (SourceType::ExcelBool, SourceValue::Bool(*value)),
                    Some(Data::DateTimeIso(text) | Data::DurationIso(text)) => (
                        SourceType::ExcelIsoDateTime,
                        SourceValue::Bytes(text.as_bytes()),
                    ),
                    Some(Data::Error(error)) => {
                        literal.push_str(&error.to_string());
                        (
                            SourceType::ExcelError,
                            SourceValue::Error {
                                code: RawErrorCode::Other.code(),
                                bytes: literal.as_bytes(),
                            },
                        )
                    }
                };
            let decoded = decode(Connector::Excel, source_type, source_value, Encoding::Utf8)?;
            if let Some(reason) = decoded.finding {
                findings.push(CellFinding {
                    read_seq,
                    col: ordinal,
                    reason,
                });
            }
            cells.push(decoded.value);
        }
        let phys = format!(
            "{}!{}{}:{}{}",
            self.source.range_decl.sheet,
            col_to_letters(self.source.range_decl.first_col),
            self.row + 1,
            col_to_letters(self.source.range_decl.last_col),
            self.row + 1
        );
        self.row += 1;
        Ok(Some(SourceRow {
            read_seq,
            phys,
            cells,
        }))
    }
}

#[cfg(test)]
mod tests;
