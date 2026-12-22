//! Encryption at rest of the files with PHI (docs/14 §4.1, §4.2, W6).
//!
//! Every file that carries PHI is stored as an age/X25519 stream encrypted to
//! the project's data key (one identity per project, wrapped by the KEK in
//! `keys\<project>.data`, docs/14 §4.3). The manifest keeps the hash and length
//! of the **plaintext** (`file.plain_b3`, docs/20 §0), so the content hashes do
//! not change when a file is encrypted or re-wrapped.
//!
//! The engine reads these files transparently: the host registers the data key
//! of a project for its directory (`register_key`), and [`read_plain`] decrypts
//! to memory when a file starts with the age header. A file is never written to
//! disk in plaintext. The registry is process-local; it holds the unwrapped
//! identities while the host lives and never logs them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use crucible_core::age::{decrypt, encrypt, Identity};
use crucible_core::error::{CrucibleError, ErrorCode, Result};

/// Suffix of an encrypted file.
pub const AGE_SUFFIX: &str = ".age";

/// The first line of an age v1 file.
const AGE_INTRO: &[u8] = b"age-encryption.org/v1\n";

fn io(context: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(context)
}

fn crypto(context: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Crypto).with_address(context)
}

fn registry() -> &'static RwLock<BTreeMap<String, Identity>> {
    static KEYS: OnceLock<RwLock<BTreeMap<String, Identity>>> = OnceLock::new();
    KEYS.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// Normalizes a path for prefix lookup: lowercase, `\` separators, no `\\?\`.
fn normalize(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// Registers the data key of a project for every path under `directory`.
pub fn register_key(directory: &Path, identity: &Identity) {
    if let Ok(mut keys) = registry().write() {
        let prefix = normalize(directory);
        // A key registered for a parent (a key rotation, W6) supersedes the
        // entries of its subdirectories, so the longest prefix never stays on
        // the previous identity.
        let nested = format!("{prefix}\\");
        keys.retain(|candidate, _| candidate != &prefix && !candidate.starts_with(&nested));
        keys.insert(prefix, identity.clone());
    }
}

/// Removes every registered key (tests only).
pub fn clear_keys() {
    if let Ok(mut keys) = registry().write() {
        keys.clear();
    }
}

/// The data key registered for a path, by longest directory prefix.
pub fn key_for(path: &Path) -> Option<Identity> {
    let keys = registry().read().ok()?;
    let mut candidate = normalize(path);
    loop {
        if let Some(identity) = keys.get(&candidate) {
            return Some(identity.clone());
        }
        let cut = candidate.rfind('\\')?;
        candidate.truncate(cut);
    }
}

/// `true` when the bytes are an age v1 stream.
pub fn is_age(bytes: &[u8]) -> bool {
    bytes.len() >= AGE_INTRO.len() && &bytes[..AGE_INTRO.len()] == AGE_INTRO
}

/// Encrypts `plaintext` to `identity` and writes it atomically at `path`.
pub fn write_encrypted(path: &Path, identity: &Identity, plaintext: &[u8]) -> Result<()> {
    let ciphertext = encrypt(&identity.recipient(), plaintext)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| io("at rest: directory"))?;
    }
    crate::atomic::write_atomic(path, &ciphertext).map_err(|_| io("at rest: write"))
}

/// Decrypts `bytes` with `identity`.
pub fn decrypt_bytes(identity: &Identity, bytes: &[u8]) -> Result<Vec<u8>> {
    if !is_age(bytes) {
        return Err(crypto("at rest: the file is not an age stream"));
    }
    decrypt(identity, bytes).map_err(|_| crypto("at rest: the file does not open with this key"))
}

/// Reads a file: decrypts it to memory when it is an age stream, using the key
/// registered for its directory; plaintext files (no PHI) are read as they are.
pub fn read_plain(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path).map_err(|_| io("at rest: file cannot be read"))?;
    if !is_age(&bytes) {
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("age"))
        {
            return Err(crypto("at rest: the file is not an age stream"));
        }
        return Ok(bytes);
    }
    let identity = key_for(path).ok_or_else(|| crypto("at rest: no data key for this file"))?;
    decrypt_bytes(&identity, &bytes)
}

/// Reads a file that may be encrypted with an explicit identity.
pub fn read_plain_with(path: &Path, identity: &Identity) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path).map_err(|_| io("at rest: file cannot be read"))?;
    if is_age(&bytes) {
        decrypt_bytes(identity, &bytes)
    } else {
        Ok(bytes)
    }
}

/// Writes `plaintext` at `path` encrypted when a key is registered for its
/// directory, or plaintext otherwise (pipeline unit tests without a host).
///
/// Returns the path actually written: `path` with `.age` appended when
/// encrypted. The callers that publish a path in a manifest use the returned
/// path.
pub fn write_atrest(path: &Path, plaintext: &[u8]) -> Result<PathBuf> {
    match key_for(path) {
        Some(identity) => {
            let target = PathBuf::from(format!("{}{}", path.to_string_lossy(), AGE_SUFFIX));
            write_encrypted(&target, &identity, plaintext)?;
            // A plaintext file left at the unencrypted path by an earlier
            // writer must not survive beside the sealed one.
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            Ok(target)
        }
        None => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|_| io("at rest: directory"))?;
            }
            crate::atomic::write_atomic(path, plaintext).map_err(|_| io("at rest: write"))?;
            let stale = PathBuf::from(format!("{}{}", path.to_string_lossy(), AGE_SUFFIX));
            if stale.exists() {
                let _ = std::fs::remove_file(stale);
            }
            Ok(path.to_path_buf())
        }
    }
}

/// Writes `plaintext` in place (same path) encrypted when a key is registered
/// for its directory, or plaintext otherwise. Used for `tmp\` working files
/// whose name is not published in a manifest.
pub fn write_atrest_in_place(path: &Path, plaintext: &[u8]) -> Result<()> {
    match key_for(path) {
        Some(identity) => write_encrypted(path, &identity, plaintext),
        None => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|_| io("at rest: directory"))?;
            }
            crate::atomic::write_atomic(path, plaintext).map_err(|_| io("at rest: write"))
        }
    }
}

/// Writes a file at rest **as its bytes are produced**: `fill` writes the
/// plaintext into the stream, which is encrypted to the project data key of
/// the directory (when one is registered) through an age stream straight into
/// a sibling temporary file, flushed to the volume and renamed over the target
/// when `fill` returns `Ok`.
///
/// No full copy of the plaintext or of the ciphertext is held in memory: the
/// sealed B of a study at scale is written this way (W0). The returned path is
/// the one written, as in [`write_atrest`].
pub fn write_atrest_streaming<F>(path: &Path, fill: F) -> Result<PathBuf>
where
    F: FnOnce(&mut dyn std::io::Write) -> Result<()>,
{
    use std::io::Write;
    let (target, identity) = match key_for(path) {
        Some(identity) => (
            PathBuf::from(format!("{}{}", path.to_string_lossy(), AGE_SUFFIX)),
            Some(identity),
        ),
        None => (path.to_path_buf(), None),
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|_| io("at rest: directory"))?;
    }
    crate::atomic::write_atomic_with(&target, |file| {
        let mut buffered = std::io::BufWriter::with_capacity(1 << 20, file);
        let result = match &identity {
            Some(identity) => {
                match crucible_core::age::encrypt_stream(&identity.recipient(), &mut buffered) {
                    Ok(mut stream) => {
                        let written = fill(&mut stream);
                        written.and_then(|()| stream.finish().map(|_| ()))
                    }
                    Err(error) => Err(error),
                }
            }
            None => fill(&mut buffered),
        };
        result.and_then(|()| {
            buffered
                .flush()
                .map_err(|_| io("at rest: the stream cannot be flushed"))
        })
    })?;
    if identity.is_some() {
        // A plaintext file left at the unencrypted path by an earlier writer
        // must not survive beside the sealed one.
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
    } else {
        let stale = PathBuf::from(format!("{}{}", path.to_string_lossy(), AGE_SUFFIX));
        if stale.exists() {
            let _ = std::fs::remove_file(stale);
        }
    }
    Ok(target)
}

/// Every regular file under `directory`, in path order.
fn files_under(directory: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(io("at rest: a directory cannot be listed")),
    };
    for entry in entries {
        let entry = entry.map_err(|_| io("at rest: a directory cannot be listed"))?;
        let kind = entry
            .file_type()
            .map_err(|_| io("at rest: a directory cannot be listed"))?;
        if kind.is_dir() {
            files_under(&entry.path(), out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(())
}

/// Encrypts in place, with the key registered for it, every plaintext file
/// under `directory` that `keep` does not name (docs/14 §4.1, W6).
///
/// A file keeps its name: the manifests that list a package's files and their
/// digests describe the **plaintext**, exactly as for every other file at rest.
/// Without a registered key (pipeline unit tests without a host) nothing is
/// touched and the count is 0. Returns the number of files encrypted.
pub fn seal_tree(directory: &Path, keep: &dyn Fn(&Path) -> bool) -> Result<u64> {
    let Some(identity) = key_for(directory) else {
        return Ok(0);
    };
    let mut files = Vec::new();
    files_under(directory, &mut files)?;
    let mut sealed = 0u64;
    for path in files {
        if keep(&path) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|_| io("at rest: file cannot be read"))?;
        if is_age(&bytes) {
            continue;
        }
        write_encrypted(&path, &identity, &bytes)?;
        sealed += 1;
    }
    Ok(sealed)
}

/// A plaintext copy of an encrypted tree, removed when dropped.
///
/// The only plaintext a process outside the engine reads (the target double
/// loading a package) lives here, under the data root's `tmp\`, for as long as
/// that process runs, like the view Auditor 2 reads (docs/14 §4.2).
#[derive(Debug)]
pub struct Staged {
    directory: PathBuf,
}

impl Staged {
    /// The directory of the plaintext copy.
    pub fn path(&self) -> &Path {
        &self.directory
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// Copies the tree `source` to `target`, decrypting every age file with the key
/// registered for it. `target` is emptied first and removed when the returned
/// guard is dropped, also on error.
pub fn stage_tree(source: &Path, target: &Path) -> Result<Staged> {
    let _ = std::fs::remove_dir_all(target);
    std::fs::create_dir_all(target).map_err(|_| io("at rest: the staging directory"))?;
    let staged = Staged {
        directory: target.to_path_buf(),
    };
    let mut files = Vec::new();
    files_under(source, &mut files)?;
    for path in files {
        let relative = path
            .strip_prefix(source)
            .map_err(|_| io("at rest: a staged file is outside its tree"))?;
        let destination = target.join(relative);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|_| io("at rest: the staging directory"))?;
        }
        let plaintext = read_plain(&path)?;
        std::fs::write(&destination, &plaintext).map_err(|_| io("at rest: a staged file"))?;
    }
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("crucible-atrest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_without_the_key_is_not_readable() {
        let dir = scratch("unreadable");
        let identity = Identity::generate();
        let path = dir.join("snapshot.parquet.age");
        write_encrypted(&path, &identity, b"PAR1 a value of A").unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(is_age(&raw));
        assert!(!raw.windows(4).any(|window| window == b"PAR1"));
        assert!(decrypt_bytes(&Identity::generate(), &raw).is_err());
        assert!(read_plain(&path).is_err(), "no key registered yet");
        register_key(&dir, &identity);
        assert_eq!(read_plain(&path).unwrap(), b"PAR1 a value of A");
        // Another directory does not inherit the key.
        let other = scratch("unreadable-other");
        let other_path = other.join("snapshot.parquet.age");
        std::fs::copy(&path, &other_path).unwrap();
        assert!(read_plain(&other_path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn write_atrest_appends_the_suffix_only_when_a_key_is_registered() {
        let dir = scratch("suffix");
        let plain = write_atrest(&dir.join("a.json"), b"{}").unwrap();
        assert_eq!(plain, dir.join("a.json"));
        let identity = Identity::generate();
        register_key(&dir, &identity);
        let sealed = write_atrest(&dir.join("b.json"), b"{\"k\":1}").unwrap();
        assert_eq!(sealed, dir.join("b.json.age"));
        assert!(is_age(&std::fs::read(&sealed).unwrap()));
        assert_eq!(read_plain(&sealed).unwrap(), b"{\"k\":1}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sealed_tree_keeps_its_names_and_stages_back_to_the_same_bytes() {
        let dir = scratch("seal-tree");
        let package = dir.join("package").join("L1");
        std::fs::create_dir_all(package.join("data")).unwrap();
        std::fs::write(package.join("crucible_manifest.json"), b"{\"files\":[]}").unwrap();
        std::fs::write(
            package.join("data").join("VS.csv"),
            b"site,subject\nS01,S01-001\n",
        )
        .unwrap();
        // No key: nothing is touched.
        let keep = |path: &Path| path.ends_with("crucible_manifest.json");
        assert_eq!(seal_tree(&dir.join("package"), &keep).unwrap(), 0);
        let identity = Identity::generate();
        register_key(&dir, &identity);
        assert_eq!(seal_tree(&dir.join("package"), &keep).unwrap(), 1);
        // A second seal finds nothing left in clear.
        assert_eq!(seal_tree(&dir.join("package"), &keep).unwrap(), 0);
        let csv = std::fs::read(package.join("data").join("VS.csv")).unwrap();
        assert!(is_age(&csv));
        assert!(!csv.windows(7).any(|window| window == b"S01-001"));
        assert_eq!(
            std::fs::read(package.join("crucible_manifest.json")).unwrap(),
            b"{\"files\":[]}"
        );
        let target = dir.join("tmp").join("stage");
        {
            let staged = stage_tree(&dir.join("package"), &target).unwrap();
            assert_eq!(
                std::fs::read(staged.path().join("L1").join("data").join("VS.csv")).unwrap(),
                b"site,subject\nS01,S01-001\n"
            );
            assert_eq!(
                std::fs::read(staged.path().join("L1").join("crucible_manifest.json")).unwrap(),
                b"{\"files\":[]}"
            );
        }
        // The plaintext copy is gone once the guard is dropped.
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
