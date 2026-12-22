//! Write rules on NTFS (docs/01 §6.2).
//!
//! | Situation | Rule |
//! | --- | --- |
//! | Writing an artifact | Temporary file **in the same directory** → `FlushFileBuffers` → `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING \| MOVEFILE_WRITE_THROUGH`. Never a `rename` without flushing first |
//! | Orphan temporary file after a power cut | Deleted on restart; no reader opens a `*.tmp` |
//! | Appending an event to a JSONL chain | One complete line ending in `\n` and `FlushFileBuffers` before the step counts as done |
//! | Disk full | The step fails cleanly, deletes its temporary file, and the gate stops with `DISK_FULL` |
//!
//! The `MoveFileExW` call needs FFI, so this module is the only place in
//! `crucible-ledger` with `unsafe`, and it is limited to the two flags above.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Suffix of a temporary file.
pub const TEMP_SUFFIX: &str = ".tmp";

/// Writes `bytes` to `path` atomically (docs/01 §6.2).
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let directory = path.parent().ok_or_else(|| {
        CrucibleError::new(ErrorCode::Io).with_address("atomic_write: no parent directory")
    })?;
    fs::create_dir_all(directory).map_err(|_| io_error("atomic_write: create_dir_all"))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| CrucibleError::new(ErrorCode::Io).with_address("atomic_write: file name"))?;
    let temporary = directory.join(format!("{file_name}{TEMP_SUFFIX}"));

    {
        let mut file = File::create(&temporary).map_err(|_| io_error("atomic_write: create"))?;
        file.write_all(bytes)
            .map_err(|_| io_error("atomic_write: write"))?;
        // FlushFileBuffers: the content is on the volume before the rename.
        file.sync_all()
            .map_err(|_| io_error("atomic_write: flush"))?;
    }

    if let Err(err) = replace(&temporary, path) {
        // Nothing half-written is left behind (docs/01 §6.2, DISK_FULL).
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    // The name must reach the volume too, when the platform allows flushing a
    // directory handle (best effort: not every volume accepts it).
    let _ = sync_directory(directory);
    Ok(())
}

/// Appends one complete line to a JSONL file and flushes it (docs/01 §6.2).
pub fn append_line(path: &Path, line: &[u8]) -> Result<()> {
    if line.last() != Some(&b'\n') {
        return Err(CrucibleError::new(ErrorCode::Internal).with_address("append_line: no newline"));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| io_error("append_line: create_dir_all"))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|_| io_error("append_line: open"))?;
    file.write_all(line)
        .map_err(|_| io_error("append_line: write"))?;
    file.sync_all()
        .map_err(|_| io_error("append_line: flush"))?;
    drop(file);
    if let Some(parent) = path.parent() {
        let _ = sync_directory(parent);
    }
    Ok(())
}

/// Deletes the orphan temporary files of a directory, as done on restart
/// after a power cut (docs/01 §6.2). Returns how many were removed.
pub fn remove_orphan_temporaries(directory: &Path) -> Result<usize> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return Ok(0),
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("tmp")
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Moves `temporary` over `target`, replacing it, and waits for the move to
/// reach the volume.
///
/// The `unsafe` block is the only one in the crate: `MoveFileExW` with
/// `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH` is the documented
/// atomic replace of docs/01 §6.2.
#[allow(unsafe_code)]
fn replace(temporary: &Path, target: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let from: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
        let to: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        // MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
        const FLAGS: u32 = 0x1 | 0x8;
        // SAFETY: both buffers are NUL-terminated wide strings that outlive the
        // call; the API does not retain them.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), FLAGS)
        };
        if ok == 0 {
            return Err(io_error("atomic_write: MoveFileExW"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::rename(temporary, target).map_err(|_| io_error("atomic_write: rename"))
    }
}

/// Flushes the directory entry of `path` on Windows (best effort).
#[cfg(windows)]
#[allow(unsafe_code)]
fn sync_directory(path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: the path outlives the call and the handle is closed below.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the handle is valid until it is closed once.
    let ok = unsafe { FlushFileBuffers(handle) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Flushes the directory entry of `path`; no-op off Windows.
#[cfg(not(windows))]
fn sync_directory(path: &Path) -> std::io::Result<()> {
    fs::File::open(path)?.sync_all()
}

fn io_error(what: &'static str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(what)
}

/// Path of a chain file: `<root>/audit/chains/<chain>.jsonl` (docs/20 §8).
pub fn chain_path(root: &Path, chain: &str) -> PathBuf {
    root.join("audit")
        .join("chains")
        .join(format!("{chain}.jsonl"))
}

/// Path of the torn tail of a chain: `<chain>.jsonl.torn` (docs/01 §6.2).
pub fn torn_path(chain_file: &Path) -> PathBuf {
    let mut name = chain_file.as_os_str().to_os_string();
    name.push(".torn");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("crucible-ledger-{name}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temporary() {
        let dir = scratch("atomic");
        let target = dir.join("artifact.json");
        atomic_write(&target, b"one").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"one");
        atomic_write(&target, b"two").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"two");
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("tmp"))
            .collect();
        assert!(leftovers.is_empty(), "a temporary file was left behind");
    }

    #[test]
    fn append_line_requires_a_newline_and_appends() {
        let dir = scratch("append");
        let target = dir.join("chain.jsonl");
        assert!(append_line(&target, b"{\"a\":1}").is_err());
        append_line(&target, b"{\"a\":1}\n").unwrap();
        append_line(&target, b"{\"a\":2}\n").unwrap();
        let content = fs::read_to_string(&target).unwrap();
        assert_eq!(content, "{\"a\":1}\n{\"a\":2}\n");
    }

    #[test]
    fn orphan_temporaries_are_removed() {
        let dir = scratch("orphans");
        fs::write(dir.join("artifact.json.tmp"), b"partial").unwrap();
        fs::write(dir.join("artifact.json"), b"complete").unwrap();
        assert_eq!(remove_orphan_temporaries(&dir).unwrap(), 1);
        assert!(!dir.join("artifact.json.tmp").exists());
        assert!(dir.join("artifact.json").exists());
    }

    #[test]
    fn chain_and_torn_paths() {
        let root = Path::new("C:/data/projects/prj_xp-301");
        let chain = chain_path(root, "project");
        assert!(chain.ends_with("audit/chains/project.jsonl"));
        assert!(torn_path(&chain).ends_with("project.jsonl.torn"));
    }
}
