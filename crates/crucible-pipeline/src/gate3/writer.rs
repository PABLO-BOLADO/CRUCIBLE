//! The block writer of GATE 3 (docs/04 §3.2): `B/blocks/` and `B/held/`.
//!
//! ```text
//! read from the extract -> transform -> ORDER BY total key -> write tmp
//! -> read statistics from the writer itself -> hash -> tranche manifest
//! -> atomic rename -> fsync
//! ```
//!
//! * **File unit = tranche:** `B/blocks/<form>/<source>/<block>/<profile>.parquet`,
//!   each with its manifest. The block is numbered **per source object**, so the
//!   source object is in the path and an `object_union` never collides.
//! * **Rows that do not reach B** go to
//!   `B/held/<form>/<source>/<block>.parquet` with their ordinal, their
//!   disposition and their reason.
//! * **Sealing unit = block:** the block manifest is written when all its
//!   tranches have a verdict from both auditors.
//!
//! The file is written to `tmp` and **renamed atomically**, so an interrupted
//! run leaves either the previous tranche or nothing: GATE 3 is resumable
//! (test 6) and a failure loses at most one tranche.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::{Hash, PlainHasher};
use crucible_core::parquet::{write, Column, ColumnType, Values, WriteOptions};

use super::tranche::{tranches_of, BlockManifest, TrancheManifest};
use super::transform::{BRow, HeldRow, PairOutcome};

/// The directory of the run's B artifacts.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The root of the run (`runs/<run>/`).
    pub root: PathBuf,
}

impl Layout {
    /// A layout under a root.
    pub fn new(root: impl Into<PathBuf>) -> Layout {
        Layout { root: root.into() }
    }

    /// `B/blocks/<form>/<source>/<block>/<profile>.parquet`.
    pub fn tranche_path(&self, form: &str, source: &str, block: u32, profile: &str) -> PathBuf {
        self.root
            .join("B")
            .join("blocks")
            .join(form)
            .join(source)
            .join(block.to_string())
            .join(format!("{profile}.parquet"))
    }

    /// The manifest of a tranche, next to its file.
    pub fn tranche_manifest_path(
        &self,
        form: &str,
        source: &str,
        block: u32,
        profile: &str,
    ) -> PathBuf {
        self.root
            .join("B")
            .join("blocks")
            .join(form)
            .join(source)
            .join(block.to_string())
            .join(format!("{profile}.manifest.json"))
    }

    /// `B/held/<form>/<source>/<block>.parquet`.
    pub fn held_path(&self, form: &str, source: &str, block: u32) -> PathBuf {
        self.root
            .join("B")
            .join("held")
            .join(form)
            .join(source)
            .join(format!("{block}.parquet"))
    }

    /// The manifest of a block.
    pub fn block_manifest_path(&self, form: &str, source: &str, block: u32) -> PathBuf {
        self.root
            .join("B")
            .join("blocks")
            .join(form)
            .join(source)
            .join(format!("{block}.manifest.json"))
    }
}

/// What one block writer call produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    /// The manifests of the tranches written.
    pub tranches: Vec<TrancheManifest>,
    /// The manifest of the block, when it was sealed.
    pub block: Option<BlockManifest>,
    /// The relative paths written, in order.
    pub paths: Vec<String>,
}

/// Writes the tranches of a pair and the held rows of a block.
///
/// The rows of a tranche are ordered by the **total key** of B (the structural
/// key and the identity), so the file is a pure function of its inputs.
pub fn write_pair(
    layout: &Layout,
    outcome: &PairOutcome,
    rows_per_block: u64,
    plan_hash: &str,
    policy_hash: &str,
    exec_hash: &str,
) -> Result<Written, CrucibleError> {
    let (source, form) = split_pair(&outcome.pair);
    // The width of the source table. The control totals know it (cells = rows
    // × columns); a synthetic outcome without totals falls back to the source
    // columns a row consumed.
    let source_columns = if outcome.totals.a_rows > 0
        && outcome.totals.a_cells.is_multiple_of(outcome.totals.a_rows)
    {
        outcome.totals.a_cells / outcome.totals.a_rows
    } else {
        outcome
            .rows
            .first()
            .map(|row| {
                row.shadow
                    .keys()
                    .filter(|key| {
                        key.starts_with("__src_")
                            && !matches!(
                                *key,
                                "__src_object" | "__src_row" | "__src_idx" | "__src_constant"
                            )
                    })
                    .count() as u64
            })
            .unwrap_or(0)
    };
    let manifests = tranches_of(
        outcome,
        rows_per_block,
        plan_hash,
        policy_hash,
        exec_hash,
        source_columns,
    );
    let mut written = Written::default();

    // The rows of each tranche, in the order of its manifest.
    let mut by_key: BTreeMap<(u32, String), Vec<&BRow>> = BTreeMap::new();
    for row in &outcome.rows {
        let ordinal: u64 = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        let block = (ordinal / rows_per_block.max(1)) as u32;
        by_key
            .entry((block, row.profile.as_str().to_string()))
            .or_default()
            .push(row);
    }

    let mut blocks: BTreeMap<u32, Vec<TrancheManifest>> = BTreeMap::new();
    for manifest in &manifests {
        let mut rows = by_key
            .remove(&(manifest.block, manifest.profile.clone()))
            .unwrap_or_default();
        rows.sort_by(|left, right| {
            left.key
                .identity()
                .cmp(&right.key.identity())
                .then_with(|| left.b_id.cmp(&right.b_id))
        });
        let path = layout.tranche_path(&form, &source, manifest.block, &manifest.profile);
        let columns = columns_of(&rows);
        write_atomic(&path, &columns)?;
        written.paths.push(relative(layout, &path));
        let manifest_path =
            layout.tranche_manifest_path(&form, &source, manifest.block, &manifest.profile);
        write_json(&manifest_path, manifest)?;
        written.paths.push(relative(layout, &manifest_path));
        blocks
            .entry(manifest.block)
            .or_default()
            .push(manifest.clone());
    }

    // The held rows of every block of the pair.
    let mut held_by_block: BTreeMap<u32, Vec<&HeldRow>> = BTreeMap::new();
    for held in &outcome.held {
        let block = (held.row_ordinal / rows_per_block.max(1)) as u32;
        held_by_block.entry(block).or_default().push(held);
    }
    for (block, rows) in held_by_block {
        let path = layout.held_path(&form, &source, block);
        let columns = held_columns(&rows);
        write_atomic(&path, &columns)?;
        written.paths.push(relative(layout, &path));
        blocks.entry(block).or_default();
    }

    // A block is sealed only when every tranche has a verdict from both
    // auditors; the caller passes that through `seal`.
    written.tranches = manifests;
    Ok(written)
}

/// Seals the blocks of a written pair and writes their manifests.
pub fn seal(
    layout: &Layout,
    outcome: &PairOutcome,
    written: &Written,
    both_verdicts: bool,
) -> Result<Vec<BlockManifest>, CrucibleError> {
    let (source, form) = split_pair(&outcome.pair);
    let mut by_block: BTreeMap<u32, Vec<TrancheManifest>> = BTreeMap::new();
    for manifest in &written.tranches {
        by_block
            .entry(manifest.block)
            .or_default()
            .push(manifest.clone());
    }
    let mut out = Vec::new();
    for (block, tranches) in by_block {
        let manifest = super::tranche::seal_block(
            &outcome.pair,
            &form,
            &source,
            block,
            tranches,
            both_verdicts,
        );
        let path = layout.block_manifest_path(&form, &source, block);
        write_json(&path, &manifest)?;
        out.push(manifest);
    }
    Ok(out)
}

/// The columns of a tranche file: the structural key, the items and the shadow
/// columns, in a fixed order.
fn columns_of(rows: &[&BRow]) -> Vec<Column> {
    let mut item_names: Vec<String> = Vec::new();
    let mut shadow_names: Vec<String> = Vec::new();
    for row in rows {
        for name in row.items.keys() {
            if !item_names.iter().any(|known| known == name) {
                item_names.push(name.to_string());
            }
        }
        for name in row.shadow.keys() {
            if !shadow_names.iter().any(|known| known == name) {
                shadow_names.push(name.to_string());
            }
        }
    }
    item_names.sort();
    shadow_names.sort();

    let mut columns = Vec::new();
    columns.push(text_column(
        "b_id",
        rows.iter().map(|row| row.b_id.clone()).collect(),
    ));
    for (name, value) in [
        ("site", 0usize),
        ("subject", 1),
        ("event_group", 2),
        ("event", 4),
        ("form", 6),
        ("item_group", 8),
    ] {
        columns.push(text_column(
            name,
            rows.iter()
                .map(|row| match value {
                    0 => row.key.site.clone(),
                    1 => row.key.subject.clone(),
                    2 => row.key.event_group.clone(),
                    4 => row.key.event.clone(),
                    6 => row.key.form.clone(),
                    _ => row.key.item_group.clone(),
                })
                .collect(),
        ));
    }
    for (name, value) in [
        ("event_group_seq", 3usize),
        ("form_seq", 7),
        ("item_group_seq", 9),
    ] {
        columns.push(Column {
            name: name.to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(
                rows.iter()
                    .map(|row| match value {
                        3 => row.key.event_group_seq as i32,
                        7 => row.key.form_seq as i32,
                        _ => row.key.item_group_seq as i32,
                    })
                    .collect(),
            ),
        });
    }
    for name in &item_names {
        columns.push(text_column(
            name,
            rows.iter()
                .map(|row| row.items.get(name).unwrap_or_default().to_string())
                .collect(),
        ));
    }
    for name in &shadow_names {
        columns.push(text_column(
            name,
            rows.iter()
                .map(|row| row.shadow.get(name).unwrap_or_default().to_string())
                .collect(),
        ));
    }
    columns
}

/// The columns of a held file: the ordinal, the disposition and the reasons.
fn held_columns(rows: &[&HeldRow]) -> Vec<Column> {
    let mut columns = Vec::new();
    columns.push(Column {
        name: "row_ordinal".to_string(),
        ty: ColumnType::Int64,
        values: Values::Int64(rows.iter().map(|row| row.row_ordinal as i64).collect()),
    });
    columns.push(text_column(
        "disposition",
        rows.iter()
            .map(|row| row.held.as_str().to_string())
            .collect(),
    ));
    columns.push(text_column(
        "reasons",
        rows.iter()
            .map(|row| {
                row.defects
                    .iter()
                    .map(|defect| defect.reason.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect(),
    ));
    columns.push(text_column(
        "raw_digest",
        rows.iter().map(|row| row.raw_digest.clone()).collect(),
    ));
    columns
}

/// A `BYTE_ARRAY` column.
fn text_column(name: &str, values: Vec<String>) -> Column {
    Column {
        name: name.to_string(),
        ty: ColumnType::ByteArray,
        values: Values::ByteArray(values.into_iter().map(|v| v.into_bytes()).collect()),
    }
}

/// Writes a Parquet file to `path` through a temporary file and an atomic
/// rename, so an interrupted run leaves either the previous file or nothing.
fn write_atomic(path: &Path, columns: &[Column]) -> Result<(), CrucibleError> {
    let bytes = write(columns, &WriteOptions::default())
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("gate3: the Parquet writer"))?;
    write_bytes_atomic(path, &bytes)
}

/// Writes bytes to `path` through a temporary file, a flush and an atomic
/// rename.
fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), CrucibleError> {
    crate::atomic::write_atomic(path, bytes)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("gate3: the block file"))
}

/// Writes a JSON document atomically.
fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), CrucibleError> {
    let json: Vec<u8> = crucible_core::jcs::to_value(value)
        .ok()
        .and_then(|value| crucible_core::jcs::jcs(&value).ok())
        .unwrap_or_default();
    write_bytes_atomic(path, &json)
}

/// The path relative to the root of the run, with `/` separators.
fn relative(layout: &Layout, path: &Path) -> String {
    path.strip_prefix(&layout.root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// `<table>→<target>` split into its two names.
fn split_pair(pair: &str) -> (String, String) {
    let mut parts = pair.split('\u{2192}');
    let source = parts.next().unwrap_or_default().to_string();
    let form = parts.next().unwrap_or_default().to_string();
    (source, form)
}

/// The digest of the files a block writer call wrote, in path order.
pub fn digest(written: &Written) -> Hash {
    let mut hasher = PlainHasher::new();
    for path in &written.paths {
        hasher.update(path.as_bytes());
        hasher.update(&[0u8]);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate3::transform::{ControlTotals, Held, Profile, StructuralKey};

    fn row(ordinal: u64, profile: Profile) -> BRow {
        BRow {
            b_id: format!("DM#DM:{ordinal}.0"),
            key: StructuralKey {
                site: "001".to_string(),
                subject: format!("S{ordinal}"),
                event_group: "SCR".to_string(),
                event_group_seq: 1,
                event: "SCR".to_string(),
                form: "DM".to_string(),
                form_seq: 1,
                item_group: "DM".to_string(),
                item_group_seq: 1,
            },
            items: [("AGE".to_string(), "42".to_string())]
                .into_iter()
                .collect(),
            profile,
            multiplexed: false,
            shadow: [
                ("__src_object".to_string(), "DM".to_string()),
                ("__src_row".to_string(), ordinal.to_string()),
                ("__src_idx".to_string(), "0".to_string()),
            ]
            .into_iter()
            .collect(),
            defects: Vec::new(),
        }
    }

    fn outcome() -> PairOutcome {
        PairOutcome {
            skipped: Vec::new(),
            pair: "DM\u{2192}DM".to_string(),
            rows: vec![row(0, Profile::T1), row(1, Profile::T5)],
            held: vec![HeldRow {
                row_ordinal: 1,
                held: Held::PendingDecision,
                defects: Vec::new(),
                raw_digest: "b3:x".to_string(),
            }],
            by_profile: BTreeMap::new(),
            totals: ControlTotals::default(),
            rows_digest: String::new(),
        }
    }

    #[test]
    fn the_layout_names_the_form_the_source_the_block_and_the_profile() {
        let layout = Layout::new("C:/run");
        let path = layout.tranche_path("LB", "LBLOC", 0, "T1");
        assert!(path.ends_with("B/blocks/LB/LBLOC/0/T1.parquet"));
        // An `object_union` never collides: the source object is in the path.
        let other = layout.tranche_path("LB", "LB", 0, "T1");
        assert_ne!(path, other);
        assert!(layout
            .held_path("LB", "LBLOC", 0)
            .ends_with("B/held/LB/LBLOC/0.parquet"));
    }

    #[test]
    fn a_tranche_file_is_written_and_read_back() {
        let dir = std::env::temp_dir().join("crucible-gate3-writer");
        let _ = std::fs::remove_dir_all(&dir);
        let layout = Layout::new(&dir);
        let written = write_pair(&layout, &outcome(), 1_000_000, "b3:p", "b3:pol", "b3:exec")
            .expect("the block is written");
        assert_eq!(written.tranches.len(), 2, "one tranche per profile");
        for path in &written.paths {
            assert!(dir.join(path).exists(), "{path} is on disk");
        }
        let bytes = std::fs::read(layout.tranche_path("DM", "DM", 0, "T1")).expect("the file");
        let file = crucible_core::parquet::read(&bytes).expect("the file reads back");
        assert_eq!(file.num_rows, 1);
        let age = file.column("AGE").expect("the item column");
        assert_eq!(age.values.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_held_rows_are_written_with_their_reason() {
        let dir = std::env::temp_dir().join("crucible-gate3-held");
        let _ = std::fs::remove_dir_all(&dir);
        let layout = Layout::new(&dir);
        write_pair(&layout, &outcome(), 1_000_000, "b3:p", "b3:pol", "b3:exec")
            .expect("the block is written");
        let bytes = std::fs::read(layout.held_path("DM", "DM", 0)).expect("the held file");
        let file = crucible_core::parquet::read(&bytes).expect("the file reads back");
        assert_eq!(file.num_rows, 1);
        let disposition = file.column("disposition").expect("the disposition");
        assert_eq!(
            disposition.values,
            Values::ByteArray(vec![b"pending_decision".to_vec()])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_twice_gives_the_same_bytes() {
        let dir = std::env::temp_dir().join("crucible-gate3-twice");
        let _ = std::fs::remove_dir_all(&dir);
        let layout = Layout::new(&dir);
        write_pair(&layout, &outcome(), 1_000_000, "b3:p", "b3:pol", "b3:exec").expect("first");
        let first = std::fs::read(layout.tranche_path("DM", "DM", 0, "T1")).expect("first file");
        write_pair(&layout, &outcome(), 1_000_000, "b3:p", "b3:pol", "b3:exec").expect("second");
        let second = std::fs::read(layout.tranche_path("DM", "DM", 0, "T1")).expect("second file");
        assert_eq!(first, second, "the writer is a pure function of its inputs");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_block_is_sealed_only_with_both_verdicts() {
        let dir = std::env::temp_dir().join("crucible-gate3-seal");
        let _ = std::fs::remove_dir_all(&dir);
        let layout = Layout::new(&dir);
        let written = write_pair(&layout, &outcome(), 1_000_000, "b3:p", "b3:pol", "b3:exec")
            .expect("the block is written");
        let open = seal(&layout, &outcome(), &written, false).expect("the manifest is written");
        assert!(open.iter().all(|block| !block.sealed));
        let sealed = seal(&layout, &outcome(), &written, true).expect("the manifest is written");
        assert!(sealed.iter().all(|block| block.sealed));
        assert_eq!(open[0].merkle_root, sealed[0].merkle_root);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
