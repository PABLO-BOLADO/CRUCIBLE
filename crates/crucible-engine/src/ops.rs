//! Operations of W6 and W7: key rotation, backup and restore of a data root,
//! and the purge the close act declares (docs/14 §4.3, §12; docs/22 §6.5).
//!
//! * **`key.rotate`** generates a new age data key for a project, re-encrypts
//!   every `.age` file of the project from the old key to the new one, stores
//!   the new key wrapped by the KEK and returns the fingerprints; the host
//!   records `DATA_KEY_ROTATED`.
//! * **`backup.create`** writes one archive file with a signed, hashed manifest
//!   (the files of the data root except the regenerable ones; docs/14 §12.1).
//! * **`backup.restore`** verifies the manifest and every file, restores into a
//!   new empty folder and runs `audit verify` on each restored project before
//!   recording `RESTORE_VERIFIED` (docs/14 §12.2).
//! * **`purge.execute`** executes the purge declared by the latest close act
//!   once the project is `CLOSED`: it keeps exactly what docs/14 §4.1 retains
//!   and deletes the rest, returning the list of deleted paths and their
//!   hashes for the `PURGE_EXECUTED` event.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use crucible_core::age::Identity;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::jcs;
use crucible_core::taxonomy::{ChainName, EventKind};
use crucible_ledger::sign::SigningKey;
use crucible_ledger::EventDraft;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn io(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(what)
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken).with_address(what)
}

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
        .with_address(what)
}

// ---------------------------------------------------------------------------
// Key rotation (W6)
// ---------------------------------------------------------------------------

/// What `key.rotate` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationOutcome {
    /// Fingerprint of the old data key (never the key).
    pub old_fingerprint: String,
    /// Fingerprint of the new data key.
    pub new_fingerprint: String,
    /// Files re-encrypted with the new key.
    pub files: u64,
    /// Plaintext bytes re-encrypted.
    pub bytes: u64,
}

/// Rotates the project data key: re-wraps every encrypted project file under a
/// fresh age identity and stores the new identity wrapped by the KEK.
pub fn rotate_project_data_key(data_root: &Path, project_id: &str) -> Result<RotationOutcome> {
    let old = crate::keys::load_data_identity(data_root, project_id)?
        .ok_or_else(|| refused("key.rotate: the project has no data key"))?;
    let new = Identity::generate();
    let project_dir = data_root.join("projects").join(project_id);
    let mut files = Vec::new();
    collect_files(&project_dir, &mut files)?;
    files.sort();
    let mut count = 0u64;
    let mut bytes = 0u64;
    for path in &files {
        let relative = path
            .strip_prefix(&project_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        // The certified archive is encrypted to the archive identity, not to
        // the project data key (docs/14 §4.3); it is left untouched.
        if relative == "archive" || relative.starts_with("archive/") {
            continue;
        }
        let ciphertext =
            std::fs::read(path).map_err(|_| io("key.rotate: a file cannot be read"))?;
        if !crucible_pipeline::atrest::is_age(&ciphertext) {
            continue;
        }
        let plaintext =
            crucible_pipeline::atrest::decrypt_bytes(&old, &ciphertext).map_err(|_| {
                invalid(&format!(
                    "key.rotate: {relative} does not open with the current data key"
                ))
            })?;
        crucible_pipeline::atrest::write_encrypted(path, &new, &plaintext)?;
        count += 1;
        bytes += plaintext.len() as u64;
    }
    crate::keys::store_data_identity(data_root, project_id, &new)?;
    crucible_pipeline::atrest::register_key(&project_dir, &new);
    Ok(RotationOutcome {
        old_fingerprint: crate::keys::data_key_fingerprint(&old),
        new_fingerprint: crate::keys::data_key_fingerprint(&new),
        files: count,
        bytes,
    })
}

fn collect_files(directory: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Backup and restore (W7)
// ---------------------------------------------------------------------------

/// Magic line of a backup archive.
pub const BACKUP_MAGIC: &[u8] = b"CRUCIBLE-BACKUP-V1\n";
/// Schema tag of the backup manifest.
pub const BACKUP_SCHEMA: &str = "crucible.backup.v1";
/// The schema of the backup manifest, compiled into the engine.
pub const BACKUP_SCHEMA_JSON: &str = include_str!("../../../schemas/backup.v1.json");

/// One file of the backup manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupFile {
    /// Relative path with `/` separators.
    pub path: String,
    /// Size in bytes.
    pub bytes: u64,
    /// BLAKE3 digest of the file.
    pub b3: String,
}

/// The signed manifest stored in a backup archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    /// `crucible.backup.v1`.
    pub schema: String,
    /// Time the backup was taken (metadata).
    pub created_unix_ms: i64,
    /// Head of each project chain at the time of the backup.
    pub chain_heads: BTreeMap<String, String>,
    /// Files, sorted by path.
    pub files: Vec<BackupFile>,
    /// Digest of the JCS of `files`.
    pub files_root: String,
    /// Public signing key of the installation that took the backup.
    pub signing_public_key: String,
}

/// Result of `backup.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupOutcome {
    /// Path of the archive file.
    pub path: String,
    /// Digest of the sealed manifest (without its signature field).
    pub manifest_hash: String,
    /// Files copied.
    pub files: u64,
    /// Bytes copied.
    pub bytes: u64,
}

/// Result of `backup.restore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreOutcome {
    /// Folder restored into.
    pub target: String,
    /// Digest of the backup manifest.
    pub manifest_hash: String,
    /// Files restored.
    pub files: u64,
    /// Projects whose `audit verify` passed.
    pub projects: Vec<String>,
    /// Events appended (`RESTORE_VERIFIED`).
    pub events: Vec<String>,
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn is_regenerable(relative: &str) -> bool {
    if relative == "tmp" || relative.starts_with("tmp/") {
        return true;
    }
    let parts: Vec<&str> = relative.split('/').collect();
    if let Some(index) = parts.iter().position(|part| *part == "runs") {
        if let Some(rest) = parts.get(index + 2) {
            if *rest == "state" || *rest == "materialized" {
                return true;
            }
        }
    }
    relative.ends_with(".tmp")
}

fn walk_files(directory: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = std::fs::read_dir(directory).map_err(|_| io("a directory cannot be read"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Creates a backup archive of `data_root` at `output`.
pub fn create_backup(
    data_root: &Path,
    output: &Path,
    signing_key: &SigningKey,
) -> Result<BackupOutcome> {
    if !data_root.is_dir() {
        return Err(refused("backup.create: the data root is not a directory"));
    }
    let output_normalized = output.to_string_lossy().replace('/', "\\").to_lowercase();
    let mut all = Vec::new();
    walk_files(data_root, &mut all)?;
    all.sort();
    let mut files = Vec::new();
    let mut by_path: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for path in all {
        let relative = relative_path(data_root, &path);
        if is_regenerable(&relative) {
            continue;
        }
        if path.to_string_lossy().replace('/', "\\").to_lowercase() == output_normalized {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|_| io("backup: a file cannot be read"))?;
        files.push(BackupFile {
            path: relative.clone(),
            bytes: bytes.len() as u64,
            b3: Hash::of(&bytes).to_b3(),
        });
        by_path.insert(relative, bytes);
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    let files_value = jcs::to_value(&files).map_err(|_| invalid("backup: the file list"))?;
    let files_bytes = jcs::jcs(&files_value).map_err(|_| invalid("backup: the file list"))?;
    let files_root = Hash::of(&files_bytes).to_b3();
    let mut chain_heads = BTreeMap::new();
    if let Ok(entries) = std::fs::read_dir(data_root.join("projects")) {
        for entry in entries.flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let Some(project_id) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if let Ok(events) = crate::run::events(data_root, &project_id) {
                if let Some(last) = events.last() {
                    if let Ok(hash) = last.hash() {
                        chain_heads.insert(project_id, hash.to_b3());
                    }
                }
            }
        }
    }
    let manifest = BackupManifest {
        schema: BACKUP_SCHEMA.to_string(),
        created_unix_ms: crucible_core::timefmt::now_unix_ms(),
        chain_heads,
        files: files.clone(),
        files_root,
        signing_public_key: signing_key.verifying_key().to_text(),
    };
    let value = jcs::to_value(&manifest).map_err(|_| invalid("backup: the manifest"))?;
    let schema = crucible_core::schema::Schema::from_json(BACKUP_SCHEMA_JSON)
        .map_err(|_| invalid("backup: the schema does not compile"))?;
    schema
        .validate(&value)
        .map_err(|_| invalid("backup: the manifest does not conform to its schema"))?;
    let sealed = crucible_ledger::manifest::seal(value, signing_key)?;
    let header = sealed.to_bytes()?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|_| io("backup: the output directory"))?;
    }
    let mut archive = Vec::with_capacity(BACKUP_MAGIC.len() + 8 + header.len());
    archive.extend_from_slice(BACKUP_MAGIC);
    archive.extend_from_slice(&(header.len() as u64).to_le_bytes());
    archive.extend_from_slice(&header);
    let mut total_bytes = 0u64;
    for file in &files {
        let bytes = by_path.remove(&file.path).unwrap_or_default();
        total_bytes += bytes.len() as u64;
        archive.extend_from_slice(&bytes);
    }
    let temporary = output.with_extension("tmp");
    std::fs::write(&temporary, &archive)
        .map_err(|_| io("backup: the archive cannot be written"))?;
    if std::fs::rename(&temporary, output).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return Err(io("backup: the archive cannot be written"));
    }
    Ok(BackupOutcome {
        path: output.to_string_lossy().to_string(),
        manifest_hash: sealed.artifact_hash.to_b3(),
        files: files.len() as u64,
        bytes: total_bytes,
    })
}

fn safe_relative(path: &str) -> bool {
    if path.is_empty() || path.contains(':') || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    let parsed = Path::new(path);
    if parsed
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return false;
    }
    !path.contains('\0')
}

/// Restores a backup archive into a new folder, verifies the manifest and every
/// file, and runs `audit verify` on each restored project.
pub fn restore_backup(
    archive_path: &Path,
    target: &Path,
    actor: &crucible_ledger::Actor,
    trusted_key: Option<&crucible_ledger::sign::VerifyingKey>,
) -> Result<RestoreOutcome> {
    let archive = std::fs::read(archive_path)
        .map_err(|_| io("backup.restore: the archive cannot be read"))?;
    if !archive.starts_with(BACKUP_MAGIC) {
        return Err(invalid(
            "backup.restore: the file is not a CRUCIBLE backup archive",
        ));
    }
    let offset = BACKUP_MAGIC.len();
    if archive.len() < offset + 8 {
        return Err(invalid("backup.restore: the archive is truncated"));
    }
    let header_len = u64::from_le_bytes(
        archive[offset..offset + 8]
            .try_into()
            .map_err(|_| invalid("backup.restore: the archive header"))?,
    ) as usize;
    let header_start = offset + 8;
    let header_end = header_start
        .checked_add(header_len)
        .filter(|end| *end <= archive.len())
        .ok_or_else(|| invalid("backup.restore: the archive header is truncated"))?;
    let header_bytes = &archive[header_start..header_end];
    let header_value: Value = serde_json::from_slice(header_bytes)
        .map_err(|_| invalid("backup.restore: the manifest is not JSON"))?;
    let signing_public_key = header_value
        .get("signing_public_key")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("backup.restore: the manifest names no signing key"))?;
    let verifying_key = crucible_ledger::sign::VerifyingKey::from_text(signing_public_key)
        .map_err(|_| invalid("backup.restore: the signing key of the manifest is invalid"))?;
    if let Some(trusted) = trusted_key {
        if trusted.to_text() != verifying_key.to_text() {
            return Err(invalid(
                "backup.restore: the manifest was signed with a key that is not the installation's",
            ));
        }
    }
    let sealed = crucible_ledger::manifest::from_value(&header_value)
        .map_err(|_| invalid("backup.restore: the manifest has no valid signature"))?;
    crucible_ledger::manifest::verify(&sealed, &verifying_key)
        .map_err(|_| invalid("backup.restore: the manifest signature does not verify"))?;
    let manifest: BackupManifest = serde_json::from_value(sealed.document.clone())
        .map_err(|_| invalid("backup.restore: the manifest is not readable"))?;
    if manifest.schema != BACKUP_SCHEMA {
        return Err(invalid("backup.restore: the manifest has another schema"));
    }
    let files_value =
        jcs::to_value(&manifest.files).map_err(|_| invalid("backup.restore: the file list"))?;
    let files_bytes =
        jcs::jcs(&files_value).map_err(|_| invalid("backup.restore: the file list"))?;
    if Hash::of(&files_bytes).to_b3() != manifest.files_root {
        return Err(invalid(
            "backup.restore: the file list does not match files_root",
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for file in &manifest.files {
        if !safe_relative(&file.path) {
            return Err(invalid(
                "backup.restore: a manifest path leaves the target folder",
            ));
        }
        if !seen.insert(file.path.clone()) {
            return Err(invalid("backup.restore: a manifest path is repeated"));
        }
    }
    // The target is a new folder, or an empty one.
    if target.exists() {
        let empty = std::fs::read_dir(target)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        if !empty {
            return Err(refused("backup.restore: the target folder is not empty"));
        }
    } else {
        std::fs::create_dir_all(target).map_err(|_| io("backup.restore: the target folder"))?;
    }
    let mut position = header_end;
    let manifest_hash = sealed.artifact_hash.to_b3();
    let restore_result = (|| -> Result<RestoreOutcome> {
        for file in &manifest.files {
            let length = file.bytes as usize;
            let end = position
                .checked_add(length)
                .filter(|end| *end <= archive.len())
                .ok_or_else(|| {
                    invalid("backup.restore: the archive is shorter than its manifest")
                })?;
            let bytes = &archive[position..end];
            position = end;
            if Hash::of(bytes).to_b3() != file.b3 {
                return Err(invalid(&format!(
                    "backup.restore: {} does not match its manifest hash",
                    file.path
                )));
            }
            let target_path = target.join(file.path.replace('/', std::path::MAIN_SEPARATOR_STR));
            if let Some(parent) = target_path.parent() {
                std::fs::create_dir_all(parent).map_err(|_| io("backup.restore: a directory"))?;
            }
            std::fs::write(&target_path, bytes).map_err(|_| io("backup.restore: a file"))?;
        }
        if position != archive.len() {
            return Err(invalid(
                "backup.restore: the archive holds bytes beyond its manifest",
            ));
        }
        // Verify every restored project with the public key of the restored
        // installation. The restored key must be the one that signed the
        // manifest: an archive that carries another key does not vouch for
        // itself.
        let restored_key = crate::keys::signing_public_key(target).ok_or_else(|| {
            invalid("backup.restore: the backup holds no signing key of the installation")
        })?;
        if restored_key.to_text() != verifying_key.to_text() {
            return Err(invalid(
                "backup.restore: the restored signing key is not the one that signed the manifest",
            ));
        }
        let public_key = restored_key;
        let mut projects = Vec::new();
        if let Ok(entries) = std::fs::read_dir(target.join("projects")) {
            for entry in entries.flatten() {
                if !entry.path().is_dir() {
                    continue;
                }
                let Some(project_id) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                let report = crate::audit::verify(target, &project_id, Some(&public_key))?;
                if !report.is_ok() {
                    return Err(invalid(&format!(
                        "backup.restore: audit verify fails for {project_id}: {}",
                        report.result
                    )));
                }
                projects.push(project_id);
            }
        }
        projects.sort();
        // Record RESTORE_VERIFIED in each restored project chain, signed with
        // the key of the restored installation. Where this account cannot open
        // that key the host could not start either, so the restore stops here.
        if !target.join(crate::keys::SIGNING_KEY_FILE).exists() {
            return Err(invalid(
                "backup.restore: the backup holds no signing key of the installation",
            ));
        }
        let signing_key = crate::keys::load_or_create_signing_key(target)?;
        let mut events = Vec::new();
        for project_id in &projects {
            let path = crate::run::chain_path(target, project_id);
            let (mut chain, _) =
                crucible_ledger::chain::Chain::open(&path, ChainName::Project, project_id, "")?;
            let event = chain.append_signed(
                EventDraft::new(
                    EventKind::RestoreVerified,
                    json!({ "project": project_id }),
                    json!({
                        "project_id": project_id,
                        "manifest_hash": manifest_hash,
                        "files": manifest.files.len(),
                        "verification": "OK",
                    }),
                    crucible_core::timefmt::now_unix_ms(),
                )
                .actor(actor.clone()),
                &signing_key,
            )?;
            events.push(event.event_id);
        }
        // One more verification after the event: the chain is still valid.
        for project_id in &projects {
            let report = crate::audit::verify(target, project_id, Some(&public_key))?;
            if !report.is_ok() {
                return Err(invalid(&format!(
                    "backup.restore: the restored chain of {project_id} does not verify"
                )));
            }
        }
        Ok(RestoreOutcome {
            target: target.to_string_lossy().to_string(),
            manifest_hash,
            files: manifest.files.len() as u64,
            projects,
            events,
        })
    })();
    match restore_result {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            let _ = std::fs::remove_dir_all(target);
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// Purge (W7)
// ---------------------------------------------------------------------------

/// One file removed by the purge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgedFile {
    /// Path relative to the project folder, `/` separators.
    pub path: String,
    /// Digest of the bytes before deleting them.
    pub b3: String,
    /// Bytes deleted.
    pub bytes: u64,
}

/// The outcome of `purge.execute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgeOutcome {
    /// Close act digest the purge executed.
    pub act_hash: String,
    /// Whether the extract's PHI files were purged.
    pub extract_purged: bool,
    /// Deleted files, in path order.
    pub deleted: Vec<PurgedFile>,
    /// Total bytes deleted.
    pub bytes: u64,
}

/// Default `retained` list of the close act (docs/14 §4.1).
pub fn default_retained(project_id: &str, retain_extract: bool) -> Vec<String> {
    let p = format!("projects/{project_id}");
    let mut out = vec![
        format!("{p}/project.json"),
        format!("{p}/close_act*.json"),
        format!("{p}/audit/"),
        format!("{p}/ledger/"),
        format!("{p}/archive/"),
        format!("{p}/signoffs/"),
        format!("{p}/design_change/"),
        format!("{p}/extracts/*/manifest.json"),
        format!("{p}/extracts/*/cellindex/"),
        format!("{p}/extracts/*/preclass/"),
        format!("{p}/runs/*/run.lock"),
        format!("{p}/runs/*/run_manifest.json"),
        format!("{p}/runs/*/machine.json"),
        format!("{p}/runs/*/contract/"),
        format!("{p}/runs/*/plan/"),
        format!("{p}/runs/*/plan.json"),
        format!("{p}/runs/*/plan_bindings.json"),
        format!("{p}/runs/*/lineage/"),
        format!("{p}/runs/*/loss_register/"),
        format!("{p}/runs/*/overrides/"),
        format!("{p}/runs/*/amendments/"),
        format!("{p}/runs/*/rebaseline/"),
        format!("{p}/runs/*/tranches/assign/"),
        format!("{p}/runs/*/audit/"),
        format!("{p}/runs/*/verdicts/"),
        format!("{p}/runs/*/load/holds/"),
        format!("{p}/runs/*/load/keymap/"),
        format!("{p}/runs/*/cutover/"),
        format!("{p}/runs/*/reports/"),
        format!("{p}/runs/*/evidence/"),
        format!("{p}/runs/*/b/*.manifest.json"),
        format!("{p}/runs/*/b/tranches.json"),
        format!("{p}/runs/*/B/*/*/*.manifest.json"),
        format!("{p}/runs/*/package/*/*/crucible_manifest.json"),
        format!("{p}/runs/*/signoff1.json"),
        format!("{p}/runs/*/signoff2.json"),
        format!("{p}/runs/*/report.json"),
        format!("{p}/runs/*/cutover.json"),
        format!("{p}/runs/*/decisions.json"),
    ];
    if retain_extract {
        out.push(format!("{p}/extracts/*/snapshot/"));
        out.push(format!("{p}/extracts/*/profile/"));
        out.push(format!("{p}/extracts/*/sidestreams/"));
        out.push(format!("{p}/runs/*/interventions/"));
    }
    out
}

/// Default `purge_after` list of the close act (docs/14 §4.1).
pub fn default_purge_after(project_id: &str, retain_extract: bool) -> Vec<String> {
    let p = format!("projects/{project_id}");
    let mut out = vec![
        format!("{p}/rulepacks/"),
        format!("{p}/runs/*/b/outcomes.json*"),
        format!("{p}/runs/*/b/events.json*"),
        format!("{p}/runs/*/B/"),
        format!("{p}/runs/*/coverage/"),
        format!("{p}/runs/*/defects/"),
        format!("{p}/runs/*/v_sample/"),
        format!("{p}/runs/*/v_lookup/"),
        format!("{p}/runs/*/load/batches/"),
        format!("{p}/runs/*/load/responses/"),
        format!("{p}/runs/*/load/packages/"),
        format!("{p}/runs/*/package/*/*/data/"),
        format!("{p}/runs/*/materialized/"),
        format!("{p}/runs/*/state/"),
        format!("{p}/runs/*/readback/"),
    ];
    if !retain_extract {
        out.push(format!("{p}/extracts/*/snapshot/"));
        out.push(format!("{p}/extracts/*/profile/"));
        out.push(format!("{p}/extracts/*/sidestreams/"));
        out.push(format!("{p}/runs/*/interventions/"));
    }
    out
}

fn keep_for_purge(relative: &str, purge_extract: bool) -> bool {
    let parts: Vec<&str> = relative.split('/').collect();
    if parts.is_empty() {
        return true;
    }
    match parts[0] {
        "project.json" | "signoffs.json" | "close_act.json" => true,
        name if name.starts_with("close_act.") && name.ends_with(".json") => true,
        "audit" | "ledger" | "archive" | "signoffs" | "design_change" | "design" => true,
        "rulepacks" => false,
        "extracts" => {
            if !purge_extract {
                return true;
            }
            // manifest.json, cellindex/ and preclass/ are never deleted
            // (docs/14 §4.1); the snapshot, profile and side streams are.
            parts.len() <= 3
                || matches!(parts.get(2), Some(&"manifest.json"))
                || matches!(parts.get(2), Some(&"cellindex") | Some(&"preclass"))
        }
        "runs" => {
            if parts.len() < 3 {
                return true;
            }
            let rest = &parts[2..];
            let head = rest[0];
            if matches!(
                head,
                "run.lock"
                    | "run_manifest.json"
                    | "machine.json"
                    | "plan.json"
                    | "plan_bindings.json"
                    | "undecided_columns.json"
                    | "side_streams.json"
                    | "decisions.json"
                    | "signoff1.json"
                    | "signoff2.json"
                    | "report.json"
                    | "cutover.json"
            ) {
                return true;
            }
            if matches!(
                head,
                "contract"
                    | "plan"
                    | "overrides"
                    | "amendments"
                    | "rebaseline"
                    | "audit"
                    | "verdicts"
                    | "lineage"
                    | "loss_register"
                    | "cutover"
                    | "reports"
                    | "evidence"
            ) {
                return true;
            }
            if head == "tranches" {
                return matches!(rest.get(1), Some(&"assign"));
            }
            if head == "load" {
                return matches!(rest.get(1), Some(&"holds") | Some(&"keymap"));
            }
            if head == "interventions" {
                return !purge_extract;
            }
            if head == "b" {
                return rest.get(1).is_some_and(|name| {
                    *name == "tranches.json" || name.ends_with(".manifest.json")
                });
            }
            if head == "B" {
                return rest
                    .last()
                    .is_some_and(|name| name.ends_with(".manifest.json"));
            }
            if head == "package" {
                return rest
                    .last()
                    .is_some_and(|name| *name == "crucible_manifest.json");
            }
            false
        }
        _ => false,
    }
}

/// Executes the purge of a closed project: keeps what docs/14 §4.1 retains and
/// what the act declares (including the extract when it was retained) and
/// deletes every other file of the project folder.
pub fn execute_purge(data_root: &Path, project_id: &str) -> Result<PurgeOutcome> {
    let project_dir = data_root.join("projects").join(project_id);
    let act_path = project_dir.join("close_act.json");
    let act_bytes =
        std::fs::read(&act_path).map_err(|_| refused("purge: the project has no close act"))?;
    let act_hash = Hash::of(&act_bytes).to_b3();
    let act: Value = serde_json::from_slice(&act_bytes)
        .map_err(|_| invalid("purge: the close act is not JSON"))?;
    let purge_after: Vec<String> = act
        .get("purge_after")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let purge_extract = purge_after.iter().any(|entry| {
        let lower = entry.to_lowercase();
        lower.contains("extract") && (lower.contains("snapshot") || lower.contains("the extract"))
    });
    let mut all = Vec::new();
    walk_files(&project_dir, &mut all)?;
    all.sort();
    let mut deleted = Vec::new();
    let mut bytes = 0u64;
    for path in all {
        let relative = relative_path(&project_dir, &path);
        if keep_for_purge(&relative, purge_extract) {
            continue;
        }
        let content = std::fs::read(&path).map_err(|_| io("purge: a file cannot be read"))?;
        let digest = Hash::of(&content).to_b3();
        let size = content.len() as u64;
        std::fs::remove_file(&path).map_err(|_| io("purge: a file cannot be deleted"))?;
        bytes += size;
        deleted.push(PurgedFile {
            path: relative,
            b3: digest,
            bytes: size,
        });
    }
    // Remove empty directories left by the purge.
    prune_empty_directories(&project_dir);
    Ok(PurgeOutcome {
        act_hash,
        extract_purged: purge_extract,
        deleted,
        bytes,
    })
}

fn prune_empty_directories(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            prune_empty_directories(&path);
            let _ = std::fs::remove_dir(&path);
        }
    }
}

/// Purges the global `tmp\` directory of leftover jobs.
pub fn purge_tmp(data_root: &Path) -> Result<()> {
    let tmp = data_root.join("tmp");
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(|_| io("purge: tmp cannot be deleted"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_purge_keeps_the_retention_table_and_deletes_the_rest() {
        // What docs/14 §4.1 retains.
        for kept in [
            "project.json",
            "close_act.json",
            "close_act.1.json",
            "audit/chains/project.jsonl",
            "ledger/prod/manifest.json",
            "archive/loss_register.json",
            "archive/audit_archive.json",
            "signoffs/uat.pdf",
            "extracts/abc/manifest.json",
            "extracts/abc/cellindex/DM/b0.parquet",
            "extracts/abc/preclass/DM/b0.parquet",
            "runs/run_1/machine.json",
            "runs/run_1/plan.json",
            "runs/run_1/signoff1.json",
            "runs/run_1/contract/test/contract.json",
            "runs/run_1/b/tranches.json",
            "runs/run_1/b/DM.manifest.json",
            "runs/run_1/B/blocks/DM/DM/0/T1.manifest.json",
            "runs/run_1/package/prod/1/crucible_manifest.json",
        ] {
            assert!(keep_for_purge(kept, true), "{kept} must be kept");
            assert!(keep_for_purge(kept, false), "{kept} must be kept");
        }
        // What the purge deletes (PHI, values sent, rulepacks).
        for deleted in [
            "rulepacks/b_poor/1/rules.toml",
            "runs/run_1/b/outcomes.json.age",
            "runs/run_1/b/events.json.age",
            "runs/run_1/B/blocks/DM/DM/0/T1.parquet.age",
            "runs/run_1/coverage/DM/b0.cov",
            "runs/run_1/defects/transform/DM/b0/T1.parquet.age",
            "runs/run_1/load/batches/prod/bat_0.json.age",
            "runs/run_1/package/prod/1/data/DM.csv",
            "runs/run_1/materialized/mat_1.db",
            "runs/run_1/state/state.db",
            "runs/run_1/readback/extract/DM.csv",
        ] {
            assert!(!keep_for_purge(deleted, true), "{deleted} must be purged");
            assert!(!keep_for_purge(deleted, false), "{deleted} must be purged");
        }
        // `purge_extract = false` retains the extract; `true` keeps only its
        // manifest, cell index and pre-classification and deletes the PHI.
        assert!(keep_for_purge(
            "extracts/abc/snapshot/DM/b0.parquet.age",
            false
        ));
        assert!(!keep_for_purge(
            "extracts/abc/snapshot/DM/b0.parquet.age",
            true
        ));
        assert!(keep_for_purge("extracts/abc/profile/DM.parquet.age", false));
        assert!(!keep_for_purge("extracts/abc/profile/DM.parquet.age", true));
    }

    #[test]
    fn backup_paths_never_leave_the_target() {
        assert!(safe_relative("projects/prj_x/project.json"));
        assert!(!safe_relative("../outside"));
        assert!(!safe_relative(r"C:\outside"));
        assert!(!safe_relative("/outside"));
        assert!(!safe_relative("a/../../b"));
        assert!(!safe_relative(""));
    }
}
