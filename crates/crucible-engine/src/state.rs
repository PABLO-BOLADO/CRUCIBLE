//! The state cache (`state.db`, docs/01 §6.2, docs/20 §8).
//!
//! > `state/state.db` ← cache; there is no command queue.
//!
//! The cache **never rules**: on restart the host and its coordinator jobs
//! reconcile it from the artifacts. It exists so that the host does not have to
//! re-read every chain to answer "where am I".
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-14).** docs/20 §8 places
//! `state\state.db` under a run. Phase 0 has no runs, so the host keeps its
//! project-level cache at `projects\<p>\state\state.db`; the run-level cache
//! arrives with the coordinator jobs in Phase 2.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use rusqlite::{Connection, OptionalExtension};
use std::path::Path;

/// A key/value cache in SQLite (WAL, docs/14 §10).
#[derive(Debug)]
pub struct StateCache {
    connection: Connection,
}

impl StateCache {
    /// Opens (or creates) the cache.
    pub fn open(path: &Path) -> Result<StateCache> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("state.db: create_dir_all")
            })?;
        }
        let connection = Connection::open(path)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("state.db: open"))?;
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 CREATE TABLE IF NOT EXISTS cache (
                     key   TEXT PRIMARY KEY,
                     value TEXT NOT NULL
                 );",
            )
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("state.db: schema"))?;
        Ok(StateCache { connection })
    }

    /// Stores a value.
    pub fn put(&self, key: &str, value: &str) -> Result<()> {
        self.connection
            .execute(
                "INSERT INTO cache (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("state.db: put"))?;
        Ok(())
    }

    /// Reads a value.
    pub fn get(&self, key: &str) -> Result<Option<String>> {
        self.connection
            .query_row("SELECT value FROM cache WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("state.db: get"))
    }

    /// Records the head of a chain.
    pub fn set_chain_head(&self, chain: &str, seq: u64, head: &str) -> Result<()> {
        self.put(&format!("chain/{chain}/seq"), &seq.to_string())?;
        self.put(&format!("chain/{chain}/head"), head)
    }

    /// Reads the head of a chain.
    pub fn chain_head(&self, chain: &str) -> Result<Option<(u64, String)>> {
        let seq = self.get(&format!("chain/{chain}/seq"))?;
        let head = self.get(&format!("chain/{chain}/head"))?;
        match (seq, head) {
            (Some(seq), Some(head)) => Ok(Some((
                seq.parse().map_err(|_| {
                    CrucibleError::new(ErrorCode::SchemaViolation).with_address("state.db: seq")
                })?,
                head,
            ))),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("crucible-state-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn values_round_trip() {
        let root = scratch("kv");
        let cache = StateCache::open(&root.join("state.db")).unwrap();
        assert_eq!(cache.get("k").unwrap(), None);
        cache.put("k", "v").unwrap();
        assert_eq!(cache.get("k").unwrap(), Some("v".to_string()));
        cache.put("k", "w").unwrap();
        assert_eq!(cache.get("k").unwrap(), Some("w".to_string()));
    }

    #[test]
    fn chain_heads_round_trip() {
        let root = scratch("heads");
        let cache = StateCache::open(&root.join("state.db")).unwrap();
        assert_eq!(cache.chain_head("project").unwrap(), None);
        cache.set_chain_head("project", 12, "b3:abc").unwrap();
        assert_eq!(
            cache.chain_head("project").unwrap(),
            Some((12, "b3:abc".to_string()))
        );
    }

    #[test]
    fn the_cache_survives_reopening() {
        let root = scratch("reopen");
        let path = root.join("state.db");
        {
            let cache = StateCache::open(&path).unwrap();
            cache.put("k", "v").unwrap();
        }
        let cache = StateCache::open(&path).unwrap();
        assert_eq!(cache.get("k").unwrap(), Some("v".to_string()));
    }
}
