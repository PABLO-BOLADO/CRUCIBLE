//! The minimal GATE 0 (docs/04 GATE 0, docs/15 §1.1, H-143, H-178).
//!
//! > **Minimal GATE 0**, split by H-178: **project-level** checks before the
//! > first `extract` — unsynchronized root (#1), BitLocker (#2), signature
//! > with the `dev_unsigned` profile if there is no certificate yet (#4), K
//! > unwrapped (#5), WER disabled (#11); **run-level** check at `run start` —
//! > `run.lock`, one active coordinator job per project (#9).
//!
//! Every assertion is recorded with its status; a blocking assertion that is
//! not `PASS` stops with exit code **8** and `reason_code`
//! `PRECONDITION_FAILED` (docs/03 §5.5, §13).
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-01).** docs/20 defines no artifact
//! for GATE 0, yet the Phase 0 checkpoint (docs/15 §2.3) requires two runs of
//! `preflight` to produce byte-identical manifests. This module therefore
//! writes `crucible.preflight.v1`, whose shape is declared in
//! `schemas/preflight.v1.json`. It carries no time: the time is in the
//! `PRECONDITION_CHECKED` event.

use crate::platform::{BitLocker, Probes, SignatureProfile, Wer};
use crucible_core::config::Config;
use crucible_core::contract::{Identity, IdentityKind};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{DigestKeys, Hash, TEST_KEY};
use crucible_core::taxonomy::{ExitCode, GateId, ReasonCode, SinkKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Schema tag of the preflight manifest.
pub const PREFLIGHT_SCHEMA: &str = "crucible.preflight.v1";

/// Status of one assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    /// The assertion holds.
    Pass,
    /// The assertion does not hold.
    Fail,
    /// The assertion belongs to a later phase and is not evaluated here.
    Deferred,
    /// The assertion does not apply.
    NotApplicable,
}

/// One assertion of GATE 0 in the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assertion {
    /// Number of the assertion in docs/04 GATE 0.
    pub number: u8,
    /// Stable name.
    pub name: String,
    /// What was observed; never a cell value.
    pub status: Status,
    /// Does a failure stop the gate?
    pub blocking: bool,
    /// Observed detail.
    pub detail: Value,
}

/// The manifest written by `preflight.run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightManifest {
    /// Schema tag.
    pub schema: String,
    /// Engine version (docs/14 §11).
    pub engine_version: String,
    /// Project the assertions were evaluated for.
    pub project_id: String,
    /// Gate and scope.
    pub gate: GateId,
    /// `project` or `run`.
    pub scope: String,
    /// Signature profile in force (docs/15 §2.1).
    pub profile: String,
    /// The assertions, in the order of docs/04 GATE 0.
    pub assertions: Vec<Assertion>,
    /// Overall result.
    pub result: Status,
    /// Exit code of the command.
    pub exit_code: u8,
    /// `reason_code` when the gate stops.
    pub reason_code: Option<ReasonCode>,
    /// `config_hash` of the `[semantics]` section (docs/14 §2).
    pub config_hash: Hash,
    /// Data root the assertions were evaluated against.
    pub data_root: String,
}

impl PreflightManifest {
    /// The canonical bytes of the manifest: the manifest is a data artifact,
    /// so its bytes are its JCS form.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let value = crucible_core::jcs::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("preflight manifest")
        })?;
        crucible_core::jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("preflight manifest"))
    }

    /// The artifact hash of the manifest (docs/20 §0.1).
    pub fn artifact_hash(&self) -> Result<Hash> {
        Ok(Hash::of(&self.to_bytes()?))
    }

    /// `true` when every blocking assertion passed.
    pub fn is_green(&self) -> bool {
        self.result == Status::Pass
    }
}

/// Everything `preflight` needs from the host.
pub struct PreflightInput<'a> {
    /// Project the assertions are evaluated for.
    pub project_id: &'a str,
    /// Configuration of the installation.
    pub config: &'a Config,
    /// The probes of the operating system.
    pub probes: &'a dyn Probes,
    /// Executables whose WER exclusion is checked (GATE 0 #11).
    pub executables: &'a [String],
    /// Is there a wrapped project key to unwrap? (GATE 0 #5)
    pub project_key_present: bool,
    /// The key-check value stored with the project key, when there is one.
    pub project_key_check: Option<Hash>,
    /// The key-check value the host derives from the project key it just
    /// unwrapped. The key itself never leaves `keys`: only this value does.
    pub project_key_check_expected: Option<Hash>,
    /// Publisher thumbprint, when the installation has a certificate.
    pub publisher_thumbprint: Option<&'a str>,
    /// Estimated size of A in bytes, when the project declares its source
    /// (GATE 0 #14). `None` when the project has no source declaration yet.
    pub source_estimate_bytes: Option<u64>,
    /// The project declares a source that cannot be listed: GATE 0 #14 fails
    /// instead of deferring.
    pub source_missing: bool,
}

impl std::fmt::Debug for PreflightInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreflightInput")
            .field("project_id", &self.project_id)
            .field("data_root", &self.config.runtime.data_root)
            .field("executables", &self.executables)
            .field("project_key_present", &self.project_key_present)
            .field("publisher_thumbprint", &self.publisher_thumbprint)
            .finish_non_exhaustive()
    }
}

/// Runs the project-level GATE 0 and builds its manifest.
///
/// The five run-level assertions (#6, #9, #10, #15, #16) are **not** evaluated
/// here: they belong to the run scope and are evaluated at `run start`
/// (docs/04 GATE 0, H-178). The manifest records them as deferred so that the
/// set of sixteen assertions is always the same.
pub fn run(input: &PreflightInput<'_>) -> Result<PreflightManifest> {
    let mut built = project_assertions(input)?;
    for (number, name, blocking) in [
        (6u8, "identity_contracts", true),
        (9, "one_active_coordinator_job", true),
        (10, "destination_identity", true),
        (15, "release_calendar", false),
        (16, "migration_permission", true),
    ] {
        built.assertions.insert(
            number,
            Assertion {
                number,
                name: name.to_string(),
                status: Status::Deferred,
                blocking,
                detail: json!({
                    "scope": "run",
                    "reason": "run-level check, evaluated at run start",
                }),
            },
        );
    }
    finish(input.config, input.project_id, "project", built)
}

/// Everything the run-level GATE 0 needs (docs/04 GATE 0, H-178).
pub struct RunLevelInput<'a> {
    /// Project the run belongs to.
    pub project_id: &'a str,
    /// The run the assertions are evaluated for.
    pub run_id: &'a str,
    /// Configuration of the installation.
    pub config: &'a Config,
    /// The probes of the operating system.
    pub probes: &'a dyn Probes,
    /// Executables whose WER exclusion is checked (GATE 0 #11).
    pub executables: &'a [String],
    /// Is there a wrapped project key to unwrap? (GATE 0 #5)
    pub project_key_present: bool,
    /// The key-check value stored with the project key.
    pub project_key_check: Option<Hash>,
    /// The key-check value derived from the key the host just unwrapped.
    pub project_key_check_expected: Option<Hash>,
    /// Publisher thumbprint, when the installation has a certificate.
    pub publisher_thumbprint: Option<&'a str>,
    /// Estimated size of A in bytes (GATE 0 #14).
    pub source_estimate_bytes: Option<u64>,
    /// The project declares a source that cannot be listed.
    pub source_missing: bool,
    /// The sink of the project.
    pub sink: SinkKind,
    /// Identity of the production destination.
    pub identity_prod: &'a Identity,
    /// Identity of the test destination, when the project has one.
    pub identity_test: Option<&'a Identity>,
    /// `contract_hash` recorded by this run's contract snapshot, per identity.
    pub run_contracts: BTreeMap<String, Hash>,
    /// The project's accepted `contract_hash` per identity.
    pub accepted_contracts: BTreeMap<String, Hash>,
    /// The run that holds `run.lock`, when it is not this one.
    pub lock_holder: Option<String>,
}

impl std::fmt::Debug for RunLevelInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunLevelInput")
            .field("project_id", &self.project_id)
            .field("run_id", &self.run_id)
            .field("sink", &self.sink)
            .field("lock_holder", &self.lock_holder)
            .finish_non_exhaustive()
    }
}

/// Runs the run-level GATE 0 and builds its manifest.
///
/// The project-level assertions are evaluated again: they are cheap, and a
/// machine that stopped being safe between the extract and the run must not be
/// able to run (IMPLEMENTATION_NOTES.md D-59).
pub fn run_scope(input: &RunLevelInput<'_>) -> Result<PreflightManifest> {
    let project = PreflightInput {
        project_id: input.project_id,
        config: input.config,
        probes: input.probes,
        executables: input.executables,
        project_key_present: input.project_key_present,
        project_key_check: input.project_key_check,
        project_key_check_expected: input.project_key_check_expected,
        publisher_thumbprint: input.publisher_thumbprint,
        source_estimate_bytes: input.source_estimate_bytes,
        source_missing: input.source_missing,
    };
    let mut built = project_assertions(&project)?;
    built.assertions.insert(6, contract_assertion(input));
    built.assertions.insert(9, lock_assertion(input));
    built.assertions.insert(10, identity_assertion(input));
    built.assertions.insert(
        15,
        Assertion {
            number: 15,
            name: "release_calendar".to_string(),
            status: Status::Deferred,
            blocking: false,
            detail: json!({
                "phase": 9,
                "reason": "the vault's release calendar is read with the destination",
            }),
        },
    );
    built
        .assertions
        .insert(16, permission_assertion(input.sink));
    finish(input.config, input.project_id, "run", built)
}

/// The assertions every scope evaluates: #1-#5, #7, #8, #11-#14.
fn project_assertions(input: &PreflightInput<'_>) -> Result<Built> {
    let mut assertions: BTreeMap<u8, Assertion> = BTreeMap::new();

    // #1 — the data root is not under a synced folder.
    let synced = input
        .probes
        .data_root_is_synced(&input.config.runtime.data_root);
    assertions.insert(
        1,
        Assertion {
            number: 1,
            name: "data_root_not_synced".to_string(),
            status: if synced { Status::Fail } else { Status::Pass },
            blocking: true,
            detail: json!({
                "data_root": input.config.runtime.data_root,
                "synced": synced,
            }),
        },
    );

    // #2 — the data volume is encrypted (BitLocker).
    let bitlocker = input.probes.bitlocker(&input.config.runtime.data_root);
    assertions.insert(
        2,
        Assertion {
            number: 2,
            name: "data_volume_bitlocker".to_string(),
            status: match &bitlocker {
                BitLocker::Encrypted => Status::Pass,
                BitLocker::NotEncrypted | BitLocker::Unavailable(_) => Status::Fail,
            },
            blocking: true,
            detail: json!({
                "status": bitlocker.as_str(),
                "reason": bitlocker.reason(),
            }),
        },
    );

    // #3 — firewall rules: Phase 7 (docs/15 §1.1).
    assertions.insert(3, deferred(3, "firewall_egress_block", 7));

    // #4 — Authenticode signature, or the declared `dev_unsigned` profile.
    let signature = input.probes.signature_profile(input.publisher_thumbprint);
    let allow_dev = input.config.runtime.security.allow_dev_unsigned;
    let status = match &signature {
        SignatureProfile::Signed { .. } => Status::Pass,
        SignatureProfile::Unsigned => {
            if allow_dev {
                Status::Pass
            } else {
                Status::Fail
            }
        }
        SignatureProfile::Unavailable(_) => Status::Fail,
    };
    assertions.insert(
        4,
        Assertion {
            number: 4,
            name: "executable_signature".to_string(),
            status,
            blocking: true,
            detail: json!({
                "profile": signature.as_str(),
                "allow_dev_unsigned": allow_dev,
                "publisher": match &signature {
                    SignatureProfile::Signed { publisher } => Some(publisher.clone()),
                    _ => None,
                },
            }),
        },
    );

    // #5 — K unwraps: the derivation vector, and the project key when it exists.
    let keys = DigestKeys::from_project_key(&TEST_KEY);
    let vector_ok = keys.cell_digest_raw(b"crucible").to_hex().len() == 64
        && DigestKeys::key_check_value(&TEST_KEY)
            .to_b3()
            .starts_with("b3:");
    let key_status = if !vector_ok {
        Status::Fail
    } else if input.project_key_present {
        match (&input.project_key_check, &input.project_key_check_expected) {
            // The stored check value is the one the engine derives from the
            // key it just unwrapped: the wrapped key is the one that was
            // wrapped, and the derivation has not changed.
            (Some(stored), Some(expected)) if stored == expected => Status::Pass,
            // A project key exists and its check value does not match: the
            // key is not the one that was wrapped, or the derivation changed.
            _ => Status::Fail,
        }
    } else {
        // No project key exists yet: creation of a project is Phase 2.
        Status::Pass
    };
    assertions.insert(
        5,
        Assertion {
            number: 5,
            name: "digest_key_unwraps".to_string(),
            status: key_status,
            blocking: true,
            detail: json!({
                "derivation_vector_ok": vector_ok,
                "project_key_present": input.project_key_present,
            }),
        },
    );

    // #7 — no listening sockets: not in the minimal GATE 0.
    assertions.insert(7, deferred(7, "no_listening_sockets", 7));

    // #8 — clock synchronized: a warning, not evaluated in Phase 0.
    assertions.insert(8, deferred(8, "clock_synchronized", 7));

    // #11 — WER disabled for the CRUCIBLE executables.
    let wer = input.probes.wer(input.executables);
    assertions.insert(
        11,
        Assertion {
            number: 11,
            name: "wer_disabled".to_string(),
            status: match &wer {
                Wer::Disabled => Status::Pass,
                Wer::Enabled(_) | Wer::Unavailable(_) => Status::Fail,
            },
            blocking: true,
            detail: json!({
                "status": wer.as_str(),
                "detail": wer.detail(),
            }),
        },
    );

    // #12 and #13: not in the minimal GATE 0.
    assertions.insert(12, deferred(12, "clipboard_policy", 7));
    assertions.insert(13, deferred(13, "no_pending_restart", 7));

    // #14 — free space: 4 x the estimated size of A, plus the configured
    // margin (docs/04 GATE 0 #14, H-126; docs/14 §2 `min_free_disk_bytes`).
    assertions.insert(
        14,
        if input.source_missing {
            Assertion {
                number: 14,
                name: "free_space".to_string(),
                status: Status::Fail,
                blocking: true,
                detail: json!({ "reason": "the declared source cannot be listed" }),
            }
        } else {
            match input.source_estimate_bytes {
                None => Assertion {
                    number: 14,
                    name: "free_space".to_string(),
                    status: Status::Deferred,
                    blocking: true,
                    detail: json!({ "reason": "the project declares no source yet" }),
                },
                Some(estimate) => {
                    let margin = input.config.runtime.min_free_disk_bytes;
                    let required = estimate.saturating_mul(4).saturating_add(margin);
                    let free = input.probes.free_bytes(&input.config.runtime.data_root);
                    Assertion {
                        number: 14,
                        name: "free_space".to_string(),
                        status: if matches!(free, Some(free) if free >= required) {
                            Status::Pass
                        } else {
                            Status::Fail
                        },
                        blocking: true,
                        detail: json!({
                            "estimate_bytes": estimate,
                            "factor": 4,
                            "margin_bytes": margin,
                            "required_bytes": required,
                            "free_bytes": free,
                        }),
                    }
                }
            }
        },
    );

    Ok(Built {
        assertions,
        profile: profile_name(&signature),
    })
}

/// #6 — the contract of each identity is present and its hash recorded,
/// including the pinned API version (docs/04 GATE 0 #6).
fn contract_assertion(input: &RunLevelInput<'_>) -> Assertion {
    let mut problems: Vec<String> = Vec::new();
    let mut identities: Vec<&str> = Vec::new();
    for (name, identity) in [
        ("prod", Some(input.identity_prod)),
        ("test", input.identity_test),
    ] {
        let Some(identity) = identity else {
            continue;
        };
        identities.push(name);
        if identity.api_version.as_deref().unwrap_or("").is_empty() {
            problems.push(format!("{name}: no pinned api_version"));
            continue;
        }
        match (
            input.run_contracts.get(name),
            input.accepted_contracts.get(name),
        ) {
            (Some(run), Some(accepted)) if run == accepted => {}
            (Some(_), Some(_)) => problems.push(format!(
                "{name}: the run's contract is not the accepted one"
            )),
            _ => problems.push(format!("{name}: no contract snapshot in the run")),
        }
    }
    Assertion {
        number: 6,
        name: "identity_contracts".to_string(),
        status: if problems.is_empty() {
            Status::Pass
        } else {
            Status::Fail
        },
        blocking: true,
        detail: json!({
            "run": input.run_id,
            "identities": identities,
            "problems": problems,
        }),
    }
}

/// #9 — one active coordinator job per project (`run.lock`, H-178).
fn lock_assertion(input: &RunLevelInput<'_>) -> Assertion {
    let holder = input.lock_holder.clone();
    let blocked = matches!(&holder, Some(holder) if holder != input.run_id);
    Assertion {
        number: 9,
        name: "one_active_coordinator_job".to_string(),
        status: if blocked { Status::Fail } else { Status::Pass },
        blocking: true,
        detail: json!({
            "run": input.run_id,
            "holder": holder,
        }),
    }
}

/// #10 — the destination identity is read and hashed, and its `remote_id`
/// equals the declared one (docs/04 GATE 0 #10, docs/05 §1.1).
///
/// With `sink_edc_migrator_package` CRUCIBLE holds no load session: the
/// identity is declared and recorded, and the load operation that runs the
/// package checks it on its side (docs/04 GATE 0, EDC sinks).
fn identity_assertion(input: &RunLevelInput<'_>) -> Assertion {
    let identity = input.identity_prod;
    let hash = identity.identity_hash().ok().map(|hash| hash.to_b3());
    match identity.kind {
        IdentityKind::File => Assertion {
            number: 10,
            name: "destination_identity".to_string(),
            status: Status::Pass,
            blocking: true,
            detail: json!({
                "identity_hash": hash,
                "remote_id": identity.remote_id,
                "mode": "declared",
                "reason": "the package sink holds no session: the load operation checks the identity",
            }),
        },
        IdentityKind::Sql | IdentityKind::Http => Assertion {
            number: 10,
            name: "destination_identity".to_string(),
            status: Status::Deferred,
            blocking: true,
            detail: json!({
                "identity_hash": hash,
                "phase": 9,
                "reason": "reading remote_id needs a session through the egress broker",
            }),
        },
    }
}

/// #16 — the migration permission, only with `sink_vault_objects` (H-240).
fn permission_assertion(sink: SinkKind) -> Assertion {
    match sink {
        SinkKind::SinkVaultObjects => Assertion {
            number: 16,
            name: "migration_permission".to_string(),
            status: Status::Deferred,
            blocking: true,
            detail: json!({
                "phase": 9,
                "reason": "the Record Migration permission is read from the destination",
            }),
        },
        _ => Assertion {
            number: 16,
            name: "migration_permission".to_string(),
            status: Status::NotApplicable,
            blocking: false,
            detail: json!({ "reason": "only with sink_vault_objects (H-240)" }),
        },
    }
}

/// The assertions of a scope, by number, with the signature profile in force.
struct Built {
    assertions: BTreeMap<u8, Assertion>,
    profile: String,
}

fn finish(
    config: &Config,
    project_id: &str,
    scope: &str,
    built: Built,
) -> Result<PreflightManifest> {
    let assertions: Vec<Assertion> = built.assertions.into_values().collect();
    let failed = assertions
        .iter()
        .any(|a| a.blocking && a.status == Status::Fail);
    let result = if failed { Status::Fail } else { Status::Pass };
    Ok(PreflightManifest {
        schema: PREFLIGHT_SCHEMA.to_string(),
        engine_version: crucible_core::ENGINE_VERSION.to_string(),
        project_id: project_id.to_string(),
        gate: GateId::Preconditions,
        scope: scope.to_string(),
        profile: built.profile,
        assertions,
        result,
        exit_code: if failed {
            ExitCode::Gate0Precondition.code()
        } else {
            ExitCode::Success.code()
        },
        reason_code: if failed {
            Some(ReasonCode::PreconditionFailed)
        } else {
            None
        },
        config_hash: config.config_hash()?,
        data_root: config.runtime.data_root.clone(),
    })
}

fn deferred(number: u8, name: &str, phase: u8) -> Assertion {
    Assertion {
        number,
        name: name.to_string(),
        status: Status::Deferred,
        blocking: false,
        detail: json!({ "phase": phase }),
    }
}

fn profile_name(signature: &SignatureProfile) -> String {
    match signature {
        SignatureProfile::Signed { .. } => "signed".to_string(),
        SignatureProfile::Unsigned => "dev_unsigned".to_string(),
        SignatureProfile::Unavailable(_) => "unknown".to_string(),
    }
}

/// The error a failing preflight produces: exit code 8.
pub fn failure_error() -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed).with_reason(ReasonCode::PreconditionFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Probes;

    struct TestProbes {
        synced: bool,
        bitlocker: BitLocker,
        signature: SignatureProfile,
        wer: Wer,
        free: Option<u64>,
    }

    impl Probes for TestProbes {
        fn data_root_is_synced(&self, _data_root: &str) -> bool {
            self.synced
        }
        fn bitlocker(&self, _data_root: &str) -> BitLocker {
            self.bitlocker.clone()
        }
        fn signature_profile(&self, _publisher: Option<&str>) -> SignatureProfile {
            self.signature.clone()
        }
        fn wer(&self, _executables: &[String]) -> Wer {
            self.wer.clone()
        }
        fn free_bytes(&self, _path: &str) -> Option<u64> {
            self.free
        }
    }

    fn green() -> TestProbes {
        TestProbes {
            synced: false,
            bitlocker: BitLocker::Encrypted,
            signature: SignatureProfile::Unsigned,
            wer: Wer::Disabled,
            free: Some(1 << 40),
        }
    }

    fn config() -> Config {
        let mut config = Config::default();
        config.runtime.security.allow_dev_unsigned = true;
        config
    }

    fn run_with(probes: &TestProbes, config: &Config) -> PreflightManifest {
        let executables = vec!["crucible-engine.exe".to_string()];
        let input = PreflightInput {
            project_id: "prj_xp-301",
            config,
            probes,
            executables: &executables,
            project_key_present: false,
            project_key_check: None,
            project_key_check_expected: None,
            publisher_thumbprint: None,
            source_estimate_bytes: None,
            source_missing: false,
        };
        run(&input).unwrap()
    }

    #[test]
    fn a_green_preflight_passes_with_the_dev_unsigned_profile() {
        let manifest = run_with(&green(), &config());
        assert_eq!(manifest.result, Status::Pass);
        assert_eq!(manifest.exit_code, 0);
        assert_eq!(manifest.reason_code, None);
        assert_eq!(manifest.profile, "dev_unsigned");
        assert_eq!(manifest.assertions.len(), 16);
        assert_eq!(manifest.schema, PREFLIGHT_SCHEMA);
    }

    #[test]
    fn the_manifest_is_byte_identical_across_runs() {
        let probes = green();
        let config = config();
        let a = run_with(&probes, &config).to_bytes().unwrap();
        let b = run_with(&probes, &config).to_bytes().unwrap();
        assert_eq!(a, b);
        assert!(!String::from_utf8(a).unwrap().contains("ts_unix"));
    }

    #[test]
    fn a_synced_data_root_stops_the_gate() {
        let mut probes = green();
        probes.synced = true;
        let manifest = run_with(&probes, &config());
        assert_eq!(manifest.result, Status::Fail);
        assert_eq!(manifest.exit_code, 8);
        assert_eq!(manifest.reason_code, Some(ReasonCode::PreconditionFailed));
        let assertion = manifest.assertions.iter().find(|a| a.number == 1).unwrap();
        assert_eq!(assertion.status, Status::Fail);
    }

    #[test]
    fn an_unencrypted_volume_stops_the_gate() {
        let mut probes = green();
        probes.bitlocker = BitLocker::NotEncrypted;
        let manifest = run_with(&probes, &config());
        assert_eq!(manifest.result, Status::Fail);
        assert_eq!(
            manifest
                .assertions
                .iter()
                .find(|a| a.number == 2)
                .unwrap()
                .status,
            Status::Fail
        );
    }

    #[test]
    fn an_unavailable_probe_stops_the_gate_and_says_why() {
        let mut probes = green();
        probes.bitlocker = BitLocker::Unavailable("no privileges".to_string());
        let manifest = run_with(&probes, &config());
        assert_eq!(manifest.result, Status::Fail);
        let assertion = manifest.assertions.iter().find(|a| a.number == 2).unwrap();
        assert_eq!(assertion.status, Status::Fail);
        assert_eq!(assertion.detail["status"], json!("UNAVAILABLE"));
        assert_eq!(assertion.detail["reason"], json!("no privileges"));
    }

    #[test]
    fn unsigned_executables_stop_the_gate_unless_dev_unsigned_is_allowed() {
        let probes = green();
        let mut strict = config();
        strict.runtime.security.allow_dev_unsigned = false;
        let manifest = run_with(&probes, &strict);
        assert_eq!(manifest.result, Status::Fail);
        assert_eq!(
            manifest
                .assertions
                .iter()
                .find(|a| a.number == 4)
                .unwrap()
                .status,
            Status::Fail
        );
    }

    #[test]
    fn wer_enabled_stops_the_gate() {
        let mut probes = green();
        probes.wer = Wer::Enabled(vec!["crucible-engine.exe".to_string()]);
        let manifest = run_with(&probes, &config());
        assert_eq!(manifest.result, Status::Fail);
        let assertion = manifest.assertions.iter().find(|a| a.number == 11).unwrap();
        assert_eq!(assertion.status, Status::Fail);
        assert_eq!(assertion.detail["detail"], json!("crucible-engine.exe"));
    }

    #[test]
    fn a_project_key_that_does_not_check_out_stops_the_gate() {
        let probes = green();
        let config = config();
        let executables = vec!["crucible-engine.exe".to_string()];
        let input = PreflightInput {
            project_id: "prj_xp-301",
            config: &config,
            probes: &probes,
            executables: &executables,
            project_key_present: true,
            project_key_check: Some(Hash::of(b"wrong")),
            project_key_check_expected: Some(DigestKeys::key_check_value(&TEST_KEY)),
            publisher_thumbprint: None,
            source_estimate_bytes: None,
            source_missing: false,
        };
        let manifest = run(&input).unwrap();
        assert_eq!(manifest.result, Status::Fail);
        assert_eq!(
            manifest
                .assertions
                .iter()
                .find(|a| a.number == 5)
                .unwrap()
                .status,
            Status::Fail
        );
    }

    #[test]
    fn a_project_key_that_checks_out_passes_the_gate() {
        // The stored value is the one derived from the project's own key, not
        // from the test vector: a key that is not TEST_KEY must pass too.
        let probes = green();
        let config = config();
        let executables = vec!["crucible-engine.exe".to_string()];
        let project_key: [u8; 32] = [7u8; 32];
        let expected = DigestKeys::key_check_value(&project_key);
        assert_ne!(expected, DigestKeys::key_check_value(&TEST_KEY));
        let input = PreflightInput {
            project_id: "prj_xp-301",
            config: &config,
            probes: &probes,
            executables: &executables,
            project_key_present: true,
            project_key_check: Some(expected),
            project_key_check_expected: Some(expected),
            publisher_thumbprint: None,
            source_estimate_bytes: None,
            source_missing: false,
        };
        let manifest = run(&input).unwrap();
        assert_eq!(manifest.result, Status::Pass);
        assert_eq!(
            manifest
                .assertions
                .iter()
                .find(|a| a.number == 5)
                .unwrap()
                .status,
            Status::Pass
        );
    }

    #[test]
    fn a_project_key_without_a_stored_check_value_stops_the_gate() {
        let probes = green();
        let config = config();
        let executables = vec!["crucible-engine.exe".to_string()];
        let input = PreflightInput {
            project_id: "prj_xp-301",
            config: &config,
            probes: &probes,
            executables: &executables,
            project_key_present: true,
            project_key_check: None,
            project_key_check_expected: Some(DigestKeys::key_check_value(&TEST_KEY)),
            publisher_thumbprint: None,
            source_estimate_bytes: None,
            source_missing: false,
        };
        let manifest = run(&input).unwrap();
        assert_eq!(
            manifest
                .assertions
                .iter()
                .find(|a| a.number == 5)
                .unwrap()
                .status,
            Status::Fail
        );
    }

    #[test]
    fn deferred_assertions_do_not_block() {
        let manifest = run_with(&green(), &config());
        for number in [3u8, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16] {
            let assertion = manifest
                .assertions
                .iter()
                .find(|a| a.number == number)
                .unwrap();
            assert_eq!(assertion.status, Status::Deferred, "#{number}");
        }
    }

    #[test]
    fn the_manifest_validates_against_its_schema() {
        let manifest = run_with(&green(), &config());
        let value = crucible_core::jcs::to_value(&manifest).unwrap();
        let schema_text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../schemas/preflight.v1.json"
        ))
        .expect("schemas/preflight.v1.json must exist");
        let schema = crucible_core::schema::Schema::from_json(&schema_text).unwrap();
        schema.validate(&value).expect("the manifest must validate");
    }
}
