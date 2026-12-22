//! Tests of the B materialization (docs/12, H-137).

use super::*;

fn column(name: &str, kind: ColumnKind, nullable: bool) -> Column {
    Column {
        name: name.to_string(),
        kind,
        nullable,
    }
}

fn text_cell(value: &str, encoded: &[u8]) -> Cell {
    Cell {
        sql: SqlValue::Text(value.to_string()),
        encoded: encoded.to_vec(),
    }
}

fn int_cell(value: i64) -> Cell {
    Cell {
        sql: SqlValue::Integer(value),
        encoded: value.to_be_bytes().to_vec(),
    }
}

/// The `VS` table of docs/12 §3.1, with two rows.
fn vs_table() -> Table {
    Table {
        name: "VS".to_string(),
        columns: vec![
            column("block_id", ColumnKind::Text, false),
            column("tranche", ColumnKind::Text, false),
            column("__src_object", ColumnKind::Text, false),
            column("__src_row", ColumnKind::Integer, false),
            column("__src_idx", ColumnKind::Integer, false),
            column("idempotency_key", ColumnKind::Text, false),
            column("site", ColumnKind::Text, false),
            column("subject", ColumnKind::Text, false),
            column("event_group", ColumnKind::Text, false),
            column("event_group_seq", ColumnKind::Integer, false),
            column("event", ColumnKind::Text, false),
            column("form_seq", ColumnKind::Integer, false),
            column("item_group", ColumnKind::Text, false),
            column("item_group_seq", ColumnKind::Integer, false),
            column("VSTIM", ColumnKind::Text, true),
            column("VSORRES_WEIGHT", ColumnKind::Text, true),
            column("VSORRES_WEIGHT:unit", ColumnKind::Text, true),
            column("__src_F", ColumnKind::Text, true),
        ],
        primary_key: vec![
            "__src_object".to_string(),
            "__src_row".to_string(),
            "__src_idx".to_string(),
        ],
        unique: vec![vec![
            "site".to_string(),
            "subject".to_string(),
            "event_group".to_string(),
            "event_group_seq".to_string(),
            "event".to_string(),
            "form_seq".to_string(),
            "item_group".to_string(),
            "item_group_seq".to_string(),
        ]],
        rows: vec![
            Row {
                cells: vec![
                    text_cell("VS/b0", b"VS/b0"),
                    text_cell("VS/VS/b0/T1", b"VS/VS/b0/T1"),
                    text_cell("VS", b"VS"),
                    int_cell(1),
                    int_cell(0),
                    text_cell("cr1-b", b"cr1-b"),
                    text_cell("014", b"014"),
                    text_cell("XP301-014-0237", b"XP301-014-0237"),
                    text_cell("WK08", b"WK08"),
                    int_cell(1),
                    text_cell("WK08", b"WK08"),
                    int_cell(1),
                    text_cell("VS", b"VS"),
                    int_cell(1),
                    text_cell("09:30", b"09:30"),
                    text_cell("72.4", b"72.4"),
                    text_cell("KG", b"KG"),
                    text_cell("160", b"160"),
                ],
            },
            Row {
                cells: vec![
                    text_cell("VS/b0", b"VS/b0"),
                    text_cell("VS/VS/b0/T1", b"VS/VS/b0/T1"),
                    text_cell("VS", b"VS"),
                    int_cell(0),
                    int_cell(0),
                    text_cell("cr1-a", b"cr1-a"),
                    text_cell("014", b"014"),
                    text_cell("XP301-014-0236", b"XP301-014-0236"),
                    text_cell("WK08", b"WK08"),
                    int_cell(1),
                    text_cell("WK08", b"WK08"),
                    int_cell(1),
                    text_cell("VS", b"VS"),
                    int_cell(1),
                    Cell {
                        sql: SqlValue::Null,
                        encoded: Vec::new(),
                    },
                    text_cell("80.1", b"80.1"),
                    text_cell("KG", b"KG"),
                    text_cell("176", b"176"),
                ],
            },
        ],
    }
}

fn materialization() -> Materialization {
    Materialization {
        mat_id: "mat_1".to_string(),
        tables: vec![vs_table()],
        views: vec![View {
            name: "item_values".to_string(),
            select:
                "SELECT site, subject, item_group, item_group_seq, \"VSTIM\" AS value\nFROM \"VS\""
                    .to_string(),
        }],
    }
}

#[test]
fn the_logical_hash_does_not_depend_on_the_order_of_the_rows() {
    let mut shuffled = materialization();
    shuffled.tables[0].rows.reverse();
    let options = MaterializeOptions::default();
    assert_eq!(
        materialization().logical_hash(&options).unwrap(),
        shuffled.logical_hash(&options).unwrap()
    );
}

#[test]
fn the_logical_hash_changes_with_any_encoded_byte() {
    let options = MaterializeOptions::default();
    let before = materialization().logical_hash(&options).unwrap();
    let mut changed = materialization();
    changed.tables[0].rows[0].cells[15].encoded = b"72.5".to_vec();
    assert_ne!(before, changed.logical_hash(&options).unwrap());
}

#[test]
fn the_digest_follows_the_primary_key_order() {
    let table = vs_table();
    let ordered = table.ordered_rows().unwrap();
    assert_eq!(ordered[0].cells[3].sql, SqlValue::Integer(0));
    assert_eq!(ordered[1].cells[3].sql, SqlValue::Integer(1));
    let digest = table.digest().unwrap();
    // The digest is over the encoded bytes in column order.
    assert!(digest.to_b3().starts_with("b3:"));
}

#[test]
fn the_ddl_carries_the_key_the_columns_and_the_unique_structural_key() {
    let ddl = vs_table().ddl().unwrap();
    assert!(ddl.starts_with("CREATE TABLE \"VS\""));
    assert!(ddl.contains("\"block_id\" TEXT NOT NULL"));
    assert!(ddl.contains("\"__src_row\" INTEGER NOT NULL"));
    assert!(ddl.contains("\"VSTIM\" TEXT,"));
    assert!(ddl.contains("PRIMARY KEY (\"__src_object\", \"__src_row\", \"__src_idx\")"));
    assert!(ddl.contains("UNIQUE (\"site\", \"subject\""));
    // The structural key is unique: two rows at the same place would fail.
    assert!(ddl.contains("\"item_group_seq\")"));
}

#[test]
fn an_insert_escapes_the_text_and_keeps_null_as_null() {
    let table = vs_table();
    let row = &table.rows[1];
    let insert = table.insert(row).unwrap();
    assert!(insert.starts_with("INSERT INTO \"VS\""));
    assert!(insert.contains("NULL"));
    let quoted = Row {
        cells: vec![text_cell("O'Brien", b"x")],
    };
    let small = Table {
        name: "T".to_string(),
        columns: vec![column("name", ColumnKind::Text, true)],
        primary_key: vec!["name".to_string()],
        unique: Vec::new(),
        rows: vec![quoted.clone()],
    };
    assert!(small.insert(&quoted).unwrap().contains("'O''Brien'"));
}

#[test]
fn the_statements_cover_the_tables_the_rows_and_the_views() {
    let statements = materialization()
        .statements(&MaterializeOptions::default())
        .unwrap();
    assert_eq!(statements[0], vs_table().ddl().unwrap());
    assert_eq!(statements.len(), 1 + 2 + 1);
    assert!(statements
        .last()
        .unwrap()
        .starts_with("CREATE VIEW \"item_values\""));
}

#[test]
fn the_selection_keeps_the_tables_the_options_name() {
    let mut two = materialization();
    two.tables.push(Table {
        name: "LB".to_string(),
        columns: vec![column("idempotency_key", ColumnKind::Text, false)],
        primary_key: vec!["idempotency_key".to_string()],
        unique: Vec::new(),
        rows: Vec::new(),
    });
    let options = MaterializeOptions {
        tables: Some(vec!["LB".to_string()]),
        ..MaterializeOptions::default()
    };
    let selected = two.selected(&options).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].name, "LB");

    let unknown = MaterializeOptions {
        tables: Some(vec!["AE".to_string()]),
        ..MaterializeOptions::default()
    };
    assert!(two.selected(&unknown).is_err());
}

#[test]
fn the_out_name_is_a_name_and_never_a_path() {
    let ok = MaterializeOptions {
        out_name: Some("audit-2026-01".to_string()),
        ..MaterializeOptions::default()
    };
    ok.check().unwrap();
    assert_eq!(ok.file_name("mat_1"), "audit-2026-01.db");
    assert_eq!(MaterializeOptions::default().file_name("mat_1"), "mat_1.db");
    for name in ["C:\\temp\\b", "..\\b", "sub/b", "D:b", "", "already.db"] {
        let options = MaterializeOptions {
            out_name: Some(name.to_string()),
            ..MaterializeOptions::default()
        };
        assert!(options.check().is_err(), "{name} must be refused");
    }
}

#[test]
fn a_build_without_sqlcipher_refuses_to_write_the_database() {
    let path = std::env::temp_dir().join("crucible-materialize-refused.db");
    let _ = std::fs::remove_file(&path);
    let key = [7u8; 32];
    let result = write_sqlite(
        &path,
        &key,
        &materialization(),
        &MaterializeOptions::default(),
    );
    if cfg!(feature = "sqlcipher") {
        result.unwrap();
        assert!(path.exists());
    } else {
        let err = result.unwrap_err();
        assert_eq!(err.code, ErrorCode::PreconditionFailed);
        // Nothing was written: the refusal leaves no file behind.
        assert!(!path.exists());
    }
}

/// The database SQLCipher writes is unreadable without the key and holds the
/// rows of the materialization with it (docs/14 §4, D-156).
#[cfg(feature = "sqlcipher")]
#[test]
fn the_sqlcipher_database_is_encrypted_and_reads_back_with_its_key() {
    let path = std::env::temp_dir().join(format!(
        "crucible-materialize-cipher-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let key = [7u8; 32];
    write_sqlite(
        &path,
        &key,
        &materialization(),
        &MaterializeOptions::default(),
    )
    .unwrap();

    // No plain SQLite header and no row value in clear.
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.starts_with(b"SQLite format 3\0"));
    assert!(!bytes.windows(3).any(|window| window == b"VS\0"));
    for row in &materialization().tables[0].rows {
        for cell in &row.cells {
            if let SqlValue::Text(text) = &cell.sql {
                if text.len() >= 4 {
                    assert!(
                        !bytes.windows(text.len()).any(|w| w == text.as_bytes()),
                        "the value {text} is in clear in the database"
                    );
                }
            }
        }
    }

    // Without the key the database cannot be read.
    let plain = rusqlite::Connection::open(&path).unwrap();
    assert!(plain
        .query_row("SELECT count(*) FROM \"VS\"", [], |row| row
            .get::<_, i64>(0))
        .is_err());
    drop(plain);

    // With a wrong key neither.
    let wrong = rusqlite::Connection::open(&path).unwrap();
    wrong
        .execute_batch(&format!("PRAGMA key = \"x'{}'\";", "08".repeat(32)))
        .unwrap();
    assert!(wrong
        .query_row("SELECT count(*) FROM \"VS\"", [], |row| row
            .get::<_, i64>(0))
        .is_err());
    drop(wrong);

    // With its key every row is there.
    let keyed = rusqlite::Connection::open(&path).unwrap();
    keyed
        .execute_batch(&format!("PRAGMA key = \"x'{}'\";", "07".repeat(32)))
        .unwrap();
    let rows: i64 = keyed
        .query_row("SELECT count(*) FROM \"VS\"", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows as usize, materialization().tables[0].rows.len());
    drop(keyed);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_no_shadow_option_is_applied_by_the_caller() {
    let options = MaterializeOptions {
        no_shadow: true,
        ..MaterializeOptions::default()
    };
    // The caller builds the tables without the `__src_*` columns; asking the
    // materialization to drop them here would silently change the digest.
    assert!(materialization().selected(&options).is_err());
}
