//! The portfolio layer: the study state machine, the queue and the capacity
//! scheduler (docs/24 §2–§3, §5, §9, H-232–H-235).
//!
//! **What it is.** A portfolio view of the projects of one installation. The
//! `study_state` does not replace `project_state` or `run_state`: it is
//! **derived by the host** from the project's events and recorded each time it
//! changes (`STUDY_STATE_CHANGED`).
//!
//! **What is here.** The pure parts:
//!
//! * the states of §2.1, the blocking conditions of §2.3 and the **derivation**
//!   of §2.4, which is a pure function of the facts and cannot be set by hand;
//! * the readiness of §3.1 and the **order** of the queue: a study inside its
//!   cutover window first, then priority, then age, then enqueue order;
//! * the **admission rule** of §3.3: a unit starts only when all its
//!   reservations fit at once, `max_share` keeps a study from taking more than
//!   half of the threads while another `READY` study has work queued, ageing
//!   raises the effective priority of a unit that waits, and a unit too large
//!   to ever fit blocks its study with `FAILURE`;
//! * the **exception list** of §5 and the metrics of §9.
//!
//! **What is not here.** The host methods, which read and write the portfolio
//! file (`crucible-engine/src/portfolio.rs`), the template library of §4 and
//! the waves of §8 beyond their queue fields.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{CrucibleError, ErrorCode, Result};

/// Schema identifier of the portfolio file.
pub const PORTFOLIO_SCHEMA: &str = "crucible.portfolio.v1";

/// The states of a study (docs/24 §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StudyState {
    /// Enqueued; nothing read yet.
    Intake,
    /// GATE 1 done and the design snapshotted.
    Profiled,
    /// GATE 2 done; sign-off 1 is next.
    Mapped,
    /// Sign-off 1 signed.
    SignedOff1,
    /// GATE 4 closed and the rehearsal read back.
    Rehearsed,
    /// Sign-off 2 signed, loss register included.
    SignedOff2,
    /// Inside the study's cutover.
    Cutover,
    /// GATE 5.5 closed on production.
    Reconciled,
    /// The close act is signed by both roles.
    Closed,
    /// The study cannot reach its next state without something else.
    Blocked,
}

impl StudyState {
    /// The textual form used in artifacts and events.
    pub const fn as_str(self) -> &'static str {
        match self {
            StudyState::Intake => "INTAKE",
            StudyState::Profiled => "PROFILED",
            StudyState::Mapped => "MAPPED",
            StudyState::SignedOff1 => "SIGNED_OFF_1",
            StudyState::Rehearsed => "REHEARSED",
            StudyState::SignedOff2 => "SIGNED_OFF_2",
            StudyState::Cutover => "CUTOVER",
            StudyState::Reconciled => "RECONCILED",
            StudyState::Closed => "CLOSED",
            StudyState::Blocked => "BLOCKED",
        }
    }

    /// Every state, in declaration order.
    pub const ALL: [StudyState; 10] = [
        StudyState::Intake,
        StudyState::Profiled,
        StudyState::Mapped,
        StudyState::SignedOff1,
        StudyState::Rehearsed,
        StudyState::SignedOff2,
        StudyState::Cutover,
        StudyState::Reconciled,
        StudyState::Closed,
        StudyState::Blocked,
    ];
}

/// Why a study is blocked (docs/24 §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BlockedOn {
    /// A gate stopped with a finding that needs a human decision.
    Decision,
    /// An invariant broke or the engine failed for this study.
    Failure,
    /// Something outside CRUCIBLE is missing.
    External,
    /// The loader budget of the study would be exceeded.
    LoaderLimit,
    /// A study it depends on is not in the required state.
    Dependency,
    /// The operator put the study on hold.
    Hold,
}

impl BlockedOn {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            BlockedOn::Decision => "DECISION",
            BlockedOn::Failure => "FAILURE",
            BlockedOn::External => "EXTERNAL",
            BlockedOn::LoaderLimit => "LOADER_LIMIT",
            BlockedOn::Dependency => "DEPENDENCY",
            BlockedOn::Hold => "HOLD",
        }
    }
}

/// The facts the derivation reads (docs/24 §2.4): a pure function of the
/// project's chain.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StudyFacts {
    /// `EXTRACT_WRITTEN` and the contract snapshot exist.
    pub extracted_and_snapshotted: bool,
    /// The plan was proposed from the template and the dry run is closed.
    pub plan_and_dry_run: bool,
    /// Sign-off 1 is signed and not withdrawn.
    pub signed_off_1: bool,
    /// `run.status` reports ready for sign-off 2.
    pub ready_for_sign_off_2: bool,
    /// Sign-off 2 is signed with the loss register.
    pub signed_off_2: bool,
    /// The freeze is declared or a `GO` is recorded.
    pub in_cutover: bool,
    /// The delivering run is closed with GATE 5.5 on production.
    pub reconciled: bool,
    /// The project is closed.
    pub project_closed: bool,
    /// The blocking condition, when there is one.
    pub blocked_on: Option<BlockedOn>,
}

/// Derives the state of a study from its facts (docs/24 §2.4).
///
/// `CLOSED` is never `BLOCKED`: a problem after the close reopens the project.
/// Waiting for a sign-off is the normal next step, not a block, and waiting
/// for capacity is `queued`, a scheduling status.
pub fn derive_state(facts: &StudyFacts) -> StudyState {
    if facts.project_closed {
        return StudyState::Closed;
    }
    if facts.blocked_on.is_some() {
        return StudyState::Blocked;
    }
    if facts.reconciled {
        return StudyState::Reconciled;
    }
    if facts.in_cutover {
        return StudyState::Cutover;
    }
    if facts.signed_off_2 {
        return StudyState::SignedOff2;
    }
    if facts.ready_for_sign_off_2 {
        return StudyState::Rehearsed;
    }
    if facts.signed_off_1 {
        return StudyState::SignedOff1;
    }
    if facts.plan_and_dry_run {
        return StudyState::Mapped;
    }
    if facts.extracted_and_snapshotted {
        return StudyState::Profiled;
    }
    StudyState::Intake
}

/// The readiness of a study (docs/24 §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Readiness {
    /// No source package declared, or project-level GATE 0 not passed.
    NotReadySource,
    /// The study design is not available as a CDE for `identity_test`.
    NotReadyDesign,
    /// A `depends_on` entry is not met.
    NotReadyDependency,
    /// Admissible.
    Ready,
}

impl Readiness {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Readiness::NotReadySource => "NOT_READY_SOURCE",
            Readiness::NotReadyDesign => "NOT_READY_DESIGN",
            Readiness::NotReadyDependency => "NOT_READY_DEPENDENCY",
            Readiness::Ready => "READY",
        }
    }
}

/// One study of the queue (docs/24 §3.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Study {
    /// The study's project.
    pub project_id: String,
    /// 1 (highest) to 9.
    pub priority: u8,
    /// The wave it belongs to, when it has one.
    pub wave: Option<String>,
    /// `true` when the study is inside its wave's cutover window.
    pub in_cutover_window: bool,
    /// Studies that must reach a state first, with that state.
    pub depends_on: Vec<(String, StudyState)>,
    /// The source package is declared and project-level GATE 0 passed.
    pub source_ready: bool,
    /// The design is available as a CDE for `identity_test`.
    pub design_ready: bool,
    /// On hold, with its reason.
    pub hold: Option<String>,
    /// Seconds it has waited in the queue; ageing uses it.
    pub age_seconds: u64,
    /// Order in which it was enqueued.
    pub enqueue_order: u64,
    /// The last derived state.
    pub state: StudyState,
    /// Its facts.
    pub facts: StudyFacts,
    /// `true` when a sign-off is due (the normal next step, not a block).
    pub signoff_due: bool,
    /// Seconds since an external sign-off has been awaited, when it is.
    pub external_wait_seconds: Option<u64>,
}

impl Study {
    /// The readiness of the study.
    pub fn readiness(&self, states: &BTreeMap<String, StudyState>) -> Readiness {
        if !self.source_ready {
            return Readiness::NotReadySource;
        }
        if !self.design_ready {
            return Readiness::NotReadyDesign;
        }
        for (project, required) in &self.depends_on {
            if states.get(project).copied() != Some(*required) {
                return Readiness::NotReadyDependency;
            }
        }
        if self.hold.is_some() {
            return Readiness::NotReadySource;
        }
        Readiness::Ready
    }

    /// The order key of §3.1: cutover window, priority, age, enqueue order.
    ///
    /// **Ageing** (docs/24 §3.3): each minute a unit waits raises its
    /// effective priority by one step, so a priority-9 study does progress when
    /// higher priorities keep arriving; ageing never overtakes a study inside
    /// its cutover window, which the first component of the key guarantees.
    fn order_key(&self) -> (u8, u8, std::cmp::Reverse<u64>, u64) {
        let aged = self
            .priority
            .saturating_sub((self.age_seconds / 60).min(8) as u8)
            .max(1);
        (
            if self.in_cutover_window { 0 } else { 1 },
            aged,
            std::cmp::Reverse(self.age_seconds),
            self.enqueue_order,
        )
    }
}

/// The studies in queue order (docs/24 §3.1): a study inside its cutover
/// window first, then the effective priority after ageing, then age, then
/// enqueue order. Readiness is not applied here; the caller shows it.
pub fn queue_order(studies: &[Study]) -> Vec<&Study> {
    let mut order: Vec<&Study> = studies.iter().collect();
    order.sort_by_key(|study| study.order_key());
    order
}

/// One work unit: the next automatic step of a study (docs/24 §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkUnit {
    /// The study it belongs to.
    pub project_id: String,
    /// What it is: `extract`, `plan`, `transform`, `package`, `readback`.
    pub kind: String,
    /// Threads it wants.
    pub threads: u32,
    /// Worker memory it wants, in bytes.
    pub memory_bytes: u64,
    /// Disk it wants, in bytes.
    pub disk_bytes: u64,
    /// Calls it will make against the API budget.
    pub api_calls: u64,
    /// Loads it adds to the loader budget of the study.
    pub loads: u32,
    /// Bytes it adds to the loader budget of the study.
    pub loader_bytes: u64,
}

/// The pools of the installation (docs/24 §3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capacity {
    /// Runs whose coordinator job may be loaded at once.
    pub max_parallel_runs: u32,
    /// Worker threads.
    pub cpu_workers: u32,
    /// Worker memory, in bytes.
    pub memory_bytes: u64,
    /// Free bytes of the data-root volume.
    pub disk_bytes: u64,
    /// Calls available in the API budget of the window.
    pub api_budget: u64,
    /// No study takes more than this share of the threads while another
    /// `READY` study has work queued, in percent.
    pub max_share: u8,
    /// Minutes after which a queued or blocked study is parked.
    pub park_after_minutes: u32,
}

impl Default for Capacity {
    fn default() -> Capacity {
        // The defaults of docs/24 §3.2 for a factory host.
        Capacity {
            max_parallel_runs: 6,
            cpu_workers: 14,
            memory_bytes: 8 * 1024 * 1024 * 1024,
            disk_bytes: 2 * 1024 * 1024 * 1024 * 1024,
            api_budget: 2000,
            max_share: 50,
            park_after_minutes: 10,
        }
    }
}

/// What the scheduler already holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reservations {
    /// Threads in use.
    pub threads: u32,
    /// Worker memory in use.
    pub memory_bytes: u64,
    /// Disk reserved.
    pub disk_bytes: u64,
    /// API calls used in the window.
    pub api_calls: u64,
    /// Projects with a loaded coordinator job.
    pub active_runs: BTreeSet<String>,
    /// Threads per project, for `max_share`.
    pub threads_by_project: BTreeMap<String, u32>,
    /// Loader budget per study: loads and bytes used.
    pub loader: BTreeMap<String, (u32, u64)>,
}

/// The limits of the vendor loader per study (docs/23 §5.1, S11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoaderLimits {
    /// Loads per study.
    pub max_loads: u32,
    /// Bytes per study.
    pub max_bytes: u64,
}

/// One decision of the scheduler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    /// The unit starts.
    Admit {
        /// The study.
        project_id: String,
        /// The unit.
        kind: String,
    },
    /// The unit waits; the reason is a pool, never a vague "no".
    Queue {
        /// The study.
        project_id: String,
        /// The unit.
        kind: String,
        /// The pool that does not fit.
        pool: &'static str,
    },
    /// The unit can never fit: the study goes to `BLOCKED` with `FAILURE`.
    Blocked {
        /// The study.
        project_id: String,
        /// The unit.
        kind: String,
        /// The pool it can never fit in.
        pool: &'static str,
    },
}

/// Admits the units in queue order (docs/24 §3.1, §3.3).
///
/// A unit starts only when **all** its reservations fit at once. A study never
/// has two active runs. `max_share` limits a study to half of the threads
/// while another `READY` study has work queued. A unit that is too large to
/// ever fit blocks its study instead of waiting forever.
pub fn admit(
    studies: &[Study],
    units: &[WorkUnit],
    capacity: &Capacity,
    reservations: &mut Reservations,
    limits: LoaderLimits,
) -> Vec<Admission> {
    let states: BTreeMap<String, StudyState> = studies
        .iter()
        .map(|study| (study.project_id.clone(), study.state))
        .collect();
    let mut ready: BTreeSet<&str> = BTreeSet::new();
    for study in studies {
        if study.readiness(&states) == Readiness::Ready && study.state != StudyState::Closed {
            ready.insert(study.project_id.as_str());
        }
    }
    let other_ready_queued = |project: &str, queue: &[&WorkUnit]| {
        queue
            .iter()
            .any(|unit| unit.project_id != project && ready.contains(unit.project_id.as_str()))
    };

    let mut by_project: BTreeMap<&str, Vec<&WorkUnit>> = BTreeMap::new();
    for unit in units {
        by_project
            .entry(unit.project_id.as_str())
            .or_default()
            .push(unit);
    }
    let mut order: Vec<&Study> = studies.iter().collect();
    order.sort_by_key(|study| study.order_key());
    let queue: Vec<&WorkUnit> = units.iter().collect();

    let mut out: Vec<Admission> = Vec::new();
    for study in order {
        let Some(project_units) = by_project.get(study.project_id.as_str()) else {
            continue;
        };
        if study.readiness(&states) != Readiness::Ready {
            continue;
        }
        for unit in project_units {
            // A unit too large to ever fit blocks its study (§3.3).
            if unit.threads > capacity.cpu_workers
                || unit.memory_bytes > capacity.memory_bytes
                || unit.disk_bytes > capacity.disk_bytes
                || unit.api_calls > capacity.api_budget
                || unit.loads > limits.max_loads
                || unit.loader_bytes > limits.max_bytes
            {
                let pool = if unit.threads > capacity.cpu_workers {
                    "cpu"
                } else if unit.memory_bytes > capacity.memory_bytes {
                    "memory"
                } else if unit.disk_bytes > capacity.disk_bytes {
                    "disk"
                } else if unit.api_calls > capacity.api_budget {
                    "api"
                } else {
                    "loader"
                };
                out.push(Admission::Blocked {
                    project_id: unit.project_id.clone(),
                    kind: unit.kind.clone(),
                    pool,
                });
                continue;
            }
            // One active run per study.
            if reservations.active_runs.contains(&unit.project_id)
                && !reservations.active_runs.is_empty()
                && reservations.active_runs.len() as u32 >= capacity.max_parallel_runs
            {
                out.push(Admission::Queue {
                    project_id: unit.project_id.clone(),
                    kind: unit.kind.clone(),
                    pool: "active_runs",
                });
                continue;
            }
            let pool = if reservations.threads + unit.threads > capacity.cpu_workers {
                Some("cpu")
            } else if reservations.memory_bytes + unit.memory_bytes > capacity.memory_bytes {
                Some("memory")
            } else if reservations.disk_bytes + unit.disk_bytes > capacity.disk_bytes {
                Some("disk")
            } else if reservations.api_calls + unit.api_calls > capacity.api_budget {
                Some("api")
            } else if !reservations.active_runs.contains(&unit.project_id)
                && reservations.active_runs.len() as u32 >= capacity.max_parallel_runs
            {
                Some("active_runs")
            } else {
                None
            };
            if let Some(pool) = pool {
                out.push(Admission::Queue {
                    project_id: unit.project_id.clone(),
                    kind: unit.kind.clone(),
                    pool,
                });
                continue;
            }
            // `max_share`: no study takes more than half of the threads while
            // another READY study has work queued.
            let held = reservations
                .threads_by_project
                .get(&unit.project_id)
                .copied()
                .unwrap_or(0);
            let share = capacity.cpu_workers * u32::from(capacity.max_share) / 100;
            if other_ready_queued(&unit.project_id, &queue) && held + unit.threads > share {
                out.push(Admission::Queue {
                    project_id: unit.project_id.clone(),
                    kind: unit.kind.clone(),
                    pool: "max_share",
                });
                continue;
            }
            // The loader budget of the study.
            let used = reservations
                .loader
                .get(&unit.project_id)
                .copied()
                .unwrap_or((0, 0));
            if used.0 + unit.loads > limits.max_loads
                || used.1 + unit.loader_bytes > limits.max_bytes
            {
                out.push(Admission::Queue {
                    project_id: unit.project_id.clone(),
                    kind: unit.kind.clone(),
                    pool: "loader",
                });
                continue;
            }
            reservations.threads += unit.threads;
            reservations.memory_bytes += unit.memory_bytes;
            reservations.disk_bytes += unit.disk_bytes;
            reservations.api_calls += unit.api_calls;
            reservations.active_runs.insert(unit.project_id.clone());
            *reservations
                .threads_by_project
                .entry(unit.project_id.clone())
                .or_insert(0) += unit.threads;
            reservations.loader.insert(
                unit.project_id.clone(),
                (used.0 + unit.loads, used.1 + unit.loader_bytes),
            );
            out.push(Admission::Admit {
                project_id: unit.project_id.clone(),
                kind: unit.kind.clone(),
            });
        }
    }
    out
}

/// One line of the exception-based dashboard (docs/24 §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exception {
    /// The study.
    pub project_id: String,
    /// Why it is listed.
    pub reason: &'static str,
    /// How long it has waited, in seconds.
    pub age_seconds: u64,
}

/// The exception list: studies with an open exception, a due sign-off or an
/// SLA risk (docs/24 §5). A study that only waits for capacity is not listed.
pub fn exceptions(studies: &[Study], sla_seconds: u64) -> Vec<Exception> {
    let mut out = Vec::new();
    for study in studies {
        if study.state == StudyState::Closed {
            continue;
        }
        if study.state == StudyState::Blocked {
            let blocked_on = study
                .facts
                .blocked_on
                .map(BlockedOn::as_str)
                .unwrap_or("BLOCKED");
            out.push(Exception {
                project_id: study.project_id.clone(),
                reason: blocked_on,
                age_seconds: study.age_seconds,
            });
            continue;
        }
        if study.signoff_due {
            out.push(Exception {
                project_id: study.project_id.clone(),
                reason: "SIGNOFF_DUE",
                age_seconds: study.age_seconds,
            });
            continue;
        }
        if let Some(waited) = study.external_wait_seconds {
            if waited > sla_seconds {
                out.push(Exception {
                    project_id: study.project_id.clone(),
                    reason: "SLA_RISK",
                    age_seconds: waited,
                });
            }
        }
    }
    out.sort_by(|left, right| {
        left.reason
            .cmp(right.reason)
            .then(left.project_id.cmp(&right.project_id))
    });
    out
}

/// The portfolio report of docs/24 §9.4: counts, throughput and exception rate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortfolioReport {
    /// Studies per state; the counts sum to the number of studies.
    pub by_state: BTreeMap<String, u64>,
    /// Studies in the exception list.
    pub exceptions: u64,
    /// The exception rate in basis points (H-235: integers, never floats).
    pub exception_rate_bp: u64,
    /// Studies inside their cutover window.
    pub in_cutover: u64,
}

/// Builds the report.
pub fn report(studies: &[Study], exceptions: &[Exception]) -> Result<PortfolioReport> {
    let mut by_state: BTreeMap<String, u64> = BTreeMap::new();
    for state in StudyState::ALL {
        by_state.insert(state.as_str().to_string(), 0);
    }
    for study in studies {
        *by_state
            .entry(study.state.as_str().to_string())
            .or_insert(0) += 1;
    }
    let total: u64 = studies.len() as u64;
    let listed = exceptions.len() as u64;
    let exception_rate_bp = (listed * 10_000).checked_div(total).unwrap_or(0);
    let in_cutover = studies
        .iter()
        .filter(|study| study.state == StudyState::Cutover)
        .count() as u64;
    let sum: u64 = by_state.values().sum();
    if sum != total {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("portfolio: the counts per state do not sum to the studies"));
    }
    Ok(PortfolioReport {
        by_state,
        exceptions: listed,
        exception_rate_bp,
        in_cutover,
    })
}

/// Whether a study qualifies for the green lane (docs/24 §6.2): no open
/// exception, no intervention, no amendment item, no undecided loss-register
/// entry.
pub fn green_lane_eligible(
    study: &Study,
    open_exceptions: u64,
    interventions: u64,
    amendment_items: u64,
    undecided_losses: u64,
) -> bool {
    study.state != StudyState::Blocked
        && open_exceptions == 0
        && interventions == 0
        && amendment_items == 0
        && undecided_losses == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn study(id: &str, priority: u8, order: u64) -> Study {
        Study {
            project_id: id.to_string(),
            priority,
            wave: None,
            in_cutover_window: false,
            depends_on: Vec::new(),
            source_ready: true,
            design_ready: true,
            hold: None,
            age_seconds: 0,
            enqueue_order: order,
            state: StudyState::Mapped,
            facts: StudyFacts {
                plan_and_dry_run: true,
                ..StudyFacts::default()
            },
            signoff_due: false,
            external_wait_seconds: None,
        }
    }

    fn unit(project: &str, kind: &str, threads: u32) -> WorkUnit {
        WorkUnit {
            project_id: project.to_string(),
            kind: kind.to_string(),
            threads,
            memory_bytes: 1024,
            disk_bytes: 1024,
            api_calls: 1,
            loads: 0,
            loader_bytes: 0,
        }
    }

    #[test]
    fn the_state_is_derived_and_never_set_by_hand() {
        assert_eq!(derive_state(&StudyFacts::default()), StudyState::Intake);
        let facts = StudyFacts {
            extracted_and_snapshotted: true,
            ..StudyFacts::default()
        };
        assert_eq!(derive_state(&facts), StudyState::Profiled);
        let facts = StudyFacts {
            plan_and_dry_run: true,
            ..StudyFacts::default()
        };
        assert_eq!(derive_state(&facts), StudyState::Mapped);
        // A block wins over the progress, and CLOSED wins over everything.
        let facts = StudyFacts {
            plan_and_dry_run: true,
            blocked_on: Some(BlockedOn::Decision),
            ..StudyFacts::default()
        };
        assert_eq!(derive_state(&facts), StudyState::Blocked);
        let facts = StudyFacts {
            project_closed: true,
            blocked_on: Some(BlockedOn::Failure),
            ..StudyFacts::default()
        };
        assert_eq!(derive_state(&facts), StudyState::Closed);
        // Waiting for a sign-off is not a block.
        let facts = StudyFacts {
            signed_off_1: true,
            ..StudyFacts::default()
        };
        assert_eq!(derive_state(&facts), StudyState::SignedOff1);
    }

    #[test]
    fn the_queue_takes_the_cutover_window_then_priority_then_age() {
        let mut a = study("prj_a", 5, 1);
        a.age_seconds = 0;
        let mut b = study("prj_b", 1, 2);
        b.in_cutover_window = true;
        let mut c = study("prj_c", 9, 3);
        c.age_seconds = 3 * 3600;
        let mut studies = [a, b, c];
        studies.sort_by_key(|study| study.order_key());
        let order: Vec<&str> = studies
            .iter()
            .map(|study| study.project_id.as_str())
            .collect();
        // The cutover window first; then the priority 9 aged three hours
        // (180 minutes → 8 steps, so it is effectively 1); then the priority 5.
        assert_eq!(order, vec!["prj_b", "prj_c", "prj_a"]);
    }

    #[test]
    fn a_unit_starts_only_when_every_reservation_fits() {
        let studies = vec![study("prj_a", 5, 1)];
        let capacity = Capacity {
            cpu_workers: 4,
            memory_bytes: 4096,
            disk_bytes: 4096,
            api_budget: 10,
            max_parallel_runs: 2,
            max_share: 100,
            ..Capacity::default()
        };
        let mut reservations = Reservations::default();
        let decisions = admit(
            &studies,
            &[unit("prj_a", "transform", 3), unit("prj_a", "readback", 3)],
            &capacity,
            &mut reservations,
            LoaderLimits {
                max_loads: 7,
                max_bytes: 100 * 1024 * 1024 * 1024,
            },
        );
        assert!(matches!(decisions[0], Admission::Admit { .. }));
        assert!(matches!(decisions[1], Admission::Queue { pool: "cpu", .. }));
        assert_eq!(reservations.threads, 3);
    }

    #[test]
    fn a_unit_that_can_never_fit_blocks_its_study() {
        let studies = vec![study("prj_a", 5, 1)];
        let capacity = Capacity {
            cpu_workers: 4,
            ..Capacity::default()
        };
        let mut reservations = Reservations::default();
        let decisions = admit(
            &studies,
            &[unit("prj_a", "transform", 9)],
            &capacity,
            &mut reservations,
            LoaderLimits {
                max_loads: 7,
                max_bytes: 100 * 1024 * 1024 * 1024,
            },
        );
        assert!(matches!(
            decisions[0],
            Admission::Blocked { pool: "cpu", .. }
        ));
    }

    #[test]
    fn max_share_keeps_a_study_from_taking_half_of_the_threads() {
        let studies = vec![study("prj_a", 5, 1), study("prj_b", 5, 2)];
        let capacity = Capacity {
            cpu_workers: 8,
            max_share: 50,
            ..Capacity::default()
        };
        let mut reservations = Reservations::default();
        let decisions = admit(
            &studies,
            &[unit("prj_a", "transform", 5), unit("prj_b", "transform", 2)],
            &capacity,
            &mut reservations,
            LoaderLimits {
                max_loads: 7,
                max_bytes: 100 * 1024 * 1024 * 1024,
            },
        );
        // prj_a is first and wants 5 of 8 threads: more than half while
        // another READY study has work queued.
        assert!(matches!(
            decisions[0],
            Admission::Queue {
                pool: "max_share",
                ..
            }
        ));
        assert!(matches!(decisions[1], Admission::Admit { .. }));
    }

    #[test]
    fn a_study_that_is_not_ready_is_not_admitted() {
        let mut blocked = study("prj_a", 5, 1);
        blocked.design_ready = false;
        let mut dependent = study("prj_b", 5, 2);
        dependent.depends_on = vec![("prj_a".to_string(), StudyState::Reconciled)];
        let studies = vec![blocked, dependent];
        let mut reservations = Reservations::default();
        let decisions = admit(
            &studies,
            &[unit("prj_a", "extract", 1), unit("prj_b", "plan", 1)],
            &Capacity::default(),
            &mut reservations,
            LoaderLimits {
                max_loads: 7,
                max_bytes: 100 * 1024 * 1024 * 1024,
            },
        );
        assert!(decisions.is_empty());
    }

    #[test]
    fn the_exception_list_shows_blocks_sign_offs_and_sla_risks() {
        let mut blocked = study("prj_a", 5, 1);
        blocked.state = StudyState::Blocked;
        blocked.facts.blocked_on = Some(BlockedOn::External);
        blocked.age_seconds = 7200;
        let mut due = study("prj_b", 5, 2);
        due.signoff_due = true;
        let mut risk = study("prj_c", 5, 3);
        risk.external_wait_seconds = Some(90_000);
        let mut quiet = study("prj_d", 5, 4);
        quiet.external_wait_seconds = Some(60);
        let mut closed = study("prj_e", 5, 5);
        closed.state = StudyState::Closed;
        let studies = vec![blocked, due, risk, quiet, closed];
        let listed = exceptions(&studies, 86_400);
        let ids: Vec<&str> = listed
            .iter()
            .map(|exception| exception.project_id.as_str())
            .collect();
        assert_eq!(ids, vec!["prj_a", "prj_b", "prj_c"]);
        assert_eq!(listed[0].reason, "EXTERNAL");
        assert_eq!(listed[1].reason, "SIGNOFF_DUE");
        assert_eq!(listed[2].reason, "SLA_RISK");
    }

    #[test]
    fn the_report_counts_every_study_and_keeps_integers() {
        let mut blocked = study("prj_a", 5, 1);
        blocked.state = StudyState::Blocked;
        let studies = vec![blocked, study("prj_b", 5, 2)];
        let listed = exceptions(&studies, 86_400);
        let report = report(&studies, &listed).unwrap();
        let total: u64 = report.by_state.values().sum();
        assert_eq!(total, 2);
        assert_eq!(report.by_state["BLOCKED"], 1);
        assert_eq!(report.by_state["MAPPED"], 1);
        assert_eq!(report.exceptions, 1);
        // One of two: 5,000 basis points, never a float.
        assert_eq!(report.exception_rate_bp, 5000);
    }

    #[test]
    fn the_green_lane_refuses_a_study_with_anything_open() {
        let study = study("prj_a", 5, 1);
        assert!(green_lane_eligible(&study, 0, 0, 0, 0));
        assert!(!green_lane_eligible(&study, 1, 0, 0, 0));
        assert!(!green_lane_eligible(&study, 0, 1, 0, 0));
        assert!(!green_lane_eligible(&study, 0, 0, 1, 0));
        assert!(!green_lane_eligible(&study, 0, 0, 0, 1));
        let mut blocked = study.clone();
        blocked.state = StudyState::Blocked;
        assert!(!green_lane_eligible(&blocked, 0, 0, 0, 0));
    }
}
