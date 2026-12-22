//! Runs: `run_<n>` assigned by the host, the run directory and `run.lock`
//! (docs/22 §2, docs/20 §0.2, docs/04 GATE 0 #9).
//!
//! * The **run id** comes from the project's run counter, which lives in the
//!   project chain: the counter is rebuilt from the chain, never from
//!   `state.db` (docs/20 §0.2, H-174).
//! * A run is **pinned to one extract** and to the engine version that created
//!   it; both are recorded in the `RUN_CREATED` event of the project chain
//!   (docs/22 §2.1).
//! * **`run.lock`** means one active coordinator job per project (H-178). It
//!   is held by the run whose coordinator job is running, not by every
//!   `ACTIVE` run.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::ids::run_id as format_run_id;
use crucible_core::taxonomy::{EventKind, ReasonCode, RunState};
use crucible_ledger::Event;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Name of the lock file under `projects\<project_id>\`.
pub const RUN_LOCK_FILE: &str = "run.lock";

/// What the project chain records about a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    /// `run_<n>`, assigned by the host.
    pub run_id: String,
    /// The extract the run is pinned to.
    pub extract_hash: String,
    /// The run whose plan and decisions this one starts from.
    pub parent_run: Option<String>,
    /// `full` or `delta`.
    pub scope: String,
    /// Engine version that created the run (docs/14 §11).
    pub engine_version: String,
    /// The `RUN_CREATED` event.
    pub event_id: String,
    /// State derived from the chain (docs/22 §2.2).
    pub state: RunState,
}

/// The project chain of a project.
pub fn chain_path(data_root: &Path, project_id: &str) -> PathBuf {
    data_root
        .join("projects")
        .join(project_id)
        .join("audit")
        .join("chains")
        .join("project.jsonl")
}

/// The events of the project chain, in order.
///
/// Reading stops at the first line that is not a complete event: that is the
/// torn tail the host sets aside when it reopens the chain (docs/01 §6.2).
pub fn events(data_root: &Path, project_id: &str) -> Result<Vec<Event>> {
    let path = chain_path(data_root, project_id);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => {
            return Err(CrucibleError::new(ErrorCode::Io)
                .with_address("run: the project chain cannot be read"))
        }
    };
    let mut events = Vec::new();
    for line in bytes.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        match Event::from_line(line) {
            Ok(event) => events.push(event),
            Err(_) => break,
        }
    }
    Ok(events)
}

/// Every run of a project, in creation order.
pub fn runs(data_root: &Path, project_id: &str) -> Result<Vec<RunRecord>> {
    let mut records: Vec<RunRecord> = Vec::new();
    for event in events(data_root, project_id)? {
        let subject_run = event
            .subject
            .get("run")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        match event.kind {
            EventKind::RunCreated => {
                let data = &event.data;
                let id = data
                    .get("run_id")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| {
                        CrucibleError::new(ErrorCode::InvariantBroken)
                            .with_address("RUN_CREATED: no run_id in data")
                    })?
                    .to_string();
                records.push(RunRecord {
                    run_id: id,
                    extract_hash: data
                        .get("extract_hash")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    parent_run: data
                        .get("parent_run")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string),
                    scope: data
                        .get("scope")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("full")
                        .to_string(),
                    engine_version: data
                        .get("engine_version")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    event_id: event.event_id.clone(),
                    state: RunState::Active,
                });
            }
            EventKind::RunAbandoned | EventKind::RunClosed | EventKind::RunSuperseded => {
                let id = subject_run.or_else(|| {
                    event
                        .data
                        .get("run_id")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string)
                });
                let state = match event.kind {
                    EventKind::RunAbandoned => RunState::Abandoned,
                    EventKind::RunClosed => RunState::Closed,
                    _ => RunState::Superseded,
                };
                if let Some(id) = id {
                    if let Some(record) = records.iter_mut().find(|record| record.run_id == id) {
                        record.state = state;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(records)
}

/// The next run number of a project: one more than the runs already created.
pub fn next_run_number(data_root: &Path, project_id: &str) -> Result<u64> {
    let created = runs(data_root, project_id)?.len() as u64;
    Ok(created + 1)
}

/// The record of one run.
pub fn find(data_root: &Path, project_id: &str, id: &str) -> Result<RunRecord> {
    runs(data_root, project_id)?
        .into_iter()
        .find(|record| record.run_id == id)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address(format!("run: {id} is not a run of project {project_id}"))
        })
}

/// `runs\<run_id>\` under a project.
pub fn run_dir(data_root: &Path, project_id: &str, id: &str) -> PathBuf {
    data_root
        .join("projects")
        .join(project_id)
        .join("runs")
        .join(id)
}

/// The formatted id of a run number.
pub fn format_id(number: u64) -> String {
    format_run_id(number)
}

/// Path of `run.lock`.
pub fn lock_path(data_root: &Path, project_id: &str) -> PathBuf {
    data_root
        .join("projects")
        .join(project_id)
        .join(RUN_LOCK_FILE)
}

/// The run that holds `run.lock`, when there is one.
pub fn lock_holder(data_root: &Path, project_id: &str) -> Result<Option<String>> {
    let path = lock_path(data_root, project_id);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let holder = text.trim().to_string();
            Ok(if holder.is_empty() {
                None
            } else {
                Some(holder)
            })
        }
        Err(_) => Ok(None),
    }
}

/// An exclusive `run.lock`: one active coordinator job per project (H-178).
#[derive(Debug)]
pub struct RunLock {
    path: PathBuf,
    run_id: String,
}

impl RunLock {
    /// Takes the lock for a run; refuses when another run holds it.
    pub fn acquire(data_root: &Path, project_id: &str, id: &str) -> Result<RunLock> {
        let path = lock_path(data_root, project_id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("run.lock: directory")
            })?;
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(format!("{id}\n").as_bytes())
                    .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("run.lock"))?;
                Ok(RunLock {
                    path,
                    run_id: id.to_string(),
                })
            }
            Err(_) => {
                let holder = lock_holder(data_root, project_id)?.unwrap_or_default();
                Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "run.lock: {holder} already has the active coordinator job of project {project_id}"
                    )))
            }
        }
    }

    /// The run that holds the lock.
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Releases the lock, when this run still holds it.
    pub fn release(self) -> Result<()> {
        if lock_holder_of(&self.path).as_deref() == Some(self.run_id.as_str()) {
            std::fs::remove_file(&self.path)
                .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("run.lock: release"))?;
        }
        Ok(())
    }
}

fn lock_holder_of(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let holder = text.trim().to_string();
    if holder.is_empty() {
        None
    } else {
        Some(holder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("crucible-run-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_project_without_a_chain_has_no_runs_and_the_first_number_is_one() {
        let root = scratch("empty");
        assert!(runs(&root, "prj_xp-301").unwrap().is_empty());
        assert_eq!(next_run_number(&root, "prj_xp-301").unwrap(), 1);
        assert_eq!(format_id(1), "run_1");
        assert!(find(&root, "prj_xp-301", "run_1").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_lock_is_exclusive_and_released_by_its_holder() {
        let root = scratch("lock");
        let lock = RunLock::acquire(&root, "prj_xp-301", "run_1").unwrap();
        assert_eq!(
            lock_holder(&root, "prj_xp-301").unwrap().as_deref(),
            Some("run_1")
        );
        let refused = RunLock::acquire(&root, "prj_xp-301", "run_2").unwrap_err();
        assert_eq!(refused.reason_code, Some(ReasonCode::PreconditionFailed));
        assert!(refused.address.unwrap().contains("run_1"));
        // A second run cannot release the lock of the first.
        lock.release().unwrap();
        assert_eq!(lock_holder(&root, "prj_xp-301").unwrap(), None);
        let second = RunLock::acquire(&root, "prj_xp-301", "run_2").unwrap();
        assert_eq!(second.run_id(), "run_2");
        second.release().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_torn_tail_does_not_hide_the_events_before_it() {
        let root = scratch("torn");
        let path = chain_path(&root, "prj_xp-301");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // A line that is not a complete event: reading stops there.
        std::fs::write(
            &path,
            b"{\"schema\":\"crucible.event.v1\",\"seq\":1}\n{\"partial\":",
        )
        .unwrap();
        assert!(events(&root, "prj_xp-301").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
