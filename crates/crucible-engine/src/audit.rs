//! `audit.verify`: chains, anchors and signatures (docs/14 §1, docs/20 §7.2.2).
//!
//! The method verifies, for one project:
//!
//! 1. **Every chain** of `projects\<p>\audit\chains\*.jsonl`: `seq` from 1
//!    with no gaps, `prev` linkage, and the hash of every event.
//! 2. **Every external anchor** recorded by a `CHAIN_ANCHORED` event: each
//!    anchored `(chain, seq, head)` must be a **prefix** of the final chain
//!    (docs/20 §1.2.4).
//! 3. **Every sealed artifact** of the project: the artifact hash and the
//!    Ed25519 signature.
//!
//! Ledger segments are verified from Phase 7, when a load can write one
//! (H-201); the manifest reports how many were found, which is 0 in Phase 0.
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-01).** docs/20 defines no artifact
//! for the result of `audit verify`; this module writes
//! `crucible.audit_verification.v1`, declared in
//! `schemas/audit_verification.v1.json`. It carries no time.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::{ExitCode, ReasonCode};
use crucible_ledger::anchor::{self, Anchor, ChainHeadRef};
use crucible_ledger::chain::{self, ChainHead};
use crucible_ledger::manifest;
use crucible_ledger::sign::VerifyingKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Schema tag of the verification manifest.
pub const AUDIT_VERIFICATION_SCHEMA: &str = "crucible.audit_verification.v1";

/// Result of verifying one chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainStatus {
    /// Chain name.
    pub chain: String,
    /// Number of events.
    pub events: u64,
    /// Head of the chain, when it has events.
    pub head: Option<String>,
    /// Sequence number of the head.
    pub seq: Option<u64>,
    /// `OK` or the reason it failed.
    pub status: String,
}

/// Result of verifying one anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorStatus {
    /// Event that recorded the anchor.
    pub event_id: String,
    /// Global root of the anchor.
    pub global_root: String,
    /// `OK` or the reason it failed.
    pub status: String,
}

/// The manifest written by `audit.verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditVerification {
    /// Schema tag.
    pub schema: String,
    /// Engine version.
    pub engine_version: String,
    /// Project that was verified.
    pub project_id: String,
    /// The chains, in byte order of the name.
    pub chains: Vec<ChainStatus>,
    /// The anchors, in the order of the events that recorded them.
    pub anchors: Vec<AnchorStatus>,
    /// Global root of the current heads.
    pub global_root: Option<String>,
    /// The 12-character short code of the global root (docs/10 §0).
    pub short_code: Option<String>,
    /// Number of sealed artifacts whose signature was verified.
    pub signatures_verified: u64,
    /// Number of ledger segments found; verification of segments is Phase 7.
    pub ledger_segments: u64,
    /// Public key of the installation, so that a third party can verify.
    pub signing_public_key: Option<String>,
    /// Overall result.
    pub result: String,
    /// Exit code of the command.
    pub exit_code: u8,
    /// `reason_code` when the verification failed.
    pub reason_code: Option<ReasonCode>,
}

impl AuditVerification {
    /// Canonical bytes of the manifest.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let value = crucible_core::jcs::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("audit verification")
        })?;
        crucible_core::jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("audit verification"))
    }

    /// `true` when everything verified.
    pub fn is_ok(&self) -> bool {
        self.result == "OK"
    }
}

/// Directory of a project's chains.
pub fn chains_dir(data_root: &Path, project_id: &str) -> PathBuf {
    data_root
        .join("projects")
        .join(project_id)
        .join("audit")
        .join("chains")
}

/// Verifies every chain, anchor and signature of a project.
pub fn verify(
    data_root: &Path,
    project_id: &str,
    public_key: Option<&VerifyingKey>,
) -> Result<AuditVerification> {
    let directory = chains_dir(data_root, project_id);
    let mut chains = Vec::new();
    let mut hashes: BTreeMap<String, BTreeMap<u64, Hash>> = BTreeMap::new();
    let mut heads: Vec<ChainHead> = Vec::new();
    let mut anchors: Vec<(String, Anchor)> = Vec::new();
    let mut failure: Option<ReasonCode> = None;

    let mut files: Vec<PathBuf> = match std::fs::read_dir(&directory) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("jsonl"))
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();

    // A project that does not exist cannot verify: without this check a
    // missing `projects\<id>` folder verified as an empty OK and the host
    // sealed an OK report for it.
    let project_directory = data_root.join("projects").join(project_id);
    if !project_directory.exists() {
        failure = Some(ReasonCode::HashMismatch);
        chains.push(ChainStatus {
            chain: "project".to_string(),
            events: 0,
            head: None,
            seq: None,
            status: "MISSING: the project does not exist".to_string(),
        });
    } else {
        // A project that exists must have its project chain: listing the folder
        // let a deleted chain verify as an empty OK (second audit item 5).
        let expected = directory.join("project.jsonl");
        if !expected.exists() {
            failure = Some(ReasonCode::HashMismatch);
            chains.push(ChainStatus {
                chain: "project".to_string(),
                events: 0,
                head: None,
                seq: None,
                status: "MISSING: the project chain was deleted".to_string(),
            });
        }
    }

    for file in files {
        let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let chain_name = stem.to_string();
        // The project chain binds the project and an empty run; a run chain
        // binds the run, which Phase 0 does not have. Every event must also
        // name the chain and project it is stored under.
        let binding = chain::first_prev(project_id, "", &chain_name);
        let expected_run = if chain_name == "project" {
            Some("")
        } else {
            None
        };
        let verified = match public_key {
            Some(key) => chain::verify_signed_file_bound(
                &file,
                &binding,
                &chain_name,
                Some(project_id),
                expected_run,
                key,
            ),
            None => chain::verify_file_bound(
                &file,
                &binding,
                &chain_name,
                Some(project_id),
                expected_run,
            ),
        };
        match verified {
            Ok(report) => {
                if let Some(head) = &report.head {
                    heads.push(head.clone());
                }
                let anchored = collect_anchors(&file, &chain_name);
                if anchored.malformed {
                    failure = Some(ReasonCode::HashMismatch);
                }
                anchors.extend(anchored.anchors);
                hashes.insert(chain_name.clone(), report.hashes.clone());
                chains.push(ChainStatus {
                    chain: chain_name,
                    events: report.events,
                    head: report.head.as_ref().map(|h| h.head.to_b3()),
                    seq: report.head.as_ref().map(|h| h.seq),
                    status: "OK".to_string(),
                });
            }
            Err(err) => {
                failure = Some(err.reason_code.unwrap_or(ReasonCode::HashMismatch));
                chains.push(ChainStatus {
                    chain: chain_name,
                    events: 0,
                    head: None,
                    seq: None,
                    status: format!("{}: {}", err.code, err.address.unwrap_or_default()),
                });
            }
        }
    }

    let mut anchor_statuses = Vec::new();
    for (event_id, recorded) in &anchors {
        match anchor::verify_anchor(recorded, &hashes) {
            Ok(()) => anchor_statuses.push(AnchorStatus {
                event_id: event_id.clone(),
                global_root: recorded.global_root.to_b3(),
                status: "OK".to_string(),
            }),
            Err(err) => {
                failure = Some(ReasonCode::HashMismatch);
                anchor_statuses.push(AnchorStatus {
                    event_id: event_id.clone(),
                    global_root: recorded.global_root.to_b3(),
                    status: format!("{}: {}", err.code, err.address.unwrap_or_default()),
                });
            }
        }
    }

    let mut signatures_verified = 0u64;
    if let Some(key) = public_key {
        match verify_sealed_artifacts(data_root, project_id, key) {
            Ok(count) => signatures_verified = count,
            Err(err) => {
                failure = Some(ReasonCode::HashMismatch);
                let _ = err;
            }
        }
    }

    let global = if heads.is_empty() {
        None
    } else {
        Some(anchor::global_root(&heads)?)
    };

    let ok = failure.is_none();
    Ok(AuditVerification {
        schema: AUDIT_VERIFICATION_SCHEMA.to_string(),
        engine_version: crucible_core::ENGINE_VERSION.to_string(),
        project_id: project_id.to_string(),
        chains,
        anchors: anchor_statuses,
        short_code: global.as_ref().map(anchor::short_code),
        global_root: global.map(|g| g.to_b3()),
        signatures_verified,
        ledger_segments: 0,
        signing_public_key: public_key.map(|k| k.to_text()),
        result: if ok {
            "OK".to_string()
        } else {
            "FAILED".to_string()
        },
        exit_code: if ok {
            ExitCode::Success.code()
        } else {
            ExitCode::InvariantBroken.code()
        },
        reason_code: failure,
    })
}

/// The anchors recorded by a chain file and whether any `CHAIN_ANCHORED`
/// event of it is malformed (a malformed anchor is never silently ignored).
struct AnchorsFound {
    anchors: Vec<(String, Anchor)>,
    malformed: bool,
}

/// Reads the `CHAIN_ANCHORED` events of a chain file.
fn collect_anchors(file: &Path, chain_name: &str) -> AnchorsFound {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(_) => {
            return AnchorsFound {
                anchors: Vec::new(),
                malformed: false,
            }
        }
    };
    let mut found = Vec::new();
    let mut malformed = false;
    for line in bytes.split(|b| *b == b'\n') {
        if line.is_empty() {
            continue;
        }
        let event = match crucible_ledger::Event::from_line(line) {
            Ok(event) => event,
            Err(_) => continue,
        };
        if event.kind != crucible_core::taxonomy::EventKind::ChainAnchored {
            continue;
        }
        let Some(heads) = event.data.get("heads").and_then(Value::as_array) else {
            malformed = true;
            continue;
        };
        let mut refs = Vec::new();
        for head in heads {
            let Some(object) = head.as_object() else {
                malformed = true;
                continue;
            };
            let chain = object
                .get("chain")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let seq = object
                .get("seq")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            let digest = object
                .get("head")
                .and_then(Value::as_str)
                .and_then(|text| Hash::from_b3(text).ok());
            if let Some(head) = digest {
                refs.push(ChainHeadRef {
                    chain: chain.to_string(),
                    seq,
                    head,
                });
            } else {
                malformed = true;
            }
        }
        let root = event
            .data
            .get("global_root")
            .and_then(Value::as_str)
            .and_then(|text| Hash::from_b3(text).ok());
        if let Some(global_root) = root {
            found.push((
                event.event_id.clone(),
                Anchor {
                    global_root,
                    heads: refs,
                },
            ));
        } else {
            malformed = true;
        }
    }
    let _ = chain_name;
    AnchorsFound {
        anchors: found,
        malformed,
    }
}

/// Verifies the sealed artifacts of a project: `preflight/*.json` and
/// `audit/*.json`, the acts of every run (both sign-offs, the cutover record
/// and the final report), the close act and the two documents it binds, each
/// written as a document plus its `signature`. One that carries none fails: a
/// signature that was taken off is not a document that never had it.
fn verify_sealed_artifacts(data_root: &Path, project_id: &str, key: &VerifyingKey) -> Result<u64> {
    let mut verified = 0u64;
    for sub in ["preflight", "audit"] {
        let directory = data_root.join("projects").join(project_id).join(sub);
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address(format!("audit: {sub} cannot be listed")))
            }
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        files.sort();
        for file in files {
            verify_sealed_file(&file, key)?;
            verified += 1;
        }
    }
    let project = data_root.join("projects").join(project_id);
    let mut required: Vec<PathBuf> = Vec::new();
    // The project state knows whether a close act must exist.
    if let Ok(Some(file)) = crate::project::read(data_root, project_id) {
        if file.state == crucible_core::taxonomy::ProjectState::Closed
            || project.join("close_act.json").exists()
        {
            required.push(project.join("close_act.json"));
            required.push(project.join("archive").join("loss_register.json"));
            required.push(project.join("archive").join("audit_archive.json"));
        }
    }
    let runs = match std::fs::read_dir(project.join("runs")) {
        Ok(entries) => Some(entries),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("audit: the runs folder cannot be listed"))
        }
    };
    if let Some(entries) = runs {
        for run in entries.flatten() {
            let machine_path = run.path().join("machine.json");
            let bytes = match std::fs::read(&machine_path) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err(CrucibleError::new(ErrorCode::InvariantBroken).with_address(
                        format!(
                            "audit: a run has no state machine: {}",
                            machine_path.display()
                        ),
                    ))
                }
                Err(_) => {
                    return Err(CrucibleError::new(ErrorCode::InvariantBroken).with_address(
                        format!(
                            "audit: the state machine of a run cannot be read: {}",
                            machine_path.display()
                        ),
                    ))
                }
            };
            let machine: Value = serde_json::from_slice(&bytes).map_err(|_| {
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("audit: the state machine of a run is not JSON")
            })?;
            let artifacts = machine.get("artifacts").and_then(Value::as_object);
            let has_stage = |stage: &str| artifacts.is_some_and(|map| map.contains_key(stage));
            let stage = machine.get("stage").and_then(Value::as_str).unwrap_or("");
            if has_stage("SIGNED_OFF_1") || stage_rank(stage) >= stage_rank("SIGNED_OFF_1") {
                required.push(run.path().join("signoff1.json"));
            }
            if has_stage("SIGNED_OFF_2") || stage_rank(stage) >= stage_rank("SIGNED_OFF_2") {
                required.push(run.path().join("signoff2.json"));
            }
            if has_stage("CUTOVER") || stage_rank(stage) >= stage_rank("CUTOVER") {
                required.push(run.path().join("cutover.json"));
            }
            if has_stage("REPORTED") || matches!(stage, "REPORTED" | "CLOSED") {
                required.push(run.path().join("report.json"));
            }
        }
    }
    required.sort();
    for file in required {
        if !file.exists() {
            return Err(
                CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                    "audit: a sealed act the run state requires is missing: {}",
                    file.display()
                )),
            );
        }
        verify_sealed_file(&file, key)?;
        verified += 1;
    }
    verify_archived_files(&project.join("archive"))?;
    Ok(verified)
}

/// The encrypted files the audit archive names: every one is on disk and, when
/// the archive recorded the digest of the stored file, it has not changed. The
/// signature of the archive covers the list, not the files.
pub(crate) fn verify_archived_files(directory: &Path) -> Result<()> {
    let document = directory.join("audit_archive.json");
    if !document.exists() {
        return Ok(());
    }
    let refused = |text: String| {
        Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::HashMismatch)
            .with_address(text))
    };
    let bytes = std::fs::read(&document).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("audit: the audit archive cannot be read")
    })?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation)
            .with_address("audit: the audit archive is not JSON")
    })?;
    let content = value.get("content").unwrap_or(&value);
    for file in content
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = file.get("path").and_then(Value::as_str).unwrap_or_default();
        let Ok(stored) = std::fs::read(directory.join(name)) else {
            return refused(format!("audit: the archived file {name} is missing"));
        };
        if let Some(recorded) = file.get("stored_b3").and_then(Value::as_str) {
            if Hash::of(&stored).to_b3() != recorded {
                return refused(format!("audit: the archived file {name} changed"));
            }
        }
    }
    Ok(())
}

/// Order of the run stages, so that a stage past a sign-off requires its act.
fn stage_rank(stage: &str) -> u8 {
    match stage {
        "CREATED" => 0,
        "PLANNED" => 1,
        "SIGNED_OFF_1" => 2,
        "TRANSFORMED" => 3,
        "CHECKED" => 4,
        "REHEARSED" => 5,
        "SIGNED_OFF_2" => 6,
        "CUTOVER" => 7,
        "LOADED" => 8,
        "VERIFIED" => 9,
        "REPORTED" => 10,
        "CLOSED" => 11,
        _ => 0,
    }
}

fn verify_sealed_file(file: &Path, key: &VerifyingKey) -> Result<()> {
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let address = format!("sealed artifact: {name}");
    let bytes = std::fs::read(file)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(address.clone()))?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address(address.clone())
    })?;
    manifest::from_value(&value)
        .and_then(|sealed| manifest::verify(&sealed, key))
        .map_err(|error| error.with_address(address))
}

/// The `data` of a `CHAIN_ANCHORED` event, for the coordinator.
pub fn anchor_event_data(root: &Hash, heads: &[ChainHead]) -> Value {
    json!({
        "global_root": root.to_b3(),
        "short_code": anchor::short_code(root),
        "heads": heads
            .iter()
            .map(|head| json!({
                "chain": head.chain,
                "seq": head.seq,
                "head": head.head.to_b3(),
            }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_ledger::chain::Chain;
    use crucible_ledger::sign::SigningKey;
    use crucible_ledger::{ChainName, EventDraft};

    fn scratch(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("crucible-audit-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn test_key() -> SigningKey {
        SigningKey::from_material("crucible test signing key", b"audit")
    }

    fn write_chain(root: &Path, project: &str, events: usize) -> ChainHead {
        let file = chains_dir(root, project).join("project.jsonl");
        let (mut chain, _) = Chain::open(&file, ChainName::Project, project, "").unwrap();
        for index in 0..events {
            chain
                .append_signed(
                    EventDraft::new(
                        crucible_core::taxonomy::EventKind::PreconditionChecked,
                        json!({ "n": index }),
                        json!({ "assertions": 16 }),
                        1_765_010_040_000 + index as i64,
                    ),
                    &test_key(),
                )
                .unwrap();
        }
        chain.head().expect("a head")
    }

    #[test]
    fn an_empty_project_chain_verifies_with_no_events() {
        let root = scratch("empty");
        let file = chains_dir(&root, "prj_xp-301").join("project.jsonl");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"").unwrap();
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(report.is_ok(), "{report:?}");
        assert_eq!(report.chains.len(), 1);
        assert_eq!(report.chains[0].events, 0);
        assert_eq!(report.global_root, None);
        assert_eq!(report.ledger_segments, 0);
    }

    #[test]
    fn a_project_that_does_not_exist_fails_verification() {
        let root = scratch("no-project");
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(!report.is_ok(), "a missing project is not an empty OK");
        assert_eq!(report.result, "FAILED");
        assert_eq!(report.exit_code, 3);
        assert!(report
            .chains
            .iter()
            .any(|chain| chain.chain == "project" && chain.status.starts_with("MISSING")));
    }

    #[test]
    fn a_run_without_a_state_machine_fails_verification() {
        let root = scratch("no-machine");
        write_chain(&root, "prj_xp-301", 1);
        let run = root
            .join("projects")
            .join("prj_xp-301")
            .join("runs")
            .join("run_1");
        std::fs::create_dir_all(&run).unwrap();
        let key = test_key();
        let report = verify(&root, "prj_xp-301", Some(&key.verifying_key())).unwrap();
        assert!(!report.is_ok(), "a run with no state machine is not OK");
    }

    #[test]
    fn an_event_that_names_another_chain_fails_verification() {
        let root = scratch("other-chain");
        let file = chains_dir(&root, "prj_xp-301").join("project.jsonl");
        let (mut chain, _) = Chain::open(&file, ChainName::Project, "prj_xp-301", "").unwrap();
        chain
            .append_signed(
                EventDraft::new(
                    crucible_core::taxonomy::EventKind::PreconditionChecked,
                    json!({ "n": 0 }),
                    json!({ "assertions": 16 }),
                    1_765_010_040_000,
                ),
                &test_key(),
            )
            .unwrap();
        // Copy the chain under another chain name: its binding does not
        // match nor do its events name the chain it is stored as.
        let copied = chains_dir(&root, "prj_xp-301").join("w00.jsonl");
        std::fs::copy(&file, &copied).unwrap();
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(!report.is_ok());
    }

    #[test]
    fn a_deleted_project_chain_fails_verification() {
        let root = scratch("missing-chain");
        write_chain(&root, "prj_xp-301", 2);
        let file = chains_dir(&root, "prj_xp-301").join("project.jsonl");
        std::fs::remove_file(&file).unwrap();
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(!report.is_ok(), "a deleted chain is not an empty OK");
        assert!(report
            .chains
            .iter()
            .any(|chain| chain.chain == "project" && chain.status.starts_with("MISSING")));
    }

    #[test]
    fn an_act_the_run_state_requires_and_is_missing_fails() {
        let root = scratch("missing-act");
        write_chain(&root, "prj_xp-301", 1);
        let run = root
            .join("projects")
            .join("prj_xp-301")
            .join("runs")
            .join("run_1");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(
            run.join("machine.json"),
            serde_json::to_vec(&json!({
                "stage": "CREATED",
                "artifacts": { "SIGNED_OFF_2": {} }
            }))
            .unwrap(),
        )
        .unwrap();
        let key = test_key();
        let report = verify(&root, "prj_xp-301", Some(&key.verifying_key())).unwrap();
        assert!(!report.is_ok());
        assert_eq!(report.result, "FAILED");
    }

    #[test]
    fn a_chain_signed_with_another_key_fails() {
        let root = scratch("other-key");
        write_chain(&root, "prj_xp-301", 2);
        let report = verify(&root, "prj_xp-301", Some(&test_key().verifying_key())).unwrap();
        assert!(report.is_ok(), "{report:?}");
        let other = SigningKey::from_material("crucible test signing key", b"other");
        let report = verify(&root, "prj_xp-301", Some(&other.verifying_key())).unwrap();
        assert!(!report.is_ok());
        assert_eq!(report.exit_code, 3);
    }

    #[test]
    fn a_chain_is_verified_and_its_global_root_computed() {
        let root = scratch("chain");
        let head = write_chain(&root, "prj_xp-301", 3);
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(report.is_ok());
        assert_eq!(report.chains.len(), 1);
        assert_eq!(report.chains[0].events, 3);
        assert_eq!(report.chains[0].seq, Some(3));
        assert_eq!(
            report.chains[0].head.as_deref(),
            Some(head.head.to_b3().as_str())
        );
        assert!(report.global_root.is_some());
        assert_eq!(report.short_code.as_ref().unwrap().len(), 12);
    }

    #[test]
    fn the_report_is_byte_identical_across_runs() {
        let root = scratch("determinism");
        write_chain(&root, "prj_xp-301", 2);
        let a = verify(&root, "prj_xp-301", None)
            .unwrap()
            .to_bytes()
            .unwrap();
        let b = verify(&root, "prj_xp-301", None)
            .unwrap()
            .to_bytes()
            .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn a_broken_chain_is_reported_and_fails() {
        let root = scratch("broken");
        write_chain(&root, "prj_xp-301", 2);
        let file = chains_dir(&root, "prj_xp-301").join("project.jsonl");
        let bytes = std::fs::read(&file).unwrap();
        let first_newline = bytes.iter().position(|b| *b == b'\n').unwrap();
        std::fs::write(&file, &bytes[first_newline + 1..]).unwrap();
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(!report.is_ok());
        assert_eq!(report.exit_code, 3);
        assert!(report.chains[0].status.starts_with("INVARIANT_BROKEN"));
    }

    #[test]
    fn a_sealed_artifact_is_verified() {
        let root = scratch("sealed");
        write_chain(&root, "prj_xp-301", 1);
        let key = test_key();
        let document = json!({ "schema": "crucible.preflight.v1", "result": "PASS" });
        let sealed = manifest::seal(document, &key).unwrap();
        let directory = root.join("projects").join("prj_xp-301").join("preflight");
        std::fs::create_dir_all(&directory).unwrap();
        crucible_ledger::fsutil::atomic_write(
            &directory.join("1.json"),
            &sealed.to_bytes().unwrap(),
        )
        .unwrap();

        let report = verify(&root, "prj_xp-301", Some(&key.verifying_key())).unwrap();
        assert!(report.is_ok(), "{:?}", report);
        assert_eq!(report.signatures_verified, 1);

        // A tampered artifact fails the verification.
        let mut tampered = sealed.to_value().unwrap();
        tampered["result"] = json!("FAIL");
        crucible_ledger::fsutil::atomic_write(
            &directory.join("2.json"),
            &crucible_core::jcs::jcs(&tampered).unwrap(),
        )
        .unwrap();
        let report = verify(&root, "prj_xp-301", Some(&key.verifying_key())).unwrap();
        assert!(!report.is_ok());
    }

    #[test]
    fn an_anchor_that_is_not_a_prefix_fails() {
        let root = scratch("anchor");
        let head = write_chain(&root, "prj_xp-301", 2);
        // Record an anchor for a seq that does not exist.
        let file = chains_dir(&root, "prj_xp-301").join("project.jsonl");
        let (mut chain, _) = Chain::open(&file, ChainName::Project, "prj_xp-301", "").unwrap();
        chain
            .append(EventDraft::new(
                crucible_core::taxonomy::EventKind::ChainAnchored,
                json!({ "chain": "project" }),
                json!({
                    "global_root": Hash::of(b"root").to_b3(),
                    "heads": [ { "chain": "project", "seq": 99, "head": head.head.to_b3() } ],
                }),
                1_765_010_040_999,
            ))
            .unwrap();
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(!report.is_ok());
        assert_eq!(report.anchors.len(), 1);
        assert!(report.anchors[0].status.contains("INVARIANT_BROKEN"));
    }

    #[test]
    fn a_valid_anchor_verifies() {
        let root = scratch("anchor-ok");
        let head = write_chain(&root, "prj_xp-301", 2);
        let heads = vec![head.clone()];
        let global = anchor::global_root(&heads).unwrap();
        let file = chains_dir(&root, "prj_xp-301").join("project.jsonl");
        let (mut chain, _) = Chain::open(&file, ChainName::Project, "prj_xp-301", "").unwrap();
        chain
            .append(EventDraft::new(
                crucible_core::taxonomy::EventKind::ChainAnchored,
                json!({ "chain": "project" }),
                anchor_event_data(&global, &heads),
                1_765_010_040_999,
            ))
            .unwrap();
        let report = verify(&root, "prj_xp-301", None).unwrap();
        assert!(report.is_ok(), "{:?}", report);
        assert_eq!(report.anchors.len(), 1);
        assert_eq!(report.anchors[0].status, "OK");
    }

    #[test]
    fn an_archived_file_that_changed_or_is_gone_fails_the_verification() {
        let root = scratch("archived-files");
        let stored = b"age-encryption.org/v1 ...";
        let document = json!({ "files": [{
            "path": "queries.csv.age", "kind": "queries",
            "stored_b3": Hash::of(stored).to_b3() }] });
        std::fs::write(root.join("audit_archive.json"), document.to_string()).unwrap();
        let file = root.join("queries.csv.age");
        let refused = verify_archived_files(&root).expect_err("the file is missing");
        assert!(refused.address.unwrap().contains("is missing"));
        std::fs::write(&file, stored).unwrap();
        verify_archived_files(&root).expect("the file is the one that was archived");
        std::fs::write(&file, b"another content").unwrap();
        let refused = verify_archived_files(&root).expect_err("the file changed");
        assert!(refused.address.unwrap().contains("changed"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
