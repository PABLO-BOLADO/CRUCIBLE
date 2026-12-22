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
