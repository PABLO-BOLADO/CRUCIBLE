//! `goto`: an address from `addr` or from `key` (docs/02 §B.7, §B.8,
//! docs/20 §7.2).
//!
//! * An address is valid **within one extract**: an address qualified with
//!   another extract is refused with the explicit message of docs/02 §B.7.
//! * A key is looked up in the extract's keymap, which stores only the keyed
//!   digest of the key and the row (docs/02 §B.8): whoever searches already
//!   knows the key, and the index reveals none.
//!
//! `goto` returns an address and its block, never a cell value.

use crucible_core::canonical::{composite_key, RawValue};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{DigestKeys, Hash};
use crucible_core::ids::{block_id, block_of_row, col_to_letters, resolve_in_extract, CellAddr};
use crucible_core::parquet::{self, Values};
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::extract::{self, ExtractManifest, FileRef};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The directory of an extract under a project.
pub fn extract_dir(data_root: &Path, project_id: &str, extract_hash: &Hash) -> PathBuf {
    data_root
        .join("projects")
        .join(project_id)
        .join("extracts")
        .join(extract_hash.to_hex())
}

/// Loads the manifest of an extract and checks that it hashes to the digest the
/// caller named.
pub fn load_manifest(
    data_root: &Path,
    project_id: &str,
    extract_hash: &Hash,
) -> Result<(PathBuf, ExtractManifest)> {
    let directory = extract_dir(data_root, project_id, extract_hash);
    let manifest = extract::read_manifest(&directory)?;
    let hash = extract::manifest_hash(&manifest)?;
    if hash != *extract_hash || manifest.extract_hash != extract_hash.to_b3() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address("extract: the manifest does not hash to its extract_hash"));
    }
    if manifest.project_id != project_id {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address(format!(
                "extract {} does not belong to project {project_id}",
                extract_hash.to_b3()
            )));
    }
    Ok((directory, manifest))
}

/// Reads a file of an extract and checks its plain digest against the manifest.
pub fn read_verified(directory: &Path, file: &FileRef) -> Result<Vec<u8>> {
    let bytes = std::fs::read(directory.join(&file.path)).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("extract: a file is missing")
    })?;
    if Hash::of(&bytes).to_b3() != file.plain_b3 {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::HashMismatch)
            .with_address(format!("extract: {} does not match its digest", file.path)));
    }
    Ok(bytes)
}

/// Resolves `DM!C3105` or `b3:…/DM!C3105` against the extract of the run.
pub fn resolve_address(
    data_root: &Path,
    project_id: &str,
    extract_hash: &Hash,
    text: &str,
) -> Result<Value> {
    let (object_name, addr) = resolve_in_extract(extract_hash, text)?;
    let (_directory, manifest) = load_manifest(data_root, project_id, extract_hash)?;
    let (index, object) = object_of(&manifest, &object_name)?;
    if addr.row >= object.rows {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("goto: the row is not in the object"));
    }
    if usize::from(addr.col) >= object.columns.len() {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("goto: the column is not in the object"));
    }
    Ok(answer(extract_hash, &manifest, &object_name, index, addr))
}

/// Resolves `<object>.<Column>=<literal>` (or `<object>.<C1>+<C2>=<v1>+<v2>`)
/// through the extract's keymap (docs/02 §B.8).
pub fn resolve_key(
    data_root: &Path,
    project_id: &str,
    extract_hash: &Hash,
    key: &[u8; 32],
    spec: &str,
) -> Result<Value> {
    let invalid = || {
        CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("goto: --key is <object>.<Column>=<literal>")
    };
    let (left, right) = spec.split_once('=').ok_or_else(invalid)?;
    let (object_name, letters) = left.split_once('.').ok_or_else(invalid)?;
    let columns: Vec<&str> = letters.split('+').collect();
    let literals: Vec<&str> = right.split('+').collect();
    if columns.is_empty() || columns.len() != literals.len() {
        return Err(invalid());
    }
    let name = columns.join("+");

    let (directory, manifest) = load_manifest(data_root, project_id, extract_hash)?;
    let (index, object) = object_of(&manifest, object_name)?;
    let file = object.keymaps.get(&name).ok_or_else(|| {
        CrucibleError::new(ErrorCode::InvalidArgument)
            .with_reason(ReasonCode::LookupUnresolved)
            .with_address(format!(
                "goto: {object_name}.{name} is not a candidate key of the extract"
            ))
    })?;
    let bytes = read_verified(&directory, file)?;
    let table = parquet::read(&bytes)?;
    let hashes = match table.column("key_hash").map(|column| &column.values) {
        Some(Values::ByteArray(values)) => values,
        _ => {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("keymap: its key_hash column is not BINARY"))
        }
    };
    let rows = match table.column("row").map(|column| &column.values) {
        Some(Values::Int64(values)) => values,
        _ => {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("keymap: its row column is not INT64"))
        }
    };
    if hashes.len() != rows.len() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("keymap: its two columns have different lengths"));
    }

    let components: Vec<RawValue> = literals
        .iter()
        .map(|literal| RawValue::Text((*literal).to_string()))
        .collect();
    let composite = composite_key(&components).map_err(|_| {
        CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("goto: the literal has no comparison form")
    })?;
    let wanted = DigestKeys::from_project_key(key).key_hash(&composite);
    let position = hashes
        .binary_search_by(|candidate| candidate.as_slice().cmp(wanted.as_bytes()))
        .map_err(|_| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_reason(ReasonCode::LookupUnresolved)
                .with_address("goto: no row has that key")
        })?;
    let row = u64::try_from(rows[position]).map_err(|_| {
        CrucibleError::new(ErrorCode::InvariantBroken).with_address("keymap: a negative row")
    })?;
    let col = object
        .columns
        .iter()
        .find(|column| column.letter == columns[0])
        .map(|column| column.ordinal)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("goto: the column is not in the object")
        })?;
    let addr = CellAddr {
        object: 0,
        row,
        col,
    };
    let mut answer = answer(extract_hash, &manifest, object_name, index, addr);
    if let Some(object) = answer.as_object_mut() {
        object.insert("key_hash".to_string(), json!(wanted.to_b3()));
    }
    Ok(answer)
}

fn object_of<'a>(
    manifest: &'a ExtractManifest,
    name: &str,
) -> Result<(u16, &'a extract::ObjectManifest)> {
    let index = manifest
        .objects
        .iter()
        .position(|object| object.name == name)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address(format!("goto: the extract has no object {name}"))
        })?;
    let object = &manifest.objects[index];
    Ok((index as u16, object))
}

fn answer(
    extract_hash: &Hash,
    manifest: &ExtractManifest,
    object_name: &str,
    object_index: u16,
    addr: CellAddr,
) -> Value {
    let machine = CellAddr {
        object: object_index,
        row: addr.row,
        col: addr.col,
    };
    let block = block_of_row(addr.row, manifest.rows_per_block);
    json!({
        "extract_hash": extract_hash.to_b3(),
        "object": object_name,
        "object_index": object_index,
        "address": addr.to_text(object_name),
        "qualified_address": format!("{}/{}", extract_hash.to_b3(), addr.to_text(object_name)),
        "machine_address": crucible_core::b64::hex_lower(&machine.to_be_bytes()),
        "row": addr.row,
        "col": addr.col,
        "column": col_to_letters(addr.col),
        "block": block_id(object_name, block),
        "rows_per_block": manifest.rows_per_block,
    })
}
