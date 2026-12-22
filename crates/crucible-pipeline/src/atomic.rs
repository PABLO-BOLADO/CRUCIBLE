//! Atomic file writes (docs/01 §6.2, W0): a sibling temporary file in the same
//! directory, flushed to the volume, renamed over the target. A crash leaves
//! the previous file or nothing, never a torn one.
//!
//! `crucible-pipeline` forbids `unsafe`, so the directory handle is not
//! flushed here; the engine's `write_durable` does that for the artifacts it
//! writes itself.

use std::io::Write;
use std::path::Path;

use crucible_core::error::{CrucibleError, ErrorCode, Result};

/// Writes `bytes` to `path` atomically.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        CrucibleError::new(ErrorCode::Io).with_address("atomic write: no parent directory")
    })?;
    std::fs::create_dir_all(parent)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("atomic write: directory"))?;
    let name = path
        .file_name()
        .ok_or_else(|| CrucibleError::new(ErrorCode::Io).with_address("atomic write: file name"))?;
    let mut temporary = name.to_os_string();
    temporary.push(".tmp");
    let staging = parent.join(temporary);
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&staging)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&staging, path)
    })();
    match result {
        Ok(()) => Ok(()),
        Err(_) => {
            let _ = std::fs::remove_file(&staging);
            Err(CrucibleError::new(ErrorCode::Io).with_address("atomic write: file"))
        }
    }
}

/// Writes a file atomically from a **stream**: `fill` writes into the given
/// file writer, which is flushed to the volume and renamed over `path` when
/// `fill` returns `Ok`. Nothing is held in memory here, so a large file (the
/// sealed B of a study at scale, W0) is never built as one byte vector.
pub fn write_atomic_with<F>(path: &Path, fill: F) -> Result<()>
where
    F: FnOnce(&mut std::fs::File) -> Result<()>,
{
    let parent = path.parent().ok_or_else(|| {
        CrucibleError::new(ErrorCode::Io).with_address("atomic write: no parent directory")
    })?;
    std::fs::create_dir_all(parent)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("atomic write: directory"))?;
    let name = path
        .file_name()
        .ok_or_else(|| CrucibleError::new(ErrorCode::Io).with_address("atomic write: file name"))?;
    let mut temporary = name.to_os_string();
    temporary.push(".tmp");
    let staging = parent.join(temporary);
    let mut file = std::fs::File::create(&staging)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("atomic write: file"))?;
    let filled = fill(&mut file);
    let sealed = filled.and_then(|()| {
        file.sync_all()
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("atomic write: file"))
    });
    drop(file);
    match sealed {
        Ok(()) => std::fs::rename(&staging, path).map_err(|_| {
            let _ = std::fs::remove_file(&staging);
            CrucibleError::new(ErrorCode::Io).with_address("atomic write: file")
        }),
        Err(error) => {
            let _ = std::fs::remove_file(&staging);
            Err(error)
        }
    }
}
