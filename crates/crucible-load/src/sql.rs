//! The contract of a SQLite database (docs/05 §3).
//!
//! > SQL | `information_schema` + constraints + FKs | **v1**
//!
//! SQLite has no `information_schema`; the same facts come from its
//! introspection pragmas (`table_info`, `foreign_key_list`, `index_list` and
//! `index_info`), which is what this adapter reads. The other engines (SQL
//! Server, Oracle, PostgreSQL, MySQL) are read over ODBC in Phase 6
//! (docs/15 §2).
//!
//! The mapping from a declared SQL type to a contract field type follows
//! SQLite's affinity rules, with the two choices the plan leaves open
//! recorded in IMPLEMENTATION_NOTES.md Q-23:
//!
//! * a column with **no declared type** is `String` (SQLite gives it BLOB
//!   affinity, and `Binary` accepts no mapping from A in v1);
//! * a `REAL` column is `Decimal`: SQLite stores a floating-point value, and
//!   the plan's type matrix has no float target.

use crucible_core::contract::{
    Field, FieldType, Identity, IdentityKind, Object, ObjectCapabilities, ObjectKind, Precision,
    Relation, RelationEnd, RelationKind, RelationTarget, TimeUnit,
};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use rusqlite::{Connection, OpenFlags};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::generic::GenericContract;
use crate::sinks::declaration;
use crucible_core::taxonomy::SinkKind;

fn err(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("sql contract: {what}"))
}

/// The contract of a SQLite database file, read-only.
pub fn contract_from_sqlite(path: &Path) -> Result<GenericContract> {
    let connection =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| {
            CrucibleError::new(ErrorCode::Io)
                .with_address(format!("sql contract: open {}", path.display()))
        })?;
    let mut statement = connection
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
        )
        .map_err(|_| err("the table list could not be read"))?;
    let tables: Vec<String> = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|_| err("the table list could not be read"))?
        .collect::<std::result::Result<Vec<String>, _>>()
        .map_err(|_| err("the table list could not be read"))?;
    drop(statement);

    let mut objects = Vec::with_capacity(tables.len());
    let mut fields = Vec::new();
    let mut relations = Vec::new();
    let table_names: BTreeSet<String> = tables.iter().cloned().collect();

    for table in &tables {
        let unique_columns = unique_columns(&connection, table)?;
        let mut columns = Vec::new();
        let mut statement = connection
            .prepare("SELECT name, type, \"notnull\", pk FROM pragma_table_info(?1) ORDER BY cid")
            .map_err(|_| err("the columns of a table could not be read"))?;
        let rows = statement
            .query_map([table], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|_| err("the columns of a table could not be read"))?;
        for row in rows {
            let (name, declared, notnull, pk) =
                row.map_err(|_| err("the columns of a table could not be read"))?;
            columns.push((name, declared, notnull != 0, pk != 0));
        }
        drop(statement);

        if columns.is_empty() {
            return Err(err("a table without columns"));
        }
        let mut seen = BTreeSet::new();
        for (name, declared, notnull, pk) in &columns {
            if !seen.insert(name.clone()) {
                return Err(err("two columns with the same name"));
            }
            let (field_type, max_length) = field_type_of(declared);
            fields.push(Field {
                object: table.clone(),
                name: name.clone(),
                field_type,
                max_length,
                precision: precision_of(field_type),
                required: *notnull,
                required_in_states: Vec::new(),
                applies_to_types: Vec::new(),
                read_only: false,
                server_managed: false,
                picklist: None,
                domain_class: None,
                reference: None,
                case_sensitive: true,
                // SQLite distinguishes '' from NULL.
                distinguishes_empty: true,
                unique: *pk || unique_columns.contains(name),
                decimal_scale: None,
                currency_field: None,
                tz_semantics: None,
            });
        }

        let mut statement = connection
            .prepare(
                "SELECT \"table\", \"from\", \"to\" FROM pragma_foreign_key_list(?1) \
                 ORDER BY id, seq",
            )
            .map_err(|_| err("the foreign keys of a table could not be read"))?;
        let rows = statement
            .query_map([table], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(|_| err("the foreign keys of a table could not be read"))?;
        for row in rows {
            let (target, from, to) =
                row.map_err(|_| err("the foreign keys of a table could not be read"))?;
            if !table_names.contains(&target) {
                return Err(err("a foreign key to a table that is not in the database"));
            }
            let required = columns
                .iter()
                .find(|(name, _, _, _)| *name == from)
                .is_some_and(|(_, _, notnull, _)| *notnull);
            // A foreign key with no target column names the parent's primary
            // key; the contract records the relation by object.
            let _ = to;
            relations.push(Relation {
                from: RelationEnd {
                    object: table.clone(),
                    field: from,
                },
                to: RelationTarget { object: target },
                kind: RelationKind::Reference,
                required,
            });
        }
        drop(statement);

        objects.push(Object {
            name: table.clone(),
            label: table.clone(),
            kind: ObjectKind::Entity,
            record_types: Vec::new(),
            lifecycle: None,
            capabilities: ObjectCapabilities {
                idempotency_field: None,
                idempotency_unique: false,
                idempotency_shared: false,
                supports_upsert: true,
                migration_mode: false,
                no_triggers: false,
                high_volume: false,
            },
        });
    }

    if objects.is_empty() {
        return Err(err("a database without tables"));
    }

    Ok(GenericContract {
        identity_prod: sql_identity(path),
        identity_test: None,
        objects,
        fields,
        relations,
        capabilities: declaration(SinkKind::SinkSql).capabilities.clone(),
    })
}

/// The identity of a SQLite destination (docs/05 §1.1).
pub fn sql_identity(path: &Path) -> Identity {
    Identity {
        kind: IdentityKind::Sql,
        dsn: Some(format!(
            "sqlite:{}",
            path.to_string_lossy().replace('\\', "/")
        )),
        schema: None,
        api_version: None,
        remote_id: None,
        hosts: Vec::new(),
        extra: BTreeMap::new(),
    }
}

/// The columns of `table` that a unique index covers.
fn unique_columns(connection: &Connection, table: &str) -> Result<BTreeSet<String>> {
    let mut indexes = Vec::new();
    let mut statement = connection
        .prepare("SELECT name, \"unique\" FROM pragma_index_list(?1) ORDER BY name")
        .map_err(|_| err("the indexes of a table could not be read"))?;
    let rows = statement
        .query_map([table], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|_| err("the indexes of a table could not be read"))?;
    for row in rows {
        let (name, unique) = row.map_err(|_| err("the indexes of a table could not be read"))?;
        if unique != 0 {
            indexes.push(name);
        }
    }
    drop(statement);

    let mut out = BTreeSet::new();
    for index in indexes {
        let mut statement = connection
            .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")
            .map_err(|_| err("the columns of an index could not be read"))?;
        let rows = statement
            .query_map([&index], |row| row.get::<_, Option<String>>(0))
            .map_err(|_| err("the columns of an index could not be read"))?;
        for row in rows {
            // An expression index has no column name.
            if let Some(name) = row.map_err(|_| err("the columns of an index could not be read"))? {
                out.insert(name);
            }
        }
    }
    Ok(out)
}

/// The contract field type and length of a declared SQL type.
fn field_type_of(declared: &str) -> (FieldType, Option<u32>) {
    let upper = declared.trim().to_ascii_uppercase();
    let length = declared_length(&upper);
    if upper.is_empty() {
        return (FieldType::String, None);
    }
    if upper.contains("INT") {
        (FieldType::Number, None)
    } else if upper.contains("BOOL") {
        (FieldType::Boolean, None)
    } else if upper.contains("DATETIME") || upper.contains("TIMESTAMP") {
        (FieldType::DateTime, None)
    } else if upper.contains("DATE") {
        (FieldType::Date, None)
    } else if upper.contains("BLOB") {
        (FieldType::Binary, None)
    } else if upper.contains("REAL")
        || upper.contains("FLOA")
        || upper.contains("DOUB")
        || upper.contains("NUMERIC")
        || upper.contains("DECIMAL")
    {
        (FieldType::Decimal, None)
    } else {
        // CHAR, CLOB, TEXT, VARCHAR and anything else textual.
        (FieldType::String, length)
    }
}

/// The length of a declared `VARCHAR(n)`-like type.
fn declared_length(upper: &str) -> Option<u32> {
    let open = upper.find('(')?;
    let close = upper[open..].find(')')? + open;
    upper[open + 1..close].trim().parse().ok()
}

fn precision_of(field_type: FieldType) -> Option<Precision> {
    match field_type {
        FieldType::DateTime => Some(Precision {
            significant_digits: 3,
            time_unit: TimeUnit::Ms,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::contract::TargetContract;

    /// A scratch directory for one test, removed when the test ends.
    struct Scratch {
        directory: std::path::PathBuf,
        path: std::path::PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let mut directory = std::env::temp_dir();
            directory.push(format!("crucible-load-sql-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).unwrap();
            let path = directory.join("target.db");
            Scratch { directory, path }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    fn database(name: &str) -> Scratch {
        let scratch = Scratch::new(name);
        let connection = Connection::open(&scratch.path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE subject (
                     subject_id TEXT PRIMARY KEY,
                     site_id TEXT NOT NULL REFERENCES site(site_id),
                     birth_date DATE,
                     age INTEGER,
                     weight REAL,
                     enrolled_at DATETIME,
                     active BOOLEAN,
                     payload BLOB,
                     untyped,
                     note VARCHAR(120)
                 );
                 CREATE TABLE site (site_id TEXT PRIMARY KEY, name TEXT NOT NULL);
                 CREATE UNIQUE INDEX subject_note_uq ON subject(note);
                 CREATE TABLE log (id INTEGER PRIMARY KEY AUTOINCREMENT, note TEXT);",
            )
            .unwrap();
        scratch
    }

    #[test]
    fn a_sqlite_database_becomes_an_object_contract() {
        let scratch = database("objects");
        let contract = contract_from_sqlite(&scratch.path).unwrap();
        // `sqlite_sequence` is an internal table (created by AUTOINCREMENT)
        // and is not part of the contract.
        let names: Vec<&str> = contract.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, vec!["log", "site", "subject"]);
        assert!(contract.is_well_formed());
        assert_eq!(contract.identity_prod.kind, IdentityKind::Sql);
        assert!(contract.capabilities.aggregate_readback);
        assert!(!contract.capabilities.exposes_change_log);
    }

    #[test]
    fn declared_types_follow_the_affinity_rules() {
        let scratch = database("types");
        let contract = contract_from_sqlite(&scratch.path).unwrap();
        let field = |object: &str, name: &str| {
            contract
                .fields
                .iter()
                .find(|f| f.object == object && f.name == name)
                .unwrap_or_else(|| panic!("no field {object}.{name}"))
                .clone()
        };
        assert_eq!(field("subject", "subject_id").field_type, FieldType::String);
        assert!(field("subject", "subject_id").unique);
        assert_eq!(field("subject", "site_id").field_type, FieldType::String);
        assert!(field("subject", "site_id").required);
        assert_eq!(field("subject", "birth_date").field_type, FieldType::Date);
        assert_eq!(field("subject", "age").field_type, FieldType::Number);
        assert_eq!(field("subject", "weight").field_type, FieldType::Decimal);
        assert_eq!(
            field("subject", "enrolled_at").field_type,
            FieldType::DateTime
        );
        assert_eq!(field("subject", "active").field_type, FieldType::Boolean);
        assert_eq!(field("subject", "payload").field_type, FieldType::Binary);
        assert_eq!(field("subject", "untyped").field_type, FieldType::String);
        assert_eq!(field("subject", "note").max_length, Some(120));
        // A unique index makes the column unique.
        assert!(field("subject", "note").unique);
        // SQLite distinguishes '' from NULL.
        assert!(field("subject", "note").distinguishes_empty);
        // A TEXT primary key is not NOT NULL in SQLite unless it says so.
        assert!(!field("site", "site_id").required);
        assert!(field("site", "site_id").unique);
    }

    #[test]
    fn a_foreign_key_becomes_a_relation() {
        let scratch = database("relations");
        let contract = contract_from_sqlite(&scratch.path).unwrap();
        assert_eq!(contract.relations.len(), 1);
        let relation = &contract.relations[0];
        assert_eq!(relation.from.object, "subject");
        assert_eq!(relation.from.field, "site_id");
        assert_eq!(relation.to.object, "site");
        assert_eq!(relation.kind, RelationKind::Reference);
        assert!(relation.required);
    }

    #[test]
    fn a_database_without_tables_is_refused() {
        let scratch = Scratch::new("empty");
        let _connection = Connection::open(&scratch.path).unwrap();
        assert!(contract_from_sqlite(&scratch.path).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_database_is_refused() {
        let scratch = Scratch::new("notadb");
        std::fs::write(&scratch.path, b"this is not a database").unwrap();
        assert!(contract_from_sqlite(&scratch.path).is_err());
    }
}
