//! The evidence of the close act (docs/22 §6.2), gathered from what the runs
//! left behind.
//!
//! `crucible_core::close::check_criteria` says which criterion is missing; this
//! module gives it the facts. Every fact comes from the state machine of a run,
//! from the project chain or from a document on disk. **A fact that is not
//! recorded counts as missing**: nothing here is true by default.

use std::collections::BTreeSet;

use crucible_core::close::{CloseAct, CloseEvidence};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::{EventKind, ReasonCode};
use crucible_ledger::Event;
use serde_json::Value;

use crate::machine::{Artifacts, RunMachine};

/// The counts of GATE 5.5 that have to be zero for the destination to hold
/// what CRUCIBLE sent (criterion 3). `RULE_EFFECT` and the values only the
/// destination has are classified differences, not mismatches. Neither is a query
/// thread the destination lists as `Orphaned` because it does not hold its
/// object (D-218): when the object is there and the thread is not, the readback
/// counts it in `queries_readback_mismatch`.
const MISMATCH_COUNTS: [&str; 6] = [
    "readback_mismatch",
    "missing_in_v",
    "unexpected_in_v",
    "events_readback_mismatch",
    "queries_readback_mismatch",
    "attributes_readback_mismatch",
];

/// What the person who signs declares, because no file can say it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Declared {
    /// The decision on the extract was taken (criterion 9).
    pub retention: bool,
    /// Why the records of the rehearsals stay in the test destination
    /// (criterion 7).
    pub test_records_reason: Option<String>,
}

/// The runs, the chain and the documents the criteria are checked against.
#[derive(Debug)]
pub struct Facts<'a> {
    /// The state machine of every run of the project, in order.
    pub machines: &'a [RunMachine],
    /// The events of the project chain.
    pub events: &'a [Event],
    /// Design changes of the study that the destination does not hold.
    pub design_changes_open: u64,
    /// Rows of the join index of the legacy audit archive.
    pub joined_rows: u64,
    /// Every file the archive names was read back and is the one it wrote.
    pub archive_on_disk: bool,
    /// The roles whose external sign-off the project requires.
    pub required_roles: &'a [String],
}

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

/// The runs an event of this kind names.
fn runs_with(events: &[Event], kind: EventKind) -> BTreeSet<String> {
    events
        .iter()
        .filter(|event| event.kind == kind)
        .filter_map(|event| {
            text(&event.subject, "run")
                .or_else(|| text(&event.data, "run_id"))
                .map(str::to_string)
        })
        .collect()
}

/// Whether GATE 5.5 recorded every mismatch count, and each of them as zero.
fn matches_v(verified: Option<&Artifacts>) -> bool {
    verified.is_some_and(|artifacts| {
        MISMATCH_COUNTS
            .iter()
            .all(|name| artifacts.count_of(name) == Some(0))
    })
}

/// The runs that rehearsed: each left its records in the test destination.
fn rehearsed(machines: &[RunMachine]) -> u64 {
    machines
        .iter()
        .filter(|machine| machine.artifacts.contains_key("REHEARSED"))
        .count() as u64
}

impl Declared {
    fn explains_test_records(&self) -> bool {
        self.test_records_reason
            .as_deref()
            .is_some_and(|reason| !reason.trim().is_empty())
    }

    /// Refuses before the archive is written when the person who signs left
    /// out what only a person can say (criteria 7 and 9): writing the archive
    /// of a large study takes minutes.
    pub fn check(&self, machines: &[RunMachine]) -> Result<()> {
        let missing = |text: &str| {
            Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!("project.close: {text}")))
        };
        if !self.retention {
            return missing(
                "retain_extract is not given; say whether the extract is kept or purged \
                 after the hold (docs/22 §6.2 criterion 9)",
            );
        }
        if rehearsed(machines) > 0 && !self.explains_test_records() {
            return missing(
                "test_records_reason is not given; the rehearsals left records in the test \
                 destination and the close says why they stay (docs/22 §6.2 criterion 7)",
            );
        }
        Ok(())
    }
}

/// The evidence `check_criteria` needs, for the act that is about to be signed.
pub fn gather(act: &CloseAct, facts: &Facts<'_>, declared: &Declared) -> CloseEvidence {
    let machine = |run_id: &str| {
        facts
            .machines
            .iter()
            .find(|machine| machine.run_id == run_id)
    };
    let artifacts = |run_id: &str, stage: &str| {
        machine(run_id).and_then(|machine| machine.artifacts.get(stage))
    };
    let closed: Vec<&str> = act
        .runs
        .iter()
        .filter(|run| run.state == "CLOSED")
        .map(|run| run.run_id.as_str())
        .collect();
    let reported = runs_with(facts.events, EventKind::ReportSigned);
    let exported = runs_with(facts.events, EventKind::EvidenceExported);
    // The state of a key is that of its last write (H-181), so the last closed
    // run is the one that says whether the destination matches.
    let last = closed.last().copied();

    let counted = |status: &str| -> u64 {
        act.final_row_status
            .values()
            .filter_map(|counts| counts.get(status))
            .sum()
    };
    // Nothing accepts a row that was left out one by one, so every one of them
    // is still open (criterion 5).
    let unloaded_unaccepted = counted("HELD") + counted("DEST_REJECTED");

    // A second extract is the only way a record of V can be absent from A, and
    // then somebody has to decide it (criterion 6).
    let extracts: BTreeSet<&str> = act
        .runs
        .iter()
        .filter(|run| run.state != "ABANDONED")
        .filter_map(|run| machine(&run.run_id))
        .map(|machine| machine.extract_hash.as_str())
        .collect();
    let decided = facts
        .events
        .iter()
        .any(|event| event.kind == EventKind::RemovalsDecided);
    let removals_undecided = if decided {
        0
    } else {
        (extracts.len() as u64).saturating_sub(1)
    };

    let pending = closed
        .iter()
        .map(|run| {
            artifacts(run, "SIGNED_OFF_2")
                .and_then(|artifacts| artifacts.count_of("pending_decision"))
        })
        .collect::<Vec<_>>();

    CloseEvidence {
        runs: act.runs.clone(),
        gate55_closed: closed
            .iter()
            .all(|run| artifacts(run, "VERIFIED").is_some() && reported.contains(*run)),
        ledger_matches_v: last.is_some_and(|run| matches_v(artifacts(run, "VERIFIED")))
            && act.ledger.contains_key("prod"),
        row_outcomes: act.row_outcomes.clone(),
        unloaded_unaccepted,
        removals_undecided,
        test_ledger_live_undeclared: if declared.explains_test_records() {
            0
        } else {
            rehearsed(facts.machines)
        },
        runs_without_evidence: act
            .runs
            .iter()
            .filter(|run| run.state == "CLOSED" || run.state == "SUPERSEDED")
            .filter(|run| !exported.contains(&run.run_id))
            .count() as u64,
        retention_decided: declared.retention,
        loss_register_signed: act.loss_register.is_some()
            && pending.iter().all(|count| *count == Some(0)),
        design_changes_open: facts.design_changes_open,
        audit_archive_verified: act.audit_archive.is_some()
            && facts.archive_on_disk
            && last
                .and_then(|run| artifacts(run, "TRANSFORMED"))
                .and_then(|artifacts| artifacts.count_of("b_rows"))
                == Some(facts.joined_rows),
        lineage_complete: last.and_then(|run| artifacts(run, "VERIFIED")).is_some_and(
            |artifacts| {
                artifacts.digest_of("lineage_root_abv") == Some(act.lineage_root_abv.as_str())
                    && artifacts.count_of("unexplained_abv") == Some(0)
                    && artifacts.count_of("lineage_a_cells").is_some()
            },
        ),
        required_signoff_roles: facts.required_roles.to_vec(),
        external_signoffs: act.external_signoffs.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::close::{check_criteria, CloseRun, ExternalSignoff, RowOutcomes};
    use crucible_ledger::{Chain, EventDraft};
    use serde_json::json;
    use std::collections::BTreeMap;

    const ROOT: &str = "b3:abv";

    fn machine(run_id: &str, extract: &str) -> RunMachine {
        let mut machine = RunMachine::new("prj_x", run_id, extract);
        let mut transformed = Artifacts::default();
        transformed.count("b_rows", 10);
        let mut signed = Artifacts::default();
        signed.count("pending_decision", 0);
        let mut verified = Artifacts::default();
        for name in MISMATCH_COUNTS {
            verified.count(name, 0);
        }
        verified.count("unexplained_abv", 0);
        verified.count("lineage_a_cells", 40);
        verified.digest("lineage_root_abv", ROOT);
        for (stage, artifacts) in [
            ("TRANSFORMED", transformed),
            ("REHEARSED", Artifacts::default()),
            ("SIGNED_OFF_2", signed),
            ("VERIFIED", verified),
        ] {
            machine.artifacts.insert(stage.to_string(), artifacts);
        }
        machine
    }

    fn events(runs: &[&str], kinds: &[EventKind]) -> Vec<Event> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let directory = std::env::temp_dir().join(format!(
            "crucible-close-check-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).expect("the directory of the chain");
        let (mut chain, _) = Chain::open(
            &directory.join("project.jsonl"),
            crucible_core::taxonomy::ChainName::Project,
            "prj_x",
            "",
        )
        .expect("the chain opens");
        let mut out = Vec::new();
        for run in runs {
            for kind in kinds {
                out.push(
                    chain
                        .append(EventDraft::new(
                            *kind,
                            json!({ "project": "prj_x", "run": run }),
                            json!({ "run_id": run }),
                            1,
                        ))
                        .expect("the event is appended"),
                );
            }
        }
        let _ = std::fs::remove_dir_all(&directory);
        out
    }

    fn act(runs: &[&str]) -> CloseAct {
        CloseAct {
            schema: crucible_core::close::CLOSE_ACT_SCHEMA.to_string(),
            project_id: "prj_x".to_string(),
            sequence: 1,
            supersedes: None,
            runs: runs
                .iter()
                .map(|run| CloseRun {
                    run_id: (*run).to_string(),
                    state: "CLOSED".to_string(),
                    run_manifest: "b3:manifest".to_string(),
                })
                .collect(),
            final_row_status: BTreeMap::from([(
                "DM->DM".to_string(),
                BTreeMap::from([("LOADED_CREATED".to_string(), 10u64)]),
            )]),
            ledger: BTreeMap::from([("prod".to_string(), "b3:ledger".to_string())]),
            loss_register: Some("b3:loss".to_string()),
            audit_archive: Some("b3:archive".to_string()),
            design_changes: Vec::new(),
            lineage_root_ab: Some("b3:ab".to_string()),
            lineage_root_abv: ROOT.to_string(),
            row_outcomes: RowOutcomes {
                loaded: 10,
                no_information: 0,
                sponsor_declined: 0,
                quarantined: 0,
            },
            purge_hold_days: 30,
            retained: Vec::new(),
            purge_after: Vec::new(),
            external_signoffs: vec![ExternalSignoff {
                reference: "UAT-1".to_string(),
                role: "sponsor_qa".to_string(),
                document_hash: "b3:uat".to_string(),
            }],
            chain_root: "b3:chain".to_string(),
            signature: None,
        }
    }

    const BOTH: [EventKind; 2] = [EventKind::ReportSigned, EventKind::EvidenceExported];

    fn declared() -> Declared {
        Declared {
            retention: true,
            test_records_reason: Some("the sponsor reviews the rehearsal".to_string()),
        }
    }

    /// Gathers and checks; returns the text of the refusal.
    fn verdict(
        act: &CloseAct,
        machines: &[RunMachine],
        events: &[Event],
        declared: &Declared,
        change: impl Fn(&mut Facts<'_>),
    ) -> std::result::Result<(), String> {
        let roles = vec!["sponsor_qa".to_string()];
        let mut facts = Facts {
            machines,
            events,
            design_changes_open: 0,
            joined_rows: 10,
            archive_on_disk: true,
            required_roles: &roles,
        };
        change(&mut facts);
        check_criteria(&gather(act, &facts, declared)).map_err(|error| error.to_string())
    }

    fn refused_by(result: std::result::Result<(), String>, criterion: &str) {
        let text = result.expect_err("the close is refused");
        assert!(
            text.contains(&format!("criterion {criterion} ")),
            "{criterion}: {text}"
        );
    }

    #[test]
    fn an_orphaned_thread_is_not_a_mismatch_and_a_lost_one_is() {
        let verified = |name: &str, value: u64| {
            let mut machine = machine("run_1", "b3:a");
            let artifacts = machine.artifacts.get_mut("VERIFIED").expect("the stage");
            artifacts.count(name, value);
            matches_v(machine.artifacts.get("VERIFIED"))
        };
        assert!(verified("queries_orphaned_in_v", 23));
        assert!(!verified("queries_readback_mismatch", 1));
        assert!(!verified("attributes_readback_mismatch", 1));
        assert!(!matches_v(Some(&Artifacts::default())));
    }

    #[test]
    fn a_complete_project_meets_every_criterion() {
        let machines = [machine("run_1", "x")];
        verdict(
            &act(&["run_1"]),
            &machines,
            &events(&["run_1"], &BOTH),
            &declared(),
            |_| {},
        )
        .expect("every criterion is met");
    }

    #[test]
    fn each_missing_fact_is_refused_by_its_own_criterion() {
        let machines = [machine("run_1", "x")];
        let all = events(&["run_1"], &BOTH);
        let good = act(&["run_1"]);
        // 2: the report of the run is not signed.
        let unsigned = events(&["run_1"], &BOTH[1..]);
        refused_by(
            verdict(&good, &machines, &unsigned, &declared(), |_| {}),
            "2",
        );
        // 5: a row the destination rejected.
        let mut rejected = good.clone();
        rejected
            .final_row_status
            .get_mut("DM->DM")
            .expect("the pair")
            .insert("DEST_REJECTED".to_string(), 1);
        refused_by(
            verdict(&rejected, &machines, &all, &declared(), |_| {}),
            "5",
        );
        // 7 and 9: what only a person can say.
        let no_reason = Declared {
            test_records_reason: Some("  ".to_string()),
            ..declared()
        };
        refused_by(verdict(&good, &machines, &all, &no_reason, |_| {}), "7");
        assert!(no_reason.check(&machines).is_err());
        let no_retention = Declared {
            retention: false,
            ..declared()
        };
        refused_by(verdict(&good, &machines, &all, &no_retention, |_| {}), "9");
        assert!(no_retention.check(&machines).is_err());
        assert!(declared().check(&machines).is_ok());
        // 8: no evidence package.
        let unexported = events(&["run_1"], &BOTH[..1]);
        refused_by(
            verdict(&good, &machines, &unexported, &declared(), |_| {}),
            "8",
        );
        // 10b and 11.
        let open = |facts: &mut Facts<'_>| facts.design_changes_open = 1;
        refused_by(verdict(&good, &machines, &all, &declared(), open), "10b");
        let short = |facts: &mut Facts<'_>| facts.joined_rows = 9;
        refused_by(verdict(&good, &machines, &all, &declared(), short), "11");
        let gone = |facts: &mut Facts<'_>| facts.archive_on_disk = false;
        refused_by(verdict(&good, &machines, &all, &declared(), gone), "11");
        // 12: the act carries another closure.
        let mut other = good.clone();
        other.lineage_root_abv = "b3:other".to_string();
        refused_by(verdict(&other, &machines, &all, &declared(), |_| {}), "12");
    }

    #[test]
    fn a_count_that_was_not_recorded_is_not_a_zero() {
        let mut machines = [machine("run_1", "x")];
        let all = events(&["run_1"], &BOTH);
        let verified = machines[0]
            .artifacts
            .get_mut("VERIFIED")
            .expect("the stage");
        verified.counts.remove("missing_in_v");
        refused_by(
            verdict(&act(&["run_1"]), &machines, &all, &declared(), |_| {}),
            "3",
        );
    }

    #[test]
    fn the_last_closed_run_says_whether_the_destination_matches() {
        // The parent left rows its corrective child loaded (H-181).
        let mut machines = [machine("run_1", "x"), machine("run_2", "x")];
        machines[0]
            .artifacts
            .get_mut("VERIFIED")
            .expect("the stage")
            .count("missing_in_v", 29);
        let all = events(&["run_1", "run_2"], &BOTH);
        let both = act(&["run_1", "run_2"]);
        verdict(&both, &machines, &all, &declared(), |_| {}).expect("the child settled them");
        // A second extract needs the decision on the removals.
        let machines = [machine("run_1", "x"), machine("run_2", "y")];
        refused_by(verdict(&both, &machines, &all, &declared(), |_| {}), "6");
    }
}
