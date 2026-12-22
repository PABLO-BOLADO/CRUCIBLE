//! Keys of the installation (docs/14 §4.3, docs/02 §A.7).
//!
//! | Key | Where | Phase 0 |
//! | --- | --- | --- |
//! | Signing key (Ed25519, installation) | Wrapped by the KEK; in the MVP the KEK is DPAPI of the account that runs the host (docs/15 §1.1) | Created by the host on its first start; **not** in escrow (H-73) |
//! | `K` (32 B, one per project) | Wrapped by the KEK in `keys\` | Created by `project create`, which is Phase 2; GATE 0 #5 verifies the derivation vector until then (Q-08) |
//!
//! The private key never leaves the host process and never appears in a log,
//! an event or an artifact. Only the public key is published, out of band.

use crate::platform::{dpapi_protect, dpapi_unprotect};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::DigestKeys;
use crucible_ledger::sign::{SigningKey, VerifyingKey};
use std::path::{Path, PathBuf};

/// File of the wrapped signing key.
pub const SIGNING_KEY_FILE: &str = "keys/signing.key";
/// File of the public key.
pub const SIGNING_PUBLIC_FILE: &str = "keys/signing.pub";
/// File of a wrapped project digest key.
pub fn project_key_file(project_id: &str) -> String {
    format!("keys/{project_id}.k")
}

/// File of a wrapped project data key (age X25519 identity, docs/14 §4.3).
pub fn data_key_file(project_id: &str) -> String {
    format!("keys/{project_id}.data")
}

/// Loads the project data key, creating it on the first use.
///
/// The age identity is wrapped by the KEK (the DPAPI of the account that runs
/// the host, docs/15 §1.1) exactly as the signing key is, and it never appears
/// in a log, an event or an artifact (docs/14 §5).
pub fn load_or_create_data_identity(
    data_root: &Path,
    project_id: &str,
) -> Result<crucible_core::age::Identity> {
    let relative = data_key_file(project_id);
    let path = data_root.join(&relative);
    if path.exists() {
        let wrapped = std::fs::read(&path)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(relative.clone()))?;
        let text = dpapi_unprotect(&wrapped)?;
        let text = String::from_utf8(text)
            .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address(relative.clone()))?;
        return crucible_core::age::Identity::parse(&text);
    }
    let identity = crucible_core::age::Identity::generate();
    store_data_identity(data_root, project_id, &identity)?;
    Ok(identity)
}

/// Loads the project data key; `Ok(None)` when the project has none.
pub fn load_data_identity(
    data_root: &Path,
    project_id: &str,
) -> Result<Option<crucible_core::age::Identity>> {
    let relative = data_key_file(project_id);
    let path = data_root.join(&relative);
    if !path.exists() {
        return Ok(None);
    }
    let wrapped = std::fs::read(&path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(relative.clone()))?;
    let text = dpapi_unprotect(&wrapped)?;
    let text = String::from_utf8(text)
        .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address(relative.clone()))?;
    Ok(Some(crucible_core::age::Identity::parse(&text)?))
}

/// Wraps a data identity with the KEK and writes it atomically.
pub fn store_data_identity(
    data_root: &Path,
    project_id: &str,
    identity: &crucible_core::age::Identity,
) -> Result<()> {
    let relative = data_key_file(project_id);
    let wrapped = dpapi_protect(identity.to_text().as_bytes())?;
    let path = data_root.join(&relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("keys: directory"))?;
    }
    crucible_ledger::fsutil::atomic_write(&path, &wrapped)
}

/// The public fingerprint of a data identity: BLAKE3 of its recipient text.
/// It identifies the key in events without revealing it (docs/20 §1.1).
pub fn data_key_fingerprint(identity: &crucible_core::age::Identity) -> String {
    crucible_core::hash::Hash::of(identity.recipient().to_text().as_bytes()).to_b3()
}

/// File of the wrapped idempotency material of a domain, named by the digest
/// of the domain so that no character of the domain reaches a path.
pub fn idem_key_file(domain_id: &str) -> String {
    format!("keys/idem/{domain_id}.k")
}

/// Loads the installation signing key, creating it on the first start.
pub fn load_or_create_signing_key(data_root: &Path) -> Result<SigningKey> {
    let private = data_root.join(SIGNING_KEY_FILE);
    if private.exists() {
        let wrapped = std::fs::read(&private)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(SIGNING_KEY_FILE))?;
        let seed = dpapi_unprotect(&wrapped)?;
        let array: [u8; 32] = seed
            .try_into()
            .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address(SIGNING_KEY_FILE))?;
        return Ok(SigningKey::from_seed(&array));
    }

    let seed = crate::platform::random_bytes(32)?;
    let array: [u8; 32] = seed
        .try_into()
        .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address(SIGNING_KEY_FILE))?;
    let key = SigningKey::from_seed(&array);
    let wrapped = dpapi_protect(&array)?;
    crucible_ledger::fsutil::atomic_write(&private, &wrapped)?;
    crucible_ledger::fsutil::atomic_write(
        &data_root.join(SIGNING_PUBLIC_FILE),
        key.verifying_key().to_text().as_bytes(),
    )?;
    Ok(key)
}

/// The public key of the installation, when it has been created.
pub fn signing_public_key(data_root: &Path) -> Option<VerifyingKey> {
    let text = std::fs::read_to_string(data_root.join(SIGNING_PUBLIC_FILE)).ok()?;
    VerifyingKey::from_text(text.trim()).ok()
}

/// Wraps a project digest key `K` with DPAPI and writes it.
pub fn store_project_key(data_root: &Path, project_id: &str, key: &[u8; 32]) -> Result<()> {
    store_wrapped(data_root, &project_key_file(project_id), key)
}

/// Loads a project digest key `K`; `Ok(None)` when the project has none yet.
pub fn load_project_key(data_root: &Path, project_id: &str) -> Result<Option<[u8; 32]>> {
    load_wrapped(data_root, &project_key_file(project_id))
}

/// Wraps 32 bytes with DPAPI and writes them under a relative path.
pub fn store_wrapped(data_root: &Path, relative: &str, key: &[u8; 32]) -> Result<()> {
    let wrapped = dpapi_protect(key)?;
    let path = data_root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("keys: directory"))?;
    }
    crucible_ledger::fsutil::atomic_write(&path, &wrapped)
}

/// Loads 32 bytes wrapped with DPAPI; `Ok(None)` when the file does not exist.
pub fn load_wrapped(data_root: &Path, relative: &str) -> Result<Option<[u8; 32]>> {
    let path = data_root.join(relative);
    if !path.exists() {
        return Ok(None);
    }
    let wrapped = std::fs::read(&path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(relative))?;
    let plain = dpapi_unprotect(&wrapped)?;
    let array: [u8; 32] = plain
        .try_into()
        .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address(relative))?;
    Ok(Some(array))
}

/// The key-check value stored next to a project key (GATE 0 #5).
pub fn key_check_path(data_root: &Path, project_id: &str) -> PathBuf {
    data_root.join(format!("keys/{project_id}.check"))
}

/// Writes the key-check value of a project key.
pub fn store_key_check(data_root: &Path, project_id: &str, key: &[u8; 32]) -> Result<()> {
    let value = DigestKeys::key_check_value(key);
    crucible_ledger::fsutil::atomic_write(
        &key_check_path(data_root, project_id),
        value.to_b3().as_bytes(),
    )
}

/// Reads the key-check value of a project key.
pub fn load_key_check(
    data_root: &Path,
    project_id: &str,
) -> Result<Option<crucible_core::hash::Hash>> {
    let path = key_check_path(data_root, project_id);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("key check"))?;
    crucible_core::hash::Hash::from_b3(text.trim()).map(Some)
}

/// The archive identity of the installation: the age recipient the certified
/// archive of docs/20 §11.2 is encrypted to.
pub const ARCHIVE_IDENTITY_FILE: &str = "keys/archive.age";

/// Loads the archive identity, creating it on the first close.
///
/// The secret is wrapped by the KEK (the DPAPI of the account that runs the
/// host, docs/15 §1.1) exactly as the signing key is, and it never appears in a
/// log, an event or an artifact (docs/14 §5).
pub fn load_or_create_archive_identity(data_root: &Path) -> Result<crucible_core::age::Identity> {
    let path = data_root.join(ARCHIVE_IDENTITY_FILE);
    if path.exists() {
        let wrapped = std::fs::read(&path)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(ARCHIVE_IDENTITY_FILE))?;
        let text = dpapi_unprotect(&wrapped)?;
        let text = String::from_utf8(text).map_err(|_| {
            CrucibleError::new(ErrorCode::Crypto).with_address(ARCHIVE_IDENTITY_FILE)
        })?;
        return crucible_core::age::Identity::parse(&text);
    }
    let identity = crucible_core::age::Identity::generate();
    let wrapped = dpapi_protect(identity.to_text().as_bytes())?;
    crucible_ledger::fsutil::atomic_write(&path, &wrapped)?;
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("crucible-keys-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[cfg(windows)]
    #[test]
    fn the_signing_key_is_created_once_and_reused() {
        let root = scratch("signing");
        let first = load_or_create_signing_key(&root).unwrap();
        let second = load_or_create_signing_key(&root).unwrap();
        assert_eq!(
            first.verifying_key().to_text(),
            second.verifying_key().to_text()
        );
        assert!(root.join(SIGNING_KEY_FILE).exists());
        assert!(root.join(SIGNING_PUBLIC_FILE).exists());
        // The stored bytes are not the seed: they are DPAPI-protected.
        let stored = std::fs::read(root.join(SIGNING_KEY_FILE)).unwrap();
        assert_ne!(stored.len(), 32);
    }

    #[cfg(windows)]
    #[test]
    fn a_project_key_round_trips_and_its_check_value_matches() {
        let root = scratch("project");
        let key = [7u8; 32];
        store_project_key(&root, "prj_xp-301", &key).unwrap();
        store_key_check(&root, "prj_xp-301", &key).unwrap();
        assert_eq!(load_project_key(&root, "prj_xp-301").unwrap(), Some(key));
        let check = load_key_check(&root, "prj_xp-301").unwrap().unwrap();
        assert_eq!(check, DigestKeys::key_check_value(&key));
    }

    #[cfg(windows)]
    #[test]
    fn the_data_identity_round_trips_wrapped_by_dpapi() {
        let root = scratch("data-identity");
        let first = load_or_create_data_identity(&root, "prj_xp-301").unwrap();
        let second = load_or_create_data_identity(&root, "prj_xp-301").unwrap();
        assert_eq!(first.recipient().to_text(), second.recipient().to_text());
        assert!(root.join(data_key_file("prj_xp-301")).exists());
        let stored = std::fs::read(root.join(data_key_file("prj_xp-301"))).unwrap();
        assert!(!stored.starts_with(b"AGE-SECRET-KEY-1"));
        assert_eq!(
            load_data_identity(&root, "prj_xp-301")
                .unwrap()
                .unwrap()
                .recipient()
                .to_text(),
            first.recipient().to_text()
        );
        assert_eq!(data_key_fingerprint(&first), data_key_fingerprint(&second));
    }

    #[test]
    fn a_missing_project_key_is_not_an_error() {
        let root = scratch("missing");
        assert_eq!(load_project_key(&root, "prj_none").unwrap(), None);
        assert_eq!(load_key_check(&root, "prj_none").unwrap(), None);
        assert!(signing_public_key(&root).is_none());
    }
}
