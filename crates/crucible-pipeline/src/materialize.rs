//! B materialization (docs/12, H-137, H-211).
//!
//! **What it is.** The "human" interface of B: one SQLite database, encrypted
//! with SQLCipher, with one table per form definition (EDC sinks) or per target
//! object, the identity columns of B, the structural key, one column per item
//! and the shadow columns.
//!
//! **What this module does.** It builds the tables, their DDL and their views,
//! checks the name of the output, computes the **logical hash** of H-137 and
//! writes the database. It never decides what a row contains: the caller
//! supplies the rows already encoded.
//!
//! **The logical hash (H-137).** SQLCipher encrypts each page with a random
//! salt and IV, so the file hash proves nothing. The logical hash is
//! `BLAKE3(JCS({table: digest}))`, each table digest over its rows **in primary
//! key order**, each row as the sequence of the encoded bytes of its fields in
//! column order (INTERP values with `interp_encode`, shadows with `raw_encode`).
//! It does not depend on the page format, the SQLite version or the encryption.
//!
//! **The encryption.** One random key per materialization, supplied by the
//! caller (the engine wraps it with the KEK, docs/14 §4.3). Writing the database
//! requires a build with SQLCipher; a build without it **refuses** rather than
//! writing PHI unencrypted (IMPLEMENTATION_NOTES.md D-156).

use std::collections::BTreeMap;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use serde::{Deserialize, Serialize};

#[cfg(not(feature = "sqlcipher"))]
fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed).with_address(format!("materialize: {what}"))
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("materialize: {what}"))
}

/// The SQL type of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnKind {
    /// `TEXT`.
    Text,
    /// `INTEGER`.
    Integer,
}

/// One column of a table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    /// Name; quoted in the DDL.
    pub name: String,
    /// SQL type.
    pub kind: ColumnKind,
    /// `NOT NULL` when `false`.
    pub nullable: bool,
}

/// The value of a cell, as SQLite stores it and as the digest sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// The value SQLite stores.
    pub sql: SqlValue,
    /// The bytes the logical hash uses: `interp_encode` of the value, or
    /// `raw_encode` of a shadow column (docs/12 §5.3).
    pub encoded: Vec<u8>,
}

/// A value as SQLite stores it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SqlValue {
    /// SQL `NULL`; `EMPTY` is the empty text, never `NULL` (docs/12 §3.3).
    Null,
    /// A text.
    Text(String),
    /// An integer.
    Integer(i64),
}

/// One row, in column order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The cells, one per column.
    pub cells: Vec<Cell>,
}

/// One table of the materialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// Name.
    pub name: String,
    /// Columns, in order.
    pub columns: Vec<Column>,
    /// The primary key: B's row identity (docs/02 §B.5).
    pub primary_key: Vec<String>,
    /// Unique constraints; the structural key of a form is one of them.
    pub unique: Vec<Vec<String>>,
    /// Rows.
    pub rows: Vec<Row>,
}

impl Table {
    /// The index of a column by name.
    fn index_of(&self, name: &str) -> Result<usize> {
        self.columns
            .iter()
            .position(|column| column.name == name)
            .ok_or_else(|| invalid(&format!("the column {name} is not in the table")))
    }

    /// The rows in primary-key order.
    pub fn ordered_rows(&self) -> Result<Vec<&Row>> {
        let indices: Vec<usize> = self
            .primary_key
            .iter()
            .map(|name| self.index_of(name))
            .collect::<Result<Vec<usize>>>()?;
        let mut rows: Vec<&Row> = self.rows.iter().collect();
        rows.sort_by(|left, right| {
            for index in &indices {
                let order = left.cells[*index].sql.cmp(&right.cells[*index].sql);
                if order != std::cmp::Ordering::Equal {
                    return order;
                }
            }
            std::cmp::Ordering::Equal
        });
        Ok(rows)
    }

    /// The digest of the table: its rows in primary-key order, each row as the
    /// sequence of the encoded bytes of its fields in column order.
    pub fn digest(&self) -> Result<Hash> {
        let mut bytes: Vec<u8> = Vec::new();
        for row in self.ordered_rows()? {
            for cell in &row.cells {
                bytes.extend_from_slice(&(cell.encoded.len() as u32).to_be_bytes());
                bytes.extend_from_slice(&cell.encoded);
            }
        }
        Ok(Hash::of(&bytes))
    }

    /// The `CREATE TABLE` of the table.
    pub fn ddl(&self) -> Result<String> {
        let mut out = format!("CREATE TABLE \"{}\" (\n", self.name);
        let mut parts: Vec<String> = Vec::new();
        for column in &self.columns {
            let kind = match column.kind {
                ColumnKind::Text => "TEXT",
                ColumnKind::Integer => "INTEGER",
            };
            let null = if column.nullable { "" } else { " NOT NULL" };
            parts.push(format!("  \"{}\" {kind}{null}", column.name));
        }
        let key: Vec<String> = self
            .primary_key
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect();
        parts.push(format!("  PRIMARY KEY ({})", key.join(", ")));
        for unique in &self.unique {
            let columns: Vec<String> = unique.iter().map(|name| format!("\"{name}\"")).collect();
            parts.push(format!("  UNIQUE ({})", columns.join(", ")));
        }
        out.push_str(&parts.join(",\n"));
        out.push_str("\n)");
        Ok(out)
    }

    /// The `INSERT` of one row.
    pub fn insert(&self, row: &Row) -> Result<String> {
        if row.cells.len() != self.columns.len() {
            return Err(invalid("a row does not have one cell per column"));
        }
        let names: Vec<String> = self
            .columns
            .iter()
            .map(|column| format!("\"{}\"", column.name))
            .collect();
        let values: Vec<String> = row
            .cells
            .iter()
            .map(|cell| match &cell.sql {
                SqlValue::Null => "NULL".to_string(),
                SqlValue::Integer(value) => value.to_string(),
                SqlValue::Text(text) => format!("'{}'", text.replace('\'', "''")),
            })
            .collect();
        Ok(format!(
            "INSERT INTO \"{}\" ({}) VALUES ({})",
            self.name,
            names.join(", "),
            values.join(", ")
        ))
    }
}

/// A view of the materialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    /// Name.
    pub name: String,
    /// The `SELECT` it wraps.
    pub select: String,
}

impl View {
    /// The `CREATE VIEW` of the view.
    pub fn ddl(&self) -> String {
        format!("CREATE VIEW \"{}\" AS\n{}", self.name, self.select)
    }
}

/// What one materialization contains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Materialization {
    /// Identifier assigned by the host.
    pub mat_id: String,
    /// Tables, in name order.
    pub tables: Vec<Table>,
    /// Views.
    pub views: Vec<View>,
}

/// The options of `materialize` (docs/12 §2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MaterializeOptions {
    /// Only some tables: forms for the EDC sinks, objects otherwise.
    pub tables: Option<Vec<String>>,
    /// Exclude the `__src_*` shadow columns.
    pub no_shadow: bool,
    /// The name of the file; the folder is always the run's `materialized\`.
    pub out_name: Option<String>,
}

impl MaterializeOptions {
    /// Checks `--out` (H-59): a name, never a path.
    pub fn check(&self) -> Result<()> {
        if let Some(name) = &self.out_name {
            if name.is_empty()
                || name.contains('/')
                || name.contains('\\')
                || name.contains(':')
                || name.contains("..")
                || name.ends_with(".db")
            {
                return Err(invalid(
                    "--out is a file name inside the run's materialized folder, never a path",
                ));
            }
        }
        Ok(())
    }

    /// The name of the file, with the extension.
    pub fn file_name(&self, mat_id: &str) -> String {
        match &self.out_name {
            Some(name) => format!("{name}.db"),
            None => format!("{mat_id}.db"),
        }
    }
}

impl Materialization {
    /// The tables the options keep, in name order.
    pub fn selected(&self, options: &MaterializeOptions) -> Result<Vec<&Table>> {
        let mut tables: Vec<&Table> = self.tables.iter().collect();
        if let Some(wanted) = &options.tables {
            for name in wanted {
                if !self.tables.iter().any(|table| &table.name == name) {
                    return Err(invalid(&format!("the table {name} is not in the run")));
                }
            }
            tables.retain(|table| wanted.contains(&table.name));
        }
        if options.no_shadow {
            // The shadow columns are dropped from the *digest* and from the
            // database: the caller supplies the tables already filtered.
            return Err(invalid(
                "--no-shadow is applied by the caller, which builds the tables without the __src_* columns",
            ));
        }
        tables.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(tables)
    }

    /// The logical hash of H-137.
    pub fn logical_hash(&self, options: &MaterializeOptions) -> Result<Hash> {
        let mut digests: BTreeMap<String, String> = BTreeMap::new();
        for table in self.selected(options)? {
            digests.insert(table.name.clone(), table.digest()?.to_b3());
        }
        let value = serde_json::to_value(&digests)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("materialize"))?;
        let bytes = crucible_core::jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("materialize"))?;
        Ok(Hash::of(&bytes))
    }

    /// The statements that create the database, in order.
    pub fn statements(&self, options: &MaterializeOptions) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for table in self.selected(options)? {
            out.push(table.ddl()?);
            for row in table.ordered_rows()? {
                out.push(table.insert(row)?);
            }
        }
        for view in &self.views {
            out.push(view.ddl());
        }
        Ok(out)
    }
}

/// Writes the database, encrypted with SQLCipher.
///
/// **A build without SQLCipher refuses.** Writing the database unencrypted
/// would put PHI at rest outside the encryption of docs/14 §4; the caller gets
/// a typed error instead (IMPLEMENTATION_NOTES.md D-156).
pub fn write_sqlite(
    path: &std::path::Path,
    key: &[u8; 32],
    materialization: &Materialization,
    options: &MaterializeOptions,
) -> Result<()> {
    let _ = (path, key, materialization, options);
    #[cfg(not(feature = "sqlcipher"))]
    {
        Err(refused(
            "this build has no SQLCipher, and the materialization is never written unencrypted",
        ))
    }
    #[cfg(feature = "sqlcipher")]
    {
        write_sqlcipher(path, key, materialization, options)
    }
}

#[cfg(feature = "sqlcipher")]
fn write_sqlcipher(
    path: &std::path::Path,
    key: &[u8; 32],
    materialization: &Materialization,
    options: &MaterializeOptions,
) -> Result<()> {
    use rusqlite::Connection;
    let connection = Connection::open(path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("materialize: the database"))?;
    // `PRAGMA key` is the first operation (docs/12 §5.4).
    let hex: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    connection
        .execute_batch(&format!("PRAGMA key = \"x'{hex}'\";"))
        .map_err(|_| {
            CrucibleError::new(ErrorCode::Crypto).with_address("materialize: PRAGMA key")
        })?;
    // The library linked is SQLCipher: plain SQLite answers no row here.
    let version: String = connection
        .query_row("PRAGMA cipher_version;", [], |row| row.get(0))
        .map_err(|_| {
            CrucibleError::new(ErrorCode::Crypto)
                .with_address("materialize: the SQLite library is not SQLCipher")
        })?;
    if version.trim().is_empty() {
        return Err(CrucibleError::new(ErrorCode::Crypto)
            .with_address("materialize: the SQLite library is not SQLCipher"));
    }
    for statement in materialization.statements(options)? {
        connection.execute_batch(&statement).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("materialize: a statement")
        })?;
    }
    connection.close().map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("materialize: the database cannot be closed")
    })?;
    // What reached the disk is checked, not assumed: an unencrypted SQLite
    // file starts with its plain header.
    let mut header = [0u8; 16];
    let mut file = std::fs::File::open(path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("materialize: the database"))?;
    std::io::Read::read_exact(&mut file, &mut header)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("materialize: the database"))?;
    if &header == b"SQLite format 3\0" {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(CrucibleError::new(ErrorCode::Crypto)
            .with_address("materialize: the database was written unencrypted and is removed"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
