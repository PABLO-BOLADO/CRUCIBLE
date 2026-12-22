//! A minimal Parquet writer and reader for `crucible.parquet_layout.v1`
//! (docs/20 §10).
//!
//! **Why this exists.** docs/14 §10 names `arrow` / `parquet` as the columnar
//! dependency. Neither crate is available in this offline environment and the
//! engagement forbids the network, so CRUCIBLE writes and reads the **subset
//! the layout needs** itself. The subset is fixed and small:
//!
//! | Property | Value in this module | docs/20 §10.2 |
//! | --- | --- | --- |
//! | Columns | `INT64`, `INT32`, `BYTE_ARRAY`, all **REQUIRED** | the layout has no nullable column ("Parquet null does not exist") |
//! | Encoding | `PLAIN` | "Dictionary enabled; fallback to PLAIN" — the dictionary is an optimisation, not a format |
//! | Compression | `UNCOMPRESSED` | "ZSTD level 3" — no compressor is available offline |
//! | Data pages | v1 (`DATA_PAGE`) | "Parquet 1.0 (v1 data pages)" |
//! | Rows per row group | 65,536 | 65,536 |
//! | Data page limit | 1 MiB | 1 MiB |
//! | Statistics, page index, Bloom filters | absent | disabled: `min`/`max` of a value column is PHI |
//! | Key-value metadata | `crucible.layout` only | only `crucible.layout` |
//! | `created_by` | `crucible <engine version>` | `crucible <engine_version>` |
//! | Declared sort columns | none | none |
//!
//! The two deviations (no ZSTD, no dictionary) change the **file** level only.
//! docs/20 §10.3 makes the content level normative and the file level not:
//! "Two versions of the engine (or of the Parquet library) may write different
//! files with the same content: that is not a failure."
//!
//! **Validation.** Every file this module writes is read back by its own
//! reader in the unit tests, and the writer is checked against a real Parquet
//! reader (pyarrow) by `cargo xtask parquet-pyarrow`, which reports SKIPPED
//! with its reason when that reader is not installed (IMPLEMENTATION_NOTES.md
//! D-20, Q-28).
//!
//! The reader accepts what the writer writes and, for forward compatibility,
//! skips fields and encodings it does not know **only when they are optional
//! metadata**; an unknown compression codec or an unknown physical type is an
//! error, never a guess.

use crate::error::{CrucibleError, ErrorCode, Result};
use std::collections::BTreeMap;

/// The layout tag written as the only key-value metadata (docs/20 §10.2).
pub const LAYOUT: &str = "crucible.parquet_layout.v1";
/// Rows per row group (docs/20 §10.2).
pub const ROWS_PER_GROUP: usize = 65_536;
/// Data page limit in bytes (docs/20 §10.2).
pub const DATA_PAGE_LIMIT: usize = 1024 * 1024;
/// `created_by` of the files this crate writes (docs/20 §10.2).
pub fn created_by() -> String {
    format!("crucible {}", crate::ENGINE_VERSION)
}

fn err(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("parquet: {what}"))
}

// ---------------------------------------------------------------------------
// Columns
// ---------------------------------------------------------------------------

/// Physical type of a column of the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnType {
    /// 64-bit signed integer.
    Int64,
    /// 32-bit signed integer.
    Int32,
    /// Variable-length bytes.
    ByteArray,
}

impl ColumnType {
    fn thrift(self) -> i32 {
        match self {
            ColumnType::Int64 => 2,
            ColumnType::Int32 => 1,
            ColumnType::ByteArray => 6,
        }
    }

    fn from_thrift(value: i32) -> Result<ColumnType> {
        match value {
            1 => Ok(ColumnType::Int32),
            2 => Ok(ColumnType::Int64),
            6 => Ok(ColumnType::ByteArray),
            _ => Err(err("a physical type this reader does not implement")),
        }
    }
}

/// The values of a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Values {
    /// `INT64`.
    Int64(Vec<i64>),
    /// `INT32`.
    Int32(Vec<i32>),
    /// `BYTE_ARRAY`.
    ByteArray(Vec<Vec<u8>>),
}

impl Values {
    /// Number of values.
    pub fn len(&self) -> usize {
        match self {
            Values::Int64(v) => v.len(),
            Values::Int32(v) => v.len(),
            Values::ByteArray(v) => v.len(),
        }
    }

    /// `true` when there is no value.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One column of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// Column name.
    pub name: String,
    /// Physical type.
    pub ty: ColumnType,
    /// Values, in row order.
    pub values: Values,
}

/// A file as read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParquetFile {
    /// Columns, in schema order.
    pub columns: Vec<Column>,
    /// Number of rows.
    pub num_rows: usize,
    /// Key-value metadata.
    pub metadata: BTreeMap<String, String>,
    /// `created_by`, when the file declares one.
    pub created_by: Option<String>,
    /// Number of row groups.
    pub row_groups: usize,
}

impl ParquetFile {
    /// A column by name.
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }
}

/// Options of the writer; the defaults are the ones of docs/20 §10.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOptions {
    /// Rows per row group.
    pub rows_per_group: usize,
    /// Data page limit in bytes.
    pub data_page_limit: usize,
    /// `created_by`.
    pub created_by: String,
    /// Value of the `crucible.layout` key-value metadata.
    pub layout: String,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            rows_per_group: ROWS_PER_GROUP,
            data_page_limit: DATA_PAGE_LIMIT,
            created_by: created_by(),
            layout: LAYOUT.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Thrift compact protocol
// ---------------------------------------------------------------------------

const T_BOOL_TRUE: u8 = 1;
const T_BYTE: u8 = 3;
const T_I16: u8 = 4;
const T_I32: u8 = 5;
const T_I64: u8 = 6;
const T_DOUBLE: u8 = 7;
const T_BINARY: u8 = 8;
const T_LIST: u8 = 9;
const T_SET: u8 = 10;
const T_MAP: u8 = 11;
const T_STRUCT: u8 = 12;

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

fn zigzag32(value: i32) -> u64 {
    (((value << 1) ^ (value >> 31)) as u32) as u64
}

fn zigzag64(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

/// Writer of the Thrift compact protocol.
struct ThriftWriter {
    out: Vec<u8>,
    last_field: i16,
    stack: Vec<i16>,
}

impl ThriftWriter {
    fn new() -> ThriftWriter {
        ThriftWriter {
            out: Vec::new(),
            last_field: 0,
            stack: Vec::new(),
        }
    }

    fn field(&mut self, id: i16, ty: u8) {
        let delta = id - self.last_field;
        if delta > 0 && delta <= 15 {
            self.out.push(((delta as u8) << 4) | ty);
        } else {
            self.out.push(ty);
            write_varint(&mut self.out, zigzag32(id as i32));
        }
        self.last_field = id;
    }

    fn i32_field(&mut self, id: i16, value: i32) {
        self.field(id, T_I32);
        write_varint(&mut self.out, zigzag32(value));
    }

    fn i64_field(&mut self, id: i16, value: i64) {
        self.field(id, T_I64);
        write_varint(&mut self.out, zigzag64(value));
    }

    fn i16_field(&mut self, id: i16, value: i16) {
        self.field(id, T_I16);
        write_varint(&mut self.out, zigzag32(value as i32));
    }

    fn binary_field(&mut self, id: i16, value: &[u8]) {
        self.field(id, T_BINARY);
        write_varint(&mut self.out, value.len() as u64);
        self.out.extend_from_slice(value);
    }

    fn string_field(&mut self, id: i16, value: &str) {
        self.binary_field(id, value.as_bytes());
    }

    fn list_field(&mut self, id: i16, element: u8, len: usize) {
        self.field(id, T_LIST);
        if len < 15 {
            self.out.push(((len as u8) << 4) | element);
        } else {
            self.out.push(0xF0 | element);
            write_varint(&mut self.out, len as u64);
        }
    }

    fn struct_begin(&mut self, id: i16) {
        self.field(id, T_STRUCT);
        self.element_begin();
    }

    /// A struct that is an element of a list: no field header.
    fn element_begin(&mut self) {
        self.stack.push(self.last_field);
        self.last_field = 0;
    }

    fn element_end(&mut self) {
        self.out.push(0x00);
        self.last_field = self.stack.pop().unwrap_or(0);
    }

    fn struct_end(&mut self) {
        self.element_end();
    }

    fn into_bytes(self) -> Vec<u8> {
        self.out
    }
}

/// Reader of the Thrift compact protocol.
struct ThriftReader<'a> {
    bytes: &'a [u8],
    position: usize,
    last_field: i16,
    stack: Vec<i16>,
}

impl<'a> ThriftReader<'a> {
    fn new(bytes: &'a [u8]) -> ThriftReader<'a> {
        ThriftReader {
            bytes,
            position: 0,
            last_field: 0,
            stack: Vec::new(),
        }
    }

    fn byte(&mut self) -> Result<u8> {
        let byte = *self
            .bytes
            .get(self.position)
            .ok_or_else(|| err("the metadata ends inside a field"))?;
        self.position += 1;
        Ok(byte)
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        let mut shift = 0;
        loop {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 63 {
                return Err(err("a varint that does not fit in 64 bits"));
            }
        }
        Ok(value)
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(unzigzag(self.varint()?) as i32)
    }

    fn i64(&mut self) -> Result<i64> {
        Ok(unzigzag(self.varint()?))
    }

    fn binary(&mut self) -> Result<&'a [u8]> {
        let len = self.varint()? as usize;
        let end = self
            .position
            .checked_add(len)
            .ok_or_else(|| err("a binary length that overflows"))?;
        if end > self.bytes.len() {
            return Err(err("a binary that runs past the end"));
        }
        let slice = &self.bytes[self.position..end];
        self.position = end;
        Ok(slice)
    }

    fn string(&mut self) -> Result<String> {
        let bytes = self.binary()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| err("a string that is not UTF-8"))
    }

    /// Reads the next field header; `None` at the end of the struct.
    fn field(&mut self) -> Result<Option<(i16, u8)>> {
        let header = self.byte()?;
        if header == 0 {
            return Ok(None);
        }
        let ty = header & 0x0F;
        let delta = (header >> 4) as i16;
        let id = if delta == 0 {
            self.i32()? as i16
        } else {
            self.last_field + delta
        };
        self.last_field = id;
        Ok(Some((id, ty)))
    }

    fn struct_begin(&mut self) {
        self.stack.push(self.last_field);
        self.last_field = 0;
    }

    fn struct_end(&mut self) {
        self.last_field = self.stack.pop().unwrap_or(0);
    }

    fn list_header(&mut self) -> Result<(u8, usize)> {
        let header = self.byte()?;
        let element = header & 0x0F;
        let size = if (header >> 4) == 0x0F {
            self.varint()? as usize
        } else {
            (header >> 4) as usize
        };
        Ok((element, size))
    }

    /// Skips a value of a type this reader does not interpret.
    fn skip(&mut self, ty: u8) -> Result<()> {
        match ty {
            T_BOOL_TRUE => Ok(()),
            T_BYTE => {
                self.byte()?;
                Ok(())
            }
            T_I16 | T_I32 | T_I64 => {
                self.varint()?;
                Ok(())
            }
            T_DOUBLE => {
                for _ in 0..8 {
                    self.byte()?;
                }
                Ok(())
            }
            T_BINARY => {
                self.binary()?;
                Ok(())
            }
            T_LIST | T_SET => {
                let (element, size) = self.list_header()?;
                for _ in 0..size {
                    self.skip(element)?;
                }
                Ok(())
            }
            T_MAP => {
                let size = self.varint()? as usize;
                if size > 0 {
                    let types = self.byte()?;
                    let key = types >> 4;
                    let value = types & 0x0F;
                    for _ in 0..size {
                        self.skip(key)?;
                        self.skip(value)?;
                    }
                }
                Ok(())
            }
            T_STRUCT => {
                self.struct_begin();
                while let Some((_, ty)) = self.field()? {
                    self.skip(ty)?;
                }
                self.struct_end();
                Ok(())
            }
            _ => Err(err("a Thrift type that does not exist")),
        }
    }
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// Writes a Parquet file with the columns of the layout.
///
/// Every column must have the same number of values; that number is the row
/// count. An empty file (no rows) is written with one row group of zero rows
/// only when there is at least one column.
pub fn write(columns: &[Column], options: &WriteOptions) -> Result<Vec<u8>> {
    if columns.is_empty() {
        return Err(err("a file without columns"));
    }
    let rows = columns[0].values.len();
    for column in columns {
        if column.values.len() != rows {
            return Err(err("columns of different lengths"));
        }
        if column.name.is_empty() {
            return Err(err("a column without a name"));
        }
        let matches = matches!(
            (column.ty, &column.values),
            (ColumnType::Int64, Values::Int64(_))
                | (ColumnType::Int32, Values::Int32(_))
                | (ColumnType::ByteArray, Values::ByteArray(_))
        );
        if !matches {
            return Err(err("a column whose values do not match its type"));
        }
    }
    if options.rows_per_group == 0 || options.data_page_limit == 0 {
        return Err(err("a writer option that is zero"));
    }

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"PAR1");

    // (row group ordinal, columns' metadata)
    let mut row_groups: Vec<Vec<ColumnChunkMeta>> = Vec::new();
    let mut start = 0usize;
    while start < rows || (rows == 0 && start == 0) {
        let end = (start + options.rows_per_group).min(rows);
        let mut chunks = Vec::with_capacity(columns.len());
        for column in columns {
            let first_page_offset = out.len() as i64;
            let mut pages = 0usize;
            let mut written_values = 0usize;
            let mut index = start;
            while index < end || (end == start && index == end && pages == 0) {
                let (page, count) =
                    encode_page(&column.values, index, end, options.data_page_limit);
                let header = page_header(count, page.len());
                out.extend_from_slice(&header);
                out.extend_from_slice(&page);
                index += count;
                written_values += count;
                pages += 1;
                if end == start {
                    break;
                }
            }
            let total = out.len() as i64 - first_page_offset;
            chunks.push(ColumnChunkMeta {
                ty: column.ty,
                name: column.name.clone(),
                num_values: written_values as i64,
                total_size: total,
                data_page_offset: first_page_offset,
            });
        }
        row_groups.push(chunks);
        start = end;
        if rows == 0 {
            break;
        }
    }

    let metadata = file_metadata(columns, rows, &row_groups, options);
    out.extend_from_slice(&metadata);
    let footer_len = metadata.len() as u32;
    out.extend_from_slice(&footer_len.to_le_bytes());
    out.extend_from_slice(b"PAR1");
    Ok(out)
}

struct ColumnChunkMeta {
    ty: ColumnType,
    name: String,
    num_values: i64,
    total_size: i64,
    data_page_offset: i64,
}

/// Encodes one data page: at most `limit` bytes of values.
fn encode_page(values: &Values, start: usize, end: usize, limit: usize) -> (Vec<u8>, usize) {
    let mut page = Vec::new();
    let mut index = start;
    match values {
        Values::Int64(values) => {
            while index < end && (page.is_empty() || page.len() + 8 <= limit) {
                page.extend_from_slice(&values[index].to_le_bytes());
                index += 1;
            }
        }
        Values::Int32(values) => {
            while index < end && (page.is_empty() || page.len() + 4 <= limit) {
                page.extend_from_slice(&values[index].to_le_bytes());
                index += 1;
            }
        }
        Values::ByteArray(values) => {
            while index < end {
                let value = &values[index];
                let needed = 4 + value.len();
                if !page.is_empty() && page.len() + needed > limit {
                    break;
                }
                page.extend_from_slice(&(value.len() as u32).to_le_bytes());
                page.extend_from_slice(value);
                index += 1;
            }
        }
    }
    (page, index - start)
}

/// The `PageHeader` of a data page (Thrift compact).
fn page_header(num_values: usize, size: usize) -> Vec<u8> {
    let mut w = ThriftWriter::new();
    w.element_begin();
    // 1: type = DATA_PAGE (0)
    w.i32_field(1, 0);
    // 2: uncompressed_page_size
    w.i32_field(2, size as i32);
    // 3: compressed_page_size
    w.i32_field(3, size as i32);
    // 5: data_page_header
    w.struct_begin(5);
    w.i32_field(1, num_values as i32);
    w.i32_field(2, 0); // encoding = PLAIN
    w.i32_field(3, 0); // definition_level_encoding = PLAIN (no levels: REQUIRED)
    w.i32_field(4, 0); // repetition_level_encoding = PLAIN
    w.struct_end();
    w.element_end();
    w.into_bytes()
}

fn file_metadata(
    columns: &[Column],
    rows: usize,
    row_groups: &[Vec<ColumnChunkMeta>],
    options: &WriteOptions,
) -> Vec<u8> {
    let mut w = ThriftWriter::new();
    w.element_begin();
    // 1: version = 1 (Parquet 1.0)
    w.i32_field(1, 1);
    // 2: schema
    w.list_field(2, T_STRUCT, columns.len() + 1);
    // root
    w.element_begin();
    w.string_field(4, "schema");
    w.i32_field(5, columns.len() as i32);
    w.element_end();
    for column in columns {
        w.element_begin();
        w.i32_field(1, column.ty.thrift());
        w.i32_field(3, 0); // repetition_type = REQUIRED
        w.string_field(4, &column.name);
        w.element_end();
    }
    // 3: num_rows
    w.i64_field(3, rows as i64);
    // 4: row_groups
    w.list_field(4, T_STRUCT, row_groups.len());
    for (ordinal, chunks) in row_groups.iter().enumerate() {
        let group_rows = chunks.first().map(|c| c.num_values).unwrap_or(0);
        let total: i64 = chunks.iter().map(|c| c.total_size).sum();
        let first = chunks.first().map(|c| c.data_page_offset).unwrap_or(0);
        w.element_begin();
        w.list_field(1, T_STRUCT, chunks.len());
        for chunk in chunks {
            w.element_begin();
            w.i64_field(2, chunk.data_page_offset);
            w.struct_begin(3);
            w.i32_field(1, chunk.ty.thrift());
            w.list_field(2, T_I32, 1);
            write_varint(&mut w.out, zigzag32(0)); // encodings = [PLAIN]
            w.list_field(3, T_BINARY, 1);
            write_varint(&mut w.out, chunk.name.len() as u64);
            w.out.extend_from_slice(chunk.name.as_bytes());
            w.i32_field(4, 0); // codec = UNCOMPRESSED
            w.i64_field(5, chunk.num_values);
            w.i64_field(6, chunk.total_size);
            w.i64_field(7, chunk.total_size);
            w.i64_field(9, chunk.data_page_offset);
            w.struct_end();
            w.element_end();
        }
        w.i64_field(2, total);
        w.i64_field(3, group_rows);
        w.i64_field(5, first);
        w.i64_field(6, total);
        w.i16_field(7, ordinal as i16);
        w.element_end();
    }
    // 5: key_value_metadata
    w.list_field(5, T_STRUCT, 1);
    w.element_begin();
    w.string_field(1, "crucible.layout");
    w.string_field(2, &options.layout);
    w.element_end();
    // 6: created_by
    w.string_field(6, &options.created_by);
    w.element_end();
    w.into_bytes()
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// Reads a Parquet file of the subset this module writes.
pub fn read(bytes: &[u8]) -> Result<ParquetFile> {
    if bytes.len() < 12 || &bytes[..4] != b"PAR1" || &bytes[bytes.len() - 4..] != b"PAR1" {
        return Err(err("not a Parquet file"));
    }
    let footer_len = u32::from_le_bytes(
        bytes[bytes.len() - 8..bytes.len() - 4]
            .try_into()
            .map_err(|_| err("the footer length"))?,
    ) as usize;
    let footer_start = bytes
        .len()
        .checked_sub(8 + footer_len)
        .ok_or_else(|| err("a footer length that runs past the start"))?;
    let metadata = read_metadata(&bytes[footer_start..bytes.len() - 8])?;

    // docs/20 §0: an unknown version is rejected; docs/20 §10.2: the only
    // key-value metadata is `crucible.layout`.
    match metadata.key_value.get("crucible.layout") {
        Some(layout) if layout == LAYOUT => {}
        Some(_) => return Err(err("a crucible.layout this reader does not know")),
        None => return Err(err("a file without the crucible.layout metadata")),
    }
    if metadata.key_value.len() != 1 {
        return Err(err("key-value metadata other than crucible.layout"));
    }

    let mut columns: Vec<Column> = metadata
        .schema
        .iter()
        .map(|(name, ty)| Column {
            name: name.clone(),
            ty: *ty,
            values: match ty {
                ColumnType::Int64 => Values::Int64(Vec::new()),
                ColumnType::Int32 => Values::Int32(Vec::new()),
                ColumnType::ByteArray => Values::ByteArray(Vec::new()),
            },
        })
        .collect();

    for group in &metadata.row_groups {
        for (index, chunk) in group.iter().enumerate() {
            let column = columns
                .get_mut(index)
                .ok_or_else(|| err("a column chunk without a column"))?;
            if chunk.name != column.name {
                return Err(err("a column chunk whose name does not match the schema"));
            }
            let values = read_chunk(bytes, chunk, column.ty)?;
            match (&mut column.values, values) {
                (Values::Int64(into), Values::Int64(from)) => into.extend(from),
                (Values::Int32(into), Values::Int32(from)) => into.extend(from),
                (Values::ByteArray(into), Values::ByteArray(from)) => into.extend(from),
                _ => return Err(err("a column chunk whose type does not match the schema")),
            }
        }
    }

    let num_rows = columns.first().map(|c| c.values.len()).unwrap_or(0);
    for column in &columns {
        if column.values.len() != num_rows {
            return Err(err("columns of different lengths"));
        }
    }
    Ok(ParquetFile {
        columns,
        num_rows,
        metadata: metadata.key_value,
        created_by: metadata.created_by,
        row_groups: metadata.row_groups.len(),
    })
}

struct ChunkInfo {
    name: String,
    num_values: i64,
    data_page_offset: i64,
    total_size: i64,
}

struct FileMetadata {
    schema: Vec<(String, ColumnType)>,
    row_groups: Vec<Vec<ChunkInfo>>,
    key_value: BTreeMap<String, String>,
    created_by: Option<String>,
}

fn read_metadata(bytes: &[u8]) -> Result<FileMetadata> {
    let mut r = ThriftReader::new(bytes);
    let mut schema = Vec::new();
    let mut row_groups = Vec::new();
    let mut key_value = BTreeMap::new();
    let mut created_by = None;
    r.struct_begin();
    while let Some((id, ty)) = r.field()? {
        match (id, ty) {
            (2, T_LIST) => {
                let (element, size) = r.list_header()?;
                if element != T_STRUCT {
                    return Err(err("a schema that is not a list of structs"));
                }
                for index in 0..size {
                    let element = read_schema_element(&mut r)?;
                    match element {
                        // The first element is the root: it has no type.
                        None if index == 0 => {}
                        Some(element) => schema.push(element),
                        None => return Err(err("a column of the schema without a type")),
                    }
                }
            }
            (4, T_LIST) => {
                let (element, size) = r.list_header()?;
                if element != T_STRUCT {
                    return Err(err("row groups that are not a list of structs"));
                }
                for _ in 0..size {
                    row_groups.push(read_row_group(&mut r)?);
                }
            }
            (5, T_LIST) => {
                let (element, size) = r.list_header()?;
                if element != T_STRUCT {
                    return Err(err("key-value metadata that is not a list of structs"));
                }
                for _ in 0..size {
                    let (key, value) = read_key_value(&mut r)?;
                    key_value.insert(key, value);
                }
            }
            (6, T_BINARY) => created_by = Some(r.string()?),
            (_, other) => r.skip(other)?,
        }
    }
    r.struct_end();
    if schema.is_empty() {
        return Err(err("a schema without columns"));
    }
    Ok(FileMetadata {
        schema,
        row_groups,
        key_value,
        created_by,
    })
}

fn read_schema_element(r: &mut ThriftReader<'_>) -> Result<Option<(String, ColumnType)>> {
    let mut ty = None;
    let mut name = String::new();
    r.struct_begin();
    while let Some((id, kind)) = r.field()? {
        match (id, kind) {
            (1, T_I32) => ty = Some(ColumnType::from_thrift(r.i32()?)?),
            (4, T_BINARY) => name = r.string()?,
            (_, other) => r.skip(other)?,
        }
    }
    r.struct_end();
    Ok(ty.map(|ty| (name, ty)))
}

fn read_key_value(r: &mut ThriftReader<'_>) -> Result<(String, String)> {
    let mut key = String::new();
    let mut value = String::new();
    r.struct_begin();
    while let Some((id, kind)) = r.field()? {
        match (id, kind) {
            (1, T_BINARY) => key = r.string()?,
            (2, T_BINARY) => value = r.string()?,
            (_, other) => r.skip(other)?,
        }
    }
    r.struct_end();
    Ok((key, value))
}

fn read_row_group(r: &mut ThriftReader<'_>) -> Result<Vec<ChunkInfo>> {
    let mut chunks = Vec::new();
    r.struct_begin();
    while let Some((id, ty)) = r.field()? {
        match (id, ty) {
            (1, T_LIST) => {
                let (element, size) = r.list_header()?;
                if element != T_STRUCT {
                    return Err(err("column chunks that are not a list of structs"));
                }
                for _ in 0..size {
                    chunks.push(read_column_chunk(r)?);
                }
            }
            (_, other) => r.skip(other)?,
        }
    }
    r.struct_end();
    Ok(chunks)
}

fn read_column_chunk(r: &mut ThriftReader<'_>) -> Result<ChunkInfo> {
    let mut info = ChunkInfo {
        name: String::new(),
        num_values: 0,
        data_page_offset: 0,
        total_size: 0,
    };
    r.struct_begin();
    while let Some((id, ty)) = r.field()? {
        match (id, ty) {
            (3, T_STRUCT) => {
                r.struct_begin();
                while let Some((field, kind)) = r.field()? {
                    match (field, kind) {
                        (3, T_LIST) => {
                            let (element, size) = r.list_header()?;
                            if element != T_BINARY {
                                return Err(err("a path that is not a list of strings"));
                            }
                            for _ in 0..size {
                                let part = r.string()?;
                                if info.name.is_empty() {
                                    info.name = part;
                                }
                            }
                        }
                        (4, T_I32) => {
                            let codec = r.i32()?;
                            if codec != 0 {
                                return Err(err(
                                    "a compression codec this reader does not implement",
                                ));
                            }
                        }
                        (5, T_I64) => info.num_values = r.i64()?,
                        (7, T_I64) => info.total_size = r.i64()?,
                        (9, T_I64) => info.data_page_offset = r.i64()?,
                        (_, other) => r.skip(other)?,
                    }
                }
                r.struct_end();
            }
            (_, other) => r.skip(other)?,
        }
    }
    r.struct_end();
    if info.name.is_empty() {
        return Err(err("a column chunk without a path"));
    }
    Ok(info)
}

fn read_chunk(bytes: &[u8], chunk: &ChunkInfo, ty: ColumnType) -> Result<Values> {
    let mut out = match ty {
        ColumnType::Int64 => Values::Int64(Vec::new()),
        ColumnType::Int32 => Values::Int32(Vec::new()),
        ColumnType::ByteArray => Values::ByteArray(Vec::new()),
    };
    let mut position = chunk.data_page_offset as usize;
    let end = position
        .checked_add(chunk.total_size as usize)
        .ok_or_else(|| err("a column chunk that overflows"))?;
    if end > bytes.len() {
        return Err(err("a column chunk that runs past the end of the file"));
    }
    let mut read_values = 0i64;
    while position < end && read_values < chunk.num_values {
        let (header_size, num_values, page_size) = read_page_header(&bytes[position..end])?;
        let data_start = position + header_size;
        let data_end = data_start + page_size;
        if data_end > end {
            return Err(err("a page that runs past its column chunk"));
        }
        let page = &bytes[data_start..data_end];
        decode_page(page, num_values, ty, &mut out)?;
        read_values += num_values as i64;
        position = data_end;
    }
    if read_values != chunk.num_values {
        return Err(err("a column chunk whose pages do not hold its values"));
    }
    Ok(out)
}

/// Reads a `PageHeader`; returns (header size, num values, page size).
fn read_page_header(bytes: &[u8]) -> Result<(usize, usize, usize)> {
    let mut r = ThriftReader::new(bytes);
    let mut page_type = None;
    let mut uncompressed = 0usize;
    let mut compressed = 0usize;
    let mut num_values = 0usize;
    r.struct_begin();
    while let Some((id, ty)) = r.field()? {
        match (id, ty) {
            (1, T_I32) => page_type = Some(r.i32()?),
            (2, T_I32) => uncompressed = r.i32()? as usize,
            (3, T_I32) => compressed = r.i32()? as usize,
            (5, T_STRUCT) => {
                r.struct_begin();
                while let Some((field, kind)) = r.field()? {
                    match (field, kind) {
                        (1, T_I32) => num_values = r.i32()? as usize,
                        (2, T_I32) => {
                            let encoding = r.i32()?;
                            if encoding != 0 {
                                return Err(err("an encoding this reader does not implement"));
                            }
                        }
                        (_, other) => r.skip(other)?,
                    }
                }
                r.struct_end();
            }
            (_, other) => r.skip(other)?,
        }
    }
    r.struct_end();
    if page_type != Some(0) {
        return Err(err("a page type this reader does not implement"));
    }
    if uncompressed != compressed {
        return Err(err("a compressed page"));
    }
    Ok((r.position, num_values, uncompressed))
}

fn decode_page(page: &[u8], num_values: usize, ty: ColumnType, out: &mut Values) -> Result<()> {
    match (ty, out) {
        (ColumnType::Int64, Values::Int64(into)) => {
            if page.len() != num_values * 8 {
                return Err(err("an INT64 page whose size does not match its values"));
            }
            for chunk in page.as_chunks::<8>().0 {
                into.push(i64::from_le_bytes(*chunk));
            }
        }
        (ColumnType::Int32, Values::Int32(into)) => {
            if page.len() != num_values * 4 {
                return Err(err("an INT32 page whose size does not match its values"));
            }
            for chunk in page.as_chunks::<4>().0 {
                into.push(i32::from_le_bytes(*chunk));
            }
        }
        (ColumnType::ByteArray, Values::ByteArray(into)) => {
            let mut position = 0usize;
            for _ in 0..num_values {
                if position + 4 > page.len() {
                    return Err(err("a BYTE_ARRAY page that ends inside a length"));
                }
                let len = u32::from_le_bytes(
                    page[position..position + 4]
                        .try_into()
                        .map_err(|_| err("a length"))?,
                ) as usize;
                position += 4;
                if position + len > page.len() {
                    return Err(err("a BYTE_ARRAY page that ends inside a value"));
                }
                into.push(page[position..position + len].to_vec());
                position += len;
            }
            if position != page.len() {
                return Err(err("a BYTE_ARRAY page with bytes after its values"));
            }
        }
        _ => return Err(err("a page whose type does not match the column")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Column> {
        vec![
            Column {
                name: "__row_ordinal".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64((0..5).collect()),
            },
            Column {
                name: "__read_seq".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(vec![10, 11, 12, 13, 14]),
            },
            Column {
                name: "__phys".to_string(),
                ty: ColumnType::ByteArray,
                values: Values::ByteArray(
                    (0..5).map(|i| format!("line {i}").into_bytes()).collect(),
                ),
            },
            Column {
                name: "A".to_string(),
                ty: ColumnType::ByteArray,
                values: Values::ByteArray(vec![
                    vec![0x10],
                    vec![0x11, 0, 0, 0, 0],
                    vec![0x12, 0, 0, 0, 0, 0, 0, 0, 42],
                    vec![],
                    vec![0x17, 1],
                ]),
            },
            Column {
                name: "B".to_string(),
                ty: ColumnType::Int32,
                values: Values::Int32(vec![-1, 0, 1, i32::MAX, i32::MIN]),
            },
        ]
    }

    #[test]
    fn a_file_round_trips() {
        let columns = sample();
        let bytes = write(&columns, &WriteOptions::default()).unwrap();
        let file = read(&bytes).unwrap();
        assert_eq!(file.columns, columns);
        assert_eq!(file.num_rows, 5);
        assert_eq!(file.row_groups, 1);
        assert_eq!(
            file.metadata.get("crucible.layout").map(String::as_str),
            Some(LAYOUT)
        );
        assert_eq!(file.created_by.as_deref(), Some(created_by().as_str()));
    }

    #[test]
    fn the_file_starts_and_ends_with_the_magic() {
        let bytes = write(&sample(), &WriteOptions::default()).unwrap();
        assert_eq!(&bytes[..4], b"PAR1");
        assert_eq!(&bytes[bytes.len() - 4..], b"PAR1");
        let footer_len =
            u32::from_le_bytes(bytes[bytes.len() - 8..bytes.len() - 4].try_into().unwrap());
        assert!(footer_len as usize + 12 <= bytes.len());
    }

    #[test]
    fn several_row_groups_round_trip() {
        let mut columns = sample();
        for column in &mut columns {
            column.values = match &column.values {
                Values::Int64(_) => Values::Int64((0..1000).collect()),
                Values::Int32(_) => Values::Int32((0..1000).collect()),
                Values::ByteArray(_) => {
                    Values::ByteArray((0..1000).map(|i| vec![(i % 251) as u8; i % 17]).collect())
                }
            };
        }
        let options = WriteOptions {
            rows_per_group: 100,
            ..WriteOptions::default()
        };
        let bytes = write(&columns, &options).unwrap();
        let file = read(&bytes).unwrap();
        assert_eq!(file.num_rows, 1000);
        assert_eq!(file.row_groups, 10);
        assert_eq!(file.columns, columns);
    }

    #[test]
    fn several_pages_per_column_chunk_round_trip() {
        let mut columns = sample();
        for column in &mut columns {
            column.values = match &column.values {
                Values::Int64(_) => Values::Int64((0..500).collect()),
                Values::Int32(_) => Values::Int32((0..500).collect()),
                Values::ByteArray(_) => {
                    Values::ByteArray((0..500).map(|i| vec![7u8; 40 + i % 5]).collect())
                }
            };
        }
        let options = WriteOptions {
            rows_per_group: 500,
            data_page_limit: 256,
            ..WriteOptions::default()
        };
        let bytes = write(&columns, &options).unwrap();
        let file = read(&bytes).unwrap();
        assert_eq!(file.columns, columns);
    }

    #[test]
    fn an_empty_file_has_no_rows() {
        let columns = vec![
            Column {
                name: "A".to_string(),
                ty: ColumnType::ByteArray,
                values: Values::ByteArray(Vec::new()),
            },
            Column {
                name: "B".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(Vec::new()),
            },
        ];
        let bytes = write(&columns, &WriteOptions::default()).unwrap();
        let file = read(&bytes).unwrap();
        assert_eq!(file.num_rows, 0);
        assert_eq!(file.columns, columns);
    }

    #[test]
    fn a_single_value_longer_than_the_page_limit_is_still_written() {
        let big = vec![0xABu8; 3 * DATA_PAGE_LIMIT];
        let columns = vec![Column {
            name: "A".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(vec![big.clone(), vec![1]]),
        }];
        let bytes = write(&columns, &WriteOptions::default()).unwrap();
        let file = read(&bytes).unwrap();
        assert_eq!(
            file.columns[0].values,
            Values::ByteArray(vec![big, vec![1]])
        );
    }

    #[test]
    fn columns_of_different_lengths_are_refused() {
        let columns = vec![
            Column {
                name: "A".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(vec![1, 2]),
            },
            Column {
                name: "B".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(vec![1]),
            },
        ];
        assert!(write(&columns, &WriteOptions::default()).is_err());
    }

    #[test]
    fn a_value_type_that_does_not_match_the_column_is_refused() {
        let columns = vec![Column {
            name: "A".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int32(vec![1]),
        }];
        assert!(write(&columns, &WriteOptions::default()).is_err());
    }

    #[test]
    fn a_file_that_is_not_parquet_is_refused() {
        assert!(read(b"not a parquet file at all").is_err());
        assert!(read(&[0u8; 4]).is_err());
    }

    #[test]
    fn a_truncated_file_is_refused() {
        let bytes = write(&sample(), &WriteOptions::default()).unwrap();
        let cut = bytes.len() / 2;
        assert!(read(&bytes[..cut]).is_err());
    }

    #[test]
    fn a_corrupted_footer_length_is_refused() {
        let mut bytes = write(&sample(), &WriteOptions::default()).unwrap();
        let len = bytes.len();
        bytes[len - 8] = 0xFF;
        bytes[len - 7] = 0xFF;
        assert!(read(&bytes).is_err());
    }

    #[test]
    fn the_writer_options_change_the_file_but_not_the_content() {
        let columns = sample();
        let a = write(&columns, &WriteOptions::default()).unwrap();
        let b = write(
            &columns,
            &WriteOptions {
                rows_per_group: 2,
                data_page_limit: 16,
                created_by: "crucible 0.0.9".to_string(),
                ..WriteOptions::default()
            },
        )
        .unwrap();
        assert_ne!(a, b);
        assert_eq!(read(&a).unwrap().columns, read(&b).unwrap().columns);
    }
}
