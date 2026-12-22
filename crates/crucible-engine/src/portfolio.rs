//! The portfolio of one installation: the file `portfolio\portfolio.json`
//! (`crucible.portfolio.v1`, docs/20 §11.5) and the `portfolio` chain
//! (docs/24 §3.6, H-232).
//!
//! * The engine host is the only writer. The file is sealed with the key of
//!   the installation and written by temporary file and atomic rename; a file
//!   whose signature does not verify is refused, never read.
//! * The `study_state` in the file is a cache. It is derived again from each
//!   project's chain and run state machine every time the portfolio is read
//!   ([`refresh`]); a change is recorded as `STUDY_STATE_CHANGED` in the
//!   `portfolio` chain **and** in the project's chain (docs/20 §1.1).
//! * Every change of the queue or of the capacity settings is an event of the
//!   `portfolio` chain: `STUDY_ENQUEUED` or `CONFIG_CHANGED` with the field and
//!   the old and new value, and the hash of the file after the change.
//!
//! **What this build does not do.** It does not run the scheduler: no step of
//! a study is started on its own (`portfolio.run` is refused), so no work unit
//! is estimated, admitted or parked, and the loader budget is not counted.
//! The blocking conditions it derives are the two the queue itself knows,
//! `HOLD` and `DEPENDENCY`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::portfolio::{self as core, BlockedOn, Readiness, Study, StudyFacts, StudyState};
use crucible_core::taxonomy::{ChainName, EventKind, ProjectState};
use crucible_ledger::chain::Chain;
use crucible_ledger::sign::SigningKey;
use crucible_ledger::{manifest, Event, EventDraft};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::machine::Stage;

/// Schema tag of the portfolio report.
pub const PORTFOLIO_REPORT_SCHEMA: &str = "crucible.portfolio_report.v1";

/// Priority of a study enqueued without one (docs/24 §3.1).
pub const DEFAULT_PRIORITY: u8 = 5;

/// The portfolio file (docs/20 §11.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortfolioFile {
    /// `crucible.portfolio.v1`.
    pub schema: String,
    /// The studies, in enqueue order.
    pub studies: Vec<Entry>,
    /// The capacity settings.
    pub capacity: CapacitySettings,
    /// The design gap guard (H-249).
    pub design_guard: DesignGuard,
    /// The waves and their cutover windows.
    pub waves: Vec<Wave>,
}

/// One study of the queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The study's project.
    pub project_id: String,
    /// Its source profile, as `project.create` declared it.
    pub source_profile: String,
    /// Its mapping template, as `project.create` declared it.
    pub template: String,
    /// 1 (highest) to 9.
    pub priority: u8,
    /// The wave, when it has one.
    pub wave: Option<String>,
    /// Studies that must reach a state first.
    pub depends_on: Vec<Dependency>,
    /// The planned date of its cutover (`YYYY-MM-DD`), declared.
    pub target_cutover: Option<String>,
    /// On hold, with its reason.
    pub hold: Option<Hold>,
    /// The last derived state: a cache, the chains are authoritative.
    pub study_state: String,
    /// When it became `BLOCKED`, as an ISO 8601 UTC instant.
    pub blocked_from: Option<String>,
}

/// A dependency of a study.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    /// The study it waits for.
    pub project_id: String,
    /// The state that study must reach.
    pub state: String,
}

/// A hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    /// Why.
    pub reason: String,
}

/// The capacity settings (docs/24 §3.2–§3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapacitySettings {
    /// Runs whose coordinator job may be loaded at once.
    pub max_parallel_runs: u32,
    /// Worker threads.
    pub cpu_workers: u32,
    /// Worker memory, in GiB.
    pub memory_gib: u64,
    /// Disk kept free, in GiB.
    pub disk_reserve_gib: u64,
    /// Share of the API burst limit, as a decimal string.
    pub api_budget_share: String,
    /// Share of the threads one study may take while another waits.
    pub max_share: String,
    /// Minutes after which a waiting study is parked.
    pub park_after_minutes: u32,
    /// Studies per green-lane batch sign-off.
    pub batch_max_studies: u32,
}

impl Default for CapacitySettings {
    fn default() -> Self {
        // docs/24 §3.2: 14 worker threads and 6 run slots on the factory host;
        // docs/14 §2: 20 GiB kept free.
        CapacitySettings {
            max_parallel_runs: 6,
            cpu_workers: 14,
            memory_gib: 8,
            disk_reserve_gib: 20,
            api_budget_share: "0.5".to_string(),
            max_share: "0.5".to_string(),
            park_after_minutes: 10,
            batch_max_studies: 10,
        }
    }
}

/// The design gap guard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignGuard {
    /// Above it the study is blocked with `DESIGN_GAP_TOO_LARGE`.
    pub max_new_items_per_study: u32,
}

/// A wave and its cutover window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wave {
    /// Its name.
    pub wave: String,
    /// The window.
    pub window: Window,
}

/// A window of dates, both included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    /// First day, `YYYY-MM-DD`.
    pub from: String,
    /// Last day, `YYYY-MM-DD`.
    pub to: String,
}

impl Default for PortfolioFile {
    fn default() -> Self {
        PortfolioFile {
            schema: core::PORTFOLIO_SCHEMA.to_string(),
            studies: Vec::new(),
            capacity: CapacitySettings::default(),
            design_guard: DesignGuard {
                max_new_items_per_study: 10,
            },
            waves: Vec::new(),
        }
    }
}

/// The directory of the portfolio under the data root.
pub fn directory(data_root: &Path) -> PathBuf {
    data_root.join("portfolio")
}

fn file_path(data_root: &Path) -> PathBuf {
    directory(data_root).join("portfolio.json")
}

/// The path of the `portfolio` chain.
pub fn chain_path(data_root: &Path) -> PathBuf {
    directory(data_root)
        .join("audit")
        .join("chains")
        .join("portfolio.jsonl")
}

fn invalid(address: impl Into<String>) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(address.into())
}

/// Reads the portfolio file; an installation without one has an empty
/// portfolio. A file whose signature does not verify is refused.
pub fn read(data_root: &Path, key: &SigningKey) -> Result<PortfolioFile> {
    let path = file_path(data_root);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(PortfolioFile::default()),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("portfolio.json")
    })?;
    let sealed = manifest::from_value(&value)?;
    manifest::verify(&sealed, &key.verifying_key()).map_err(|_| {
        CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("portfolio.json: the signature does not verify")
    })?;
    let file: PortfolioFile = serde_json::from_value(sealed.document).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("portfolio.json")
    })?;
    if file.schema != core::PORTFOLIO_SCHEMA {
        return Err(
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("portfolio.json: schema")
        );
    }
    Ok(file)
}

/// Seals and writes the portfolio file; returns the hash of what was written.
pub fn write(data_root: &Path, key: &SigningKey, file: &PortfolioFile) -> Result<String> {
    let value = crucible_core::jcs::to_value(file)
        .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("portfolio.json"))?;
    let sealed = manifest::seal(value, key)?;
    let bytes = sealed.to_bytes()?;
    std::fs::create_dir_all(directory(data_root))
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("portfolio: the directory"))?;
    crucible_ledger::fsutil::atomic_write(&file_path(data_root), &bytes)?;
    Ok(Hash::of(&bytes).to_b3())
}

/// Appends a signed event to the `portfolio` chain. One writer at a time.
pub fn append(data_root: &Path, key: &SigningKey, draft: EventDraft) -> Result<Event> {
    static APPEND: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = APPEND
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = chain_path(data_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("portfolio: the chain directory")
        })?;
    }
    let (mut chain, torn) = Chain::open(&path, ChainName::Portfolio, "", "")?;
    if let Some(torn) = torn {
        let draft = crucible_ledger::chain::torn_tail_draft(
            &torn,
            "portfolio",
            crucible_core::timefmt::now_unix_ms(),
        );
        chain.append_signed(draft, key)?;
    }
    chain.append_signed(draft, key)
}

/// The events of the `portfolio` chain.
pub fn events(data_root: &Path) -> Result<Vec<Event>> {
    let bytes = match std::fs::read(chain_path(data_root)) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(Vec::new()),
    };
    let mut out = Vec::new();
    for line in bytes.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        match Event::from_line(line) {
            Ok(event) => out.push(event),
            Err(_) => break,
        }
    }
    Ok(out)
}

/// A state of a study from its text.
pub fn parse_state(text: &str) -> Result<StudyState> {
    StudyState::ALL
        .into_iter()
        .find(|state| state.as_str() == text)
        .ok_or_else(|| invalid(format!("study state: {text} is not one of docs/24 §2.1")))
}

/// What a project's chain and its active run say about the study.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFacts {
    /// The facts of the derivation, without the blocking condition.
    pub facts: StudyFacts,
    /// GATE 0 passed at project level or an extract was written.
    pub source_ready: bool,
    /// The design of the identity the study rehearses in is snapshotted.
    pub design_ready: bool,
    /// A sign-off is the next step.
    pub signoff_due: bool,
    /// The active run and its stage, when there is one.
    pub active_run: Option<(String, Stage)>,
}

/// Reads the facts of one project (docs/24 §2.4): a pure function of its
/// chain, its project file and the state machine of its active run.
pub fn project_facts(data_root: &Path, project_id: &str) -> Result<ProjectFacts> {
    let file = crate::project::read(data_root, project_id)?.ok_or_else(|| {
        invalid(format!(
            "portfolio: the project {project_id} does not exist"
        ))
    })?;
    let events = crate::run::events(data_root, project_id)?;
    let extracted = events
        .iter()
        .any(|event| event.kind == EventKind::ExtractWritten);
    let preflight_passed = events
        .iter()
        .rev()
        .find(|event| event.kind == EventKind::PreconditionChecked)
        .and_then(|event| event.data.get("result").and_then(Value::as_str))
        == Some("PASS");
    let snapshotted = !file.contracts.test.is_empty() || !file.contracts.prod.is_empty();
    let design_ready = if file.identity_test.is_some() {
        !file.contracts.test.is_empty()
    } else {
        !file.contracts.prod.is_empty()
    };
    // The active run: the last one that is neither abandoned nor superseded.
    let mut active_run = None;
    for record in crate::run::runs(data_root, project_id)?.iter().rev() {
        let path = crate::run::run_dir(data_root, project_id, &record.run_id).join("machine.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let machine: crate::machine::RunMachine = serde_json::from_str(&text).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "portfolio: the state machine of {} is not readable",
                record.run_id
            ))
        })?;
        if matches!(machine.stage, Stage::Abandoned | Stage::Superseded) {
            continue;
        }
        active_run = Some((record.run_id.clone(), machine.stage));
        break;
    }
    let stage = active_run.as_ref().map(|(_, stage)| *stage);
    let reached = |at_least: Stage| stage.is_some_and(|stage| stage >= at_least);
    let facts = StudyFacts {
        extracted_and_snapshotted: extracted && snapshotted,
        plan_and_dry_run: reached(Stage::Planned),
        signed_off_1: reached(Stage::SignedOff1),
        ready_for_sign_off_2: reached(Stage::Rehearsed),
        signed_off_2: reached(Stage::SignedOff2),
        in_cutover: reached(Stage::Cutover),
        reconciled: reached(Stage::Verified),
        project_closed: file.state == ProjectState::Closed,
        blocked_on: None,
    };
    Ok(ProjectFacts {
        signoff_due: matches!(stage, Some(Stage::Planned) | Some(Stage::Rehearsed)),
        facts,
        source_ready: preflight_passed || extracted,
        design_ready,
        active_run,
    })
}

/// One change of a derived state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateChange {
    /// The study.
    pub project_id: String,
    /// The cached state.
    pub from: String,
    /// The derived one.
    pub to: String,
    /// For `BLOCKED`, why.
    pub blocked_on: Option<&'static str>,
}

/// The studies of the portfolio, derived now.
#[derive(Debug, Clone)]
pub struct Derived {
    /// Each study, in enqueue order.
    pub studies: Vec<Study>,
    /// The facts read for each.
    pub facts: BTreeMap<String, ProjectFacts>,
    /// The states that differ from the cache.
    pub changes: Vec<StateChange>,
}

/// `true` when `day` (`YYYY-MM-DD`) lies inside the window of the wave.
fn in_window(file: &PortfolioFile, wave: Option<&str>, day: &str) -> bool {
    let Some(wave) = wave else {
        return false;
    };
    file.waves
        .iter()
        .find(|entry| entry.wave == wave)
        .is_some_and(|entry| entry.window.from.as_str() <= day && day <= entry.window.to.as_str())
}

/// Derives the state of every study and updates the cache of `file`. The
/// caller records the changes and writes the file.
pub fn refresh(data_root: &Path, file: &mut PortfolioFile, now_ms: i64) -> Result<Derived> {
    let enqueued = enqueue_times(data_root)?;
    let today = crucible_core::timefmt::iso8601_utc(now_ms)
        .get(..10)
        .unwrap_or_default()
        .to_string();
    let mut facts_by_project = BTreeMap::new();
    let mut studies = Vec::new();
    for (index, entry) in file.studies.iter().enumerate() {
        let facts = project_facts(data_root, &entry.project_id)?;
        let mut depends_on = Vec::new();
        for dependency in &entry.depends_on {
            depends_on.push((
                dependency.project_id.clone(),
                parse_state(&dependency.state)?,
            ));
        }
        let (since_ms, order) = enqueued
            .get(&entry.project_id)
            .copied()
            .unwrap_or((now_ms, index as u64));
        let mut study_facts = facts.facts.clone();
        if entry.hold.is_some() {
            study_facts.blocked_on = Some(BlockedOn::Hold);
        }
        studies.push(Study {
            project_id: entry.project_id.clone(),
            priority: entry.priority,
            wave: entry.wave.clone(),
            in_cutover_window: in_window(file, entry.wave.as_deref(), &today),
            depends_on,
            source_ready: facts.source_ready,
            design_ready: facts.design_ready,
            hold: entry.hold.as_ref().map(|hold| hold.reason.clone()),
            age_seconds: u64::try_from((now_ms - since_ms).max(0) / 1000).unwrap_or(0),
            enqueue_order: order,
            state: core::derive_state(&study_facts),
            facts: study_facts,
            signoff_due: facts.signoff_due,
            external_wait_seconds: None,
        });
        facts_by_project.insert(entry.project_id.clone(), facts);
    }
    // A dependency is met on the state the other study reached by itself.
    let states: BTreeMap<String, StudyState> = studies
        .iter()
        .map(|study| (study.project_id.clone(), study.state))
        .collect();
    for study in &mut studies {
        let unmet = study
            .depends_on
            .iter()
            .any(|(project, required)| states.get(project).is_none_or(|state| state < required));
        if unmet && study.facts.blocked_on.is_none() && study.state != StudyState::Closed {
            study.facts.blocked_on = Some(BlockedOn::Dependency);
            study.state = core::derive_state(&study.facts);
        }
    }
    let mut changes = Vec::new();
    let instant = crucible_core::timefmt::iso8601_utc(now_ms);
    for (entry, study) in file.studies.iter_mut().zip(&studies) {
        let to = study.state.as_str().to_string();
        if entry.study_state != to {
            changes.push(StateChange {
                project_id: entry.project_id.clone(),
                from: entry.study_state.clone(),
                to: to.clone(),
                blocked_on: study.facts.blocked_on.map(BlockedOn::as_str),
            });
            entry.blocked_from = (study.state == StudyState::Blocked).then(|| instant.clone());
            entry.study_state = to;
        }
    }
    Ok(Derived {
        studies,
        facts: facts_by_project,
        changes,
    })
}

/// When each study was enqueued, and in which order: the last
/// `STUDY_ENQUEUED` of each project in the `portfolio` chain.
fn enqueue_times(data_root: &Path) -> Result<BTreeMap<String, (i64, u64)>> {
    let mut out = BTreeMap::new();
    for event in events(data_root)? {
        if event.kind != EventKind::StudyEnqueued {
            continue;
        }
        if let Some(project) = event.data.get("project_id").and_then(Value::as_str) {
            out.insert(project.to_string(), (event.ts_unix_ms, event.seq));
        }
    }
    Ok(out)
}

/// The next step of a study in a given state, and whether a person takes it
/// (docs/24 §3.3: the scheduler never signs, decides or writes to prod).
pub fn next_step(state: StudyState) -> (&'static str, bool) {
    match state {
        StudyState::Intake => (
            "GATE 0 and GATE 1: preflight, extract and contract snapshot",
            false,
        ),
        StudyState::Profiled => ("GATE 2: the plan", false),
        StudyState::Mapped => ("sign-off 1", true),
        StudyState::SignedOff1 => ("GATE 3 to 4.5: transform, check and rehearsal", false),
        StudyState::Rehearsed => ("sign-off 2", true),
        StudyState::SignedOff2 => ("cutover go/no-go", true),
        StudyState::Cutover => ("GATE 5 and 5.5: load and verify", true),
        StudyState::Reconciled => ("final report and close act", true),
        StudyState::Closed => ("none", false),
        StudyState::Blocked => ("clear the block", true),
    }
}

/// The JSON of one study for `portfolio.status` and `portfolio.plan`.
pub fn study_value(entry: &Entry, study: &Study, facts: Option<&ProjectFacts>) -> Value {
    let (step, human) = next_step(study.state);
    json!({
        "project_id": entry.project_id,
        "study_state": study.state.as_str(),
        "blocked_on": study.facts.blocked_on.map(BlockedOn::as_str),
        "blocked_from": entry.blocked_from,
        "priority": entry.priority,
        "wave": entry.wave,
        "target_cutover": entry.target_cutover,
        "hold": entry.hold.as_ref().map(|hold| hold.reason.clone()),
        "depends_on": entry.depends_on,
        "source_profile": entry.source_profile,
        "template": entry.template,
        "age_seconds": study.age_seconds,
        "signoff_due": study.signoff_due,
        "in_cutover_window": study.in_cutover_window,
        "active_run": facts.and_then(|facts| facts.active_run.as_ref()).map(|(run, stage)| json!({
            "run_id": run,
            "stage": stage.as_str(),
        })),
        "next_step": step,
        "next_step_is_human": human,
    })
}

/// The readiness of each study (docs/24 §3.1).
pub fn readiness(studies: &[Study]) -> BTreeMap<String, Readiness> {
    let states: BTreeMap<String, StudyState> = studies
        .iter()
        .map(|study| (study.project_id.clone(), study.state))
        .collect();
    studies
        .iter()
        .map(|study| (study.project_id.clone(), study.readiness(&states)))
        .collect()
}

/// Applies one capacity key; returns the old and the new value.
pub fn set_capacity(
    capacity: &mut CapacitySettings,
    key: &str,
    value: &Value,
) -> Result<(Value, Value)> {
    let integer = |minimum: u64| -> Result<u64> {
        let number = value
            .as_u64()
            .or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
            .ok_or_else(|| invalid(format!("capacity.{key}: an integer")))?;
        if number < minimum {
            return Err(invalid(format!("capacity.{key}: at least {minimum}")));
        }
        Ok(number)
    };
    let share = || -> Result<String> {
        let text = value
            .as_str()
            .map(str::to_string)
            .or_else(|| value.as_f64().map(|number| number.to_string()))
            .ok_or_else(|| invalid(format!("capacity.{key}: a decimal")))?;
        let valid = text.split_once('.').map_or_else(
            || !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()),
            |(whole, part)| {
                !whole.is_empty()
                    && !part.is_empty()
                    && whole.bytes().all(|b| b.is_ascii_digit())
                    && part.bytes().all(|b| b.is_ascii_digit())
            },
        );
        let in_range = text
            .parse::<f64>()
            .is_ok_and(|number| number > 0.0 && number <= 1.0);
        if !valid || !in_range {
            return Err(invalid(format!(
                "capacity.{key}: a decimal above 0 and at most 1"
            )));
        }
        Ok(text)
    };
    let narrow = |number: u64| -> Result<u32> {
        u32::try_from(number).map_err(|_| invalid(format!("capacity.{key}: too large")))
    };
    let old = serde_json::to_value(&*capacity)
        .ok()
        .and_then(|all| all.get(key).cloned())
        .ok_or_else(|| {
            invalid(format!(
                "capacity.{key}: not a capacity key of docs/24 §3.2"
            ))
        })?;
    match key {
        "max_parallel_runs" => capacity.max_parallel_runs = narrow(integer(1)?)?,
        "cpu_workers" => capacity.cpu_workers = narrow(integer(1)?)?,
        "memory_gib" => capacity.memory_gib = integer(1)?,
        "disk_reserve_gib" => capacity.disk_reserve_gib = integer(0)?,
        "api_budget_share" => capacity.api_budget_share = share()?,
        "max_share" => capacity.max_share = share()?,
        "park_after_minutes" => capacity.park_after_minutes = narrow(integer(0)?)?,
        "batch_max_studies" => capacity.batch_max_studies = narrow(integer(1)?)?,
        _ => {
            return Err(invalid(format!(
                "capacity.{key}: not a capacity key of docs/24 §3.2"
            )))
        }
    }
    let new = serde_json::to_value(&*capacity)
        .ok()
        .and_then(|all| all.get(key).cloned())
        .unwrap_or(Value::Null);
    Ok((old, new))
}

/// `true` for a calendar date `YYYY-MM-DD`.
pub fn is_date(text: &str) -> bool {
    text.len() == 10 && crucible_core::timefmt::is_calendar_date(text)
}

/// Time spent in each state by each study, from the `STUDY_STATE_CHANGED`
/// events of the `portfolio` chain inside `[from_ms, to_ms]` (docs/24 §9.2).
/// The state a study is in at `to_ms` counts up to `to_ms`.
pub fn lead_times(
    events: &[Event],
    from_ms: i64,
    to_ms: i64,
) -> BTreeMap<String, BTreeMap<String, i64>> {
    let mut out: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    let mut open: BTreeMap<String, (String, i64)> = BTreeMap::new();
    for event in events {
        let Some(project) = event.data.get("project_id").and_then(Value::as_str) else {
            continue;
        };
        let entered = match event.kind {
            EventKind::StudyEnqueued => event
                .data
                .get("study_state")
                .and_then(Value::as_str)
                .map(str::to_string),
            EventKind::StudyStateChanged => event
                .data
                .get("to")
                .and_then(Value::as_str)
                .map(str::to_string),
            _ => None,
        };
        let Some(state) = entered else {
            continue;
        };
        let at = event.ts_unix_ms;
        if let Some((previous, since)) = open.remove(project) {
            let start = since.max(from_ms);
            let end = at.min(to_ms);
            if end > start {
                *out.entry(project.to_string())
                    .or_default()
                    .entry(previous)
                    .or_insert(0) += end - start;
            }
        }
        open.insert(project.to_string(), (state, at));
    }
    for (project, (state, since)) in open {
        let start = since.max(from_ms);
        if to_ms > start {
            *out.entry(project).or_default().entry(state).or_insert(0) += to_ms - start;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: EventKind, seq: u64, ts: i64, data: Value) -> Event {
        Event {
            schema: crucible_ledger::EVENT_SCHEMA.to_string(),
            event_id: crucible_core::ids::event_id("portfolio", seq),
            chain: "portfolio".to_string(),
            seq,
            prev: Hash::of(b""),
            caused_by: Vec::new(),
            ts_unix_ms: ts,
            project_id: None,
            run_id: None,
            gate: None,
            kind,
            actor: None,
            subject: json!({}),
            data,
            reason_code: None,
            signature: None,
        }
    }

    #[test]
    fn a_capacity_key_is_checked_and_reported_with_its_old_value() {
        let mut capacity = CapacitySettings::default();
        let (old, new) = set_capacity(&mut capacity, "cpu_workers", &json!(8)).unwrap();
        assert_eq!((old, new), (json!(14), json!(8)));
        assert!(set_capacity(&mut capacity, "cpu_workers", &json!(0)).is_err());
        assert!(set_capacity(&mut capacity, "max_share", &json!("1.5")).is_err());
        assert!(set_capacity(&mut capacity, "max_share", &json!("0.25")).is_ok());
        assert_eq!(capacity.max_share, "0.25");
        assert!(set_capacity(&mut capacity, "threads", &json!(4)).is_err());
    }

    #[test]
    fn the_lead_time_of_a_state_runs_from_its_event_to_the_next() {
        let events = vec![
            event(
                EventKind::StudyEnqueued,
                1,
                1_000,
                json!({ "project_id": "prj_a", "study_state": "INTAKE" }),
            ),
            event(
                EventKind::StudyStateChanged,
                2,
                5_000,
                json!({ "project_id": "prj_a", "from": "INTAKE", "to": "PROFILED" }),
            ),
        ];
        let times = lead_times(&events, 0, 9_000);
        assert_eq!(times["prj_a"]["INTAKE"], 4_000);
        assert_eq!(times["prj_a"]["PROFILED"], 4_000);
        // A period that starts later cuts the first state.
        let times = lead_times(&events, 3_000, 9_000);
        assert_eq!(times["prj_a"]["INTAKE"], 2_000);
    }

    #[test]
    fn every_state_has_its_text_and_a_next_step() {
        for state in StudyState::ALL {
            assert_eq!(parse_state(state.as_str()).unwrap(), state);
            assert!(!next_step(state).0.is_empty());
        }
        assert!(parse_state("DONE").is_err());
    }

    #[test]
    fn the_file_is_sealed_and_a_changed_file_is_refused() {
        let root = std::env::temp_dir().join(format!("crucible-portfolio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let key = SigningKey::from_seed(&[7; 32]);
        assert_eq!(read(&root, &key).unwrap(), PortfolioFile::default());
        let mut file = PortfolioFile::default();
        file.waves.push(Wave {
            wave: "W1".to_string(),
            window: Window {
                from: "2027-01-01".to_string(),
                to: "2027-01-31".to_string(),
            },
        });
        write(&root, &key, &file).unwrap();
        assert_eq!(read(&root, &key).unwrap(), file);
        let path = file_path(&root);
        let text = std::fs::read_to_string(&path).unwrap().replace("W1", "W9");
        std::fs::write(&path, text).unwrap();
        assert!(read(&root, &key).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
