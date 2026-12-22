//! SAS XPORT v5, one dataset per source object (docs/04 §1.8, docs/25 §6.2).
//!
//! XPORT v5 is a sequence of 80-byte records:
//!
//! ```text
//! HEADER RECORD*******LIBRARY HEADER RECORD!!!!!!!   + 2 data records
//! HEADER RECORD*******MEMBER  HEADER RECORD!!!!!!!   + DSCRPTR header + 160 bytes of data
//! HEADER RECORD*******NAMESTR HEADER RECORD!!!!!!!   + n × 140-byte NAMESTR records
//! HEADER RECORD*******OBS     HEADER RECORD!!!!!!!   + the observations
//! ```
//!
//! What the format does **not** have is a row count: the number of
//! observations is derived from the file length, the row length and the
//! 80-byte padding of the data area (IMPLEMENTATION_NOTES.md D-27). A file cut
//! anywhere is `EXTRACT_ABORTED` with `defect_class = structural`
//! (docs/25 §4.1, BP-01): GATE 1 keeps no extract.
//!
//! Cells go through [`super::mapping::decode`], so the source type → RAW type
//! table of docs/02 §A.3.1 rule 4c is applied in one place: a numeric variable
//! is the stored number as `RAW_FLOAT` (rule 4f), `.` is `RAW_NULL` and `._`,
//! `.A`–`.Z` are their literal as `RAW_TEXT` (rule 4e), and a character value
//! is `RAW_TEXT` decoded with the declared encoding or `RAW_BYTES` with
//! `ENCODING_INVALID` (rule 5).
//!
//! `__phys` is the observation number, 1-based, as
//! `observation 39 870 of vs.xpt` (docs/02 §B.11); `read_seq` is the 0-based
//! delivery index (IMPLEMENTATION_NOTES.md D-26).

use std::fmt;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crucible_core::canonical::RawValue;
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::source::{CellFinding, RowStream, SourceRow};
use crucible_core::taxonomy::ReasonCode;

use super::mapping::{decode, Connector, SourceType, SourceValue};

/// Length of a record of the format.
const RECORD: usize = 80;
/// Length of a NAMESTR record in XPORT v5.
pub const NAMESTR_SIZE_V5: usize = 140;
/// Longest character value XPORT v5 allows (docs/25 §6.2).
pub const MAX_CHARACTER_LENGTH: usize = 200;

const LIBRARY_HEADER: &[u8] = b"HEADER RECORD*******LIBRARY HEADER RECORD!!!!!!!";
const MEMBER_HEADER: &[u8] = b"HEADER RECORD*******MEMBER  HEADER RECORD!!!!!!!";
const DSCRPTR_HEADER: &[u8] = b"HEADER RECORD*******DSCRPTR HEADER RECORD!!!!!!!";
const LABEL_HEADER: &[u8] = b"HEADER RECORD*******LABEL   HEADER RECORD!!!!!!!";
const NAMESTR_HEADER: &[u8] = b"HEADER RECORD*******NAMESTR HEADER RECORD!!!!!!!";
const OBS_HEADER: &[u8] = b"HEADER RECORD*******OBS     HEADER RECORD!!!!!!!";

/// One variable of an XPT dataset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XptVariable {
    /// 1-based variable number, as the NAMESTR declares it.
    pub number: u16,
    /// Variable name, at most 8 characters (the annotation, never the
    /// identity: the identity is the column ordinal).
    pub name: String,
    /// Variable label, at most 40 characters.
    pub label: String,
    /// `true` for a numeric variable, `false` for a character one.
    pub numeric: bool,
    /// Length in the observation: 8 for a numeric variable.
    pub length: usize,
    /// Byte offset inside the observation.
    pub position: usize,
    /// Name of the SAS display format, when the variable declares one.
    pub format: String,
    /// Name of the SAS informat, when the variable declares one.
    pub informat: String,
}

/// The header of an XPT dataset: everything but the observations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XptDataset {
    /// Member (dataset) name.
    pub name: String,
    /// Dataset label.
    pub label: String,
    /// Variables in observation order.
    pub variables: Vec<XptVariable>,
    /// Bytes per observation.
    pub row_len: usize,
    /// Number of observations, derived from the file (D-27).
    pub rows: u64,
    /// Offset of the first observation in the file.
    pub data_offset: u64,
    /// Length of the file.
    pub file_len: u64,
    /// Bytes of padding after the last observation (0 to 79).
    pub trailing_pad: usize,
}

impl XptDataset {
    /// The variables as source columns, in `col_ordinal` order.
    pub fn columns(&self) -> Vec<crucible_core::source::SourceColumn> {
        self.variables
            .iter()
            .enumerate()
            .map(|(ordinal, variable)| crucible_core::source::SourceColumn {
                ordinal: ordinal as u16,
                name: variable.name.clone(),
            })
            .collect()
    }

    /// `col_ordinal` of a variable name.
    pub fn column_of(&self, name: &str) -> Option<u16> {
        self.variables
            .iter()
            .position(|variable| variable.name == name)
            .map(|index| index as u16)
    }
}

/// An XPT v5 file, opened and with its header parsed.
#[derive(Debug)]
pub struct XptFile {
    path: PathBuf,
    file_name: String,
    dataset: XptDataset,
    encoding: Encoding,
}

impl XptFile {
    /// Opens the file and parses its header.
    ///
    /// The declared encoding decodes the metadata (names, labels, formats) and
    /// the character values; a metadata text that does not decode is refused,
    /// because a source whose metadata cannot be read is not a source CRUCIBLE
    /// can read.
    pub fn open(path: &Path, encoding: Encoding) -> Result<XptFile> {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown".to_string());
        let mut file =
            File::open(path).map_err(|_| aborted(&file_name, "the file cannot be opened"))?;
        let dataset = parse_header(&mut file, &file_name, encoding)?;
        Ok(XptFile {
            path: path.to_path_buf(),
            file_name,
            dataset,
            encoding,
        })
    }

    /// The parsed header.
    pub fn dataset(&self) -> &XptDataset {
        &self.dataset
    }

    /// The name of the file, as declared by the source.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// Opens the observations as a stream in delivery order.
    pub fn rows(&self) -> Result<XptRowStream<BufReader<File>>> {
        let mut file = File::open(&self.path)
            .map_err(|_| aborted(&self.file_name, "the file cannot be reopened"))?;
        file.seek(SeekFrom::Start(self.dataset.data_offset))
            .map_err(|_| aborted(&self.file_name, "the data area cannot be reached"))?;
        Ok(XptRowStream::new(
            BufReader::new(file),
            self.dataset.clone(),
            self.encoding,
            self.file_name.clone(),
        ))
    }
}

/// A stream of observations in delivery order.
pub struct XptRowStream<R> {
    reader: R,
    dataset: XptDataset,
    encoding: Encoding,
    file_name: String,
    read_seq: u64,
    buffer: Vec<u8>,
}

impl<R: Read> XptRowStream<R> {
    /// Builds a stream over a reader positioned at the first observation.
    pub fn new(
        reader: R,
        dataset: XptDataset,
        encoding: Encoding,
        file_name: String,
    ) -> XptRowStream<R> {
        let buffer = vec![0u8; dataset.row_len];
        XptRowStream {
            reader,
            dataset,
            encoding,
            file_name,
            read_seq: 0,
            buffer,
        }
    }
}

impl<R> fmt::Debug for XptRowStream<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("XptRowStream")
            .field("dataset", &self.dataset.name)
            .field("read_seq", &self.read_seq)
            .finish_non_exhaustive()
    }
}

impl<R: Read> RowStream for XptRowStream<R> {
    fn next_row(&mut self, findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        if self.read_seq >= self.dataset.rows {
            return Ok(None);
        }
        self.reader
            .read_exact(&mut self.buffer)
            .map_err(|_| aborted(&self.file_name, "the data area ends inside an observation"))?;
        let mut cells = Vec::with_capacity(self.dataset.variables.len());
        for (ordinal, variable) in self.dataset.variables.iter().enumerate() {
            let bytes = &self.buffer[variable.position..variable.position + variable.length];
            let source = if variable.numeric {
                SourceType::XptNumeric
            } else {
                SourceType::XptCharacter
            };
            let decoded = decode(
                Connector::XptV5,
                source,
                SourceValue::Bytes(bytes),
                self.encoding,
            )?;
            if let Some(reason) = decoded.finding {
                findings.push(CellFinding {
                    read_seq: self.read_seq,
                    col: ordinal as u16,
                    reason,
                });
            }
            cells.push(decoded.value);
        }
        let phys = format!(
            "observation {} of {}",
            group_digits(self.read_seq + 1),
            self.file_name
        );
        let row = SourceRow {
            read_seq: self.read_seq,
            phys,
            cells,
        };
        self.read_seq += 1;
        Ok(Some(row))
    }
}

/// Digits grouped in threes with a space, as `observation 39 870 of vs.xpt`
/// (docs/02 §B.11).
use super::group_digits;

/// Any failure to read A in GATE 1 keeps no extract: `EXTRACT_ABORTED`
/// (docs/04 §1.0.1, docs/03 §5.5; IMPLEMENTATION_NOTES.md D-28).
fn aborted(file: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("xpt {file}: {what}"))
}

/// Reads 80-byte records and keeps the offset.
struct Records<'a, R> {
    reader: &'a mut R,
    offset: u64,
    name: String,
}

impl<R: Read> Records<'_, R> {
    fn next(&mut self) -> Result<[u8; RECORD]> {
        let mut record = [0u8; RECORD];
        self.reader
            .read_exact(&mut record)
            .map_err(|_| aborted(&self.name, "the file ends inside a header record"))?;
        self.offset += RECORD as u64;
        Ok(record)
    }

    fn read_exact(&mut self, buffer: &mut [u8], what: &str) -> Result<()> {
        self.reader
            .read_exact(buffer)
            .map_err(|_| aborted(&self.name, what))?;
        self.offset += buffer.len() as u64;
        Ok(())
    }

    fn skip(&mut self, bytes: u64, what: &str) -> Result<()> {
        let mut sink = [0u8; RECORD];
        let mut left = bytes;
        while left > 0 {
            let take = left.min(RECORD as u64) as usize;
            self.reader
                .read_exact(&mut sink[..take])
                .map_err(|_| aborted(&self.name, what))?;
            left -= take as u64;
        }
        self.offset += bytes;
        Ok(())
    }
}

/// Parses the header of an XPT v5 file.
///
/// `reader` is read from its start; the returned `data_offset` is the offset
/// of the first observation in the same stream.
pub fn parse_header<R: Read + Seek>(
    reader: &mut R,
    name: &str,
    encoding: Encoding,
) -> Result<XptDataset> {
    let file_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|_| aborted(name, "the file length cannot be read"))?;
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|_| aborted(name, "the file cannot be rewound"))?;
    let mut records = Records {
        reader,
        offset: 0,
        name: name.to_string(),
    };

    // 1. The library header and its two data records.
    expect(
        &records.next()?,
        LIBRARY_HEADER,
        name,
        "not an XPT v5 library header",
    )?;
    records.next()?;
    records.next()?;

    // 2. The member header, which declares the sizes that follow.
    let member = records.next()?;
    expect(&member, MEMBER_HEADER, name, "no member header")?;
    let member_data_size = ascii_number(&member[64..68], name, "the member header size")?;
    let namestr_size = ascii_number(&member[74..78], name, "the NAMESTR size")?;
    if namestr_size != NAMESTR_SIZE_V5 as u64 {
        return Err(aborted(
            name,
            "the NAMESTR size is not 140: only XPORT v5 is read",
        ));
    }
    if member_data_size < 2 * RECORD as u64 || member_data_size % RECORD as u64 != 0 {
        return Err(aborted(
            name,
            "the member header size is not a whole number of records",
        ));
    }

    // 3. The descriptor header and its data: the dataset name and the label.
    expect(
        &records.next()?,
        DSCRPTR_HEADER,
        name,
        "no descriptor header",
    )?;
    let mut member_data = vec![0u8; member_data_size as usize];
    records.read_exact(
        &mut member_data,
        "the file ends inside the member header data",
    )?;
    let dataset_name = text(&member_data[8..16], encoding, name, "the dataset name")?;
    let mut label = text(
        &member_data[RECORD + 32..RECORD + 72],
        encoding,
        name,
        "the dataset label",
    )?;

    // 4. The NAMESTR header; some writers put a LABEL header record first.
    let mut namestr_header = records.next()?;
    if starts_with(&namestr_header, LABEL_HEADER) {
        let label_record = records.next()?;
        let candidate = text(&label_record[32..72], encoding, name, "the dataset label")?;
        if !candidate.is_empty() {
            label = candidate;
        }
        namestr_header = records.next()?;
    }
    expect(&namestr_header, NAMESTR_HEADER, name, "no NAMESTR header")?;
    let variables_count = ascii_number(&namestr_header[54..58], name, "the variable count")?;
    if variables_count == 0 || variables_count > 32_767 {
        return Err(aborted(
            name,
            "the variable count is not one XPORT v5 allows",
        ));
    }

    // 5. The NAMESTR records, padded to a whole number of 80-byte records.
    let namestr_bytes = (variables_count as usize)
        .checked_mul(NAMESTR_SIZE_V5)
        .ok_or_else(|| aborted(name, "the NAMESTR area is too large"))?;
    let mut raw = vec![0u8; namestr_bytes];
    records.read_exact(&mut raw, "the file ends inside the NAMESTR records")?;
    let padding = (RECORD - (namestr_bytes % RECORD)) % RECORD;
    if padding > 0 {
        records.skip(padding as u64, "the file ends inside the NAMESTR padding")?;
    }
    let variables = parse_namestr(&raw, variables_count as usize, encoding, name)?;
    let row_len: usize = variables.iter().map(|variable| variable.length).sum();

    // 6. The observation header, then the data area.
    expect(&records.next()?, OBS_HEADER, name, "no observation header")?;
    let data_offset = records.offset;
    let remaining = file_len
        .checked_sub(data_offset)
        .ok_or_else(|| aborted(name, "the data area is beyond the end of the file"))?;
    if remaining % RECORD as u64 != 0 {
        return Err(aborted(
            name,
            "the data area is not a whole number of 80-byte records",
        ));
    }
    if row_len == 0 {
        return Err(aborted(name, "the row length is zero"));
    }

    // 7. The row count: the format has none (D-27).
    let mut rows = remaining / row_len as u64;
    let mut pad = remaining - rows * row_len as u64;
    if pad >= RECORD as u64 {
        return Err(aborted(
            name,
            "the bytes after the last observation are not 80-byte padding",
        ));
    }
    if pad > 0
        && !tail_is_blank(
            records.reader,
            data_offset + rows * row_len as u64,
            pad,
            name,
        )?
    {
        return Err(aborted(
            name,
            "the bytes after the last observation are not blank padding",
        ));
    }
    // A second member after this one would be read as observations of the
    // first: refuse the file explicitly instead of losing or mixing its rows
    // (second audit item 10).
    if contains_after(records.reader, data_offset, file_len, MEMBER_HEADER, name)? {
        return Err(aborted(
            name,
            "the XPT file holds more than one member; reading several members is not supported, so the file is refused rather than keeping only the first",
        ));
    }
    // A file whose last computed row and last 80-byte record are both all
    // blanks ends in all-blank rows that the format cannot tell from padding;
    // it is refused explicitly rather than dropping rows (second audit item 10).
    if remaining >= RECORD as u64 && rows > 0 {
        records
            .reader
            .seek(SeekFrom::Start(data_offset + (rows - 1) * row_len as u64))
            .map_err(|_| aborted(name, "the data area cannot be reached"))?;
        let mut last_row = vec![0u8; row_len];
        records
            .reader
            .read_exact(&mut last_row)
            .map_err(|_| aborted(name, "the data area cannot be read"))?;
        if last_row.iter().all(|byte| *byte == b' ') {
            records
                .reader
                .seek(SeekFrom::Start(file_len - RECORD as u64))
                .map_err(|_| aborted(name, "the data area cannot be reached"))?;
            let mut last_record = [0u8; RECORD];
            records
                .reader
                .read_exact(&mut last_record)
                .map_err(|_| aborted(name, "the data area cannot be read"))?;
            if last_record.iter().all(|byte| *byte == b' ') {
                return Err(aborted(
                    name,
                    "the data area ends in all-blank rows that cannot be told from 80-byte padding; the file is refused rather than dropping rows",
                ));
            }
        }
    }
    // An all-blank tail that fits the 80-byte padding of a shorter reading is
    // the padding of the transport format (D-27); its bytes are never an
    // observation out of the record boundary above.
    while rows > 0 {
        let shorter = rows - 1;
        let used = shorter * row_len as u64;
        let shorter_pad = (RECORD as u64 - (used % RECORD as u64)) % RECORD as u64;
        if used + shorter_pad != remaining {
            break;
        }
        if !tail_is_blank(
            records.reader,
            data_offset + shorter * row_len as u64,
            row_len as u64,
            name,
        )? {
            break;
        }
        rows = shorter;
        pad = remaining - rows * row_len as u64;
    }

    Ok(XptDataset {
        name: dataset_name,
        label,
        variables,
        row_len,
        rows,
        data_offset,
        file_len,
        trailing_pad: pad as usize,
    })
}

fn starts_with(record: &[u8; RECORD], literal: &[u8]) -> bool {
    record.len() >= literal.len() && &record[..literal.len()] == literal
}

fn expect(record: &[u8; RECORD], literal: &[u8], name: &str, what: &str) -> Result<()> {
    if starts_with(record, literal) {
        Ok(())
    } else {
        Err(aborted(name, what))
    }
}

fn ascii_number(bytes: &[u8], name: &str, what: &str) -> Result<u64> {
    if !bytes.iter().all(|byte| byte.is_ascii_digit()) {
        return Err(aborted(name, &format!("{what} is not a number")));
    }
    let mut value = 0u64;
    for byte in bytes {
        value = value * 10 + u64::from(byte - b'0');
    }
    Ok(value)
}

fn text(bytes: &[u8], encoding: Encoding, name: &str, what: &str) -> Result<String> {
    let trimmed = trim_trailing(bytes, b' ');
    encoding.decode(trimmed).map_err(|_| {
        aborted(
            name,
            &format!("{what} does not decode with the declared encoding"),
        )
    })
}

fn trim_trailing(bytes: &[u8], blank: u8) -> &[u8] {
    let end = bytes
        .iter()
        .rposition(|byte| *byte != blank)
        .map(|index| index + 1)
        .unwrap_or(0);
    &bytes[..end]
}

fn parse_namestr(
    raw: &[u8],
    count: usize,
    encoding: Encoding,
    name: &str,
) -> Result<Vec<XptVariable>> {
    let mut variables = Vec::with_capacity(count);
    let mut position = 0usize;
    for index in 0..count {
        let record = &raw[index * NAMESTR_SIZE_V5..(index + 1) * NAMESTR_SIZE_V5];
        let ntype = u16::from_be_bytes([record[0], record[1]]);
        let length = usize::from(u16::from_be_bytes([record[4], record[5]]));
        let number = u16::from_be_bytes([record[6], record[7]]);
        let declared_position = usize::from(u16::from_be_bytes([record[86], record[87]]));
        let numeric = match ntype {
            1 => true,
            2 => false,
            _ => return Err(aborted(name, "a variable is neither numeric nor character")),
        };
        if numeric && length != 8 {
            return Err(aborted(name, "a numeric variable is not 8 bytes long"));
        }
        if !numeric && !(1..=MAX_CHARACTER_LENGTH).contains(&length) {
            return Err(aborted(
                name,
                "a character variable is longer than XPORT v5 allows",
            ));
        }
        if number as usize != index + 1 {
            return Err(aborted(
                name,
                "the variable numbers are not consecutive from 1",
            ));
        }
        if declared_position != position {
            return Err(aborted(
                name,
                "a variable position does not match the lengths before it",
            ));
        }
        let variable_name = text(&record[8..16], encoding, name, "a variable name")?;
        if variable_name.is_empty() || !variable_name.is_ascii() {
            return Err(aborted(name, "a variable name is empty or not ASCII"));
        }
        if variables
            .iter()
            .any(|other: &XptVariable| other.name == variable_name)
        {
            return Err(aborted(name, "two variables have the same name"));
        }
        variables.push(XptVariable {
            number,
            name: variable_name,
            label: text(&record[16..56], encoding, name, "a variable label")?,
            numeric,
            length,
            position,
            format: text(&record[56..64], encoding, name, "a variable format")?,
            informat: text(&record[72..80], encoding, name, "a variable informat")?,
        });
        position += length;
    }
    Ok(variables)
}

/// Does the region `[start, end)` of the file contain `needle`?
fn contains_after<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    needle: &[u8],
    name: &str,
) -> Result<bool> {
    if end <= start || needle.is_empty() {
        return Ok(false);
    }
    reader
        .seek(SeekFrom::Start(start))
        .map_err(|_| aborted(name, "the data area cannot be reached"))?;
    let overlap = needle.len() - 1;
    let mut buffer = vec![0u8; 64 * 1024 + overlap];
    let mut carry = 0usize;
    let mut left = end - start;
    while left > 0 {
        let take = (left as usize).min(64 * 1024);
        reader
            .read_exact(&mut buffer[carry..carry + take])
            .map_err(|_| aborted(name, "the data area cannot be read"))?;
        let end = carry + take;
        if buffer[..end]
            .windows(needle.len())
            .any(|window| window == needle)
        {
            return Ok(true);
        }
        let new_carry = overlap.min(end);
        if new_carry > 0 && new_carry < end {
            let tail: Vec<u8> = buffer[end - new_carry..end].to_vec();
            buffer[..new_carry].copy_from_slice(&tail);
        }
        carry = new_carry;
        left -= take as u64;
    }
    Ok(false)
}

fn tail_is_blank<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    length: u64,
    name: &str,
) -> Result<bool> {
    if length == 0 {
        return Ok(true);
    }
    reader
        .seek(SeekFrom::Start(offset))
        .map_err(|_| aborted(name, "the data area cannot be reached"))?;
    let mut buffer = vec![0u8; length as usize];
    reader
        .read_exact(&mut buffer)
        .map_err(|_| aborted(name, "the file ends inside the data area"))?;
    Ok(buffer.iter().all(|byte| *byte == b' '))
}

/// The RAW cell of one variable of one observation, for tests and for the
/// vectors of the mapping table.
pub fn cell_of(variable: &XptVariable, bytes: &[u8], encoding: Encoding) -> Result<RawValue> {
    let source = if variable.numeric {
        SourceType::XptNumeric
    } else {
        SourceType::XptCharacter
    };
    Ok(decode(
        Connector::XptV5,
        source,
        SourceValue::Bytes(bytes),
        encoding,
    )?
    .value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A variable of a synthetic dataset.
    struct Var {
        name: &'static str,
        label: &'static str,
        numeric: bool,
        length: usize,
    }

    fn pad(text: impl AsRef<[u8]>, length: usize) -> Vec<u8> {
        let mut bytes = text.as_ref().to_vec();
        bytes.resize(length, b' ');
        bytes
    }

    fn record(prefix: &[u8], filler: &[u8]) -> Vec<u8> {
        let mut out = prefix.to_vec();
        out.extend_from_slice(filler);
        out.resize(RECORD, b' ');
        out
    }

    fn namestr(var: &Var, number: u16, position: usize) -> Vec<u8> {
        let mut out = vec![0u8; NAMESTR_SIZE_V5];
        out[0..2].copy_from_slice(&(if var.numeric { 1u16 } else { 2u16 }).to_be_bytes());
        out[4..6].copy_from_slice(&(var.length as u16).to_be_bytes());
        out[6..8].copy_from_slice(&number.to_be_bytes());
        out[8..16].copy_from_slice(&pad(var.name, 8));
        out[16..56].copy_from_slice(&pad(var.label, 40));
        out[56..64].copy_from_slice(&pad("", 8));
        out[72..80].copy_from_slice(&pad("", 8));
        out[86..88].copy_from_slice(&(position as u16).to_be_bytes());
        out
    }

    /// Builds an XPT v5 file: `rows` holds the bytes of each variable of each
    /// observation, already padded to the variable length.
    fn build_xpt(
        dataset: &str,
        label: &str,
        vars: &[Var],
        rows: &[Vec<Vec<u8>>],
        pad_byte: u8,
    ) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&record(LIBRARY_HEADER, b"000000000000000000000000000000"));
        out.extend_from_slice(&record(b"SAS     SAS     SASLIB  6.06    bsd4.2", b""));
        out.extend_from_slice(&record(b"01JAN26:00:00:00", b""));
        let mut member = MEMBER_HEADER.to_vec();
        member.extend_from_slice(b"0000000000000000");
        member.extend_from_slice(b"0160");
        member.extend_from_slice(b"0000000140");
        member.resize(RECORD, b' ');
        out.extend_from_slice(&member);
        out.extend_from_slice(&record(DSCRPTR_HEADER, b"000000000000000000000000000000"));
        let mut descriptor = b"SAS     ".to_vec();
        descriptor.extend_from_slice(&pad(dataset, 8));
        descriptor.extend_from_slice(b"SASDATA 6.06    bsd4.2  ");
        descriptor.resize(64, b' ');
        descriptor.extend_from_slice(b"01JAN26:00:00:00");
        out.extend_from_slice(&descriptor);
        let mut label_record = b"01JAN26:00:00:00".to_vec();
        label_record.resize(32, b' ');
        label_record.extend_from_slice(&pad(label, 40));
        label_record.resize(RECORD, b' ');
        out.extend_from_slice(&label_record);
        let mut namestr_header = NAMESTR_HEADER.to_vec();
        namestr_header.extend_from_slice(format!("{:010}", vars.len()).as_bytes());
        namestr_header.extend_from_slice(&[b'0'; 20]);
        namestr_header.resize(RECORD, b' ');
        out.extend_from_slice(&namestr_header);
        let mut position = 0usize;
        for (index, var) in vars.iter().enumerate() {
            out.extend_from_slice(&namestr(var, index as u16 + 1, position));
            position += var.length;
        }
        let namestr_bytes = vars.len() * NAMESTR_SIZE_V5;
        let padding = (RECORD - (namestr_bytes % RECORD)) % RECORD;
        out.extend(std::iter::repeat_n(b' ', padding));
        out.extend_from_slice(&record(OBS_HEADER, b"000000000000000000000000000000"));
        for row in rows {
            assert_eq!(row.len(), vars.len(), "one cell per variable");
            for (index, cell) in row.iter().enumerate() {
                assert_eq!(cell.len(), vars[index].length, "cell length");
                out.extend_from_slice(cell);
            }
        }
        let trailing = (RECORD - (out.len() % RECORD)) % RECORD;
        out.extend(std::iter::repeat_n(pad_byte, trailing));
        out
    }

    fn open_bytes(bytes: &[u8], name: &str) -> Result<XptDataset> {
        let mut cursor = Cursor::new(bytes.to_vec());
        parse_header(&mut cursor, name, Encoding::Utf8)
    }

    fn stream_bytes(
        bytes: &[u8],
        dataset: &XptDataset,
        name: &str,
    ) -> XptRowStream<Cursor<Vec<u8>>> {
        XptRowStream::new(
            Cursor::new(bytes[dataset.data_offset as usize..].to_vec()),
            dataset.clone(),
            Encoding::Utf8,
            name.to_string(),
        )
    }

    fn two_vars() -> Vec<Var> {
        vec![
            Var {
                name: "SUBJID",
                label: "Subject key",
                numeric: false,
                length: 6,
            },
            Var {
                name: "EVENTSEQ",
                label: "Legacy event repeat key",
                numeric: true,
                length: 8,
            },
        ]
    }

    fn row(subject: &str, numeric: [u8; 8]) -> Vec<Vec<u8>> {
        vec![pad(subject, 6), numeric.to_vec()]
    }

    /// The **header** decides the RAW type (docs/02 A.3.1 rule 4c): a variable
    /// whose `ntype` is 1 is numeric and arrives as `RAW_FLOAT`; a variable
    /// whose `ntype` is 2 is a character and arrives as `RAW_TEXT`.
    ///
    /// This is the check the owner asked for after the A_control vital signs
    /// were held: the columns of a value are written as **character** in the
    /// XPT, and the engine must read them as text.
    #[test]
    fn the_header_type_decides_the_raw_type() {
        let vars = vec![
            Var {
                name: "SYSBP",
                label: "Systolic blood pressure",
                numeric: false,
                length: 3,
            },
            Var {
                name: "EVENTSEQ",
                label: "Legacy event repeat key",
                numeric: true,
                length: 8,
            },
        ];
        // `120` as a character value, and the IBM hexadecimal float 1.0.
        let rows = vec![vec![pad("120", 3), vec![0x41, 0x10, 0, 0, 0, 0, 0, 0]]];
        let bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        let dataset = open_bytes(&bytes, "VS.xpt").unwrap();
        // The header: variable type 1 is numeric, 2 is character.
        assert!(
            !dataset.variables[0].numeric,
            "SYSBP is a character variable"
        );
        assert!(
            dataset.variables[1].numeric,
            "EVENTSEQ is a numeric variable"
        );
        // The cells follow the header, never the shape of the text.
        let mut stream = stream_bytes(&bytes, &dataset, "VS.xpt");
        let mut findings = Vec::new();
        let row = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(row.cells[0], RawValue::Text("120".to_string()));
        assert_eq!(row.cells[1], RawValue::Float(1.0));
        assert!(findings.is_empty());
    }

    #[test]
    fn a_dataset_round_trips() {
        let vars = two_vars();
        let rows = vec![
            row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0]),
            row("S-0002", [0x41, 0x20, 0, 0, 0, 0, 0, 0]),
            row("S-0003", [b'.', 0, 0, 0, 0, 0, 0, 0]),
        ];
        let bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        let dataset = open_bytes(&bytes, "VS.xpt").unwrap();
        assert_eq!(dataset.name, "VS");
        assert_eq!(dataset.label, "Vital signs");
        assert_eq!(dataset.variables.len(), 2);
        assert_eq!(dataset.variables[0].name, "SUBJID");
        assert_eq!(dataset.variables[0].label, "Subject key");
        assert!(!dataset.variables[0].numeric);
        assert_eq!(dataset.variables[0].position, 0);
        assert!(dataset.variables[1].numeric);
        assert_eq!(dataset.variables[1].position, 6);
        assert_eq!(dataset.row_len, 14);
        assert_eq!(dataset.rows, 3);
        assert_eq!(dataset.trailing_pad, (RECORD - (3 * 14) % RECORD) % RECORD);

        let mut stream = stream_bytes(&bytes, &dataset, "VS.xpt");
        let mut findings = Vec::new();
        let first = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(first.read_seq, 0);
        assert_eq!(first.phys, "observation 1 of VS.xpt");
        assert_eq!(
            first.cells,
            vec![RawValue::Text("S-0001".to_string()), RawValue::Float(1.0)]
        );
        let second = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(second.read_seq, 1);
        assert_eq!(second.phys, "observation 2 of VS.xpt");
        assert_eq!(second.cells[1], RawValue::Float(2.0));
        let third = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(third.cells[1], RawValue::Null);
        assert!(stream.next_row(&mut findings).unwrap().is_none());
        assert!(findings.is_empty());
    }

    #[test]
    fn the_columns_are_the_variables_in_observation_order() {
        let vars = two_vars();
        let rows = vec![row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0])];
        let bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        let dataset = open_bytes(&bytes, "VS.xpt").unwrap();
        let columns = dataset.columns();
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].ordinal, 0);
        assert_eq!(columns[0].name, "SUBJID");
        assert_eq!(columns[1].ordinal, 1);
        assert_eq!(columns[1].name, "EVENTSEQ");
        assert_eq!(dataset.column_of("EVENTSEQ"), Some(1));
        assert_eq!(dataset.column_of("NOPE"), None);
    }

    #[test]
    fn a_file_cut_in_the_middle_of_an_observation_is_aborted() {
        let vars = two_vars();
        let rows = vec![
            row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0]),
            row("S-0002", [0x41, 0x20, 0, 0, 0, 0, 0, 0]),
            row("S-0003", [0x41, 0x30, 0, 0, 0, 0, 0, 0]),
        ];
        let mut bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        bytes.truncate(bytes.len() - 10);
        let err = open_bytes(&bytes, "VS.xpt").unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
        assert_eq!(err.exit_code as u8, 2);
        let address = err.address.unwrap();
        assert!(address.contains("VS.xpt"), "{address}");
        // The address never carries a value.
        assert!(!address.contains("S-0001"), "{address}");
    }

    #[test]
    fn a_file_cut_inside_the_header_is_aborted() {
        let vars = two_vars();
        let rows = vec![row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0])];
        let bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        let err = open_bytes(&bytes[..RECORD * 4], "VS.xpt").unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
    }

    #[test]
    fn a_file_that_is_not_xpt_is_refused() {
        let err = open_bytes(&[0u8; 400], "VS.xpt").unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
    }

    #[test]
    fn padding_that_is_not_blank_is_refused() {
        let vars = two_vars();
        let rows = vec![row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0])];
        let bytes = build_xpt("VS", "Vital signs", &vars, &rows, 0);
        let err = open_bytes(&bytes, "VS.xpt").unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
        assert!(err.address.unwrap().contains("blank padding"));
    }

    #[test]
    fn an_all_blank_tail_that_fits_a_shorter_reading_is_padding() {
        // One observation of 40 bytes padded to 80: the 40 blank bytes are
        // padding, not a second observation (D-27).
        let vars = vec![Var {
            name: "A",
            label: "",
            numeric: false,
            length: 40,
        }];
        let rows = vec![vec![pad("x", 40)]];
        let bytes = build_xpt("T", "", &vars, &rows, b' ');
        let dataset = open_bytes(&bytes, "T.xpt").unwrap();
        assert_eq!(dataset.rows, 1);
        assert_eq!(dataset.trailing_pad, 40);
    }

    #[test]
    fn a_trailing_all_blank_record_is_refused_not_dropped() {
        // A full 80-byte record of spaces after a row cannot be padding (at
        // most 79 bytes); it is an all-blank observation and is refused
        // explicitly rather than dropped (second audit item 10).
        let vars = vec![Var {
            name: "A",
            label: "",
            numeric: false,
            length: 40,
        }];
        let rows = vec![vec![pad("x", 40)], vec![pad("", 40)], vec![pad("", 40)]];
        let bytes = build_xpt("T", "", &vars, &rows, b' ');
        let err = open_bytes(&bytes, "T.xpt").unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
        let address = err.address.unwrap();
        assert!(address.contains("all-blank rows"), "{address}");
    }

    #[test]
    fn a_multi_member_xpt_is_refused() {
        let vars = two_vars();
        let rows = vec![row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0])];
        let mut bytes = build_xpt("DM", "Demographics", &vars, &rows, b' ');
        let mut second = MEMBER_HEADER.to_vec();
        second.resize(RECORD, b' ');
        bytes.extend_from_slice(&second);
        let err = open_bytes(&bytes, "DM.xpt").unwrap_err();
        assert_eq!(err.reason_code, Some(ReasonCode::ExtractAborted));
        let address = err.address.unwrap();
        assert!(address.contains("more than one member"), "{address}");
    }

    #[test]
    fn a_position_that_does_not_match_the_lengths_is_refused() {
        let vars = two_vars();
        let rows = vec![row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0])];
        let mut bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        // The NAMESTR area starts after 8 records; the second NAMESTR's
        // position field is at offset 86 of its 140 bytes.
        let namestr_start = 8 * RECORD + NAMESTR_SIZE_V5;
        let position_field = namestr_start + 86;
        bytes[position_field..position_field + 2].copy_from_slice(&7u16.to_be_bytes());
        let err = open_bytes(&bytes, "VS.xpt").unwrap_err();
        assert!(err.address.unwrap().contains("position"));
    }

    #[test]
    fn a_namestr_size_other_than_140_is_refused() {
        let vars = two_vars();
        let rows = vec![row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0])];
        let mut bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        // The member header record is the fourth; its NAMESTR size is at
        // offset 74.
        let member = 3 * RECORD;
        bytes[member + 74..member + 78].copy_from_slice(b"0136");
        let err = open_bytes(&bytes, "VS.xpt").unwrap_err();
        assert!(err.address.unwrap().contains("XPORT v5"));
    }

    #[test]
    fn special_missing_values_and_undecodable_text_are_reported() {
        let vars = vec![
            Var {
                name: "CMTRT",
                label: "Concomitant treatment",
                numeric: false,
                length: 12,
            },
            Var {
                name: "N",
                label: "Number",
                numeric: true,
                length: 8,
            },
        ];
        let rows = vec![
            vec![
                pad(b"Parac\xE9tamol", 12),
                [b'A', 0, 0, 0, 0, 0, 0, 0].to_vec(),
            ],
            vec![
                pad("Paracetamol", 12),
                [0x41, 0x10, 0, 0, 0, 0, 0, 0].to_vec(),
            ],
        ];
        let bytes = build_xpt("CM", "Concomitant medications", &vars, &rows, b' ');
        let dataset = open_bytes(&bytes, "CM.xpt").unwrap();
        let mut stream = stream_bytes(&bytes, &dataset, "CM.xpt");
        let mut findings = Vec::new();
        let first = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(first.cells[0], RawValue::Bytes(b"Parac\xE9tamol".to_vec()));
        assert_eq!(first.cells[1], RawValue::Text(".A".to_string()));
        assert_eq!(
            findings,
            vec![CellFinding {
                read_seq: 0,
                col: 0,
                reason: ReasonCode::EncodingInvalid
            }]
        );
        let second = stream.next_row(&mut findings).unwrap().unwrap();
        assert_eq!(second.cells[0], RawValue::Text("Paracetamol".to_string()));
        assert_eq!(second.cells[1], RawValue::Float(1.0));
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn the_same_file_read_twice_gives_the_same_rows() {
        let vars = two_vars();
        let rows = vec![
            row("S-0001", [0x41, 0x10, 0, 0, 0, 0, 0, 0]),
            row("S-0002", [0x41, 0x20, 0, 0, 0, 0, 0, 0]),
        ];
        let bytes = build_xpt("VS", "Vital signs", &vars, &rows, b' ');
        let dataset = open_bytes(&bytes, "VS.xpt").unwrap();
        let read = |dataset: &XptDataset| {
            let mut stream = stream_bytes(&bytes, dataset, "VS.xpt");
            let mut findings = Vec::new();
            let mut out = Vec::new();
            while let Some(row) = stream.next_row(&mut findings).unwrap() {
                out.push(row);
            }
            out
        };
        assert_eq!(read(&dataset), read(&dataset));
    }

    #[test]
    fn digits_are_grouped_as_the_specification_shows_them() {
        assert_eq!(group_digits(1), "1");
        assert_eq!(group_digits(999), "999");
        assert_eq!(group_digits(1_000), "1 000");
        assert_eq!(group_digits(39_870), "39 870");
        assert_eq!(group_digits(1_234_567), "1 234 567");
        assert_eq!(group_digits(0), "0");
    }

    #[test]
    fn a_cell_can_be_decoded_on_its_own() {
        let variable = XptVariable {
            number: 1,
            name: "A".to_string(),
            label: String::new(),
            numeric: false,
            length: 3,
            position: 0,
            format: String::new(),
            informat: String::new(),
        };
        assert_eq!(
            cell_of(&variable, b"ab ", Encoding::Utf8).unwrap(),
            RawValue::Text("ab".to_string())
        );
    }
}
