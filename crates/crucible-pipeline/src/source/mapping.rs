//! The source type → RAW type mapping: one fixed, versioned table per
//! connector (docs/02 §A.3.1 rule 4c).
//!
//! Rule 4c: *"The source type → RAW type mapping is a fixed table per
//! connector, versioned and with vectors (`tests/vectors/source_types.jsonl`).
//! Two connector versions with different tables produce different
//! `extract_hash` values."*
//!
//! Every adapter decodes its cells through [`decode`], so the table is the
//! single place where a source type becomes a RAW value, and the vectors test
//! it byte for byte. A connector may not deliver a source type that its table
//! does not declare: that is an error, never a fallback.

use crucible_core::canonical::{raw_kind, RawValue};
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::{RawKind, ReasonCode};

/// A connector: the reader of one source format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Connector {
    /// SAS XPORT v5.
    XptV5,
    /// RFC 4180 CSV with a declared dialect.
    CsvRfc4180,
    /// SQLite, one read-only transaction.
    Sqlite,
    /// The Parquet subset of `crucible.parquet_layout.v1`.
    Parquet,
    /// CDISC ODM 1.3.2 `ClinicalData`.
    Odm132,
    /// An Excel workbook, read with `calamine` (docs/04 §1.0.1, docs/15 Phase 6).
    Excel,
    /// A SQL source read through ODBC (docs/04 §1.0.1, docs/15 Phase 6).
    Odbc,
}

impl Connector {
    /// Every connector, in canonical order.
    pub const ALL: [Connector; 7] = [
        Connector::XptV5,
        Connector::CsvRfc4180,
        Connector::Sqlite,
        Connector::Parquet,
        Connector::Odm132,
        Connector::Excel,
        Connector::Odbc,
    ];

    /// Stable identifier, as recorded in the extract manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            Connector::XptV5 => "xpt-v5",
            Connector::CsvRfc4180 => "csv-rfc4180",
            Connector::Sqlite => "sqlite",
            Connector::Parquet => "parquet",
            Connector::Odm132 => "odm-1.3.2",
            Connector::Excel => "excel",
            Connector::Odbc => "odbc",
        }
    }

    /// Version of this connector's mapping table. It enters `extract_hash`
    /// (docs/02 §A.3.1 rule 4c).
    pub const fn version(self) -> u32 {
        1
    }

    /// Parses a declared connector name.
    pub fn parse(name: &str) -> Result<Connector> {
        Connector::ALL
            .into_iter()
            .find(|connector| connector.as_str() == name)
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("source.connector: not a connector of this engine")
            })
    }
}

/// A source type, as the connector delivers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceType {
    /// XPT numeric variable (8 bytes, IBM System/360 hexadecimal float).
    XptNumeric,
    /// XPT character variable, blank-padded to its length.
    XptCharacter,
    /// One CSV field, as the dialect delivered it.
    CsvField,
    /// SQLite `NULL`.
    SqlNull,
    /// SQLite `INTEGER`.
    SqlInteger,
    /// SQLite `REAL`.
    SqlReal,
    /// SQLite `TEXT`, as bytes.
    SqlText,
    /// SQLite `BLOB`.
    SqlBlob,
    /// Parquet `INT64`.
    ParquetInt64,
    /// Parquet `INT32`.
    ParquetInt32,
    /// Parquet `BYTE_ARRAY`.
    ParquetByteArray,
    /// ODM `ItemData/@Value`.
    OdmItemValue,
    /// ODM `ItemData` with `IsNull="Yes"`.
    OdmItemIsNull,
    /// An ODM item with no `ItemData` at all.
    OdmItemAbsent,
    /// An Excel number: every number of the workbook, dates included
    /// (docs/02 §A.3.1 rule 4).
    ExcelNumber,
    /// The text of an Excel cell, as the reader decoded it.
    ExcelText,
    /// An Excel cell that holds no value at all.
    ExcelEmpty,
    /// An Excel boolean cell.
    ExcelBool,
    /// An Excel error cell (`#N/A`, `#VALUE!`, …).
    ExcelError,
    /// An Excel cell whose date, time or duration is stored as ISO-8601 text.
    ExcelIsoDateTime,
    /// An SQL `NULL` of an ODBC source.
    OdbcNull,
    /// An SQL integer that fits `i64`.
    OdbcInteger,
    /// An SQL integer outside `i64` (docs/02 §A.3.1 rule 3).
    OdbcBigInteger,
    /// An SQL approximate number.
    OdbcFloat,
    /// An SQL exact decimal, with the scale its column declares.
    OdbcDecimal,
    /// An SQL decimal that does not fit `i128` at its scale.
    OdbcBigDecimal,
    /// A narrow (byte) text column of an ODBC source.
    OdbcText,
    /// A wide (UTF-16) text column of an ODBC source, as UTF-8.
    OdbcWideText,
    /// An SQL binary column.
    OdbcBinary,
    /// An SQL `BIT`.
    OdbcBit,
    /// An SQL `DATE`, `TIME` or `TIMESTAMP`, as the driver's literal.
    OdbcDateTime,
}

impl SourceType {
    /// Stable identifier used in the vectors and in the manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            SourceType::XptNumeric => "xpt_numeric",
            SourceType::XptCharacter => "xpt_character",
            SourceType::CsvField => "csv_field",
            SourceType::SqlNull => "sql_null",
            SourceType::SqlInteger => "sql_integer",
            SourceType::SqlReal => "sql_real",
            SourceType::SqlText => "sql_text",
            SourceType::SqlBlob => "sql_blob",
            SourceType::ParquetInt64 => "parquet_int64",
            SourceType::ParquetInt32 => "parquet_int32",
            SourceType::ParquetByteArray => "parquet_byte_array",
            SourceType::OdmItemValue => "odm_item_value",
            SourceType::OdmItemIsNull => "odm_item_is_null",
            SourceType::OdmItemAbsent => "odm_item_absent",
            SourceType::ExcelNumber => "excel_number",
            SourceType::ExcelText => "excel_text",
            SourceType::ExcelEmpty => "excel_empty",
            SourceType::ExcelBool => "excel_bool",
            SourceType::ExcelError => "excel_error",
            SourceType::ExcelIsoDateTime => "excel_iso_date_time",
            SourceType::OdbcNull => "odbc_null",
            SourceType::OdbcInteger => "odbc_integer",
            SourceType::OdbcBigInteger => "odbc_big_integer",
            SourceType::OdbcFloat => "odbc_float",
            SourceType::OdbcDecimal => "odbc_decimal",
            SourceType::OdbcBigDecimal => "odbc_big_decimal",
            SourceType::OdbcText => "odbc_text",
            SourceType::OdbcWideText => "odbc_wide_text",
            SourceType::OdbcBinary => "odbc_binary",
            SourceType::OdbcBit => "odbc_bit",
            SourceType::OdbcDateTime => "odbc_date_time",
        }
    }

    /// Parses the identifier of a source type.
    pub fn parse(name: &str) -> Option<SourceType> {
        const ALL: [SourceType; 31] = [
            SourceType::XptNumeric,
            SourceType::XptCharacter,
            SourceType::CsvField,
            SourceType::SqlNull,
            SourceType::SqlInteger,
            SourceType::SqlReal,
            SourceType::SqlText,
            SourceType::SqlBlob,
            SourceType::ParquetInt64,
            SourceType::ParquetInt32,
            SourceType::ParquetByteArray,
            SourceType::OdmItemValue,
            SourceType::OdmItemIsNull,
            SourceType::OdmItemAbsent,
            SourceType::ExcelNumber,
            SourceType::ExcelText,
            SourceType::ExcelEmpty,
            SourceType::ExcelBool,
            SourceType::ExcelError,
            SourceType::ExcelIsoDateTime,
            SourceType::OdbcNull,
            SourceType::OdbcInteger,
            SourceType::OdbcBigInteger,
            SourceType::OdbcFloat,
            SourceType::OdbcDecimal,
            SourceType::OdbcBigDecimal,
            SourceType::OdbcText,
            SourceType::OdbcWideText,
            SourceType::OdbcBinary,
            SourceType::OdbcBit,
            SourceType::OdbcDateTime,
        ];
        ALL.into_iter().find(|source| source.as_str() == name)
    }
}

/// One entry of the table: a source type and the RAW type it becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MappingEntry {
    /// Connector the entry belongs to.
    pub connector: Connector,
    /// Source type.
    pub source: SourceType,
    /// RAW type produced (`RAW_TEXT`, `RAW_FLOAT`, …).
    pub raw_type: &'static str,
    /// When this entry applies, in the words of docs/02 §A.3.1.
    pub condition: &'static str,
}

/// The table. A connector may only deliver the source types listed for it.
pub const MAPPINGS: &[MappingEntry] = &[
    MappingEntry {
        connector: Connector::XptV5,
        source: SourceType::XptNumeric,
        raw_type: "RAW_FLOAT",
        condition: "the stored number, never a date (rule 4f)",
    },
    MappingEntry {
        connector: Connector::XptV5,
        source: SourceType::XptNumeric,
        raw_type: "RAW_NULL",
        condition: "the ordinary SAS missing value `.` (rule 4e)",
    },
    MappingEntry {
        connector: Connector::XptV5,
        source: SourceType::XptNumeric,
        raw_type: "RAW_TEXT",
        condition: "a special missing value `._` or `.A`-`.Z`, as its literal (rule 4e)",
    },
    MappingEntry {
        connector: Connector::XptV5,
        source: SourceType::XptCharacter,
        raw_type: "RAW_TEXT",
        condition: "decoded with the declared encoding, trailing blanks removed (rule 4e)",
    },
    MappingEntry {
        connector: Connector::XptV5,
        source: SourceType::XptCharacter,
        raw_type: "RAW_BYTES",
        condition: "the text does not decode with the declared encoding (rule 5)",
    },
    MappingEntry {
        connector: Connector::CsvRfc4180,
        source: SourceType::CsvField,
        raw_type: "RAW_TEXT",
        condition: "decoded with the declared encoding; an empty field is a text of length 0",
    },
    MappingEntry {
        connector: Connector::CsvRfc4180,
        source: SourceType::CsvField,
        raw_type: "RAW_BYTES",
        condition: "the text does not decode with the declared encoding (rule 5)",
    },
    MappingEntry {
        connector: Connector::Sqlite,
        source: SourceType::SqlNull,
        raw_type: "RAW_NULL",
        condition: "SQL NULL",
    },
    MappingEntry {
        connector: Connector::Sqlite,
        source: SourceType::SqlInteger,
        raw_type: "RAW_INT",
        condition: "an integer that fits i64",
    },
    MappingEntry {
        connector: Connector::Sqlite,
        source: SourceType::SqlReal,
        raw_type: "RAW_FLOAT",
        condition: "a source float, captured without loss (D13)",
    },
    MappingEntry {
        connector: Connector::Sqlite,
        source: SourceType::SqlText,
        raw_type: "RAW_TEXT",
        condition: "decoded with the declared encoding",
    },
    MappingEntry {
        connector: Connector::Sqlite,
        source: SourceType::SqlText,
        raw_type: "RAW_BYTES",
        condition: "the text does not decode with the declared encoding (rule 5)",
    },
    MappingEntry {
        connector: Connector::Sqlite,
        source: SourceType::SqlBlob,
        raw_type: "RAW_BYTES",
        condition: "binary as it is",
    },
    MappingEntry {
        connector: Connector::Parquet,
        source: SourceType::ParquetInt64,
        raw_type: "RAW_INT",
        condition: "INT64",
    },
    MappingEntry {
        connector: Connector::Parquet,
        source: SourceType::ParquetInt32,
        raw_type: "RAW_INT",
        condition: "INT32",
    },
    MappingEntry {
        connector: Connector::Parquet,
        source: SourceType::ParquetByteArray,
        raw_type: "RAW_BYTES",
        condition: "BYTE_ARRAY: the layout declares no logical type, so the bytes are kept",
    },
    MappingEntry {
        connector: Connector::Odm132,
        source: SourceType::OdmItemValue,
        raw_type: "RAW_TEXT",
        condition: "XML text as it is (docs/02 §B.11)",
    },
    MappingEntry {
        connector: Connector::Odm132,
        source: SourceType::OdmItemIsNull,
        raw_type: "RAW_NULL",
        condition: "IsNull=\"Yes\" (docs/02 §B.11)",
    },
    MappingEntry {
        connector: Connector::Odm132,
        source: SourceType::OdmItemAbsent,
        raw_type: "RAW_NULL",
        condition: "an absent ItemData (docs/02 §B.11)",
    },
    MappingEntry {
        connector: Connector::Excel,
        source: SourceType::ExcelNumber,
        raw_type: "RAW_FLOAT",
        condition: "every number of the workbook, dates included, as the binary64 Excel stores (rule 4)",
    },
    MappingEntry {
        connector: Connector::Excel,
        source: SourceType::ExcelText,
        raw_type: "RAW_TEXT",
        condition: "the text as the reader decoded it; the connector refuses a declaration that is not UTF-8, because rule 5 cannot apply to text that is already decoded",
    },
    MappingEntry {
        connector: Connector::Excel,
        source: SourceType::ExcelEmpty,
        raw_type: "RAW_NULL",
        condition: "a cell that holds no value at all",
    },
    MappingEntry {
        connector: Connector::Excel,
        source: SourceType::ExcelBool,
        raw_type: "RAW_BOOL",
        condition: "a boolean cell",
    },
    MappingEntry {
        connector: Connector::Excel,
        source: SourceType::ExcelError,
        raw_type: "RAW_ERROR",
        condition: "an error cell: it exists with its address and its literal (rule 6)",
    },
    MappingEntry {
        connector: Connector::Excel,
        source: SourceType::ExcelIsoDateTime,
        raw_type: "RAW_TEXT",
        condition: "a date, time or duration stored as ISO-8601 text, as the reader delivers it (rule 4b)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcNull,
        raw_type: "RAW_NULL",
        condition: "SQL NULL",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcInteger,
        raw_type: "RAW_INT",
        condition: "an integer that fits i64",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcBigInteger,
        raw_type: "RAW_DECIMAL",
        condition: "an integer outside i64, with scale 0 (rule 3)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcFloat,
        raw_type: "RAW_FLOAT",
        condition: "an approximate number, captured without loss (D13)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcDecimal,
        raw_type: "RAW_DECIMAL",
        condition: "an exact decimal with the scale its column declares",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcBigDecimal,
        raw_type: "RAW_BIGDEC",
        condition: "a decimal that does not fit i128 at its scale, in canonical ASCII (rule 3)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcText,
        raw_type: "RAW_TEXT",
        condition: "decoded with the declared encoding",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcText,
        raw_type: "RAW_BYTES",
        condition: "the text does not decode with the declared encoding (rule 5)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcWideText,
        raw_type: "RAW_TEXT",
        condition: "a wide column as UTF-8: the driver already decoded it, so the declared encoding does not apply (rule 4b)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcWideText,
        raw_type: "RAW_BYTES",
        condition: "UTF-16 code units that are not valid text (an unpaired surrogate), as little-endian bytes, with ENCODING_INVALID (rule 5)",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcBinary,
        raw_type: "RAW_BYTES",
        condition: "binary as it is",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcBit,
        raw_type: "RAW_BOOL",
        condition: "an SQL BIT",
    },
    MappingEntry {
        connector: Connector::Odbc,
        source: SourceType::OdbcDateTime,
        raw_type: "RAW_TEXT",
        condition: "a DATE, TIME or TIMESTAMP as the driver's literal; converting it is a plan operation (rule 4b, docs/04 §1.0.1)",
    },
];

/// `true` when the connector's table declares this source type.
pub fn declares(connector: Connector, source: SourceType) -> bool {
    MAPPINGS
        .iter()
        .any(|entry| entry.connector == connector && entry.source == source)
}

/// The RAW types a source type may become under a connector.
pub fn raw_types_of(connector: Connector, source: SourceType) -> Vec<&'static str> {
    MAPPINGS
        .iter()
        .filter(|entry| entry.connector == connector && entry.source == source)
        .map(|entry| entry.raw_type)
        .collect()
}

/// A value as the connector delivered it, before the mapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SourceValue<'a> {
    /// Raw bytes (a text, a field, a blob, an XPT variable).
    Bytes(&'a [u8]),
    /// An integer.
    I64(i64),
    /// A source float.
    F64(f64),
    /// The ordinary SAS missing value `.`.
    Missing,
    /// A special SAS missing value: the byte of its letter (`_`, `A`…`Z`).
    SpecialMissing(u8),
    /// An SQL `NULL` or an ODM null.
    Null,
    /// A boolean of the source.
    Bool(bool),
    /// An exact decimal with the scale the source declares.
    Decimal {
        /// Scale as declared by the source, 0-38.
        scale: u8,
        /// Unscaled value.
        value: i128,
    },
    /// A decimal that does not fit `i128` at its scale, in canonical ASCII.
    BigDecimal(&'a str),
    /// UTF-16 code units that are not valid text (an unpaired surrogate), as
    /// little-endian bytes.
    InvalidWide(&'a [u8]),
    /// An error cell of the source: its code and whatever could be read.
    Error {
        /// One of `crucible_core::canonical::RawErrorCode`.
        code: u16,
        /// The literal of the cell, as bytes.
        bytes: &'a [u8],
    },
}

/// The result of the mapping.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    /// The RAW cell.
    pub value: RawValue,
    /// The reason code to record for this cell, when the mapping found one.
    pub finding: Option<ReasonCode>,
}

/// Applies the table: one source value becomes one RAW cell.
///
/// `Err` means the connector does not declare this source type, or the bytes
/// are not what the source type promises (an XPT numeric that is not 8 bytes
/// long). A text that does not decode is **not** an error: it is `RAW_BYTES`
/// with `ENCODING_INVALID` (docs/02 §A.3.1 rule 5).
pub fn decode(
    connector: Connector,
    source: SourceType,
    value: SourceValue<'_>,
    encoding: Encoding,
) -> Result<Decoded> {
    if !declares(connector, source) {
        return Err(
            CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                "source mapping: {} does not declare {}",
                connector.as_str(),
                source.as_str()
            )),
        );
    }
    let (value, finding) = match (connector, source, value) {
        (_, SourceType::XptNumeric, SourceValue::Bytes(bytes)) => {
            let array: [u8; 8] = bytes.try_into().map_err(|_| {
                CrucibleError::new(ErrorCode::SchemaViolation)
                    .with_address("source mapping: an XPT numeric is 8 bytes")
            })?;
            numeric_cell(array)
        }
        (_, SourceType::XptNumeric, SourceValue::Missing) => (RawValue::Null, None),
        (_, SourceType::XptNumeric, SourceValue::SpecialMissing(letter)) => {
            (special_missing(letter)?, None)
        }
        (_, SourceType::XptCharacter, SourceValue::Bytes(bytes)) => {
            text_cell(trim_trailing_blanks(bytes), encoding)
        }
        (
            _,
            SourceType::CsvField
            | SourceType::SqlText
            | SourceType::OdmItemValue
            | SourceType::ExcelText
            | SourceType::ExcelIsoDateTime
            | SourceType::OdbcText
            | SourceType::OdbcDateTime,
            SourceValue::Bytes(bytes),
        ) => text_cell(bytes, encoding),
        (_, SourceType::OdbcWideText, SourceValue::Bytes(bytes)) => {
            // The driver delivered UTF-16 and the adapter converted it: the
            // bytes are UTF-8 whatever the declaration says (rule 4b).
            text_cell(bytes, Encoding::Utf8)
        }
        (_, SourceType::OdbcWideText, SourceValue::InvalidWide(bytes)) => (
            RawValue::Bytes(bytes.to_vec()),
            Some(ReasonCode::EncodingInvalid),
        ),
        (
            _,
            SourceType::SqlNull
            | SourceType::OdmItemIsNull
            | SourceType::OdmItemAbsent
            | SourceType::ExcelEmpty
            | SourceType::OdbcNull,
            SourceValue::Null,
        ) => (RawValue::Null, None),
        (_, SourceType::ExcelBool | SourceType::OdbcBit, SourceValue::Bool(v)) => {
            (RawValue::Bool(v), None)
        }
        (_, SourceType::ExcelError, SourceValue::Error { code, bytes }) => (
            RawValue::Error {
                code,
                bytes: bytes.to_vec(),
            },
            None,
        ),
        (
            _,
            SourceType::OdbcBigInteger | SourceType::OdbcDecimal,
            SourceValue::Decimal { scale, value },
        ) => (RawValue::Decimal { scale, value }, None),
        (_, SourceType::OdbcBigDecimal, SourceValue::BigDecimal(text)) => {
            (RawValue::BigDec(text.to_string()), None)
        }
        (
            _,
            SourceType::SqlInteger
            | SourceType::ParquetInt64
            | SourceType::ParquetInt32
            | SourceType::OdbcInteger,
            SourceValue::I64(v),
        ) => (RawValue::Int(v), None),
        (
            _,
            SourceType::SqlReal | SourceType::ExcelNumber | SourceType::OdbcFloat,
            SourceValue::F64(v),
        ) => (RawValue::Float(v), None),
        (
            _,
            SourceType::SqlBlob | SourceType::ParquetByteArray | SourceType::OdbcBinary,
            SourceValue::Bytes(bytes),
        ) => (RawValue::Bytes(bytes.to_vec()), None),
        _ => {
            return Err(
                CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                    "source mapping: {} cannot deliver {} in this shape",
                    connector.as_str(),
                    source.as_str()
                )),
            )
        }
    };
    Ok(Decoded { value, finding })
}

/// A text cell: decoded with the declared encoding, or `RAW_BYTES` with
/// `ENCODING_INVALID` (docs/02 §A.3.1 rule 5).
fn text_cell(bytes: &[u8], encoding: Encoding) -> (RawValue, Option<ReasonCode>) {
    match encoding.decode(bytes) {
        Ok(text) => (RawValue::Text(text), None),
        Err(_) => (
            RawValue::Bytes(bytes.to_vec()),
            Some(ReasonCode::EncodingInvalid),
        ),
    }
}

/// SAS character values are blank-padded to the variable length; the padding
/// is storage, not value (docs/02 §A.3.1 rule 4e: a blank value is a text of
/// length 0).
fn trim_trailing_blanks(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .rposition(|byte| *byte != b' ')
        .map(|index| index + 1)
        .unwrap_or(0);
    &bytes[..end]
}

/// The literal of a special missing value (`.A`…`.Z`, `._`).
fn special_missing(letter: u8) -> Result<RawValue> {
    let is_letter = letter == b'_' || letter.is_ascii_uppercase();
    if !is_letter {
        return Err(CrucibleError::new(ErrorCode::SchemaViolation)
            .with_address("source mapping: not a special missing value"));
    }
    let mut text = String::with_capacity(2);
    text.push('.');
    text.push(letter as char);
    Ok(RawValue::Text(text))
}

/// An XPT numeric cell: the ordinary missing value, a special missing value,
/// or the stored number as `RAW_FLOAT` (docs/02 §A.3.1 rules 4e and 4f).
fn numeric_cell(bytes: [u8; 8]) -> (RawValue, Option<ReasonCode>) {
    if bytes[1..] == [0u8; 7] {
        match bytes[0] {
            // The ordinary missing value `.`.
            b'.' => return (RawValue::Null, None),
            b'_' | b'A'..=b'Z' => {
                if let Ok(value) = special_missing(bytes[0]) {
                    return (value, None);
                }
            }
            _ => {}
        }
    }
    (RawValue::Float(ibm_to_f64(bytes)), None)
}

/// IBM System/360 hexadecimal floating point → IEEE-754 binary64.
///
/// `value = sign · mantissa · 16^(exponent − 64)`, with a 56-bit mantissa.
/// The mantissa is converted to `f64` with the IEEE round-to-nearest rule and
/// scaled by an exact power of two, so the result is the correctly rounded
/// binary64 of the stored value and is identical on every platform.
///
/// A mantissa wider than 53 bits is rounded: that is the only lossy step, it
/// is the one the format forces, and it is recorded in
/// IMPLEMENTATION_NOTES.md D-21.
pub fn ibm_to_f64(bytes: [u8; 8]) -> f64 {
    if bytes == [0u8; 8] {
        return 0.0;
    }
    let negative = bytes[0] & 0x80 != 0;
    let exponent = i32::from(bytes[0] & 0x7F) - 64;
    let mantissa = u64::from_be_bytes([
        0, bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    let magnitude = (mantissa as f64) * 2f64.powi(4 * exponent - 56);
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

/// The `raw_kind` of a decoded cell, for the cell index (docs/02 §A.5).
pub fn kind_of(value: &RawValue) -> RawKind {
    raw_kind(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_declares_every_connector() {
        for connector in Connector::ALL {
            assert!(
                MAPPINGS.iter().any(|entry| entry.connector == connector),
                "{} has no entry",
                connector.as_str()
            );
        }
    }

    #[test]
    fn a_connector_may_not_deliver_a_type_it_does_not_declare() {
        assert!(!declares(Connector::XptV5, SourceType::SqlInteger));
        let err = decode(
            Connector::XptV5,
            SourceType::SqlInteger,
            SourceValue::I64(1),
            Encoding::Utf8,
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn an_xpt_numeric_of_the_wrong_length_is_refused() {
        let err = decode(
            Connector::XptV5,
            SourceType::XptNumeric,
            SourceValue::Bytes(&[0x41, 0x10]),
            Encoding::Utf8,
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::SchemaViolation);
    }

    #[test]
    fn ibm_floats_convert_to_the_expected_binary64() {
        // 1.0: exponent 65 (0x41), mantissa 0x10000000000000.
        assert_eq!(ibm_to_f64([0x41, 0x10, 0, 0, 0, 0, 0, 0]), 1.0);
        // -1.0.
        assert_eq!(ibm_to_f64([0xC1, 0x10, 0, 0, 0, 0, 0, 0]), -1.0);
        // 0.5: exponent 64, mantissa 0x80000000000000.
        assert_eq!(ibm_to_f64([0x40, 0x80, 0, 0, 0, 0, 0, 0]), 0.5);
        // Zero is all zero bytes.
        assert_eq!(ibm_to_f64([0; 8]), 0.0);
        // 2.0: exponent 65, mantissa 0x20000000000000.
        assert_eq!(ibm_to_f64([0x41, 0x20, 0, 0, 0, 0, 0, 0]), 2.0);
        // A SAS datetime: 2024-10-03T16:47:00Z is 20448.699305555555… days
        // after 1960-01-01, here written as the seconds 1767228420 exactly
        // representable in the format.
        let seconds = 1_767_228_420f64;
        let bits = seconds.to_bits();
        // Rebuild the IBM form of an exact integer of 31 bits: exponent 64+8,
        // mantissa = seconds << 24.
        let mantissa = (seconds as u64) << 24;
        let ibm = [
            0x40 + 8,
            ((mantissa >> 48) & 0xFF) as u8,
            ((mantissa >> 40) & 0xFF) as u8,
            ((mantissa >> 32) & 0xFF) as u8,
            ((mantissa >> 24) & 0xFF) as u8,
            ((mantissa >> 16) & 0xFF) as u8,
            ((mantissa >> 8) & 0xFF) as u8,
            (mantissa & 0xFF) as u8,
        ];
        assert_eq!(ibm_to_f64(ibm).to_bits(), bits);
    }

    #[test]
    fn missing_values_follow_rule_4e() {
        let dot = decode(
            Connector::XptV5,
            SourceType::XptNumeric,
            SourceValue::Bytes(&[b'.', 0, 0, 0, 0, 0, 0, 0]),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(dot.value, RawValue::Null);

        let special = decode(
            Connector::XptV5,
            SourceType::XptNumeric,
            SourceValue::Bytes(&[b'A', 0, 0, 0, 0, 0, 0, 0]),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(special.value, RawValue::Text(".A".to_string()));

        let underscore = decode(
            Connector::XptV5,
            SourceType::XptNumeric,
            SourceValue::Bytes(&[b'_', 0, 0, 0, 0, 0, 0, 0]),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(underscore.value, RawValue::Text("._".to_string()));
    }

    #[test]
    fn a_text_that_does_not_decode_is_bytes_with_encoding_invalid() {
        let decoded = decode(
            Connector::XptV5,
            SourceType::XptCharacter,
            SourceValue::Bytes(b"Parac\xE9tamol"),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(decoded.value, RawValue::Bytes(b"Parac\xE9tamol".to_vec()));
        assert_eq!(decoded.finding, Some(ReasonCode::EncodingInvalid));

        let decoded = decode(
            Connector::XptV5,
            SourceType::XptCharacter,
            SourceValue::Bytes(b"Parac\xE9tamol"),
            Encoding::Windows1252,
        )
        .unwrap();
        assert_eq!(
            decoded.value,
            RawValue::Text("Parac\u{e9}tamol".to_string())
        );
        assert_eq!(decoded.finding, None);
    }

    #[test]
    fn trailing_blanks_are_storage_not_value() {
        let decoded = decode(
            Connector::XptV5,
            SourceType::XptCharacter,
            SourceValue::Bytes(b"AB   "),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(decoded.value, RawValue::Text("AB".to_string()));

        let blank = decode(
            Connector::XptV5,
            SourceType::XptCharacter,
            SourceValue::Bytes(b"    "),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(blank.value, RawValue::Text(String::new()));
        assert_eq!(kind_of(&blank.value), RawKind::Empty);
    }

    #[test]
    fn an_empty_csv_field_is_a_text_of_length_zero() {
        let decoded = decode(
            Connector::CsvRfc4180,
            SourceType::CsvField,
            SourceValue::Bytes(b""),
            Encoding::Utf8,
        )
        .unwrap();
        assert_eq!(decoded.value, RawValue::Text(String::new()));
        assert_eq!(kind_of(&decoded.value), RawKind::Empty);
    }

    #[test]
    fn sqlite_and_parquet_keep_their_types() {
        assert_eq!(
            decode(
                Connector::Sqlite,
                SourceType::SqlInteger,
                SourceValue::I64(-7),
                Encoding::Utf8
            )
            .unwrap()
            .value,
            RawValue::Int(-7)
        );
        assert_eq!(
            decode(
                Connector::Sqlite,
                SourceType::SqlReal,
                SourceValue::F64(1.5),
                Encoding::Utf8
            )
            .unwrap()
            .value,
            RawValue::Float(1.5)
        );
        assert_eq!(
            decode(
                Connector::Parquet,
                SourceType::ParquetByteArray,
                SourceValue::Bytes(&[0, 1, 2]),
                Encoding::Utf8
            )
            .unwrap()
            .value,
            RawValue::Bytes(vec![0, 1, 2])
        );
        assert_eq!(
            decode(
                Connector::Sqlite,
                SourceType::SqlNull,
                SourceValue::Null,
                Encoding::Utf8
            )
            .unwrap()
            .value,
            RawValue::Null
        );
    }

    #[test]
    fn the_table_is_the_same_for_every_connector_version() {
        // Rule 4c: the version is part of the table; this test pins version 1
        // and the number of entries of **each** connector, so that changing
        // the table of a connector forces a version bump of that connector.
        for connector in Connector::ALL {
            assert_eq!(connector.version(), 1, "{}", connector.as_str());
        }
        let expected: [(Connector, usize); 7] = [
            (Connector::XptV5, 5),
            (Connector::CsvRfc4180, 2),
            (Connector::Sqlite, 6),
            (Connector::Parquet, 3),
            (Connector::Odm132, 3),
            (Connector::Excel, 6),
            (Connector::Odbc, 13),
        ];
        for (connector, entries) in expected {
            let count = MAPPINGS
                .iter()
                .filter(|entry| entry.connector == connector)
                .count();
            assert_eq!(count, entries, "{}", connector.as_str());
        }
        assert_eq!(MAPPINGS.len(), 38);
    }
}
