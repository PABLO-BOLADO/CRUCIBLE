//! The extract diff by key (docs/22 §4.2, H-106).
//!
//! A re-extraction with `--previous` compares the new extract with the
//! previous one of the same project, object by object. Both use the project
//! key, so their key hashes and RAW digests are comparable.
//!
//! | Class | Condition |
//! | --- | --- |
//! | `ADDED` | the key is in the new extract and not in the previous one |
//! | `REMOVED` | the key is in the previous extract and not in the new one |
//! | `CHANGED` | it is in both and the RAW digest of the row differs |
//! | `UNCHANGED` | it is in both with the same RAW digest |
//!
//! An object is compared **by key** when both extracts declare the same
//! unique key and wrote its keymap. Otherwise the identity of a row is the
//! complete RAW row: a change shows as one `REMOVED` plus one `ADDED`, and
//! the object says `keyed: false`.
//!
//! The diff carries no value: counts, and the key hashes of the rows that are
//! not `UNCHANGED`, which a delta run (§4.5) and the decisions carried by key
//! (§4.3) read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::canonical::raw_encode;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{DigestKeys, Hash, Layer};
use crucible_core::ids::col_to_letters;
use crucible_core::parquet::Values;
use serde::{Deserialize, Serialize};

use super::{read_manifest, ExtractManifest, ObjectManifest};

/// Schema tag of the diff.
pub const EXTRACT_DIFF_SCHEMA: &str = "crucible.extract_diff.v1";

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!("extract diff: {what}"))
}

/// The diff of one object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectDiff {
    /// The object.
    pub object: String,
    /// `true` when compared by its declared key.
    pub keyed: bool,
    /// The declared key, when compared by it.
    pub key: Option<Vec<String>>,
    /// Rows of the new extract whose key is new.
    pub added: u64,
    /// Rows of the previous extract whose key is gone.
    pub removed: u64,
    /// Keys in both whose row changed.
    pub changed: u64,
    /// Keys in both whose row is the same.
    pub unchanged: u64,
    /// The key hashes of the `ADDED` rows, sorted (keyed objects only).
    pub added_keys: Vec<String>,
    /// The key hashes of the `REMOVED` rows, sorted (keyed objects only).
    pub removed_keys: Vec<String>,
    /// The key hashes of the `CHANGED` rows, sorted (keyed objects only).
    pub changed_keys: Vec<String>,
}

/// The diff of two extracts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractDiff {
    /// [`EXTRACT_DIFF_SCHEMA`].
    pub schema: String,
    /// The previous extract.
    pub previous: String,
    /// The new extract.
    pub current: String,
    /// Each object of either extract, by name.
    pub objects: Vec<ObjectDiff>,
    /// Sums over the objects.
    pub totals: DiffTotals,
}

/// Sums over the objects.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffTotals {
    /// `ADDED`.
    pub added: u64,
    /// `REMOVED`.
    pub removed: u64,
    /// `CHANGED`.
    pub changed: u64,
    /// `UNCHANGED`.
    pub unchanged: u64,
}

/// The RAW digest of every row of an object, by row ordinal.
fn row_digests(directory: &Path, object: &ObjectManifest, keys: &DigestKeys) -> Result<Vec<Hash>> {
    let width = object.columns.len();
    let mut out = Vec::with_capacity(object.rows as usize);
    for block in &object.blocks {
        let rows = super::blocks::read_snapshot(&directory.join(&block.snapshot.path), width)?;
        for row in rows {
            if row.row_ordinal != out.len() as u64 {
                return Err(broken("the rows of the snapshots are not in order"));
            }
            let cells: Vec<Hash> = row
                .cells
                .iter()
                .map(|cell| keys.cell_digest_raw(&raw_encode(cell)))
                .collect();
            out.push(keys.row_digest(Layer::Raw, &cells));
        }
    }
    if out.len() as u64 != object.rows {
        return Err(broken(
            "an object has fewer rows in its snapshots than declared",
        ));
    }
    Ok(out)
}

/// The name of the keymap of the declared key, as the extraction wrote it.
fn declared_keymap(object: &ObjectManifest) -> Option<(Vec<String>, String)> {
    let names = object.declared_key.clone()?;
    if object.declared_key_unique != Some(true) {
        return None;
    }
    let mut letters = Vec::with_capacity(names.len());
    for name in &names {
        let ordinal = object
            .columns
            .iter()
            .position(|column| &column.name == name)?;
        letters.push(col_to_letters(ordinal as u16));
    }
    let keymap = letters.join("+");
    object
        .keymaps
        .contains_key(&keymap)
        .then_some((names, keymap))
}

/// `key_hash → row ordinal` of a keymap.
fn read_keymap(
    directory: &Path,
    object: &ObjectManifest,
    name: &str,
) -> Result<BTreeMap<Hash, u64>> {
    let file = object
        .keymaps
        .get(name)
        .ok_or_else(|| broken("a keymap is missing"))?;
    let bytes = crate::atrest::read_plain(&directory.join(&file.path))
        .map_err(|_| broken("a keymap cannot be read"))?;
    let table =
        crucible_core::parquet::read(&bytes).map_err(|_| broken("a keymap is not Parquet"))?;
    let hashes = match table.column("key_hash").map(|column| &column.values) {
        Some(Values::ByteArray(values)) => values,
        _ => return Err(broken("a keymap has no key_hash column")),
    };
    let rows = match table.column("row").map(|column| &column.values) {
        Some(Values::Int64(values)) => values,
        _ => return Err(broken("a keymap has no row column")),
    };
    let mut out = BTreeMap::new();
    for (hash, row) in hashes.iter().zip(rows) {
        let bytes: [u8; 32] = hash
            .as_slice()
            .try_into()
            .map_err(|_| broken("a key hash is not 32 bytes"))?;
        if out.insert(Hash::from_bytes(bytes), *row as u64).is_some() {
            return Err(broken("a declared unique key repeats in its keymap"));
        }
    }
    Ok(out)
}

fn compare_object(
    previous: Option<(&Path, &ObjectManifest)>,
    current: Option<(&Path, &ObjectManifest)>,
    keys: &DigestKeys,
) -> Result<ObjectDiff> {
    let name = current
        .or(previous)
        .map(|(_, object)| object.name.clone())
        .unwrap_or_default();
    let mut diff = ObjectDiff {
        object: name,
        keyed: false,
        key: None,
        added: 0,
        removed: 0,
        changed: 0,
        unchanged: 0,
        added_keys: Vec::new(),
        removed_keys: Vec::new(),
        changed_keys: Vec::new(),
    };
    let (Some((old_dir, old)), Some((new_dir, new))) = (previous, current) else {
        diff.added = current.map_or(0, |(_, object)| object.rows);
        diff.removed = previous.map_or(0, |(_, object)| object.rows);
        return Ok(diff);
    };
    let old_digests = row_digests(old_dir, old, keys)?;
    let new_digests = row_digests(new_dir, new, keys)?;
    let keyed = match (declared_keymap(old), declared_keymap(new)) {
        (Some((old_key, old_map)), Some((new_key, new_map))) if old_key == new_key => {
            Some((new_key, old_map, new_map))
        }
        _ => None,
    };
    if let Some((key, old_map, new_map)) = keyed {
        let old_rows = read_keymap(old_dir, old, &old_map)?;
        let new_rows = read_keymap(new_dir, new, &new_map)?;
        diff.keyed = true;
        diff.key = Some(key);
        for (hash, row) in &new_rows {
            match old_rows.get(hash) {
                None => {
                    diff.added += 1;
                    diff.added_keys.push(hash.to_b3());
                }
                Some(old_row) => {
                    let before = old_digests.get(*old_row as usize);
                    let after = new_digests.get(*row as usize);
                    if before.is_none() || after.is_none() {
                        return Err(broken("a keymap points past the rows of its object"));
                    }
                    if before == after {
                        diff.unchanged += 1;
                    } else {
                        diff.changed += 1;
                        diff.changed_keys.push(hash.to_b3());
                    }
                }
            }
        }
        for hash in old_rows.keys() {
            if !new_rows.contains_key(hash) {
                diff.removed += 1;
                diff.removed_keys.push(hash.to_b3());
            }
        }
        return Ok(diff);
    }
    // No common unique key: the identity is the complete RAW row.
    let mut remaining: BTreeMap<Hash, u64> = BTreeMap::new();
    for digest in &old_digests {
        *remaining.entry(*digest).or_insert(0) += 1;
    }
    for digest in &new_digests {
        match remaining.get_mut(digest) {
            Some(count) if *count > 0 => {
                *count -= 1;
                diff.unchanged += 1;
            }
            _ => diff.added += 1,
        }
    }
    diff.removed = remaining.values().sum();
    Ok(diff)
}

/// Compares two extracts of one project (docs/22 §4.2). The two hashes are
/// the `extract_hash` of each directory, recorded in the diff.
pub fn diff(
    previous: &Path,
    current: &Path,
    hashes: (&str, &str),
    project_key: &[u8; 32],
) -> Result<ExtractDiff> {
    let keys = DigestKeys::from_project_key(project_key);
    let old: ExtractManifest = read_manifest(previous)?;
    let new: ExtractManifest = read_manifest(current)?;
    let by_name = |manifest: &ExtractManifest| -> BTreeMap<String, ObjectManifest> {
        manifest
            .objects
            .iter()
            .map(|object| (object.name.clone(), object.clone()))
            .collect()
    };
    let old_objects = by_name(&old);
    let new_objects = by_name(&new);
    let names: BTreeSet<&String> = old_objects.keys().chain(new_objects.keys()).collect();
    let mut objects = Vec::with_capacity(names.len());
    let mut totals = DiffTotals::default();
    for name in names {
        let object = compare_object(
            old_objects.get(name).map(|object| (previous, object)),
            new_objects.get(name).map(|object| (current, object)),
            &keys,
        )?;
        totals.added += object.added;
        totals.removed += object.removed;
        totals.changed += object.changed;
        totals.unchanged += object.unchanged;
        objects.push(object);
    }
    Ok(ExtractDiff {
        schema: EXTRACT_DIFF_SCHEMA.to_string(),
        previous: hashes.0.to_string(),
        current: hashes.1.to_string(),
        objects,
        totals,
    })
}
