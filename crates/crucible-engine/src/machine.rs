//! The state machine of a run (docs/22 §2–§9).
//!
//! A run is one effective plan applied to one extract. This module is the
//! **only** place that decides whether a gate may run: every host method that
//! advances a run asks [`RunMachine::require`] first, and every transition
//! appends an event to the run's chain. The machine holds no data of A or V.
//!
//! | Stage | What has happened | Next |
//! | --- | --- | --- |
//! | `Created` | `run new` pinned the run to an extract | GATE 2 |
//! | `Planned` | GATE 2 wrote the plan | sign-off 1 |
//! | `SignedOff1` | a Supervisor signed the plan | GATE 3 |
//! | `Transformed` | GATE 3 wrote B and the two auditors agreed | GATE 4 |
//! | `Checked` | GATE 4 passed its checks and wrote the report | GATE 4.5 |
//! | `Rehearsed` | the rehearsal in `identity_test` read back clean | sign-off 2 |
//! | `SignedOff2` | Release signed the evidence | cutover |
//! | `Cutover` | the window and the go/no-go are recorded | GATE 5 |
//! | `Loaded` | GATE 5 wrote to `identity_prod` | GATE 5.5 |
//! | `Verified` | GATE 5.5 closed against the prod ledger | report, close |
//! | `Reported` | the final report is signed | close |
//! | `Closed` | the close act is signed | terminal |
//!
//! `ABANDONED` and `SUPERSEDED` are terminal states of the run itself
//! (docs/22 §2.2); `SUPERSEDED` is set by the engine when a corrective child
//! run covers every key the parent left with a discrepancy.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::ReasonCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The stage a run has reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stage {
    /// `run new`.
    Created,
    /// GATE 2 wrote the plan.
    Planned,
    /// Sign-off 1 is signed.
    SignedOff1,
    /// GATE 3 wrote B and the two auditors agreed (GATE 3.2).
    Transformed,
    /// GATE 4 passed and wrote the report.
    Checked,
    /// GATE 4.5 rehearsed in `identity_test` and read back clean.
    Rehearsed,
    /// Sign-off 2 is signed.
    SignedOff2,
    /// The cutover window and the go/no-go are recorded.
    Cutover,
    /// GATE 5 wrote to `identity_prod`.
    Loaded,
    /// GATE 5.5 closed against the prod ledger.
    Verified,
    /// The final report is signed.
    Reported,
    /// The close act is signed.
    Closed,
    /// The run was abandoned (docs/22 §7).
    Abandoned,
    /// A corrective child run covers every discrepancy of this one
    /// (docs/22 §2.2, H-180).
    Superseded,
}

impl Stage {
    /// The textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Stage::Created => "CREATED",
            Stage::Planned => "PLANNED",
            Stage::SignedOff1 => "SIGNED_OFF_1",
            Stage::Transformed => "TRANSFORMED",
            Stage::Checked => "CHECKED",
            Stage::Rehearsed => "REHEARSED",
            Stage::SignedOff2 => "SIGNED_OFF_2",
            Stage::Cutover => "CUTOVER",
            Stage::Loaded => "LOADED",
            Stage::Verified => "VERIFIED",
            Stage::Reported => "REPORTED",
            Stage::Closed => "CLOSED",
            Stage::Abandoned => "ABANDONED",
            Stage::Superseded => "SUPERSEDED",
        }
    }

    /// Is the stage terminal?
    pub const fn is_terminal(self) -> bool {
        matches!(self, Stage::Closed | Stage::Abandoned | Stage::Superseded)
    }

    /// The stage that must be reached before `self`.
    pub const fn predecessor(self) -> Option<Stage> {
        Some(match self {
            Stage::Created => return None,
            Stage::Planned => Stage::Created,
            Stage::SignedOff1 => Stage::Planned,
            Stage::Transformed => Stage::SignedOff1,
            Stage::Checked => Stage::Transformed,
            Stage::Rehearsed => Stage::Checked,
            Stage::SignedOff2 => Stage::Rehearsed,
            Stage::Cutover => Stage::SignedOff2,
            Stage::Loaded => Stage::Cutover,
            Stage::Verified => Stage::Loaded,
            Stage::Reported => Stage::Verified,
            Stage::Closed => Stage::Reported,
            Stage::Abandoned | Stage::Superseded => return None,
        })
    }
}

/// What a gate wrote, by name: the artifacts the next stage and the evidence
/// need. A name is a path relative to the run directory; a digest is `b3:…`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifacts {
    /// Path → digest.
    pub files: BTreeMap<String, String>,
    /// Named digests: `plan_hash`, `exec_hash`, `lineage_root_ab`, …
    pub digests: BTreeMap<String, String>,
    /// Named counts: `b_rows`, `equal`, `unexplained_ab`, …
    pub counts: BTreeMap<String, u64>,
}

/// The ASCII form of an artifact key. The machine is canonical JSON and JCS
/// refuses a non-ASCII key (docs/20 §0.3), so the arrow of a pair name
/// (`AE→AE`) becomes `->` and any other non-ASCII character becomes its
/// `\uXXXX` escape.
pub fn ascii_key(name: &str) -> String {
    if name.is_ascii() {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for ch in name.chars() {
        match ch {
            '\u{2192}' => out.push_str("->"),
            ch if ch.is_ascii() => out.push(ch),
            ch => out.push_str(&format!("\\u{:04x}", ch as u32)),
        }
    }
    out
}

impl Artifacts {
    /// Records a file and its digest.
    pub fn file(&mut self, path: impl Into<String>, digest: impl Into<String>) {
        let path = path.into();
        self.files.insert(ascii_key(&path), digest.into());
    }

    /// Records a named digest.
    pub fn digest(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        self.digests.insert(ascii_key(&name), value.into());
    }

    /// Records a named count.
    pub fn count(&mut self, name: impl Into<String>, value: u64) {
        let name = name.into();
        self.counts.insert(ascii_key(&name), value);
    }

    /// The value of a named digest.
    pub fn digest_of(&self, name: &str) -> Option<&str> {
        self.digests.get(&ascii_key(name)).map(String::as_str)
    }

    /// The value of a named count.
    pub fn count_of(&self, name: &str) -> Option<u64> {
        self.counts.get(&ascii_key(name)).copied()
    }
}

/// One transition of the machine, as it is written in the run's chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    /// The stage the run was in.
    pub from: Stage,
    /// The stage it reached.
    pub to: Stage,
    /// The gate or the act that moved it (`GATE 2`, `SIGNOFF_1`, …).
    pub act: String,
    /// Who did it; the Windows account, never a name from the data.
    pub actor: String,
    /// What the act wrote.
    pub artifacts: Artifacts,
    /// A sentence; never a value of A or V.
    pub note: String,
}

/// The state machine of one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMachine {
    /// The run.
    pub run_id: String,
    /// The project.
    pub project_id: String,
    /// The extract the run is pinned to.
    pub extract_hash: String,
    /// The stage reached.
    pub stage: Stage,
    /// Every transition, in order.
    pub history: Vec<Transition>,
    /// What each stage wrote.
    pub artifacts: BTreeMap<String, Artifacts>,
    /// `true` when the run wrote to `identity_prod`: such a run cannot be
    /// abandoned (docs/22 §7.2).
    pub wrote_to_prod: bool,
}

impl RunMachine {
    /// A run that has just been created.
    pub fn new(project_id: &str, run_id: &str, extract_hash: &str) -> RunMachine {
        RunMachine {
            run_id: run_id.to_string(),
            project_id: project_id.to_string(),
            extract_hash: extract_hash.to_string(),
            stage: Stage::Created,
            history: Vec::new(),
            artifacts: BTreeMap::new(),
            wrote_to_prod: false,
        }
    }

    /// Refuses unless the run is exactly in `expected`.
    pub fn require(&self, expected: Stage, act: &str) -> Result<()> {
        if self.stage == expected {
            return Ok(());
        }
        Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "run {}: {act} needs the stage {}, and the run is {}",
                self.run_id,
                expected.as_str(),
                self.stage.as_str()
            )))
    }

    /// Refuses unless the run has **reached** `stage` (it may be further on).
    pub fn require_reached(&self, stage: Stage, act: &str) -> Result<()> {
        if self.stage >= stage && !self.stage.is_terminal() {
            return Ok(());
        }
        Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "run {}: {act} needs the stage {} and the run is {}",
                self.run_id,
                stage.as_str(),
                self.stage.as_str()
            )))
    }

    /// Moves the run to `to`, refusing any transition that is not the next one.
    pub fn advance(
        &mut self,
        to: Stage,
        act: &str,
        actor: &str,
        artifacts: Artifacts,
        note: &str,
    ) -> Result<()> {
        if self.stage.is_terminal() {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: it is {} and advances no further",
                    self.run_id,
                    self.stage.as_str()
                )));
        }
        let expected = to.predecessor().ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address(format!("run {}: {act} names a terminal stage", self.run_id))
        })?;
        if self.stage != expected {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: {act} moves {} to {}, and the run is {}",
                    self.run_id,
                    expected.as_str(),
                    to.as_str(),
                    self.stage.as_str()
                )));
        }
        if to == Stage::Loaded {
            self.wrote_to_prod = true;
        }
        self.artifacts
            .insert(to.as_str().to_string(), artifacts.clone());
        self.history.push(Transition {
            from: self.stage,
            to,
            act: act.to_string(),
            actor: actor.to_string(),
            artifacts,
            note: note.to_string(),
        });
        self.stage = to;
        Ok(())
    }

    /// A targeted **re-plan** inside the same run (docs/22 §2.3): the contract
    /// was re-baselined and GATE 2 runs again on the diff. The stage does not
    /// change; the transition is recorded.
    pub fn replan(
        &mut self,
        act: &str,
        actor: &str,
        artifacts: Artifacts,
        note: &str,
    ) -> Result<()> {
        self.require(Stage::Planned, act)?;
        self.artifacts
            .insert(Stage::Planned.as_str().to_string(), artifacts.clone());
        self.history.push(Transition {
            from: Stage::Planned,
            to: Stage::Planned,
            act: act.to_string(),
            actor: actor.to_string(),
            artifacts,
            note: note.to_string(),
        });
        Ok(())
    }

    /// Takes a run that was transformed and is not signed yet back to sign-off
    /// 1, so that GATE 3 runs again with the decisions recorded since
    /// (docs/04 §4.5.1). What the later gates wrote no longer describes the
    /// run; the history keeps it, and the acts that follow are new ones.
    pub fn reopen_transformation(&mut self, actor: &str) -> Result<()> {
        if !matches!(
            self.stage,
            Stage::Transformed | Stage::Checked | Stage::Rehearsed
        ) {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: GATE 3 runs again only between GATE 3 and sign-off 2, and the run \
                     is {}",
                    self.run_id,
                    self.stage.as_str()
                )));
        }
        for stage in [Stage::Transformed, Stage::Checked, Stage::Rehearsed] {
            self.artifacts.remove(stage.as_str());
        }
        self.history.push(Transition {
            from: self.stage,
            to: Stage::SignedOff1,
            act: "GATE 3 (again)".to_string(),
            actor: actor.to_string(),
            artifacts: Artifacts::default(),
            note: "the transformation runs again with the decisions recorded since".to_string(),
        });
        self.stage = Stage::SignedOff1;
        Ok(())
    }

    /// Abandons the run (docs/22 §7). A run that wrote to `identity_prod`
    /// cannot be abandoned.
    pub fn abandon(&mut self, actor: &str, reason: &str) -> Result<()> {
        if self.wrote_to_prod || self.stage >= Stage::Loaded {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: it wrote to identity_prod and cannot be abandoned (docs/22 §7.2)",
                    self.run_id
                )));
        }
        if self.stage.is_terminal() {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: it is {} and advances no further",
                    self.run_id,
                    self.stage.as_str()
                )));
        }
        let from = self.stage;
        self.stage = Stage::Abandoned;
        self.history.push(Transition {
            from,
            to: Stage::Abandoned,
            act: "RUN_ABANDON".to_string(),
            actor: actor.to_string(),
            artifacts: Artifacts::default(),
            note: reason.to_string(),
        });
        Ok(())
    }

    /// Marks the run superseded by a corrective child (docs/22 §2.2, H-180).
    pub fn supersede(&mut self, actor: &str, child_run: &str) -> Result<()> {
        if self.stage.is_terminal() {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: a run at {} cannot be SUPERSEDED",
                    self.run_id,
                    self.stage.as_str()
                )));
        }
        if !self.wrote_to_prod {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run {}: a run that never wrote to identity_prod cannot be SUPERSEDED",
                    self.run_id
                )));
        }
        let from = self.stage;
        self.stage = Stage::Superseded;
        self.history.push(Transition {
            from,
            to: Stage::Superseded,
            act: "RUN_SUPERSEDED".to_string(),
            actor: actor.to_string(),
            artifacts: Artifacts::default(),
            note: format!("covered by {child_run}"),
        });
        Ok(())
    }

    /// The artifacts of a stage.
    pub fn artifacts_of(&self, stage: Stage) -> Option<&Artifacts> {
        self.artifacts.get(stage.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> RunMachine {
        RunMachine::new("prj_xp-301", "run_1", "b3:extract")
    }

    #[test]
    fn the_transformation_runs_again_until_sign_off_2_and_no_later() {
        let mut run = machine();
        assert!(run.reopen_transformation("op").is_err());
        for (stage, act) in [
            (Stage::Planned, "GATE 2"),
            (Stage::SignedOff1, "SIGNOFF_1"),
            (Stage::Transformed, "GATE 3"),
            (Stage::Checked, "GATE 4"),
            (Stage::Rehearsed, "GATE 4.5"),
        ] {
            run.advance(stage, act, "op", Artifacts::default(), "")
                .unwrap();
        }
        run.reopen_transformation("op").unwrap();
        assert_eq!(run.stage, Stage::SignedOff1);
        assert!(run.artifacts_of(Stage::Rehearsed).is_none());
        assert!(run.artifacts_of(Stage::SignedOff1).is_some());
        // Nothing is erased from the history.
        assert_eq!(run.history.len(), 6);
        for (stage, act) in [
            (Stage::Transformed, "GATE 3"),
            (Stage::Checked, "GATE 4"),
            (Stage::Rehearsed, "GATE 4.5"),
            (Stage::SignedOff2, "SIGNOFF_2"),
        ] {
            run.advance(stage, act, "op", Artifacts::default(), "")
                .unwrap();
        }
        assert!(run.reopen_transformation("op").is_err());
    }

    #[test]
    fn a_run_advances_one_stage_at_a_time() {
        let mut run = machine();
        assert_eq!(run.stage, Stage::Created);
        // GATE 3 before sign-off 1 is refused.
        let refused = run
            .advance(Stage::Transformed, "GATE 3", "op", Artifacts::default(), "")
            .unwrap_err();
        assert!(refused.address.unwrap().contains("SIGNED_OFF_1"));
        run.advance(Stage::Planned, "GATE 2", "op", Artifacts::default(), "")
            .unwrap();
        run.advance(
            Stage::SignedOff1,
            "SIGNOFF_1",
            "sup",
            Artifacts::default(),
            "",
        )
        .unwrap();
        run.advance(Stage::Transformed, "GATE 3", "op", Artifacts::default(), "")
            .unwrap();
        assert_eq!(run.history.len(), 3);
        assert_eq!(run.history[2].from, Stage::SignedOff1);
    }

    #[test]
    fn a_gate_needs_its_exact_stage() {
        let mut run = machine();
        run.advance(Stage::Planned, "GATE 2", "op", Artifacts::default(), "")
            .unwrap();
        assert!(run.require(Stage::Created, "GATE 2").is_err());
        assert!(run.require(Stage::Planned, "SIGNOFF_1").is_ok());
        assert!(run.require_reached(Stage::Created, "SIGNOFF_1").is_ok());
    }

    #[test]
    fn a_run_that_wrote_to_prod_cannot_be_abandoned() {
        let mut run = machine();
        for (stage, act) in [
            (Stage::Planned, "GATE 2"),
            (Stage::SignedOff1, "SIGNOFF_1"),
            (Stage::Transformed, "GATE 3"),
            (Stage::Checked, "GATE 4"),
            (Stage::Rehearsed, "GATE 4.5"),
            (Stage::SignedOff2, "SIGNOFF_2"),
            (Stage::Cutover, "CUTOVER"),
            (Stage::Loaded, "GATE 5"),
        ] {
            run.advance(stage, act, "op", Artifacts::default(), "")
                .unwrap();
        }
        assert!(run.wrote_to_prod);
        let refused = run.abandon("op", "extract replaced").unwrap_err();
        assert!(refused.address.unwrap().contains("identity_prod"));
        // It can be superseded by a corrective child.
        run.supersede("rel", "run_2").unwrap();
        assert_eq!(run.stage, Stage::Superseded);
        assert!(run
            .advance(Stage::Verified, "GATE 5.5", "op", Artifacts::default(), "")
            .is_err());
    }

    #[test]
    fn a_rehearsal_only_run_can_be_abandoned() {
        let mut run = machine();
        run.advance(Stage::Planned, "GATE 2", "op", Artifacts::default(), "")
            .unwrap();
        run.abandon("op", "extract replaced").unwrap();
        assert_eq!(run.stage, Stage::Abandoned);
        assert!(run.stage.is_terminal());
        assert!(run.abandon("op", "again").is_err());
    }

    #[test]
    fn the_artifacts_of_a_stage_are_kept() {
        let mut run = machine();
        let mut artifacts = Artifacts::default();
        artifacts.file("plan.json", "b3:plan");
        artifacts.digest("plan_hash", "b3:plan");
        artifacts.count("pairs", 10);
        run.advance(Stage::Planned, "GATE 2", "op", artifacts, "")
            .unwrap();
        let kept = run.artifacts_of(Stage::Planned).unwrap();
        assert_eq!(kept.digest_of("plan_hash"), Some("b3:plan"));
        assert_eq!(kept.count_of("pairs"), Some(10));
        assert_eq!(
            kept.files.get("plan.json").map(String::as_str),
            Some("b3:plan")
        );
    }
}
