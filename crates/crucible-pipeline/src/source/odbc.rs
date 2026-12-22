//! SQL over ODBC source adapter (docs/04 §1.0.1, docs/15 Phase 6).
//!
//! One source object per declared statement. **Nothing is guessed**: the
//! connection string, the statement, the dialect and the isolation are
//! declarations, and the connector refuses what it cannot read faithfully.
//!
//! **What is captured** (docs/02 §A.3.1):
//!
//! * an integer that fits `i64` as `RAW_INT`; an integer outside `i64` as
//!   `RAW_DECIMAL` with scale 0 (rule 3);
//! * an approximate number as `RAW_FLOAT` (D13);
//! * an exact decimal as `RAW_DECIMAL` with **the scale its column declares**,
//!   parsed exactly from the text the driver delivers; a decimal that does not
//!   fit `i128` at its scale, or whose column declares a scale outside 0-38,
//!   as `RAW_BIGDEC` in canonical ASCII (rule 3);
//! * a narrow text column with the **declared encoding** (rule 5), a wide
//!   (UTF-16) column as UTF-8 (rule 4b), a binary column as `RAW_BYTES`, an
//!   SQL `BIT` as `RAW_BOOL`;
//! * a `DATE`, `TIME` or `TIMESTAMP` as the **literal the driver delivers**
//!   (rule 4b): converting it is a plan operation, exactly like an Excel or
//!   SAS serial (docs/04 §1.0.1);
//! * an SQL `NULL` as `RAW_NULL`.
//!
//! **One read transaction.** Autocommit is off for the whole extraction and
//! the declared isolation is set with the statement of the declared dialect,
//! or the connector records that the dialect has none (Oracle, whose reads are
//! snapshot-consistent by default). A driver that cannot open a transaction —
//! the text driver of the end-to-end test, for one — does not stop the read:
//! the connector issues no isolation statement and reports
//! `single_transaction = false`, the risk docs/04 §1.0.1 asks to record in the
//! extract manifest. Every driver failure crosses the boundary as a typed
//! error whose message is hashed and discarded (docs/14 §5.1).
//!
//! **Why the rows arrive through a sink and not a `RowStream`.** An ODBC
//! connection borrows its environment, so a stream that owned both would need
//! a self-referential struct; the session therefore lives in one function
//! scope and pushes every row to the sink as it is fetched.

use crucible_core::canonical::RawValue;
use crucible_core::config::{SourceDecl, SqlIsolation};
use crucible_core::encoding::Encoding;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::source::{CellFinding, SourceColumn, SourceRow};
use crucible_core::taxonomy::ReasonCode;
use odbc_api::buffers::{BufferDesc, ColumnarDynBuffer};
use odbc_api::{Bit, ConnectionOptions, Cursor, DataType, Environment, ResultSetMetadata};

use super::mapping::{decode, Connector, SourceType, SourceValue};

/// Rows fetched per round trip.
const BATCH_ROWS: usize = 1024;

/// Bytes of a text column when the driver declares no octet length.
const DEFAULT_TEXT_BYTES: usize = 4096;

/// Upper bound of a buffer of one cell; a longer value is refused by the
/// truncation check instead of being cut.
const MAX_TEXT_BYTES: usize = 1 << 20;

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("odbc: {what}"))
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("odbc: {what}"))
}

fn boundary<E: std::fmt::Display>(err: E, what: &str) -> CrucibleError {
    CrucibleError::external(err).with_address(format!("odbc: {what}"))
}

/// The dialect of the server behind the driver.
///
/// It only decides which statement sets the declared isolation; the type
/// mapping is the ODBC one, common to every dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdbcDialect {
    /// Microsoft SQL Server.
    SqlServer,
    /// Oracle.
    Oracle,
    /// PostgreSQL.
    PostgreSql,
    /// MySQL / MariaDB.
    MySql,
}

impl OdbcDialect {
    /// Every dialect, in canonical order.
    pub const ALL: [OdbcDialect; 4] = [
        OdbcDialect::SqlServer,
        OdbcDialect::Oracle,
        OdbcDialect::PostgreSql,
        OdbcDialect::MySql,
    ];

    /// Stable identifier, as recorded in the extract manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            OdbcDialect::SqlServer => "sqlserver",
            OdbcDialect::Oracle => "oracle",
            OdbcDialect::PostgreSql => "postgresql",
            OdbcDialect::MySql => "mysql",
        }
    }

    /// Parses a declared dialect.
    pub fn parse(text: &str) -> Result<OdbcDialect> {
        OdbcDialect::ALL
            .into_iter()
            .find(|dialect| dialect.as_str() == text)
            .ok_or_else(|| invalid("the dialect is sqlserver, oracle, postgresql or mysql"))
    }

    /// The statement that sets the declared isolation inside the read
    /// transaction, or `None` when the dialect has none to set.
    ///
    /// PostgreSQL and MySQL have no `SNAPSHOT` level: their `REPEATABLE READ`
    /// **is** snapshot isolation, so the declared `SNAPSHOT` maps to it.
    /// Oracle reads are snapshot-consistent without any statement.
    pub const fn isolation_statement(self, isolation: SqlIsolation) -> Option<&'static str> {
        match (self, isolation) {
            (OdbcDialect::SqlServer, SqlIsolation::Snapshot) => {
                Some("SET TRANSACTION ISOLATION LEVEL SNAPSHOT")
            }
            (OdbcDialect::SqlServer, SqlIsolation::RepeatableRead)
            | (OdbcDialect::PostgreSql, SqlIsolation::Snapshot)
            | (OdbcDialect::PostgreSql, SqlIsolation::RepeatableRead)
            | (OdbcDialect::MySql, SqlIsolation::Snapshot)
            | (OdbcDialect::MySql, SqlIsolation::RepeatableRead) => {
                Some("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            }
            (OdbcDialect::Oracle, _) => None,
        }
    }
}

/// The declaration of an ODBC source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbcDecl {
    /// Name of the source object, for the manifest.
    pub object_name: String,
    /// The connection string, as declared by the operator.
    pub connection_string: String,
    /// The `SELECT` that reads the object, as declared by the operator.
    pub statement: String,
    /// The dialect of the server.
    pub dialect: OdbcDialect,
}

impl OdbcDecl {
    /// The declaration of an ODBC source (docs/04 §1.0.1).
    ///
    /// The isolation is the one of the declaration; a SQL source must declare
    /// it (docs/04 §1.0.1), so a declaration without it is refused here.
    pub fn from_declared(declaration: &SourceDecl) -> Result<(OdbcDecl, SqlIsolation)> {
        let odbc = declaration
            .odbc
            .as_ref()
            .ok_or_else(|| invalid("the declaration has no source.odbc"))?;
        let isolation = declaration
            .isolation
            .ok_or_else(|| invalid("a SQL source declares its isolation"))?;
        Ok((
            OdbcDecl {
                object_name: odbc.object_name.clone(),
                connection_string: odbc.connection_string.clone(),
                statement: odbc.statement.clone(),
                dialect: OdbcDialect::parse(&odbc.dialect)?,
            },
            isolation,
        ))
    }
}

/// One column of the result set, and how it is read.
#[derive(Debug, Clone)]
pub struct OdbcColumn {
    /// Name as the driver declares it.
    pub name: String,
    /// The buffer the connector binds.
    pub buffer: BufferDesc,
    /// How a cell of the column is read.
    pub kind: ColumnKind,
}

/// How a cell of a column is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnKind {
    /// A 64-bit integer.
    Int,
    /// A 64-bit float.
    Float64,
    /// A 32-bit float.
    Float32,
    /// An SQL `BIT`.
    Bit,
    /// Narrow text: the bytes are decoded with the declared encoding.
    Text,
    /// Wide text: UTF-16 code units.
    WideText,
    /// Binary.
    Binary,
    /// An exact decimal, read as text and parsed at the declared scale.
    Decimal {
        /// Scale the column declares; negative or above 38 goes to
        /// `RAW_BIGDEC`.
        scale: i16,
    },
    /// A `DATE`, `TIME` or `TIMESTAMP`, read as the literal of the driver.
    DateTimeText,
}

/// The description of one object of an ODBC source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbcObject {
    /// Name of the object.
    pub name: String,
    /// Columns in `col_ordinal` order.
    pub columns: Vec<SourceColumn>,
    /// The statement that set the isolation, when one was issued.
    pub isolation_statement: Option<String>,
    /// `true` when the whole read happens inside one transaction.
    pub single_transaction: bool,
    /// The driver the connection string names, with its version.
    pub driver: Option<String>,
}

/// What one streaming read delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbcSummary {
    /// Rows delivered to the sink.
    pub rows: u64,
    /// Findings recorded while reading.
    pub findings: Vec<CellFinding>,
    /// The statement that set the isolation, when one was issued.
    pub isolation_statement: Option<String>,
    /// `true` when the whole read happened inside one transaction; `false` is
    /// the risk docs/04 §1.0.1 asks to record in the extract manifest.
    pub single_transaction: bool,
    /// The driver the connection string names, with its version.
    pub driver: Option<String>,
}

/// One open session: the connection and what was set on it.
struct Session<'c, 'env> {
    connection: &'c odbc_api::Connection<'env>,
    single_transaction: bool,
    isolation_statement: Option<&'static str>,
    driver: Option<String>,
}

/// The driver the connection string names, with its version.
///
/// A driver applies the **locale of the machine** when it converts a value
/// (the end-to-end test shows a text driver reading `12.34` as `1234` where
/// the decimal separator is a comma), so an extract is only reproducible with
/// the same driver: the manifest records it.
fn driver_of(environment: &Environment, connection_string: &str) -> Option<String> {
    let drivers = environment.drivers().ok()?;
    let named = drivers
        .iter()
        .find(|driver| connection_string.contains(driver.description.as_str()))?;
    let version = named
        .attributes
        .get("Version")
        .cloned()
        .unwrap_or_else(|| "unknown version".to_string());
    Some(format!("{} ({version})", named.description))
}

/// Plans one column: the buffer it is bound with and how it is read.
///
/// Every buffer is **nullable**, even for a column the driver declares
/// `NOT NULL`: a driver that delivers a null must not crash the reader.
pub fn plan_column(
    name: &str,
    data_type: DataType,
    octet_length: Option<usize>,
) -> Result<OdbcColumn> {
    let text_bytes = |declared: Option<usize>| -> usize {
        declared
            .filter(|bytes| *bytes > 0)
            .unwrap_or(DEFAULT_TEXT_BYTES)
            .min(MAX_TEXT_BYTES)
    };
    let (buffer, kind) = match data_type {
        DataType::Integer | DataType::SmallInt | DataType::TinyInt | DataType::BigInt => {
            (BufferDesc::I64 { nullable: true }, ColumnKind::Int)
        }
        DataType::Float { precision } if precision <= 24 => {
            (BufferDesc::F32 { nullable: true }, ColumnKind::Float32)
        }
        DataType::Float { .. } | DataType::Double => {
            (BufferDesc::F64 { nullable: true }, ColumnKind::Float64)
        }
        DataType::Real => (BufferDesc::F32 { nullable: true }, ColumnKind::Float32),
        DataType::Bit => (BufferDesc::Bit { nullable: true }, ColumnKind::Bit),
        DataType::Numeric { scale, .. } | DataType::Decimal { scale, .. } => (
            BufferDesc::Text {
                max_str_len: text_bytes(octet_length).max(64),
            },
            ColumnKind::Decimal { scale },
        ),
        DataType::Char { length }
        | DataType::Varchar { length }
        | DataType::LongVarchar { length } => (
            BufferDesc::Text {
                max_str_len: text_bytes(octet_length.or_else(|| length.map(usize::from))),
            },
            ColumnKind::Text,
        ),
        DataType::WChar { length }
        | DataType::WVarchar { length }
        | DataType::WLongVarchar { length } => (
            BufferDesc::WText {
                // The length of a wide buffer counts 2-byte characters.
                max_str_len: (text_bytes(octet_length.or_else(|| length.map(usize::from))) / 2)
                    .max(1),
            },
            ColumnKind::WideText,
        ),
        DataType::Binary { length }
        | DataType::Varbinary { length }
        | DataType::LongVarbinary { length } => (
            BufferDesc::Binary {
                max_bytes: text_bytes(octet_length.or_else(|| length.map(usize::from))),
            },
            ColumnKind::Binary,
        ),
        DataType::Date | DataType::Time { .. } | DataType::Timestamp { .. } => (
            BufferDesc::Text {
                max_str_len: text_bytes(octet_length).max(64),
            },
            ColumnKind::DateTimeText,
        ),
        // Rule 4b: any other type the driver can deliver as text.
        DataType::Other { .. } => (
            BufferDesc::Text {
                max_str_len: text_bytes(octet_length),
            },
            ColumnKind::Text,
        ),
        DataType::Unknown => {
            return Err(refused(&format!(
                "the driver declares no type for the column {name}"
            )))
        }
    };
    Ok(OdbcColumn {
        name: name.to_string(),
        buffer,
        kind,
    })
}

/// An exact decimal read from the text the driver delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExactDecimal {
    /// The unscaled value at the declared scale fits `i128`.
    Fits(i128),
    /// It does not fit, or the column declares a scale outside 0-38; the
    /// canonical ASCII of the value.
    TooLarge(String),
}

/// Parses the text of an exact decimal at the declared scale.
///
/// Nothing is truncated: a fraction with more digits than the scale is
/// accepted only when the extra digits are zeros; anything else is refused.
pub fn exact_decimal(text: &[u8], scale: i16) -> Result<ExactDecimal> {
    let mut digits: Vec<u8> = Vec::new();
    let mut fraction: Vec<u8> = Vec::new();
    let mut negative = false;
    let mut seen_radix = false;
    let mut seen_digit = false;
    for (index, byte) in text.iter().enumerate() {
        match byte {
            b'+' | b'-' if index == 0 => negative = *byte == b'-',
            b'0'..=b'9' => {
                seen_digit = true;
                if seen_radix {
                    fraction.push(*byte);
                } else {
                    digits.push(*byte);
                }
            }
            b'.' | b',' if !seen_radix => seen_radix = true,
            _ => {
                return Err(refused(
                    "the driver delivered a decimal that is not a decimal",
                ))
            }
        }
    }
    if !seen_digit {
        return Err(refused("the driver delivered an empty decimal"));
    }
    let canonical = canonical_decimal(negative, &digits, &fraction);
    if !(0..=38).contains(&scale) {
        // A negative or oversized scale has no `RAW_DECIMAL`: the value is
        // kept as canonical ASCII (docs/02 §A.3.1 rule 3).
        return Ok(ExactDecimal::TooLarge(canonical));
    }
    let scale = usize::try_from(scale).unwrap_or(0);
    if fraction.len() > scale && fraction[scale..].iter().any(|digit| *digit != b'0') {
        return Err(refused(
            "the driver delivered more decimal digits than the column declares",
        ));
    }
    let mut value: i128 = 0;
    let mut overflow = false;
    for digit in digits.iter().chain(fraction.iter().take(scale)) {
        value = match value
            .checked_mul(10)
            .and_then(|value| value.checked_add(i128::from(digit - b'0')))
        {
            Some(value) => value,
            None => {
                overflow = true;
                break;
            }
        };
    }
    if overflow {
        return Ok(ExactDecimal::TooLarge(canonical));
    }
    for _ in fraction.len()..scale {
        value = match value.checked_mul(10) {
            Some(value) => value,
            None => return Ok(ExactDecimal::TooLarge(canonical)),
        };
    }
    Ok(ExactDecimal::Fits(if negative { -value } else { value }))
}

/// The canonical ASCII of a decimal: `-?digits(.digits)?` without leading
/// zeros.
fn canonical_decimal(negative: bool, digits: &[u8], fraction: &[u8]) -> String {
    let mut integer: Vec<u8> = digits.to_vec();
    while integer.len() > 1 && integer[0] == b'0' {
        integer.remove(0);
    }
    if integer.is_empty() {
        integer.push(b'0');
    }
    let mut text = String::new();
    if negative {
        text.push('-');
    }
    text.push_str(std::str::from_utf8(&integer).unwrap_or("0"));
    if !fraction.is_empty() {
        text.push('.');
        text.push_str(std::str::from_utf8(fraction).unwrap_or("0"));
    }
    text
}

/// Opens the session declared by `decl` inside one read transaction and runs
/// `body` with it.
fn with_session<T>(
    decl: &OdbcDecl,
    isolation: SqlIsolation,
    body: impl FnOnce(&Session<'_, '_>) -> Result<T>,
) -> Result<T> {
    let environment = Environment::new().map_err(|err| boundary(err, "the environment"))?;
    let connection = environment
        .connect_with_connection_string(&decl.connection_string, ConnectionOptions::default())
        .map_err(|err| boundary(err, "the connection"))?;
    // A driver that cannot open a transaction is not a failure: the read goes
    // on and the risk is reported (docs/04 §1.0.1).
    let single_transaction = connection.set_autocommit(false).is_ok();
    let isolation_statement = if single_transaction {
        decl.dialect.isolation_statement(isolation)
    } else {
        None
    };
    if let Some(statement) = isolation_statement {
        connection
            .execute(statement, (), None)
            .map_err(|err| boundary(err, "the isolation statement"))?;
    }
    let session = Session {
        connection: &connection,
        single_transaction,
        isolation_statement,
        driver: driver_of(&environment, &decl.connection_string),
    };
    let out = body(&session)?;
    if single_transaction {
        // The transaction is read-only: rolling it back releases the snapshot.
        connection
            .rollback()
            .map_err(|err| boundary(err, "the end of the read transaction"))?;
    }
    Ok(out)
}

/// The columns of a result set, as the driver declares them.
fn columns_of(
    cursor: &mut impl ResultSetMetadata,
) -> Result<Vec<(String, DataType, Option<usize>)>> {
    let count = cursor
        .num_result_cols()
        .map_err(|err| boundary(err, "the columns of the statement"))?;
    if count <= 0 {
        return Err(refused("the declared statement has no column"));
    }
    let mut columns = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for ordinal in 1..=count {
        let number = u16::try_from(ordinal).unwrap_or(u16::MAX);
        let name = cursor
            .col_name(number)
            .map_err(|err| boundary(err, "the name of a column"))?;
        let data_type = cursor
            .col_data_type(number)
            .map_err(|err| boundary(err, "the type of a column"))?;
        let octet_length = cursor
            .col_octet_length(number)
            .ok()
            .flatten()
            .map(usize::from);
        columns.push((name, data_type, octet_length));
    }
    Ok(columns)
}

/// Describes the object without reading a row.
///
/// The statement is executed and no row is fetched: a driver that cannot
/// describe a prepared statement still describes its cursor.
pub fn describe(decl: &OdbcDecl, isolation: SqlIsolation) -> Result<OdbcObject> {
    with_session(decl, isolation, |session| {
        let mut cursor = session
            .connection
            .execute(&decl.statement, (), None)
            .map_err(|err| boundary(err, "the statement"))?
            .ok_or_else(|| refused("the declared statement returns no result set"))?;
        let columns = columns_of(&mut cursor)?
            .into_iter()
            .enumerate()
            .map(|(ordinal, (name, _, _))| SourceColumn {
                ordinal: u16::try_from(ordinal).unwrap_or(u16::MAX),
                name,
            })
            .collect();
        Ok(OdbcObject {
            name: decl.object_name.clone(),
            columns,
            isolation_statement: session.isolation_statement.map(str::to_string),
            single_transaction: session.single_transaction,
            driver: session.driver.clone(),
        })
    })
}

/// Streams every row of the object to `sink`, in delivery order.
pub fn stream(
    decl: &OdbcDecl,
    isolation: SqlIsolation,
    encoding: Encoding,
    sink: &mut dyn FnMut(SourceRow, &mut Vec<CellFinding>) -> Result<()>,
) -> Result<OdbcSummary> {
    with_session(decl, isolation, |session| {
        let connection = session.connection;
        let mut cursor = connection
            .execute(&decl.statement, (), None)
            .map_err(|err| boundary(err, "the statement"))?
            .ok_or_else(|| refused("the declared statement returns no result set"))?;
        let mut plans: Vec<OdbcColumn> = Vec::new();
        for (name, data_type, octet_length) in columns_of(&mut cursor)? {
            plans.push(plan_column(&name, data_type, octet_length)?);
        }
        let buffer =
            ColumnarDynBuffer::from_descs(BATCH_ROWS, plans.iter().map(|plan| plan.buffer));
        let mut block = cursor
            .bind_buffer(buffer)
            .map_err(|err| boundary(err, "the buffers of the statement"))?;
        let mut findings: Vec<CellFinding> = Vec::new();
        let mut read_seq: u64 = 0;
        while let Some(buffer) = block
            .fetch_with_truncation_check(true)
            .map_err(|err| boundary(err, "a batch of rows"))?
        {
            for row in 0..buffer.num_rows() {
                let mut cells: Vec<RawValue> = Vec::with_capacity(plans.len());
                for (ordinal, plan) in plans.iter().enumerate() {
                    let decoded = cell(plan, buffer.column(ordinal), row, encoding)?;
                    if let Some(reason) = decoded.finding {
                        findings.push(CellFinding {
                            read_seq,
                            col: u16::try_from(ordinal).unwrap_or(u16::MAX),
                            reason,
                        });
                    }
                    cells.push(decoded.value);
                }
                sink(
                    SourceRow {
                        read_seq,
                        phys: format!(
                            "row {} of {}",
                            super::group_digits(read_seq + 1),
                            decl.object_name
                        ),
                        cells,
                    },
                    &mut findings,
                )?;
                read_seq += 1;
            }
        }
        Ok(OdbcSummary {
            rows: read_seq,
            findings,
            isolation_statement: session.isolation_statement.map(str::to_string),
            single_transaction: session.single_transaction,
            driver: session.driver.clone(),
        })
    })
}

/// Reads one object to its end; for tests and for objects known to be small.
pub fn read_all(
    decl: &OdbcDecl,
    isolation: SqlIsolation,
    encoding: Encoding,
) -> Result<(Vec<SourceRow>, Vec<CellFinding>)> {
    let mut rows: Vec<SourceRow> = Vec::new();
    let mut all: Vec<CellFinding> = Vec::new();
    let mut sink = |row: SourceRow, findings: &mut Vec<CellFinding>| -> Result<()> {
        rows.push(row);
        all.append(findings);
        Ok(())
    };
    stream(decl, isolation, encoding, &mut sink)?;
    Ok((rows, all))
}

/// Decodes one cell of a batch.
fn cell(
    plan: &OdbcColumn,
    slice: odbc_api::buffers::AnyColumnBufferSlice<'_>,
    row: usize,
    encoding: Encoding,
) -> Result<super::mapping::Decoded> {
    let internal = |what: &str| -> CrucibleError {
        CrucibleError::new(ErrorCode::Internal).with_address(format!("odbc: {what}"))
    };
    match plan.kind {
        ColumnKind::Int => {
            let values = slice
                .as_nullable_slice::<i64>()
                .ok_or_else(|| internal("the integer buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(value) => decode(
                    Connector::Odbc,
                    SourceType::OdbcInteger,
                    SourceValue::I64(*value),
                    encoding,
                ),
            }
        }
        ColumnKind::Float64 => {
            let values = slice
                .as_nullable_slice::<f64>()
                .ok_or_else(|| internal("the float buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(value) => decode(
                    Connector::Odbc,
                    SourceType::OdbcFloat,
                    SourceValue::F64(*value),
                    encoding,
                ),
            }
        }
        ColumnKind::Float32 => {
            let values = slice
                .as_nullable_slice::<f32>()
                .ok_or_else(|| internal("the float buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                // An `f32` widens to `f64` without loss.
                Some(value) => decode(
                    Connector::Odbc,
                    SourceType::OdbcFloat,
                    SourceValue::F64(f64::from(*value)),
                    encoding,
                ),
            }
        }
        ColumnKind::Bit => {
            let values = slice
                .as_nullable_slice::<Bit>()
                .ok_or_else(|| internal("the bit buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(Bit(0)) => decode(
                    Connector::Odbc,
                    SourceType::OdbcBit,
                    SourceValue::Bool(false),
                    encoding,
                ),
                Some(Bit(1)) => decode(
                    Connector::Odbc,
                    SourceType::OdbcBit,
                    SourceValue::Bool(true),
                    encoding,
                ),
                Some(Bit(other)) => Err(refused(&format!(
                    "the driver delivered {other} for an SQL BIT of the column {}",
                    plan.name
                ))),
            }
        }
        ColumnKind::Text | ColumnKind::DateTimeText => {
            let values = slice
                .as_text()
                .ok_or_else(|| internal("the text buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(bytes) => {
                    let source = if plan.kind == ColumnKind::DateTimeText {
                        SourceType::OdbcDateTime
                    } else {
                        SourceType::OdbcText
                    };
                    decode(Connector::Odbc, source, SourceValue::Bytes(bytes), encoding)
                }
            }
        }
        ColumnKind::WideText => {
            let values = slice
                .as_wide_text()
                .ok_or_else(|| internal("the wide text buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(units) => match String::from_utf16(units) {
                    Ok(text) => decode(
                        Connector::Odbc,
                        SourceType::OdbcWideText,
                        SourceValue::Bytes(text.as_bytes()),
                        encoding,
                    ),
                    Err(_) => {
                        // An unpaired surrogate: the code units are kept as
                        // little-endian bytes, with the finding of rule 5.
                        let mut bytes = Vec::with_capacity(units.len() * 2);
                        for unit in units {
                            bytes.extend_from_slice(&unit.to_le_bytes());
                        }
                        decode(
                            Connector::Odbc,
                            SourceType::OdbcWideText,
                            SourceValue::InvalidWide(&bytes),
                            encoding,
                        )
                    }
                },
            }
        }
        ColumnKind::Binary => {
            let values = slice
                .as_binary()
                .ok_or_else(|| internal("the binary buffer of a column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(bytes) => decode(
                    Connector::Odbc,
                    SourceType::OdbcBinary,
                    SourceValue::Bytes(bytes),
                    encoding,
                ),
            }
        }
        ColumnKind::Decimal { scale } => {
            let values = slice
                .as_text()
                .ok_or_else(|| internal("the text buffer of a decimal column"))?;
            match values.get(row) {
                None => decode(
                    Connector::Odbc,
                    SourceType::OdbcNull,
                    SourceValue::Null,
                    encoding,
                ),
                Some(bytes) => match exact_decimal(bytes, scale)? {
                    ExactDecimal::Fits(value) => {
                        let scale = u8::try_from(scale).unwrap_or(0);
                        if scale == 0 {
                            if let Ok(integer) = i64::try_from(value) {
                                return decode(
                                    Connector::Odbc,
                                    SourceType::OdbcInteger,
                                    SourceValue::I64(integer),
                                    encoding,
                                );
                            }
                            return decode(
                                Connector::Odbc,
                                SourceType::OdbcBigInteger,
                                SourceValue::Decimal { scale: 0, value },
                                encoding,
                            );
                        }
                        decode(
                            Connector::Odbc,
                            SourceType::OdbcDecimal,
                            SourceValue::Decimal { scale, value },
                            encoding,
                        )
                    }
                    ExactDecimal::TooLarge(text) => decode(
                        Connector::Odbc,
                        SourceType::OdbcBigDecimal,
                        SourceValue::BigDecimal(&text),
                        encoding,
                    ),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests;
