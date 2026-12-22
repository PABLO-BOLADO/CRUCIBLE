//! Tests of the ODBC adapter (docs/15 test 38: SQL with concurrent writes
//! during extraction; docs/02 §A.3.1 rules 3, 4b, 5).
//!
//! The pure parts — the isolation statement of each dialect, the plan of a
//! column, the exact decimal — are tested here. The end-to-end read needs a
//! 64-bit ODBC driver, so it is `#[ignore]`d and must be run on purpose:
//!
//! ```text
//! cargo test -p crucible-pipeline --lib source::odbc -- --ignored
//! ```

use super::*;

use crucible_core::config::SqlIsolation;

#[test]
fn the_declared_isolation_is_set_with_the_statement_of_the_dialect() {
    use OdbcDialect::{MySql, Oracle, PostgreSql, SqlServer};
    assert_eq!(
        SqlServer.isolation_statement(SqlIsolation::Snapshot),
        Some("SET TRANSACTION ISOLATION LEVEL SNAPSHOT")
    );
    assert_eq!(
        SqlServer.isolation_statement(SqlIsolation::RepeatableRead),
        Some("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
    );
    // PostgreSQL and MySQL have no SNAPSHOT level: their REPEATABLE READ is
    // snapshot isolation.
    for dialect in [PostgreSql, MySql] {
        for isolation in [SqlIsolation::Snapshot, SqlIsolation::RepeatableRead] {
            assert_eq!(
                dialect.isolation_statement(isolation),
                Some("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ"),
                "{}",
                dialect.as_str()
            );
        }
    }
    // Oracle reads are snapshot-consistent without any statement.
    assert_eq!(Oracle.isolation_statement(SqlIsolation::Snapshot), None);
    assert_eq!(
        Oracle.isolation_statement(SqlIsolation::RepeatableRead),
        None
    );
}

#[test]
fn the_declaration_becomes_the_odbc_declaration() {
    let declaration = SourceDecl {
        odbc: Some(crucible_core::config::OdbcSourceDecl {
            object_name: "LB".to_string(),
            connection_string: "Driver={ODBC Driver 18 for SQL Server};Server=db;".to_string(),
            statement: "SELECT * FROM LB".to_string(),
            dialect: "sqlserver".to_string(),
        }),
        isolation: Some(SqlIsolation::Snapshot),
        ..SourceDecl::default()
    };
    let (decl, isolation) = OdbcDecl::from_declared(&declaration).unwrap();
    assert_eq!(decl.object_name, "LB");
    assert_eq!(decl.dialect, OdbcDialect::SqlServer);
    assert_eq!(isolation, SqlIsolation::Snapshot);

    // A SQL source declares its isolation (docs/04 §1.0.1).
    let without_isolation = SourceDecl {
        isolation: None,
        ..declaration.clone()
    };
    let err = OdbcDecl::from_declared(&without_isolation).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);

    // A declaration without `source.odbc` opens nothing.
    let err = OdbcDecl::from_declared(&SourceDecl::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn a_dialect_that_is_not_declared_is_refused() {
    assert_eq!(
        OdbcDialect::parse("sqlserver").unwrap(),
        OdbcDialect::SqlServer
    );
    assert_eq!(OdbcDialect::parse("oracle").unwrap(), OdbcDialect::Oracle);
    let err = OdbcDialect::parse("db2").unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn every_sql_type_is_planned_with_a_buffer_that_keeps_it() {
    let cases: Vec<(DataType, ColumnKind)> = vec![
        (DataType::Integer, ColumnKind::Int),
        (DataType::SmallInt, ColumnKind::Int),
        (DataType::TinyInt, ColumnKind::Int),
        (DataType::BigInt, ColumnKind::Int),
        (DataType::Double, ColumnKind::Float64),
        (DataType::Float { precision: 53 }, ColumnKind::Float64),
        (DataType::Float { precision: 24 }, ColumnKind::Float32),
        (DataType::Real, ColumnKind::Float32),
        (DataType::Bit, ColumnKind::Bit),
        (
            DataType::Numeric {
                precision: 18,
                scale: 4,
            },
            ColumnKind::Decimal { scale: 4 },
        ),
        (
            DataType::Decimal {
                precision: 38,
                scale: 0,
            },
            ColumnKind::Decimal { scale: 0 },
        ),
        (DataType::Char { length: None }, ColumnKind::Text),
        (DataType::Varchar { length: None }, ColumnKind::Text),
        (DataType::LongVarchar { length: None }, ColumnKind::Text),
        (DataType::WChar { length: None }, ColumnKind::WideText),
        (DataType::WVarchar { length: None }, ColumnKind::WideText),
        (
            DataType::WLongVarchar { length: None },
            ColumnKind::WideText,
        ),
        (DataType::Binary { length: None }, ColumnKind::Binary),
        (DataType::Varbinary { length: None }, ColumnKind::Binary),
        (DataType::LongVarbinary { length: None }, ColumnKind::Binary),
        (DataType::Date, ColumnKind::DateTimeText),
        (DataType::Time { precision: 0 }, ColumnKind::DateTimeText),
        (
            DataType::Timestamp { precision: 3 },
            ColumnKind::DateTimeText,
        ),
        (
            DataType::Other {
                data_type: odbc_api::sys::SqlDataType::UNKNOWN_TYPE,
                column_size: None,
                decimal_digits: 0,
            },
            ColumnKind::Text,
        ),
    ];
    for (data_type, expected) in cases {
        let plan = plan_column("C", data_type, Some(128)).unwrap();
        assert_eq!(plan.kind, expected, "{data_type:?}");
        // Every buffer is nullable, whatever the driver declares.
        match plan.buffer {
            BufferDesc::Text { max_str_len } => assert!(max_str_len >= 64),
            BufferDesc::WText { max_str_len } => assert!(max_str_len >= 1),
            BufferDesc::Binary { max_bytes } => assert!(max_bytes >= 64),
            BufferDesc::I64 { nullable }
            | BufferDesc::F64 { nullable }
            | BufferDesc::F32 { nullable }
            | BufferDesc::Bit { nullable } => assert!(nullable),
            other => panic!("{data_type:?} was planned with {other:?}"),
        }
    }
}

#[test]
fn a_column_of_an_undeclared_type_is_refused() {
    let err = plan_column("C", DataType::Unknown, None).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

#[test]
fn an_exact_decimal_is_parsed_at_the_declared_scale() {
    use ExactDecimal::{Fits, TooLarge};
    assert_eq!(exact_decimal(b"123.45", 2).unwrap(), Fits(12_345));
    assert_eq!(exact_decimal(b"-123.45", 2).unwrap(), Fits(-12_345));
    assert_eq!(exact_decimal(b"+7", 0).unwrap(), Fits(7));
    assert_eq!(exact_decimal(b"123", 2).unwrap(), Fits(12_300));
    // The radix character of the driver is accepted.
    assert_eq!(exact_decimal(b"123,45", 2).unwrap(), Fits(12_345));
    // Extra digits that are zeros do not lose anything.
    assert_eq!(exact_decimal(b"123.4500", 2).unwrap(), Fits(12_345));
    assert_eq!(exact_decimal(b"0.000", 3).unwrap(), Fits(0));
    assert_eq!(
        exact_decimal(b"12345678901234567890123456789012345678", 0).unwrap(),
        Fits("12345678901234567890123456789012345678".parse().unwrap())
    );
    // Beyond i128 the value is kept as canonical ASCII.
    assert_eq!(
        exact_decimal(b"1234567890123456789012345678901234567890", 0).unwrap(),
        TooLarge("1234567890123456789012345678901234567890".to_string())
    );
    // A scale outside 0-38 has no RAW_DECIMAL.
    assert_eq!(
        exact_decimal(b"1.5", -2).unwrap(),
        TooLarge("1.5".to_string())
    );
    assert_eq!(
        exact_decimal(b"1.5", 39).unwrap(),
        TooLarge("1.5".to_string())
    );
    // Canonical ASCII: no leading zeros of the integer part.
    assert_eq!(
        exact_decimal(b"0007.50", 39).unwrap(),
        TooLarge("7.50".to_string())
    );
}

#[test]
fn a_decimal_is_never_truncated_and_never_guessed() {
    // More digits than the scale, and they are not zeros.
    let err = exact_decimal(b"123.456", 2).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
    let err = exact_decimal(b"12a", 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
    let err = exact_decimal(b"", 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
    let err = exact_decimal(b"1.2.3", 2).unwrap_err();
    assert_eq!(err.code, ErrorCode::SchemaViolation);
}

/// The end-to-end read of a declared ODBC source.
///
/// It uses the 64-bit **Microsoft Access Text Driver**, which reads a
/// directory of text files as a database, so the test needs no server. It is
/// `#[ignore]`d because the driver is an external dependency (docs/14 §7).
///
/// **The fixture avoids every value whose reading depends on the locale of the
/// machine**: a driver converts text with its own decimal separator, so a
/// `12.34` in the file is read as `1234` where the separator is a comma. Only
/// integers, text, booleans and a decimal without a radix are pinned; the
/// `DateTime` column of an earlier draft came back as `NULL` in this locale
/// and is not part of the fixture.
#[test]
#[ignore = "needs a 64-bit ODBC text driver; run with --ignored"]
fn a_declared_odbc_source_is_read_end_to_end() {
    let dir = std::env::temp_dir().join("crucible-pipeline-odbc-e2e");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("data.txt"),
        "ID\tNAME\tVALUE\tFLAG\tAMOUNT\r\n1\tAna\t15\t1\t1234\r\n2\tBea\t25\t0\t-50\r\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("schema.ini"),
        "[data.txt]\r\nColNameHeader=True\r\nFormat=TabDelimited\r\nCharacterSet=ANSI\r\nCol1=ID Long\r\nCol2=NAME Char Width 40\r\nCol3=VALUE Double\r\nCol4=FLAG Bit\r\nCol5=AMOUNT Currency\r\n",
    )
    .unwrap();
    let decl = OdbcDecl {
        object_name: "DATA".to_string(),
        connection_string: format!(
            "Driver={{Microsoft Access Text Driver (*.txt, *.csv)}};Dbq={};",
            dir.display()
        ),
        statement: "SELECT * FROM [data.txt]".to_string(),
        // The dialect only decides the isolation statement; the text driver
        // supports none, so the test declares the one that issues nothing.
        dialect: OdbcDialect::Oracle,
    };
    let object = describe(&decl, SqlIsolation::RepeatableRead).unwrap();
    assert_eq!(
        object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect::<Vec<_>>(),
        vec!["ID", "NAME", "VALUE", "FLAG", "AMOUNT"]
    );
    // The text driver cannot open a transaction: the connector issues no
    // isolation statement and reports the risk instead of failing
    // (docs/04 §1.0.1).
    assert_eq!(object.isolation_statement, None);
    assert!(!object.single_transaction);
    // The driver is recorded: an extract is only reproducible with it.
    let driver = object.driver.expect("the driver is named");
    assert!(
        driver.starts_with("Microsoft Access Text Driver (*.txt, *.csv)"),
        "{driver}"
    );

    let (rows, findings) = read_all(&decl, SqlIsolation::RepeatableRead, Encoding::Utf8).unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(findings.is_empty(), "{findings:?}");
    assert_eq!(rows[0].read_seq, 0);
    assert_eq!(rows[0].phys, "row 1 of DATA");
    assert_eq!(
        rows[0].cells,
        vec![
            RawValue::Int(1),
            RawValue::Text("Ana".to_string()),
            RawValue::Float(15.0),
            RawValue::Bool(true),
            // The scale the column declares, not the scale of the text.
            RawValue::Decimal {
                scale: 4,
                value: 12_340_000,
            },
        ]
    );
    assert_eq!(
        rows[1].cells,
        vec![
            RawValue::Int(2),
            RawValue::Text("Bea".to_string()),
            RawValue::Float(25.0),
            RawValue::Bool(false),
            RawValue::Decimal {
                scale: 4,
                value: -500_000,
            },
        ]
    );
}
