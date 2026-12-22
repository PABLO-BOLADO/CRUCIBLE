//! The engine host: one per installation, the only writer of project-level
//! state (docs/01 §6.0, docs/20 §7.1, H-174).
//!
//! * It listens on the single well-known local named pipe `\\.\pipe\crucible`.
//! * It owns `project.json`, the project ledger, the ID counters and the
//!   project lock; it runs one coordinator job per active run **as a task
//!   inside the host** (Phase 2).
//! * It stays alive when every client closes.
//! * **Stdout is forbidden**: it has no console and no inherited channel with a
//!   client; everything goes to the application log, without PHI.
//! * It never opens a socket.
//!
//! Phase 0 serves three methods: `session.hello`, `preflight.run` and
//! `audit.verify` (docs/20 §7.2). Every other method arrives with its phase.

use crate::audit::{self, AuditVerification};
use crate::auth::{Actor, Roles};
use crate::contract;
use crate::goto;
use crate::keys;
use crate::platform::Probes;
use crate::preflight::{self, PreflightInput, PreflightManifest, RunLevelInput};
use crate::project::{self, AcceptedContract, ProjectFile};
use crate::rpc::{Request, Response, RpcError, RpcFailedAssertion, CODE_METHOD_NOT_FOUND};
use crate::run;
use crate::state::StateCache;
use crucible_core::config::Config;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::ids::validate_project_id;
use crucible_core::log::{Level, LogRecord, LogSink, RecordKind};
use crucible_core::taxonomy::ChainName;
use crucible_core::taxonomy::{
    Capability, EventKind, ExitCode, GateId, ProjectState, ReasonCode, Role, RunState,
    SourceProfile,
};
use crucible_ledger::chain::Chain;
use crucible_ledger::manifest;
use crucible_ledger::sign::SigningKey;
use crucible_ledger::EventDraft;
use crucible_pipeline::extract::{self, ExtractManifest, ExtractRequest};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Schema versions this engine reads and writes (docs/14 §11).
pub const SCHEMA_VERSIONS: [&str; 5] = [
    "crucible.event.v1",
    "crucible.preflight.v1",
    "crucible.project.v1",
    "crucible.contract_snapshot.v1",
    "crucible.extract_manifest.v1",
];

/// The engine host.
pub struct Host {
    /// Configuration of the installation.
    pub config: Config,
    /// Data root, outside OneDrive, on a BitLocker volume.
    pub data_root: PathBuf,
    /// Role assignment of the installation.
    pub roles: Roles,
    /// Installation signing key.
    pub signing_key: SigningKey,
    /// Probes of the operating system.
    pub probes: Arc<dyn Probes>,
    /// Application log.
    pub log: Arc<dyn LogSink>,
    /// Project-level cache.
    pub state: Mutex<StateCache>,
    /// Executables whose WER exclusion is checked by GATE 0 #11.
    pub executables: Vec<String>,
    /// Publisher thumbprint, when the installation has a certificate.
    pub publisher_thumbprint: Option<String>,
    /// The contiguous row range each actor has seen per run and pair, so that
    /// `CELL_VALUE_VIEWED` is coalesced per range (H-211).
    grid_views: Mutex<BTreeMap<String, (u64, u64)>>,
    /// What `grid.page` and `decisions.list` read from B, by file version.
    b_views: Mutex<crate::bview::Cache>,
    /// Serializes requests: the host serves one client per thread, and a
    /// read-modify-write of a run state machine or `project.json` by two
    /// clients at once would lose one of the two acts.
    dispatch_lock: Mutex<()>,
    /// The open re-authentication sessions (docs/14 §1.3, H-198).
    pub reauth: Mutex<crate::reauth::Sessions>,
    /// The open challenges of the personal signatures (docs/14 §1.3).
    pub personal: Mutex<crate::personal::Challenges>,
}

thread_local! {
    /// The re-authentication of the act this thread is serving: every event
    /// the act writes carries it (`data.reauth`).
    static ACT_REAUTH: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
    /// The personal signature of the act this thread is serving: every event
    /// the act writes carries it (`data.personal_signature`).
    static ACT_PERSONAL: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// Holds the personal signature of an act while it is served.
struct ActPersonal;

impl ActPersonal {
    fn set(stamp: Option<Value>) -> Self {
        ACT_PERSONAL.with(|slot| *slot.borrow_mut() = stamp);
        ActPersonal
    }
}

impl Drop for ActPersonal {
    fn drop(&mut self) {
        ACT_PERSONAL.with(|slot| *slot.borrow_mut() = None);
    }
}

/// Clears the re-authentication of the act when the act ends, on every path.
struct ActReauth;

impl ActReauth {
    fn set(stamp: Value) -> Self {
        ACT_REAUTH.with(|slot| *slot.borrow_mut() = Some(stamp));
        ActReauth
    }
}

impl Drop for ActReauth {
    fn drop(&mut self) {
        ACT_REAUTH.with(|slot| *slot.borrow_mut() = None);
    }
}

impl std::fmt::Debug for Host {
    /// Prints the shape of the host; never the signing key, never a value.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("data_root", &self.data_root)
            .field("project", &self.config.runtime.project)
            .field("roles", &self.roles.sids())
            .field("executables", &self.executables)
            .field("publisher_thumbprint", &self.publisher_thumbprint)
            .finish_non_exhaustive()
    }
}

impl Host {
    /// Builds a host over an explicit data root.
    pub fn new(
        config: Config,
        data_root: PathBuf,
        probes: Arc<dyn Probes>,
        log: Arc<dyn LogSink>,
    ) -> Result<Host> {
        std::fs::create_dir_all(&data_root).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("data root: create_dir_all")
        })?;
        let roles = load_roles(&data_root)?;
        let signing_key = keys::load_or_create_signing_key(&data_root)?;
        let state = StateCache::open(&data_root.join("state").join("host.db"))?;
        // Register the data key of every project that already exists so that
        // the engine reads its PHI files transparently (docs/14 §4.2, W6).
        if let Ok(entries) = std::fs::read_dir(data_root.join("projects")) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if let Ok(Some(identity)) = keys::load_data_identity(&data_root, name) {
                        crucible_pipeline::atrest::register_key(&entry.path(), &identity);
                    }
                }
            }
        }
        let executables = vec![
            "crucible-engine.exe".to_string(),
            "crucible-cli.exe".to_string(),
        ];
        Ok(Host {
            config,
            data_root,
            roles,
            signing_key,
            probes,
            log,
            state: Mutex::new(state),
            executables,
            publisher_thumbprint: None,
            grid_views: Mutex::new(BTreeMap::new()),
            b_views: Mutex::new(crate::bview::Cache::default()),
            dispatch_lock: Mutex::new(()),
            reauth: Mutex::new(crate::reauth::Sessions::default()),
            personal: Mutex::new(crate::personal::Challenges::default()),
        })
    }

    /// Serves one request. The actor comes from the pipe, never from the
    /// message (docs/20 §7.1).
    pub fn dispatch(&self, actor: &Actor, request: &Request) -> Response {
        if !request.is_valid() {
            return Response::err(
                request.id.clone(),
                RpcError::protocol(
                    crate::rpc::CODE_INVALID_REQUEST,
                    "INVALID_REQUEST",
                    ExitCode::ConfigOrArgument,
                ),
            );
        }
        // An act of the reauth list is served only with a session the host
        // verified for this caller, this method and these parameters; the
        // session id is then removed from the parameters the method reads.
        let reauthed;
        let _act_reauth;
        let request = if crate::reauth::required(&request.method) {
            match self.act_reauth(actor, request) {
                Ok(stamp) => {
                    _act_reauth = ActReauth::set(stamp);
                    let mut cleaned = request.clone();
                    if let Some(params) = cleaned.params.as_object_mut() {
                        params.remove("reauth");
                    }
                    reauthed = cleaned;
                    &reauthed
                }
                Err(err) => {
                    self.log.append(
                        &LogRecord::new(Level::Warn, RecordKind::MethodRefused)
                            .method(&request.method)
                            .actor(&actor.sid)
                            .error(err.code)
                            .reason(err.reason_code.unwrap_or(ReasonCode::CapabilityDenied)),
                    );
                    return Response::err(request.id.clone(), RpcError::from_crucible(&err));
                }
            }
        } else {
            request
        };
        // A sign-off act of a person with an enrolled key carries their
        // signature over a host challenge; it is checked here and then
        // removed from the parameters the method reads.
        let personally_signed;
        let _act_personal;
        let request = if crate::personal::required(&request.method) {
            match self.act_personal(actor, request) {
                Ok(stamp) => {
                    _act_personal = ActPersonal::set(stamp);
                    let mut cleaned = request.clone();
                    if let Some(params) = cleaned.params.as_object_mut() {
                        params.remove("personal_signature");
                    }
                    personally_signed = cleaned;
                    &personally_signed
                }
                Err(err) => {
                    self.log.append(
                        &LogRecord::new(Level::Warn, RecordKind::MethodRefused)
                            .method(&request.method)
                            .actor(&actor.sid)
                            .error(err.code)
                            .reason(err.reason_code.unwrap_or(ReasonCode::CapabilityDenied)),
                    );
                    return Response::err(request.id.clone(), RpcError::from_crucible(&err));
                }
            }
        } else {
            request
        };
        let mut gate0_failure: Option<Gate0Failure> = None;
        // One request at a time: run state and project files are read, changed
        // and written back, and two clients interleaving that would lose an
        // act (or hand out the same run id twice).
        let _dispatch_guard = self
            .dispatch_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = match request.method.as_str() {
            "session.hello" => self.session_hello(actor),
            "auth.begin" => self.auth_begin(actor, &request.params),
            "auth.step" => self.auth_step(actor, &request.params),
            "signer.status" => self.signer_status(actor),
            "signer.challenge" => self.signer_challenge(actor, &request.params),
            "signer.enroll" => self.signer_enroll(actor, &request.params),
            "preflight.run" => self.preflight_run(actor, &request.params),
            "audit.verify" => self.audit_verify(actor, &request.params),
            "project.create" => self.project_create(actor, &request.params),
            "project.draft" => self.project_draft(actor, &request.params),
            "fs.list" => self.fs_list(actor, &request.params),
            "project.list" => self.project_list(actor),
            "portfolio.add" => self.portfolio_add(actor, &request.params),
            "portfolio.status" => self.portfolio_status(actor, &request.params),
            "portfolio.plan" => self.portfolio_plan(actor, &request.params),
            "portfolio.set" => self.portfolio_set(actor, &request.params),
            "portfolio.report" => self.portfolio_report(actor, &request.params),
            "portfolio.run" => self.portfolio_run(actor),
            "project.get" => self.project_get(actor, &request.params),
            "evidence.get" => self.evidence_get(actor, &request.params),
            "evidence.export" => self.evidence_export(actor, &request.params),
            "audit.events" => self.audit_events(actor, &request.params),
            "project.close" => self.project_close(actor, &request.params),
            "extract.start" => self.extract_start(actor, &request.params, &mut gate0_failure),
            "run.create" => self.run_create(actor, &request.params),
            "run.list" => self.run_list(actor, &request.params),
            "contract.snapshot" => self.contract_snapshot(actor, &request.params),
            "goto" => self.goto(actor, &request.params),
            "grid.page" => self.grid_page(actor, &request.params),
            "decisions.list" => self.decisions_list(actor, &request.params),
            "plan.preview_column" => self.plan_preview_column(actor, &request.params),
            "plan.edit_steps" => self.plan_edit_steps(actor, &request.params),
            "gate.plan" => self.gate_plan(actor, &request.params),
            "gate.signoff1" => self.gate_signoff1(actor, &request.params),
            "gate.transform" => self.gate_transform(actor, &request.params),
            "gate.check" => self.gate_check(actor, &request.params),
            "gate.rehearse" => self.gate_rehearse(actor, &request.params),
            "gate.signoff2" => self.gate_signoff2(actor, &request.params),
            "gate.cutover" => self.gate_cutover(actor, &request.params),
            "gate.load" => self.gate_load(actor, &request.params),
            "gate.verify" => self.gate_verify(actor, &request.params),
            "gate.report" => self.gate_report(actor, &request.params),
            "gate.close" => self.gate_close(actor, &request.params),
            "run.state" => self.run_state(actor, &request.params),
            "run.supersede" => self.run_supersede(actor, &request.params),
            "site.register" => self.site_register(actor, &request.params),
            "evidence.ack" => self.evidence_ack(actor, &request.params),
            "evidence.required" => self.evidence_required(actor, &request.params),
            "design_change.approve" => self.design_change_approve(actor, &request.params),
            "design_change.apply" => self.design_change_apply(actor, &request.params),
            "migration.set" => self.migration_set(actor, &request.params),
            "target.snapshot" => self.target_snapshot(actor, &request.params),
            "plan.declare" => self.plan_declare(actor, &request.params),
            "policy.decide" => self.policy_decide(actor, &request.params),
            "amendment.apply" => self.amendment_apply(actor, &request.params),
            "row.decide" => self.row_decide(actor, &request.params),
            "column.decide" => self.column_decide(actor, &request.params),
            "sponsor.signoff" => self.sponsor_signoff(actor, &request.params),
            "signoff.attach" => self.signoff_attach(actor, &request.params),
            "key.rotate" => self.key_rotate(actor, &request.params),
            "backup.create" => self.backup_create(actor, &request.params),
            "backup.restore" => self.backup_restore(actor, &request.params),
            "purge.execute" | "purge" => self.purge_execute(actor, &request.params),
            "log.rotate" => self.log_rotate(actor),
            other => {
                return Response::err(
                    request.id.clone(),
                    RpcError::protocol(
                        CODE_METHOD_NOT_FOUND,
                        "METHOD_NOT_FOUND",
                        ExitCode::ConfigOrArgument,
                    ),
                )
                .with_method(other)
            }
        };
        match result {
            Ok(value) => {
                self.log.append(
                    &LogRecord::new(Level::Info, RecordKind::MethodServed)
                        .method(&request.method)
                        .actor(&actor.sid),
                );
                Response::ok(request.id.clone(), value)
            }
            Err(err) => {
                let mut rpc = RpcError::from_crucible(&err);
                if let Some(failure) = gate0_failure {
                    rpc.data.detail = Some(failure.detail);
                    rpc.data.failed = failure.failed;
                }
                let detail = rpc.data.detail.clone();
                let log_record = LogRecord::new(Level::Warn, RecordKind::MethodRefused)
                    .method(&request.method)
                    .actor(&actor.sid)
                    .error(err.code)
                    .reason(err.reason_code.unwrap_or(ReasonCode::CapabilityDenied));
                let log_record = match detail.as_deref() {
                    Some(address) => log_record.address(address),
                    None => log_record,
                };
                self.log.append(&log_record);
                Response::err(request.id.clone(), rpc)
            }
        }
    }

    /// The re-authentication of an act: the verified session it names, or
    /// the declared test bypass of the installation (never in a product
    /// configuration; the events of the act say so).
    fn act_reauth(&self, actor: &Actor, request: &Request) -> Result<Value> {
        let names_session = request.params.get("reauth").is_some();
        if !names_session && self.config.runtime.security.reauth_bypass_for_tests {
            return Ok(json!({ "method": "bypassed-for-tests" }));
        }
        let mut sessions = self
            .reauth
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let verified = sessions.consume(&actor.sid, &request.method, &request.params)?;
        Ok(verified.to_json())
    }

    /// `auth.begin`: opens a re-authentication session for one act.
    fn auth_begin(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let method = string_param(params, "method")?;
        let act_params = params.get("params").cloned().unwrap_or_else(|| json!({}));
        let mut sessions = self
            .reauth
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let auth_id = sessions.begin(&actor.sid, &method, &act_params)?;
        Ok(json!({
            "auth_id": auth_id,
            "package": crate::reauth::PACKAGE,
            "expires_in_s": crate::reauth::SESSION_TTL.as_secs(),
        }))
    }

    /// `auth.step`: one SSPI token of the exchange of a session.
    fn auth_step(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let auth_id = string_param(params, "auth_id")?;
        let token = crucible_core::b64::base64url_nopad_decode(&string_param(params, "token")?)
            .map_err(|_| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("auth.step: the token is not base64url")
            })?;
        let mut sessions = self
            .reauth
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let answer = sessions.step(&actor.sid, &auth_id, &token)?;
        Ok(json!({
            "token": crucible_core::b64::base64url_nopad(&answer.token),
            "done": answer.done,
        }))
    }

    /// The personal signature of a sign-off act: required when the caller has
    /// an enrolled key, or for everyone when the installation says so. `None`
    /// when the caller has no key and none is required.
    fn act_personal(&self, actor: &Actor, request: &Request) -> Result<Option<Value>> {
        let signers = crate::personal::read_signers(&self.data_root)?;
        let Some(signer) = signers.of(&actor.sid) else {
            if self.config.runtime.security.require_personal_signature {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::CapabilityDenied)
                    .with_address(format!(
                        "personal signature: {} needs a personal signature and this account \
                         has no enrolled key (a Supervisor enrols it with signer.enroll)",
                        request.method
                    )));
            }
            if request.params.get("personal_signature").is_some() {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::CapabilityDenied)
                    .with_address("personal signature: this account has no enrolled key"));
            }
            return Ok(None);
        };
        let mut challenges = self
            .personal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        challenges
            .consume(&actor.sid, &request.method, &request.params, signer)
            .map(Some)
    }

    /// `signer.status`: whether the caller has an enrolled key, and whether
    /// the installation requires one for every sign-off.
    fn signer_status(&self, actor: &Actor) -> Result<Value> {
        let signers = crate::personal::read_signers(&self.data_root)?;
        let entry = signers.of(&actor.sid);
        Ok(json!({
            "sid": actor.sid,
            "enrolled": entry.is_some(),
            "key_id": entry.map(|entry| entry.key_id.clone()),
            "algorithm": crate::personal::ALGORITHM,
            "required_for_everyone": self.config.runtime.security.require_personal_signature,
            "methods": ["gate.signoff1", "gate.signoff2", "gate.cutover", "gate.close", "project.close"],
        }))
    }

    /// `signer.challenge`: the text the caller's key signs for one sign-off
    /// act with these parameters.
    fn signer_challenge(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let method = string_param(params, "method")?;
        if !crate::personal::required(&method) {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("signer.challenge: the method is not a sign-off act"));
        }
        let act_params = params.get("params").cloned().unwrap_or_else(|| json!({}));
        let nonce = crate::platform::random_bytes(32)?;
        let mut challenges = self
            .personal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (challenge_id, text) = challenges.issue(&actor.sid, &method, &act_params, &nonce)?;
        Ok(json!({
            "challenge_id": challenge_id,
            "text": text,
            "algorithm": crate::personal::ALGORITHM,
            "expires_in_s": crate::personal::CHALLENGE_TTL.as_secs(),
        }))
    }

    /// `signer.enroll`: a Supervisor enrols a person's public key in
    /// `signers.toml`; `SIGNER_ENROLLED` is recorded in the chain of every
    /// open project of the data root.
    fn signer_enroll(&self, actor: &Actor, params: &Value) -> Result<Value> {
        if !self.roles.roles_of(&actor.sid).contains(&Role::Supervisor) {
            return Err(CrucibleError::new(ErrorCode::CapabilityDenied)
                .with_reason(ReasonCode::CapabilityDenied)
                .with_address("signer.enroll: a Supervisor enrols a signing key"));
        }
        let sid = string_param(params, "sid")?;
        let name = string_param(params, "name")?;
        let public =
            crucible_core::b64::base64url_nopad_decode(&string_param(params, "public_key")?)
                .map_err(|_| {
                    CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address("signer.enroll: the public key is not base64url")
                })?;
        // A point that CNG cannot import is refused before it is written.
        crate::personal::check_public_key(&public)?;
        let entry = crate::personal::SignerEntry {
            sid: sid.clone(),
            name: name.clone(),
            public_key: crucible_core::b64::base64url_nopad(&public),
            key_id: crate::personal::key_id(&public),
            algorithm: crate::personal::ALGORITHM.to_string(),
            enrolled_by: actor.sid.clone(),
            enrolled_at: crucible_core::timefmt::now_unix_ms(),
        };
        let mut signers = crate::personal::read_signers(&self.data_root)?;
        let replaced = signers.enrol(entry.clone());
        crate::personal::write_signers(&self.data_root, &signers)?;
        let mut recorded = Vec::new();
        let ids: Vec<String> = std::fs::read_dir(self.data_root.join("projects"))
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
                    .filter(|id| validate_project_id(id).is_ok())
                    .collect()
            })
            .unwrap_or_default();
        for project_id in ids {
            let Some(file) = project::read(&self.data_root, &project_id)? else {
                continue;
            };
            if file.state != ProjectState::Open {
                continue;
            }
            let event = self.append_project_event(
                &project_id,
                EventDraft::new(
                    EventKind::SignerEnrolled,
                    json!({ "project": project_id, "signer": sid }),
                    json!({
                        "sid": sid,
                        "name": name,
                        "key_id": entry.key_id,
                        "public_key": entry.public_key,
                        "algorithm": entry.algorithm,
                        "replaces": replaced.as_ref().map(|old| old.key_id.clone()),
                    }),
                    entry.enrolled_at,
                )
                .actor(actor.into()),
            )?;
            recorded.push(json!({ "project_id": project_id, "event_id": event.event_id }));
        }
        Ok(json!({
            "sid": sid,
            "key_id": entry.key_id,
            "replaces": replaced.map(|old| old.key_id),
            "recorded": recorded,
        }))
    }

    /// The machine of a run, read from `runs\<run_id>\machine.json`.
    fn machine_of(&self, project_id: &str, run_id: &str) -> Result<crate::machine::RunMachine> {
        let path = crate::run::run_dir(&self.data_root, project_id, run_id).join("machine.json");
        let text = std::fs::read_to_string(&path).map_err(|_| {
            CrucibleError::new(ErrorCode::NotFound)
                .with_address(format!("run: {run_id} has no state machine yet"))
        })?;
        serde_json::from_str(&text).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "run: the state machine of {run_id} is not readable"
            ))
        })
    }

    /// The run a decision belongs to, and the directory of its decisions.
    fn decision_run(&self, params: &Value) -> Result<(String, String, std::path::PathBuf)> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        crucible_core::ids::validate_run_id(&run_id)?;
        if project::read(&self.data_root, &project_id)?.is_none() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("decision: the project does not exist"));
        }
        let run_dir = crate::run::run_dir(&self.data_root, &project_id, &run_id);
        if !run_dir.join("machine.json").exists() {
            return Err(CrucibleError::new(ErrorCode::NotFound)
                .with_address(format!("decision: the run {run_id} does not exist")));
        }
        // Sign-off 2 signs the decisions with the set to load: one that came
        // later would change what was signed (docs/04 §4.5.1, docs/11 §8).
        let machine = self.machine_of(&project_id, &run_id)?;
        if machine.stage >= crate::machine::Stage::SignedOff2 {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "decision: the run {run_id} is {} and its decisions are signed; a new \
                     decision needs a new run",
                    machine.stage.as_str()
                )));
        }
        Ok((project_id, run_id, run_dir))
    }

    /// Records a decision of a run and answers the digest of the file.
    ///
    /// A decision is a person's act: the caller holds the capability of its
    /// kind **before** anything is written, and the act is an event of the
    /// project's chain. The event names the decision by its address and
    /// carries the digest of the decisions file after it; it never carries
    /// what the person typed (docs/11 §3, U10).
    fn decision_record(
        &self,
        actor: &Actor,
        params: &Value,
        capability: Capability,
        kind: EventKind,
        what: &str,
        change: impl FnOnce(&mut crucible_pipeline::decisions::Decisions),
    ) -> Result<Value> {
        self.roles.check(&actor.sid, capability)?;
        let (project_id, run_id, run_dir) = self.decision_run(params)?;
        let digest = crate::decisions::record(&run_dir, change)?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                kind,
                json!({ "run": run_id }),
                json!({
                    "decision": what,
                    "decisions_hash": digest,
                    "capability": capability.as_str(),
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "run_id": run_id,
            "decision": what,
            "actor": actor.sid,
            "decisions_hash": digest,
            "event_id": event.event_id,
        }))
    }

    /// `plan.declare`: the declarations of the plan that are not rows of A
    /// (docs/04 §2.17.3): the events that did not occur, the load
    /// dependencies and the status map of the legacy queries.
    fn plan_declare(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let did_not_occur: Vec<crucible_pipeline::decisions::DidNotOccur> =
            crate::decisions::param_or_default(params, "did_not_occur")?;
        let dependencies: Vec<crucible_pipeline::decisions::LoadDependency> =
            crate::decisions::param_or_default(params, "load_dependencies")?;
        let status_map: Option<Value> = params.get("query_status_map").cloned();
        // The rule that declares the events that did not occur (docs/04
        // §2.17.3): every scheduled event of the design with no instance.
        let did_not_occur_rule: Option<crucible_pipeline::decisions::DidNotOccurRule> =
            crate::decisions::param_or_default(params, "did_not_occur_rule")?;
        // The load plan of the run (docs/10 §0.3.5): the loads of a set that
        // loads in several packages and the corrective load of a child run.
        let load_plan: Option<crucible_pipeline::decisions::LoadPlan> =
            crate::decisions::param_or_default(params, "load_plan")?;
        self.decision_record(
            actor,
            params,
            Capability::Decide,
            EventKind::PolicyDecided,
            "plan_declare",
            |decisions| {
                decisions.did_not_occur.extend(did_not_occur);
                decisions.load_dependencies.extend(dependencies);
                if status_map.is_some() {
                    decisions.query_status_map = status_map;
                }
                if did_not_occur_rule.is_some() {
                    decisions.did_not_occur_rule = did_not_occur_rule;
                }
                if load_plan.is_some() {
                    decisions.load_plan = load_plan;
                }
            },
        )
    }

    /// `policy.decide`: a policy in force (docs/07 §9).
    fn policy_decide(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let policy: crucible_pipeline::decisions::Policy =
            crate::decisions::param(params, "policy")?;
        let id = policy.id.clone();
        self.decision_record(
            actor,
            params,
            Capability::Decide,
            EventKind::PolicyDecided,
            &format!("policy:{id}"),
            |decisions| {
                decisions.policies.retain(|existing| existing.id != id);
                decisions.policies.push(policy);
            },
        )
    }

    /// `amendment.apply`: an amendment of a pattern (docs/07 §9).
    fn amendment_apply(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let amendment: crucible_pipeline::decisions::Amendment =
            crate::decisions::param(params, "amendment")?;
        let id = amendment.id.clone();
        self.decision_record(
            actor,
            params,
            Capability::Decide,
            EventKind::PolicyDecided,
            &format!("amendment:{id}"),
            |decisions| {
                decisions.amendments.retain(|existing| existing.id != id);
                decisions.amendments.push(amendment);
            },
        )
    }

    /// `row.decide`: one row decision (`review-rows`, docs/11 §3.1).
    fn row_decide(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let decision: crucible_pipeline::decisions::RowDecision =
            crate::decisions::param(params, "decision")?;
        if decision.action == crucible_pipeline::decisions::RowAction::LoadSupplemental
            && decision.supplemental_reason().is_none()
        {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "row.decide: LOAD_SUPPLEMENTAL on {}:{} needs a reason_code and a reference",
                    decision.dataset, decision.xpt_row
                )));
        }
        let address = format!("{}:{}", decision.dataset, decision.xpt_row);
        self.decision_record(
            actor,
            params,
            Capability::Intervene,
            EventKind::ManualIntervention,
            &format!("row:{address}"),
            |decisions| {
                decisions.row_decisions.retain(|existing| {
                    !(existing.dataset == decision.dataset
                        && existing.xpt_row == decision.xpt_row
                        && existing.form == decision.form)
                });
                decisions.row_decisions.push(decision);
            },
        )
    }

    /// `column.decide`: one column that is not carried (docs/11 §3.2).
    fn column_decide(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let decision: crucible_pipeline::decisions::ColumnDecision =
            crate::decisions::param(params, "decision")?;
        let address = format!(
            "{}.{}",
            decision.dataset,
            decision.column.clone().unwrap_or_default()
        );
        self.decision_record(
            actor,
            params,
            Capability::Decide,
            EventKind::PolicyDecided,
            &format!("column:{address}"),
            |decisions| {
                decisions.column_decisions.retain(|existing| {
                    !(existing.dataset == decision.dataset && existing.column == decision.column)
                });
                decisions.column_decisions.push(decision);
            },
        )
    }

    /// `sponsor.signoff`: the external decision of the sponsor's data owner
    /// (`intervene ATTACH_SIGNOFF`, docs/11 §3.3).
    fn sponsor_signoff(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let decision: crucible_pipeline::decisions::SponsorDecision =
            crate::decisions::param(params, "decision")?;
        let id = decision.id.clone();
        self.decision_record(
            actor,
            params,
            Capability::AttachSignoff,
            EventKind::PolicyDecided,
            &format!("sponsor:{id}"),
            |decisions| {
                decisions
                    .sponsor_decisions
                    .retain(|existing| existing.id != id);
                decisions.sponsor_decisions.push(decision);
            },
        )
    }

    /// Writes the machine of a run.
    fn machine_save(
        &self,
        project_id: &str,
        run_id: &str,
        machine: &crate::machine::RunMachine,
    ) -> Result<()> {
        let path = crate::run::run_dir(&self.data_root, project_id, run_id).join("machine.json");
        let value = crucible_core::jcs::to_value(machine).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("run: the state machine does not serialise")
        })?;
        let bytes = crucible_core::jcs::jcs(&value).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("run: the state machine is not JCS")
        })?;
        crate::gates::write_durable(&path, &bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::Io)
                .with_address("run: the state machine cannot be written")
        })
    }

    /// The study and the machine of a run, for a gate method.
    fn gate_context(
        &self,
        params: &Value,
    ) -> Result<(
        String,
        String,
        crate::gates::Study,
        crate::machine::RunMachine,
    )> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        crucible_core::ids::validate_run_id(&run_id)?;
        let file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("gate: the project does not exist")
        })?;
        let machine = self.machine_of(&project_id, &run_id)?;
        let extract_hash =
            crucible_core::hash::Hash::from_b3(&machine.extract_hash).map_err(|_| {
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("run: the extract of the machine is not a digest")
            })?;
        let extract_dir = goto::extract_dir(&self.data_root, &project_id, &extract_hash);
        let study = crate::gates::Study::open(
            Path::new(&file.config_path),
            &crate::run::run_dir(&self.data_root, &project_id, &run_id),
            &extract_dir,
        )?;
        Ok((project_id, run_id, study, machine))
    }

    /// The answer of a gate method: the stage and what the gate wrote.
    fn gate_answer(machine: &crate::machine::RunMachine) -> Value {
        json!({
            "run_id": machine.run_id,
            "stage": machine.stage.as_str(),
            "artifacts": machine.artifacts.get(machine.stage.as_str()),
        })
    }

    /// The study of a run, without the machine.
    fn study_of(&self, params: &Value) -> Result<(String, String, crate::gates::Study)> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        crucible_core::ids::validate_run_id(&run_id)?;
        let file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("gate: the project does not exist")
        })?;
        let machine = self.machine_of(&project_id, &run_id)?;
        let extract_hash =
            crucible_core::hash::Hash::from_b3(&machine.extract_hash).map_err(|_| {
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("run: the extract of the machine is not a digest")
            })?;
        let study = crate::gates::Study::open(
            Path::new(&file.config_path),
            &crate::run::run_dir(&self.data_root, &project_id, &run_id),
            &goto::extract_dir(&self.data_root, &project_id, &extract_hash),
        )?;
        Ok((project_id, run_id, study))
    }

    fn site_register(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ConfigChange)?;
        let (_, _, study) = self.study_of(params)?;
        crate::gates::register_sites(&study)
    }

    /// `evidence.required`: the evidence items the next sign-off requires
    /// acknowledged (docs/04 §2.16, docs/20 §7.2).
    fn evidence_required(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveGate2)?;
        let (_, _, study) = self.study_of(params)?;
        let items = crate::gates::signoff1_evidence(&study)?;
        Ok(json!({ "signoff": 1, "items": items }))
    }

    /// `evidence.ack`: records `EVIDENCE_ACKNOWLEDGED` for one required item of
    /// sign-off 1. The hash is the one the plan holds for that mapping, never a
    /// value the caller declares: a different declared hash is refused.
    fn evidence_ack(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveGate2)?;
        let (project_id, run_id, study) = self.study_of(params)?;
        let item = string_param(params, "item")?;
        let machine = self.machine_of(&project_id, &run_id)?;
        if machine.stage != crate::machine::Stage::Planned {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "evidence.ack: the run {run_id} is {} and sign-off 1 is signed over the plan \
                     of stage PLANNED",
                    machine.stage.as_str()
                )));
        }
        let plan_hash = machine
            .artifacts_of(crate::machine::Stage::Planned)
            .and_then(|artifacts| artifacts.digest_of("plan_hash"))
            .unwrap_or_default()
            .to_string();
        let required = crate::gates::signoff1_evidence(&study)?;
        let entry = required
            .iter()
            .find(|entry| entry.item == item)
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                    "evidence.ack: {item} is not a required evidence item of this plan"
                ))
            })?;
        if let Some(declared) = params.get("evidence_hash").and_then(Value::as_str) {
            if declared != entry.evidence_hash {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::HashMismatch)
                    .with_address(format!(
                        "evidence.ack: the declared hash {declared} is not the hash of the \
                         evidence of {item} ({})",
                        entry.evidence_hash
                    )));
            }
        }
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::EvidenceAcknowledged,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "run_id": run_id,
                    "signoff": 1,
                    "item": entry.item,
                    "kind": entry.kind,
                    "evidence_hash": entry.evidence_hash,
                    "plan_hash": plan_hash,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "run_id": run_id,
            "item": entry.item,
            "evidence_hash": entry.evidence_hash,
            "event_id": event.event_id,
        }))
    }

    /// `design_change.approve`: a Supervisor approves the document of a design
    /// change. The event records the BLAKE3 of the change file; `apply`
    /// refuses a file whose hash no such event names (docs/20 §1.1, W0).
    fn design_change_approve(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles
            .check(&actor.sid, Capability::ApproveDesignChange)?;
        let (project_id, run_id, study) = self.study_of(params)?;
        let change_id = string_param(params, "change_id")?;
        let document_hash = crate::gates::design_change_hash(&study, &change_id)?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::DesignChangeApproved,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "change_id": change_id,
                    "document_hash": document_hash,
                    "decision": "APPROVED",
                    "role": "Supervisor",
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "run_id": run_id,
            "change_id": change_id,
            "document_hash": document_hash,
            "event_id": event.event_id,
        }))
    }

    fn design_change_apply(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles
            .check(&actor.sid, Capability::ApproveDesignChange)?;
        let (project_id, run_id, study) = self.study_of(params)?;
        let change_id = string_param(params, "change_id")?;
        // The plan is signed over the design: a change comes before sign-off 1
        // and GATE 2 runs again after it (docs/04 §2.17.5).
        let machine = self.machine_of(&project_id, &run_id)?;
        if machine.stage > crate::machine::Stage::Planned {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "design change {change_id}: the plan of the run {run_id} is signed; a change \
                     of the design needs a new run"
                )));
        }
        // The approval is an event over the hash of the document, never the
        // review fields the file declares (docs/20 §1.1, W0).
        let document_hash = crate::gates::design_change_hash(&study, &change_id)?;
        let events = crate::run::events(&self.data_root, &project_id)?;
        let approved = events.iter().rev().find(|event| {
            event.kind == EventKind::DesignChangeApproved
                && event
                    .data
                    .get("change_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id == change_id)
        });
        let Some(event) = approved else {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "design change {change_id}: no DESIGN_CHANGE_APPROVED event; a Supervisor                      approves it with design_change.approve before it is applied"
                )));
        };
        let approved_hash = event
            .data
            .get("document_hash")
            .and_then(Value::as_str)
            .unwrap_or_default();
        crate::gates::verify_design_change_hash(&change_id, &document_hash, approved_hash)?;
        let applied = crate::gates::apply_design_change(&study, &change_id, &document_hash)?;
        self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::DesignChangeApplied,
                json!({ "run": run_id, "change": change_id }),
                applied.clone(),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(applied)
    }

    fn migration_set(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let (_, _, study) = self.study_of(params)?;
        let migration_id = string_param(params, "migration_id")?;
        crate::gates::set_migration(&study, &migration_id)
    }

    fn target_snapshot(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let (_, run_id, study) = self.study_of(params)?;
        let work =
            crate::run::run_dir(&self.data_root, &project_of(params)?, &run_id).join("target");
        std::fs::create_dir_all(&work).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("target: the working directory")
        })?;
        crate::gates::snapshot(&study, &work)
    }

    /// Signs a document of a run or of a project in place, with the key of the
    /// installation, and answers the digest of what is on disk.
    fn seal_document(&self, path: &Path) -> Result<String> {
        let bytes = std::fs::read(path)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("seal: the document"))?;
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address("seal: not a document")
        })?;
        if let Some(document) = value.as_object_mut() {
            document.remove("signature");
        }
        let sealed = manifest::seal(value, &self.signing_key)?.to_bytes()?;
        crate::gates::write_durable(path, &sealed)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("seal: the document"))?;
        Ok(crucible_core::hash::Hash::of(&sealed).to_b3())
    }

    /// Signs the document an act wrote, and records the digest of the signed
    /// bytes among the artifacts of its stage.
    fn seal_stage_document(
        &self,
        study: &crate::gates::Study,
        machine: &mut crate::machine::RunMachine,
        stage: crate::machine::Stage,
        name: &str,
    ) -> Result<String> {
        let digest = self.seal_document(&study.run_dir.join(name))?;
        if let Some(artifacts) = machine.artifacts.get_mut(stage.as_str()) {
            artifacts.file(name, digest.clone());
        }
        Ok(digest)
    }

    /// Ends an act of a run: signs its document, records in the project chain
    /// who did it and the digest of everything it wrote, and saves the machine.
    /// The chain is what makes the machine of the run tamper-evident.
    #[allow(clippy::too_many_arguments)]
    fn record_stage(
        &self,
        actor: &Actor,
        study: &crate::gates::Study,
        machine: &mut crate::machine::RunMachine,
        stage: crate::machine::Stage,
        kind: EventKind,
        gate: GateId,
        document: Option<&str>,
    ) -> Result<()> {
        if let Some(name) = document {
            self.seal_stage_document(study, machine, stage, name)?;
        }
        let artifacts = machine.artifacts.get(stage.as_str()).ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("run: the act left no artifacts")
        })?;
        let artifacts_hash = crucible_core::jcs::to_value(artifacts)
            .ok()
            .and_then(|value| crucible_core::jcs::jcs(&value).ok())
            .map(|bytes| crucible_core::hash::Hash::of(&bytes).to_b3())
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("run: the artifacts are not JCS")
            })?;
        let mut data = json!({
            "run_id": machine.run_id,
            "stage": stage.as_str(),
            "artifacts_hash": artifacts_hash,
        });
        if stage == crate::machine::Stage::SignedOff1 {
            data["signoff"] = json!(1);
            data["plan_hash"] = json!(artifacts.digest_of("plan_hash").unwrap_or_default());
        }
        let (project_id, run_id) = (machine.project_id.clone(), machine.run_id.clone());
        self.append_project_event(
            &project_id,
            EventDraft::new(
                kind,
                json!({ "project": project_id, "run": run_id }),
                data,
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(gate)
            .actor(actor.into()),
        )?;
        self.machine_save(&project_id, &run_id, machine)
    }

    fn gate_plan(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        crucible_core::ids::validate_run_id(&run_id)?;
        // GATE 0 at the level of the run (docs/04 GATE 0, D-59): a machine that
        // stopped being safe between the extract and the run plans nothing.
        let (config, estimate, missing) = self.config_and_source(&project_id)?;
        let checked = self.gate0(
            actor,
            &project_id,
            &config,
            estimate,
            missing,
            Some(&run_id),
        )?;
        // The contract of each identity (#6) is a requirement of the plan:
        // `contract.snapshot` must have recorded it for the run identity
        // (docs/04 GATE 0, Q-69, second audit item 14).
        let failed: Vec<&str> = checked
            .manifest
            .assertions
            .iter()
            .filter(|assertion| assertion.blocking && assertion.status == preflight::Status::Fail)
            .map(|assertion| assertion.name.as_str())
            .collect();
        if !failed.is_empty() {
            return Err(preflight::failure_error()
                .with_address(format!("gate0: {} of the run failed", failed.join(", "))));
        }
        let (_, _, study, mut machine) = self.gate_context(params)?;
        crate::gates::gate2(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Planned,
            EventKind::PlanCompiled,
            GateId::Evaluation,
            None,
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_signoff1(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveGate2)?;
        let (project_id, run_id, study, mut machine) = self.gate_context(params)?;
        let plan_hash = string_param(params, "plan_hash")?;
        // Every required evidence item is acknowledged for this plan
        // (docs/04 §2.16, H-74): an item without EVIDENCE_ACKNOWLEDGED blocks
        // sign-off 1 (second audit item 6).
        let required = crate::gates::signoff1_evidence(&study)?;
        let events = crate::run::events(&self.data_root, &project_id)?;
        let acknowledged = |entry: &crate::gates::Signoff1Evidence| {
            events.iter().any(|event| {
                event.kind == EventKind::EvidenceAcknowledged
                    && event.data.get("run_id").and_then(Value::as_str) == Some(run_id.as_str())
                    && event.data.get("signoff").and_then(Value::as_u64) == Some(1)
                    && event.data.get("plan_hash").and_then(Value::as_str)
                        == Some(plan_hash.as_str())
                    && event.data.get("item").and_then(Value::as_str) == Some(entry.item.as_str())
                    && event.data.get("evidence_hash").and_then(Value::as_str)
                        == Some(entry.evidence_hash.as_str())
            })
        };
        let missing: Vec<&str> = required
            .iter()
            .filter(|entry| !acknowledged(entry))
            .map(|entry| entry.item.as_str())
            .collect();
        if !missing.is_empty() {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "signoff1: {} evidence item(s) are not acknowledged for this plan: {}; \
                     record each with evidence.ack",
                    missing.len(),
                    missing.join(", ")
                )));
        }
        crate::gates::signoff1(&study, &mut machine, &actor.sid, &plan_hash)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::SignedOff1,
            EventKind::ApprovalSigned,
            GateId::Evaluation,
            Some("signoff1.json"),
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_transform(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let (project_id, run_id, study, mut machine) = self.gate_context(params)?;
        // A decision recorded after GATE 3 takes effect when GATE 3 runs again:
        // the run goes back to sign-off 1 first, and it is saved there, so an
        // interruption never leaves a later stage over a B that changed.
        if machine.stage > crate::machine::Stage::SignedOff1 {
            machine.reopen_transformation(&actor.sid)?;
            self.machine_save(&project_id, &run_id, &machine)?;
        }
        crate::gates::gate3(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Transformed,
            EventKind::TrancheWritten,
            GateId::Transformation,
            None,
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_check(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let (_, _, study, mut machine) = self.gate_context(params)?;
        crate::gates::gate4(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Checked,
            EventKind::PackageWritten,
            GateId::Reconciliation,
            None,
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_rehearse(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let (_, _, study, mut machine) = self.gate_context(params)?;
        crate::gates::gate45(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Rehearsed,
            EventKind::ReadbackCompared,
            GateId::Rehearsal,
            None,
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_signoff2(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveGate4)?;
        let (project_id, run_id, study, mut machine) = self.gate_context(params)?;
        crate::gates::signoff2(&study, &mut machine, &actor.sid)?;
        let document = self.seal_stage_document(
            &study,
            &mut machine,
            crate::machine::Stage::SignedOff2,
            "signoff2.json",
        )?;
        // The approval is an event of the project chain: the cutover record
        // names it (docs/22 §9.4), so it is recorded here and not invented
        // later.
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::ApprovalSigned,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "run_id": run_id,
                    "signoff": 2,
                    "document": document,
                    "plan_hash": machine
                        .artifacts
                        .get("PLANNED")
                        .and_then(|artifacts| artifacts.digest_of("plan_hash"))
                        .unwrap_or_default(),
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::Reconciliation)
            .actor(actor.into()),
        )?;
        if let Some(artifacts) = machine.artifacts.get_mut("SIGNED_OFF_2") {
            artifacts.digest("approve_gate4_event", event.event_id.clone());
        }
        self.machine_save(&project_id, &run_id, &machine)?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_cutover(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveCutover)?;
        let (project_id, run_id, study, mut machine) = self.gate_context(params)?;
        let approval_gate4 = machine
            .artifacts
            .get("SIGNED_OFF_2")
            .and_then(|artifacts| artifacts.digest_of("approve_gate4_event"))
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address(
                        "cutover: the run has no APPROVAL_SIGNED event for sign-off 2; sign off 2 first (docs/22 §9.4)",
                    )
            })?
            .to_string();
        // The source fingerprint is checked against the extract here: every
        // file of the source is read again, and the event is what the record
        // names (docs/22 §9.2 steps 2-3, §4.6).
        machine.require(crate::machine::Stage::SignedOff2, "CUTOVER")?;
        let compared = crate::gates::check_source_fingerprint(&study)?;
        let fingerprint = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::SourceFingerprintChecked,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "run_id": run_id,
                    "extract_hash": machine.extract_hash,
                    "files_compared": compared,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::Load)
            .actor(actor.into()),
        )?;
        let mut declarations = crate::gates::CutoverDeclarations {
            approval_gate4,
            source_fingerprint_event: fingerprint.event_id.clone(),
            freeze_declared_by: string_param(params, "freeze_declared_by")?,
            freeze_reference: string_param(params, "freeze_reference")?,
            window_from: string_param(params, "window_from")?,
            window_to: string_param(params, "window_to")?,
            measured_records_per_hour: params
                .get("measured_records_per_hour")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            measured_api_hours: optional_string(params, "measured_api_hours")
                .unwrap_or_else(|| "0".to_string()),
            general_release_conflict: params
                .get("general_release_conflict")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            access_control: optional_string(params, "access_control"),
            rollback_criteria: optional_string(params, "rollback_criteria"),
            checklist: Vec::new(),
            communications_log: params
                .get("communications_log")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|entry| crucible_core::hash::Hash::of(entry.as_bytes()).to_b3())
                        .collect()
                })
                .unwrap_or_default(),
            portfolio_wave: optional_string(params, "portfolio_wave"),
            go: params.get("go").and_then(Value::as_bool).unwrap_or(false),
        };
        // The items the engine checks itself cannot be ticked by hand
        // (docs/22 §9.3): sign-off 2 done, the rehearsal read back 100 %, and
        // no row left needing a decision.
        declarations
            .checklist
            .push(crucible_core::cutover::ChecklistItem {
                item: "sign-off 2 of the run signed".to_string(),
                status: "OK".to_string(),
            });
        let rehearsal_clean = machine
            .artifacts
            .get("REHEARSED")
            .and_then(|artifacts| artifacts.count_of("readback_mismatch"))
            .unwrap_or(1)
            == 0;
        declarations
            .checklist
            .push(crucible_core::cutover::ChecklistItem {
                item: "the rehearsal reads back 100 % of the values".to_string(),
                status: if rehearsal_clean {
                    "OK".to_string()
                } else {
                    "NOT_OK".to_string()
                },
            });
        let no_pending = machine
            .artifacts
            .get("SIGNED_OFF_2")
            .and_then(|artifacts| artifacts.count_of("pending_decision"))
            == Some(0);
        declarations
            .checklist
            .push(crucible_core::cutover::ChecklistItem {
                item: "0 rows pending a decision".to_string(),
                status: if no_pending {
                    "OK".to_string()
                } else {
                    "NOT_OK".to_string()
                },
            });
        let decided = crate::gates::cutover(&study, &mut machine, &actor.sid, &declarations);
        if let Err(refused) = decided {
            // A NO-GO is a decision too: its record is signed and it is in the
            // chain, and the run stays where it was (docs/22 §9.4). Any other
            // refusal wrote no record.
            if !declarations.go && study.run_dir.join("cutover.json").exists() {
                let document = self.seal_document(&study.run_dir.join("cutover.json"))?;
                self.append_project_event(
                    &project_id,
                    EventDraft::new(
                        EventKind::GoNoGoRecorded,
                        json!({ "project": project_id, "run": run_id }),
                        json!({ "run_id": run_id, "decision": "NO_GO", "document": document }),
                        crucible_core::timefmt::now_unix_ms(),
                    )
                    .gate(GateId::Load)
                    .actor(actor.into()),
                )?;
            }
            return Err(refused);
        }
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Cutover,
            EventKind::GoNoGoRecorded,
            GateId::Load,
            Some("cutover.json"),
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_load(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Load)?;
        let (_, _, study, mut machine) = self.gate_context(params)?;
        crate::gates::gate5(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Loaded,
            EventKind::DestRequest,
            GateId::Load,
            None,
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_verify(&self, actor: &Actor, params: &Value) -> Result<Value> {
        // GATE 5.5 loads the package and reads it back, so it writes to the
        // destination: verifying is not enough to be allowed to load
        // (docs/04 GATE 5, docs/14 §1).
        self.roles.check(&actor.sid, Capability::AuditVerify)?;
        self.roles.check(&actor.sid, Capability::Load)?;
        let (_, _, study, mut machine) = self.gate_context(params)?;
        crate::gates::gate55(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Verified,
            EventKind::ReadbackCompared,
            GateId::PostLoadReconciliation,
            None,
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_report(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Report)?;
        let (_, _, study, mut machine) = self.gate_context(params)?;
        crate::gates::report(&study, &mut machine, &actor.sid)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Reported,
            EventKind::ReportSigned,
            GateId::PostLoadReconciliation,
            Some("report.json"),
        )?;
        Ok(Self::gate_answer(&machine))
    }

    fn gate_close(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveClose)?;
        let (project_id, run_id, _study, mut machine) = self.gate_context(params)?;
        // The **run** closes here; the project's act is a separate call
        // (`project.close`, docs/22 §6.1: the act closes the project, not a
        // run) and it names every run with its state. The machine answers first:
        // a run that cannot close leaves no RUN_CLOSED behind.
        crate::gates::close(&mut machine, &actor.sid)?;
        self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::RunClosed,
                json!({ "project": project_id, "run": run_id }),
                json!({ "run_id": run_id }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::PostLoadReconciliation)
            .actor(actor.into()),
        )?;
        self.machine_save(&project_id, &run_id, &machine)?;
        self.export_evidence(actor, &project_id, &run_id)?;
        Ok(Self::gate_answer(&machine))
    }

    /// `evidence.export`: writes the evidence package of a run again, for
    /// instance after a document of it was added (docs/22 §6.2 criterion 8).
    fn evidence_export(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Report)?;
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        crucible_core::ids::validate_run_id(&run_id)?;
        let (package_hash, documents) = self.export_evidence(actor, &project_id, &run_id)?;
        Ok(json!({
            "project_id": project_id,
            "run_id": run_id,
            "package_hash": package_hash,
            "documents": documents,
        }))
    }

    /// Writes the evidence package of a run and records it in the chain.
    fn export_evidence(
        &self,
        actor: &Actor,
        project_id: &str,
        run_id: &str,
    ) -> Result<(String, usize)> {
        let head = self
            .project_chain(project_id)?
            .head()
            .map(|head| head.head.to_b3())
            .unwrap_or_default();
        let (package_hash, documents) = crate::evidence::export_run(
            &self.data_root,
            project_id,
            run_id,
            &head,
            &self.signing_key,
        )?;
        self.append_project_event(
            project_id,
            EventDraft::new(
                EventKind::EvidenceExported,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "run_id": run_id,
                    "package_hash": package_hash,
                    "profile": "default",
                    "documents": documents,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok((package_hash, documents))
    }

    /// `project.close`: the close act of the project (docs/22 §6.1, H-109).
    ///
    /// It is **not** a gate: it names every run of the project with its state,
    /// the `final_row_status` per pair, the digests of both ledgers and their
    /// root, the loss and exclusion register, the legacy audit archive, the
    /// design changes, the two lineage roots and the external sign-offs. The
    /// act is refused while a required external sign-off is missing, and it is
    /// validated against `schemas/close_act.v1.json` before the first
    /// signature.
    ///
    /// **Two signatures** (docs/22 §6.1): the first call builds the act, writes
    /// it and signs it (`CLOSE_ACT_SIGNED`); the second reviews **the same act
    /// — the same hash** — and signs it, and only then is `PROJECT_CLOSED`
    /// emitted and the project moved to `CLOSED`. One signature is a
    /// Supervisor's and the other a Release's; when the same identity holds
    /// both roles, `SAME_ACTOR_BOTH_APPROVALS` is recorded. Between the two
    /// signatures the act on disk is verified against the hash that was signed:
    /// an act that changed is refused, never re-signed.
    fn project_close(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ApproveClose)?;
        let project_id = project_of(params)?;
        // The signed act is immutable (docs/22 §6.1, H-176): a `CLOSED`
        // project takes no second act. A later problem is handled by reopening
        // the project and signing a **new** act that supersedes the first.
        if let Some(file) = project::read(&self.data_root, &project_id)? {
            if file.state == ProjectState::Closed {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address(
                        "project.close: the project is CLOSED and its act is immutable; reopen it first (docs/22 §6.1, H-176)",
                    ));
            }
        }
        let directory = self.data_root.join("projects").join(&project_id);
        let events = crate::run::events(&self.data_root, &project_id)?;
        // The act that is waiting for its second signature: the last one signed
        // whose `PROJECT_CLOSED` has not been emitted.
        let last_signed = events
            .iter()
            .rev()
            .find(|event| event.kind == EventKind::CloseActSigned);
        let last_closed = events
            .iter()
            .rev()
            .find(|event| event.kind == EventKind::ProjectClosed)
            .and_then(|event| event.data.get("act_hash").and_then(Value::as_str))
            .map(str::to_string);
        let pending = last_signed.and_then(|event| {
            let hash = event.data.get("act_hash").and_then(Value::as_str)?;
            (last_closed.as_deref() != Some(hash)).then(|| {
                (
                    hash.to_string(),
                    event.actor.as_ref().map(|actor| actor.sid.clone()),
                )
            })
        });
        if let Some((signed_hash, first_actor)) = pending {
            return self.sign_the_act_again(
                actor,
                &project_id,
                &directory,
                &signed_hash,
                first_actor.as_deref(),
            );
        }
        let runs = crate::run::runs(&self.data_root, &project_id)?;
        if runs.is_empty() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("project.close: the project has no run to close"));
        }
        // Criterion 1 of docs/22 §6.2: no run is ACTIVE.
        if let Some(active) = runs.iter().find(|run| run.state == RunState::Active) {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "project.close: run {} is ACTIVE; every run is CLOSED, SUPERSEDED or ABANDONED (docs/22 §6.2 criterion 1)",
                    active.run_id
                )));
        }
        // The act is built from the project's final delivering run: the run
        // whose artifacts hold the A → B → V closure and the statuses of the
        // rows (docs/22 §6.3, H-181).
        let reference = runs
            .iter()
            .rev()
            .find(|run| run.state == RunState::Closed)
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address(
                        "project.close: at least one run is CLOSED (docs/22 §6.2 criterion 2)",
                    )
            })?
            .run_id
            .clone();
        let (_, _, study) = self.study_of(&json!({
            "project_id": project_id,
            "run_id": reference,
        }))?;
        let machine = self.machine_of(&project_id, &reference)?;
        let machines = runs
            .iter()
            .map(|run| self.machine_of(&project_id, &run.run_id))
            .collect::<Result<Vec<_>>>()?;
        // What only the person who signs can say (criteria 7 and 9).
        let declared = crate::close_check::Declared {
            retention: params
                .get("retain_extract")
                .and_then(Value::as_bool)
                .is_some()
                || params
                    .get("purge_after")
                    .and_then(Value::as_array)
                    .is_some(),
            test_records_reason: optional_string(params, "test_records_reason"),
        };
        declared.check(&machines)?;
        // A run closed before the package was written at `gate.close` gets it
        // now, and so does a superseded run (criterion 8).
        for run in &runs {
            let delivered = matches!(run.state, RunState::Closed | RunState::Superseded);
            let exported = events.iter().any(|event| {
                event.kind == EventKind::EvidenceExported
                    && event.data.get("run_id").and_then(Value::as_str) == Some(run.run_id.as_str())
            });
            if delivered && !exported {
                self.export_evidence(actor, &project_id, &run.run_id)?;
            }
        }
        let mut evidence = self.close_declarations(&project_id, &reference, &study, params)?;
        // A reopened project gets a **new** act that supersedes the previous
        // one, and the previous act stays on disk as a historical record
        // (docs/22 §6.1, H-176). The sequence is never invented: it is the
        // sequence of the act already written, plus one.
        let previous = std::fs::read(directory.join("close_act.json")).ok();
        if let Some(bytes) = &previous {
            let before: Value = serde_json::from_slice(bytes).map_err(|_| {
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("project.close: the act already on disk is not JSON")
            })?;
            let sequence = before.get("sequence").and_then(Value::as_u64).unwrap_or(0);
            evidence.sequence = u32::try_from(sequence)
                .ok()
                .and_then(|number| number.checked_add(1))
                .ok_or_else(|| {
                    CrucibleError::new(ErrorCode::InvariantBroken).with_address(
                        "project.close: the sequence of the previous act cannot be advanced",
                    )
                })?;
            evidence.supersedes = Some(crucible_core::hash::Hash::of(bytes).to_b3());
        } else if evidence.supersedes.is_some() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("project.close: there is no previous act to supersede"));
        }
        // The two documents the act binds are written **before** the act is
        // assembled (D-236): the loss and exclusion register (docs/23 §7) and
        // the certified legacy audit archive (docs/20 §11.2). A close without
        // either is refused, so they are not optional.
        let archive_directory = directory.join("archive");
        let identity = keys::load_or_create_archive_identity(&self.data_root)?;
        let close_evidence = crate::gates::close_evidence(&study, &machine, "prod")?;
        let rows = crate::gates::recorded_rows(&machine)?;
        let archives = crate::archive::write(
            &study,
            &project_id,
            &reference,
            &archive_directory,
            &identity,
            &self.signing_key,
            &close_evidence,
            &rows,
        )?;
        evidence.loss_register = Some(archives.loss_register);
        evidence.audit_archive = Some(archives.audit_archive);
        let act = crate::gates::close_act(&study, &machine, &evidence)?;
        // The explicit criteria of docs/22 §6.2, all of them, before the first
        // signature: the refusal names the one that is missing.
        audit::verify_archived_files(&archive_directory)?;
        let events = crate::run::events(&self.data_root, &project_id)?;
        let facts = crate::close_check::Facts {
            machines: &machines,
            events: &events,
            design_changes_open: study.unapplied_design_changes()?.len() as u64,
            joined_rows: close_evidence.joined_rows,
            archive_on_disk: true,
            required_roles: &evidence.required_roles,
        };
        crucible_core::close::check_criteria(&crate::close_check::gather(&act, &facts, &declared))
            .map_err(|error| error.with_reason(ReasonCode::PreconditionFailed))?;
        // The act lives with the project (docs/20 §8). The digest is taken over
        // the JCS bytes that are written, so that what is signed is what is on
        // disk. The previous act is kept beside it (H-176).
        std::fs::create_dir_all(&directory).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("project.close: the directory")
        })?;
        let sealed = manifest::seal(act.to_value()?, &self.signing_key)?;
        let bytes = sealed.to_bytes()?;
        let act_hash = crucible_core::hash::Hash::of(&bytes).to_b3();
        if let Some(before) = &previous {
            let kept = directory.join(format!("close_act.{}.json", act.sequence - 1));
            crate::gates::write_durable(&kept, before).map_err(|_| {
                CrucibleError::new(ErrorCode::Io)
                    .with_address("project.close: the previous act is kept")
            })?;
        }
        crate::gates::write_durable(&directory.join("close_act.json"), &bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("project.close: the act")
        })?;
        // The **first** signature: the act is built, written and signed. The
        // project stays `OPEN` until the second signature reviews the same act
        // (docs/22 §6.1).
        let role = self.closing_role(&actor.sid).ok_or_else(|| {
            CrucibleError::new(ErrorCode::CapabilityDenied)
                .with_reason(ReasonCode::CapabilityDenied)
                .with_address(
                    "project.close: the act is signed by a Supervisor and a Release (docs/22 §6.1)",
                )
        })?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::CloseActSigned,
                json!({ "project": project_id }),
                json!({
                    "sequence": act.sequence,
                    "act_hash": act_hash,
                    "role": role,
                    "signatures": 1,
                    "runs": act.runs.len(),
                    "external_signoffs": act.external_signoffs.len(),
                    "retain_extract": params.get("retain_extract").and_then(Value::as_bool),
                    "test_records_reason": declared.test_records_reason,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "state": "OPEN",
            "signatures": 1,
            "awaiting": "the second signature of the same act",
            "act": sealed.to_value()?,
            "act_hash": act_hash,
            "event_id": event.event_id,
        }))
    }

    /// The role a signature of the close act is made with: a Supervisor's or a
    /// Release's (docs/22 §6.1). An identity that holds both signs as a
    /// Supervisor, and the second signature is then a Release's.
    fn closing_role(&self, sid: &str) -> Option<&'static str> {
        let roles = self.roles.roles_of(sid);
        if roles.contains(&Role::Supervisor) {
            Some("Supervisor")
        } else if roles.contains(&Role::Release) {
            Some("Release")
        } else {
            None
        }
    }

    /// The **second** signature of the close act (docs/22 §6.1): the same act,
    /// the same hash, and the other role. With the second signature
    /// `PROJECT_CLOSED` is emitted and the project moves to `CLOSED`.
    fn sign_the_act_again(
        &self,
        actor: &Actor,
        project_id: &str,
        directory: &Path,
        signed_hash: &str,
        first_actor: Option<&str>,
    ) -> Result<Value> {
        let bytes = std::fs::read(directory.join("close_act.json")).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("project.close: the act that was signed is not on disk")
        })?;
        let on_disk = crucible_core::hash::Hash::of(&bytes).to_b3();
        if on_disk != signed_hash {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "project.close: the act on disk is {on_disk} and the act that was signed is {signed_hash}; an act that changed is never re-signed (docs/22 §6.1, H-176)"
            )));
        }
        let act: Value = serde_json::from_slice(&bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("project.close: the act on disk is not JSON")
        })?;
        // The role of the first signature is read from the chain, so that the
        // second signature is the other one.
        let events = crate::run::events(&self.data_root, project_id)?;
        let first_role = events
            .iter()
            .rev()
            .find(|event| event.kind == EventKind::CloseActSigned)
            .and_then(|event| event.data.get("role").and_then(Value::as_str))
            .unwrap_or("Supervisor")
            .to_string();
        let needed = if first_role == "Supervisor" {
            "Release"
        } else {
            "Supervisor"
        };
        let roles = self.roles.roles_of(&actor.sid);
        let holds = |name: &str| {
            roles.contains(&if name == "Supervisor" {
                Role::Supervisor
            } else {
                Role::Release
            })
        };
        if !holds(needed) {
            return Err(CrucibleError::new(ErrorCode::CapabilityDenied)
                .with_reason(ReasonCode::CapabilityDenied)
                .with_address(format!(
                    "project.close: the first signature is a {first_role}'s, so the second is a {needed}'s (docs/22 §6.1)"
                )));
        }
        let same_actor = first_actor.is_some_and(|first| first == actor.sid);
        if same_actor
            && !self
                .config
                .runtime
                .security
                .allow_single_identity_close_for_tests
        {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::SameActorBothApprovals)
                .with_address(
                    "project.close: the two signatures of the close act need two identities; \
                     the same actor signed both (docs/22 §6.1, W0)",
                ));
        }
        let mut draft = EventDraft::new(
            EventKind::CloseActSigned,
            json!({ "project": project_id }),
            json!({
                "act_hash": signed_hash,
                "role": needed,
                "signatures": 2,
                "single_identity_test_mode": same_actor,
            }),
            crucible_core::timefmt::now_unix_ms(),
        )
        .actor(actor.into());
        if same_actor {
            // Only the explicit test flag allows one identity to sign both:
            // it is recorded and declared, never hidden (docs/22 §6.1, I2).
            draft = draft.reason(ReasonCode::SameActorBothApprovals);
        }
        self.append_project_event(project_id, draft)?;
        let event = self.append_project_event(
            project_id,
            EventDraft::new(
                EventKind::ProjectClosed,
                json!({ "project": project_id }),
                json!({
                    "sequence": act.get("sequence").and_then(Value::as_u64).unwrap_or(1),
                    "act_hash": signed_hash,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        if let Some(mut file) = project::read(&self.data_root, project_id)? {
            file.state = ProjectState::Closed;
            project::write(&self.data_root, &file)?;
        }
        Ok(json!({
            "project_id": project_id,
            "state": "CLOSED",
            "signatures": 2,
            "same_actor_both_approvals": same_actor,
            "single_identity_test_mode": same_actor,
            "act": act,
            "act_hash": signed_hash,
            "event_id": event.event_id,
        }))
    }

    /// The evidence the close act names, assembled from what the host alone can
    /// read: every run of the project, the chain root, the external sign-offs
    /// attached and the two ledgers (docs/22 §6, H‑247).
    fn close_declarations(
        &self,
        project_id: &str,
        run_id: &str,
        study: &crate::gates::Study,
        params: &Value,
    ) -> Result<crate::gates::CloseDeclarations> {
        let mut runs = Vec::new();
        let mut run_rows = Vec::new();
        let mut run_corrective = Vec::new();
        for record in crate::run::runs(&self.data_root, project_id)? {
            let machine = self.machine_of(project_id, &record.run_id)?;
            let path = crate::run::run_dir(&self.data_root, project_id, &record.run_id)
                .join("machine.json");
            let bytes = std::fs::read(&path).map_err(|_| {
                CrucibleError::new(ErrorCode::Io)
                    .with_address("close: the state machine of a run cannot be read")
            })?;
            // The rows of the run, settled by what GATE 5.5 confirmed, and
            // whether the run is made of corrective loads only (H-181).
            run_rows.push(crate::gates::recorded_rows(&machine)?);
            run_corrective.push(
                machine
                    .artifacts
                    .get("LOADED")
                    .and_then(|loaded| loaded.count_of("corrective_load"))
                    .unwrap_or(0)
                    == 1,
            );
            runs.push(crucible_core::close::CloseRun {
                run_id: record.run_id.clone(),
                state: record.state.as_str().to_string(),
                run_manifest: crucible_core::hash::Hash::of(&bytes).to_b3(),
            });
        }
        let chain_root = self
            .project_chain(project_id)?
            .head()
            .map(|head| head.head.to_b3())
            .ok_or_else(|| {
                // A project with no event has no root to anchor, and the act
                // has to carry one: it is never invented (docs/22 §6.2).
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("project.close: the chain of the project has no head")
            })?;
        let signoffs = self.external_signoffs(project_id)?;
        let required_roles: Vec<String> = study
            .config
            .project
            .as_ref()
            .map(|project| {
                project
                    .required_external_signoffs
                    .iter()
                    .filter(|required| required.point == "close_act")
                    .map(|required| required.role.clone())
                    .collect()
            })
            .unwrap_or_else(|| vec![crucible_core::close::DEFAULT_REQUIRED_SIGNOFF.to_string()]);
        let ledger = ledger_digests(study)?;
        let mut design_changes = Vec::new();
        for file in study.design_change_files()? {
            let bytes = std::fs::read(&file).map_err(|_| {
                CrucibleError::new(ErrorCode::Io)
                    .with_address("close: a design change cannot be read")
            })?;
            design_changes.push(crucible_core::hash::Hash::of(&bytes).to_b3());
        }
        design_changes.sort();
        let _ = run_id;
        let sequence = match params.get("sequence") {
            None | Some(Value::Null) => 1u32,
            Some(value) => value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(|| {
                    CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address("project.close: sequence is not a valid act number")
                })?,
        };
        let purge_hold_days = match params.get("correction_window_days") {
            None | Some(Value::Null) => 30u32,
            Some(value) => value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(|| {
                    CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                        "project.close: correction_window_days is not a valid number of days",
                    )
                })?,
        };
        Ok(crate::gates::CloseDeclarations {
            runs,
            run_rows,
            run_corrective,
            chain_root,
            external_signoffs: signoffs,
            required_roles,
            ledger,
            sequence,
            supersedes: optional_string(params, "supersedes"),
            purge_hold_days,
            retained: params
                .get("retained")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_else(|| {
                    crate::ops::default_retained(
                        project_id,
                        params
                            .get("retain_extract")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    )
                }),
            purge_after: params
                .get("purge_after")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_else(|| {
                    // Criterion 9 of docs/22 §6.2: the retention decision is
                    // taken here, and an extract that is retained is not
                    // declared for the purge. The patterns are the retention
                    // table of docs/14 §4.1 (W7).
                    crate::ops::default_purge_after(
                        project_id,
                        params
                            .get("retain_extract")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    )
                }),
            design_changes,
            loss_register: loss_register_digest(study),
            audit_archive: audit_archive_digest(),
        })
    }

    /// The external sign-offs attached to a project (`signoff.attach`).
    fn external_signoffs(
        &self,
        project_id: &str,
    ) -> Result<Vec<crucible_core::close::ExternalSignoff>> {
        let path = self
            .data_root
            .join("projects")
            .join(project_id)
            .join("signoffs.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(Vec::new());
        };
        serde_json::from_slice(&bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address("signoffs: the file is not a list of external sign-offs")
        })
    }

    /// `signoff.attach`: the external sign-off of a role that is not a tool
    /// role (docs/22 §6.1, H-202, H-247).
    ///
    /// The host reads the evidence document itself, hashes its bytes with
    /// BLAKE3 and archives it under `projects/<id>/signoffs/`. A
    /// `document_hash` the caller declares is only checked: a different one is
    /// refused (W0).
    fn signoff_attach(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::AttachSignoff)?;
        let project_id = project_of(params)?;
        let reference = string_param(params, "reference")?;
        let role = string_param(params, "role")?;
        if reference.trim().is_empty() || role.trim().is_empty() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("signoff.attach: the reference and the role are named"));
        }
        let document_path = path_param(params, "document_path")?;
        let document_bytes = std::fs::read(&document_path).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address(format!(
                "signoff.attach: the evidence document {} cannot be read",
                document_path.display()
            ))
        })?;
        let computed = crucible_core::hash::Hash::of(&document_bytes).to_b3();
        if let Some(declared) = params.get("document_hash").and_then(Value::as_str) {
            if declared != computed {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::HashMismatch)
                    .with_address(format!(
                        "signoff.attach: the declared hash {declared} does not match the document \
                         ({computed})"
                    )));
            }
        }
        let signoff = crucible_core::close::ExternalSignoff {
            reference,
            role,
            document_hash: computed.clone(),
        };
        let mut signoffs = self.external_signoffs(&project_id)?;
        signoffs.retain(|existing| {
            !(existing.role == signoff.role && existing.reference == signoff.reference)
        });
        signoffs.push(signoff.clone());
        let directory = self.data_root.join("projects").join(&project_id);
        let archive_dir = directory.join("signoffs");
        std::fs::create_dir_all(&archive_dir).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("signoff.attach: the directory")
        })?;
        let archived = archive_dir.join(format!(
            "{}.bin",
            computed
                .trim_start_matches("b3:")
                .replace([':', '/', '\\'], "_")
        ));
        crate::gates::write_durable(&archived, &document_bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("signoff.attach: the evidence document")
        })?;
        let bytes = serde_json::to_vec(&signoffs).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("signoff.attach: the sign-offs do not serialise")
        })?;
        crate::gates::write_durable(&directory.join("signoffs.json"), &bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("signoff.attach: the file")
        })?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::ExternalSignoffAttached,
                json!({ "project": project_id }),
                json!({
                    "reference": signoff.reference,
                    "role": signoff.role,
                    "document_hash": signoff.document_hash,
                    "document": format!(
                        "signoffs/{}",
                        archived.file_name().unwrap_or_default().to_string_lossy()
                    ),
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "signoffs": signoffs.len(),
            "document_hash": signoff.document_hash,
            "event_id": event.event_id,
        }))
    }

    /// The state machine of a run, as the UI and the CLI read it.
    fn run_state(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        self.roles.check(&actor.sid, Capability::Run)?;
        let machine = self.machine_of(&project_id, &run_id)?;
        Ok(json!({
            "run_id": machine.run_id,
            "project_id": machine.project_id,
            "extract_hash": machine.extract_hash,
            "stage": machine.stage.as_str(),
            "wrote_to_prod": machine.wrote_to_prod,
            "history": machine.history,
            "artifacts": machine.artifacts,
        }))
    }

    /// `run.supersede`: a corrective child run covers every discrepancy of
    /// this run (docs/22 §2.2, H-180). The run must have written to
    /// `identity_prod`, the child must exist and have closed, and the act is
    /// recorded in the project chain (`RUN_SUPERSEDED`), never only in the
    /// state machine: `run.list` and `project.close` read the chain.
    fn run_supersede(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        let child = string_param(params, "child_run")?;
        crucible_core::ids::validate_run_id(&run_id)?;
        crucible_core::ids::validate_run_id(&child)?;
        if child == run_id {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("run.supersede: a run cannot be superseded by itself"));
        }
        let child_record = run::find(&self.data_root, &project_id, &child)?;
        if child_record.state != RunState::Closed {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "run.supersede: the corrective child {child} must be CLOSED (it is {})",
                    child_record.state.as_str()
                )));
        }
        let mut machine = self.machine_of(&project_id, &run_id)?;
        machine.supersede(&actor.sid, &child)?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::RunSuperseded,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "run_id": run_id,
                    "child_run": child,
                    "child_extract_hash": child_record.extract_hash,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        self.machine_save(&project_id, &run_id, &machine)?;
        Ok(json!({
            "project_id": project_id,
            "run_id": run_id,
            "stage": machine.stage.as_str(),
            "superseded_by": child,
            "event_id": event.event_id,
        }))
    }

    fn session_hello(&self, actor: &Actor) -> Result<Value> {
        let capabilities: Vec<&str> = self
            .roles
            .capabilities_of(&actor.sid)
            .iter()
            .map(|c| c.as_str())
            .collect();
        Ok(json!({
            "engine_version": crucible_core::ENGINE_VERSION,
            "unicode_version": crucible_core::UNICODE_VERSION,
            "schema_versions": SCHEMA_VERSIONS,
            "actor": { "sid": actor.sid, "name": actor.name },
            "roles": self.roles.roles_of(&actor.sid),
            "capabilities": capabilities,
            "signature_profile": if self.publisher_thumbprint.is_some() { "signed" } else { "dev_unsigned" },
        }))
    }

    fn preflight_run(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Run)?;
        let run_id = optional_string(params, "run_id");
        if let Some(run) = &run_id {
            crucible_core::ids::validate_run_id(run)?;
        }

        let (config, estimate, missing) = self.config_and_source(&project_id)?;
        let outcome = self.gate0(
            actor,
            &project_id,
            &config,
            estimate,
            missing,
            run_id.as_deref(),
        )?;
        Ok(json!({
            "manifest": outcome.sealed.to_value()?,
            "manifest_hash": outcome.sealed.artifact_hash.to_b3(),
            "path": outcome.path.to_string_lossy(),
            "event_id": outcome.event_id,
            // The method succeeds so that the manifest reaches the caller; the
            // gate's own exit code travels with it and the CLI returns it
            // (docs/04 GATE 0: exit code 8 when a blocking assertion fails).
            "result": outcome.manifest.result,
            "exit_code": outcome.manifest.exit_code,
        }))
    }

    /// The configuration a project's assertions are evaluated against: the
    /// project's own file when the project exists, the installation's
    /// otherwise (Phase 0 behaviour).
    fn config_and_source(&self, project_id: &str) -> Result<(Config, Option<u64>, bool)> {
        let config = match project::read(&self.data_root, project_id)? {
            Some(project) => {
                let config = project::read_config(Path::new(&project.config_path))?;
                if !project::same_path(Path::new(&config.runtime.data_root), &self.data_root) {
                    return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                        .with_reason(ReasonCode::PreconditionFailed)
                        .with_address(
                            "config: its data_root is not the data root of this installation",
                        ));
                }
                config
            }
            None => self.config.clone(),
        };
        let (estimate, missing) = source_estimate(&config);
        Ok((config, estimate, missing))
    }

    /// Runs GATE 0 at the requested scope, writes its manifest and records the
    /// `PRECONDITION_CHECKED` event (docs/04 GATE 0, H-178).
    #[allow(clippy::too_many_arguments)]
    fn gate0(
        &self,
        actor: &Actor,
        project_id: &str,
        config: &Config,
        estimate: Option<u64>,
        missing: bool,
        run_id: Option<&str>,
    ) -> Result<Gate0Outcome> {
        let project_key = keys::load_project_key(&self.data_root, project_id)?;
        let key_check = keys::load_key_check(&self.data_root, project_id)?;
        let key_check_expected = project_key
            .as_ref()
            .map(crucible_core::hash::DigestKeys::key_check_value);
        let manifest = match run_id {
            None => preflight::run(&PreflightInput {
                project_id,
                config,
                probes: self.probes.as_ref(),
                executables: &self.executables,
                project_key_present: project_key.is_some(),
                project_key_check: key_check,
                project_key_check_expected: key_check_expected,
                publisher_thumbprint: self.publisher_thumbprint.as_deref(),
                source_estimate_bytes: estimate,
                source_missing: missing,
            })?,
            Some(run) => {
                // The run must exist; its state does not matter for the
                // assertions, but an unknown id is an argument error.
                run::find(&self.data_root, project_id, run)?;
                let project = project::read(&self.data_root, project_id)?.ok_or_else(|| {
                    CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address("preflight: the project does not exist")
                })?;
                let public = self.signing_key.verifying_key();
                let mut run_contracts: BTreeMap<String, Hash> = BTreeMap::new();
                for which in ["prod", "test"] {
                    if let Some(snapshot) =
                        contract::read_verified(&self.data_root, project_id, run, which, &public)?
                    {
                        run_contracts.insert(which.to_string(), snapshot.contract_hash);
                    }
                }
                let mut accepted: BTreeMap<String, Hash> = BTreeMap::new();
                for which in ["prod", "test"] {
                    if let Some(entry) = project.contracts.last(which) {
                        accepted.insert(which.to_string(), entry.contract_hash);
                    }
                }
                preflight::run_scope(&RunLevelInput {
                    project_id,
                    run_id: run,
                    config,
                    probes: self.probes.as_ref(),
                    executables: &self.executables,
                    project_key_present: project_key.is_some(),
                    project_key_check: key_check,
                    project_key_check_expected: key_check_expected,
                    publisher_thumbprint: self.publisher_thumbprint.as_deref(),
                    source_estimate_bytes: estimate,
                    source_missing: missing,
                    sink: project.sink,
                    identity_prod: &project.identity_prod,
                    identity_test: project.identity_test.as_ref(),
                    run_contracts,
                    accepted_contracts: accepted,
                    lock_holder: run::lock_holder(&self.data_root, project_id)?,
                })?
            }
        };
        let sealed = manifest::seal(
            crucible_core::jcs::to_value(&manifest).map_err(|_| {
                CrucibleError::new(ErrorCode::Internal).with_address("preflight manifest")
            })?,
            &self.signing_key,
        )?;
        let path = self.next_artifact_path(project_id, "preflight")?;
        crucible_ledger::fsutil::atomic_write(&path, &sealed.to_bytes()?)?;

        let event = self.append_project_event(
            project_id,
            EventDraft::new(
                EventKind::PreconditionChecked,
                json!({ "project": project_id, "run": run_id }),
                json!({
                    "manifest": sealed.artifact_hash.to_b3(),
                    "result": manifest.result,
                    "exit_code": manifest.exit_code,
                    "assertions": manifest.assertions.len(),
                    "profile": manifest.profile,
                    "scope": manifest.scope,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::Preconditions)
            .actor(actor.into()),
        )?;
        Ok(Gate0Outcome {
            manifest,
            sealed,
            path,
            event_id: event.event_id,
        })
    }

    fn audit_verify(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::AuditVerify)?;
        let public = self.signing_key.verifying_key();
        let report = audit::verify(&self.data_root, &project_id, Some(&public))?;
        let sealed = manifest::seal(
            crucible_core::jcs::to_value(&report).map_err(|_| {
                CrucibleError::new(ErrorCode::Internal).with_address("audit verification")
            })?,
            &self.signing_key,
        )?;
        let path = self.next_artifact_path(&project_id, "audit")?;
        crucible_ledger::fsutil::atomic_write(&path, &sealed.to_bytes()?)?;
        Ok(json!({
            "report": sealed.to_value()?,
            "report_hash": sealed.artifact_hash.to_b3(),
            "path": path.to_string_lossy(),
        }))
    }

    /// `project.create`: creates the project, its `K` and the idempotency key
    /// of its domain, and records `PROJECT_CREATED` (docs/22 §1.1, H-174).
    /// First start of a portable installation (portable contract, point d):
    /// when `[runtime].first_start_project` is set, the data root holds no
    /// project and the installation's own
    /// configuration declares a `[project]` and a `[study]`, that project is
    /// registered exactly as `project.create` would, so the interface opens on
    /// the demo study without a manual command. It returns the project id it
    /// created, or `None` when the data root already had a project or the
    /// configuration declares none. Every act after this one is still signed
    /// by a person: only the registration is automatic.
    pub fn first_start_project(&self, config_path: &Path, actor: &Actor) -> Result<Option<String>> {
        let has_project = std::fs::read_dir(self.data_root.join("projects"))
            .map(|entries| entries.flatten().any(|entry| entry.path().is_dir()))
            .unwrap_or(false);
        if !self.config.runtime.first_start_project
            || has_project
            || self.config.project.is_none()
            || self.config.study.is_none()
        {
            return Ok(None);
        }
        let project_id = self.config.runtime.project.clone();
        self.project_create(
            actor,
            &json!({
                "project_id": project_id,
                "config_path": config_path.to_string_lossy(),
            }),
        )?;
        Ok(Some(project_id))
    }

    fn project_create(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Run)?;
        let config_path = path_param(params, "config_path")?;
        let config = project::read_config(&config_path)?;
        if config.runtime.project != project_id {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("config: its [runtime].project is not this project"));
        }
        if !project::same_path(Path::new(&config.runtime.data_root), &self.data_root) {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                "config: its [runtime].data_root is not the data root of this installation",
            ));
        }
        let declared = config.project.clone().ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("config: the [project] section is required to create a project")
        })?;
        if project::read(&self.data_root, &project_id)?.is_some()
            || keys::load_project_key(&self.data_root, &project_id)?.is_some()
        {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("project: it already exists in the data root"));
        }

        // `K`: one per project, wrapped by the KEK (docs/14 §4.3).
        let key_bytes = crate::platform::random_bytes(32)?;
        let key: [u8; 32] = key_bytes
            .try_into()
            .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address("project key"))?;
        keys::store_project_key(&self.data_root, &project_id, &key)?;
        keys::store_key_check(&self.data_root, &project_id, &key)?;
        // The project data key (age X25519), wrapped by the KEK: it encrypts
        // the extract, the working files with PHI and B (docs/14 §4.3, W6).
        let data_identity = keys::load_or_create_data_identity(&self.data_root, &project_id)?;
        crucible_pipeline::atrest::register_key(
            &self.data_root.join("projects").join(&project_id),
            &data_identity,
        );

        // `K_idem`: one per `idempotency_domain`. The first project of the
        // domain creates it; a later project of the same domain imports it, so
        // that both upsert the same records in V (docs/02 §A.7, H-175). Escrow
        // is Phase 7.
        let domain_id = Hash::of(declared.idempotency_domain.as_bytes());
        let idem_file = keys::idem_key_file(&domain_id.to_hex());
        if keys::load_wrapped(&self.data_root, &idem_file)?.is_none() {
            let material = crate::platform::random_bytes(32)?;
            let material: [u8; 32] = material.try_into().map_err(|_| {
                CrucibleError::new(ErrorCode::Crypto).with_address("idempotency key")
            })?;
            keys::store_wrapped(&self.data_root, &idem_file, &material)?;
        }

        let file = ProjectFile::new(&project_id, &config_path, &config, domain_id)?;
        let hash = file.artifact_hash()?;
        project::write(&self.data_root, &file)?;

        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::ProjectCreated,
                json!({ "project": project_id }),
                json!({
                    "project_id": project_id,
                    "project_json": hash.to_b3(),
                    "idempotency_domain": declared.idempotency_domain,
                    "target_application": declared.target_application,
                    "sink": declared.sink,
                    "source_profile": declared.source_profile,
                    "mapping_template": declared.mapping_template,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::Preconditions)
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project": file.to_value()?,
            "project_hash": hash.to_b3(),
            "event_id": event.event_id,
        }))
    }

    /// `project.get`: the project's state, for the board and the CLI.
    fn project_get(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Board)?;
        let file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("project: it does not exist")
        })?;
        Ok(json!({
            "project": file.to_value()?,
            "project_hash": file.artifact_hash()?.to_b3(),
        }))
    }

    /// `extract.start`: GATE 1, project-scoped (docs/22 §4, docs/04 §1).
    ///
    /// The project-level GATE 0 runs **first**: no byte of A is read before it
    /// is green (H-178).
    fn extract_start(
        &self,
        actor: &Actor,
        params: &Value,
        gate0_failure: &mut Option<Gate0Failure>,
    ) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Extract)?;
        let config_path = path_param(params, "config_path")?;
        let file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("extract: the project does not exist")
        })?;
        if file.state != ProjectState::Open {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("extract: the project is CLOSED"));
        }
        if !project::same_path(&config_path, Path::new(&file.config_path)) {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("extract: the configuration is not the one of the project"));
        }
        // A re-extraction names the previous extract of the same project; the
        // diff by key is computed once the new one is written (docs/22 §4.2).
        let extracts_root = self
            .data_root
            .join("projects")
            .join(&project_id)
            .join("extracts");
        let previous = match optional_string(params, "previous") {
            None => None,
            Some(text) => {
                let hash = Hash::from_b3(&text).map_err(|_| {
                    CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address("extract: --previous is an extract hash, b3:…")
                })?;
                let directory = extracts_root.join(hash.to_hex());
                if !directory.join("manifest.json").exists() {
                    return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address("extract: --previous is not an extract of this project"));
                }
                Some((hash.to_b3(), directory))
            }
        };
        let config = project::read_config(&config_path)?;
        if config.runtime.project != project_id {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("config: its [runtime].project is not this project"));
        }
        let source_path = config.source.path.clone().ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("extract: [source] declares no path")
        })?;

        // GATE 0, project level, before any byte of A is read (H-178).
        let (estimate, missing) = source_estimate(&config);
        let outcome = self.gate0(actor, &project_id, &config, estimate, missing, None)?;
        if !outcome.manifest.is_green() {
            *gate0_failure = Some(Gate0Failure::of(&outcome.manifest));
            return Err(preflight::failure_error());
        }

        let job_id = self.next_job_id(&project_id)?;
        let key = keys::load_project_key(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("extract: the project has no key")
        })?;
        let data_key = keys::load_or_create_data_identity(&self.data_root, &project_id)?;
        crucible_pipeline::atrest::register_key(
            &self.data_root.join("projects").join(&project_id),
            &data_key,
        );
        let request = ExtractRequest {
            project_id: project_id.clone(),
            profile: file.source_profile.name,
            declaration: config.source.clone(),
            rows_per_block: config.semantics.rows_per_block,
            key,
            data_key,
            engine_version: crate::ENGINE_VERSION.to_string(),
            unicode_version: crucible_core::UNICODE_VERSION.to_string(),
            extracts_dir: self
                .data_root
                .join("projects")
                .join(&project_id)
                .join("extracts"),
            tmp_dir: self.data_root.join("tmp").join(&job_id),
            run_bytes: (config.runtime.profile_mem_bytes / 2).max(1 << 20),
            profile_mem_bytes: config.runtime.profile_mem_bytes,
            max_bytes_per_block: config.runtime.max_bytes_per_block,
        };
        // The reader is chosen by the profile the project declared, never by
        // the files found (docs/03 §14.2).
        let source = Path::new(&source_path);
        let extracted = match file.source_profile.name {
            SourceProfile::GenericOdm => {
                extract::extract_generic_odm_package(source, &config.source, &request)
            }
            SourceProfile::Rave => extract::extract_rave_package(source, &config.source, &request),
            SourceProfile::Inform => {
                extract::extract_inform_package(source, &config.source, &request)
            }
            SourceProfile::GenericCsv => {
                extract::extract_generic_csv(source, &config.source, &request)
            }
        };
        let extracted = match extracted {
            Ok(extracted) => extracted,
            Err(err) => {
                // GATE 1 is not resumable: the partial extract is gone and the
                // abort is recorded (docs/04 §1.0.1, H-115).
                let _ = self.append_project_event(
                    &project_id,
                    EventDraft::new(
                        EventKind::ExtractAborted,
                        json!({ "job": job_id }),
                        json!({
                            "job_id": job_id,
                            "code": err.code.as_str(),
                            "where": err.address,
                        }),
                        crucible_core::timefmt::now_unix_ms(),
                    )
                    .gate(GateId::Indexing)
                    .actor(actor.into())
                    .reason(err.reason_code.unwrap_or(ReasonCode::ExtractAborted)),
                );
                return Err(err);
            }
        };

        let manifest_hash = self.seal_extract(&extracted.directory)?;
        let fingerprint = fingerprint_hash(&extracted.manifest)?;
        let totals = &extracted.manifest.totals;
        let current_hash = extracted.extract_hash.to_b3();
        let diff = match &previous {
            None => None,
            Some((previous_hash, directory)) => {
                let diff = crucible_pipeline::extract::diff::diff(
                    directory,
                    &extracted.directory,
                    (previous_hash, &current_hash),
                    &key,
                )?;
                let sealed = manifest::seal(
                    crucible_core::jcs::to_value(&diff).map_err(|_| {
                        CrucibleError::new(ErrorCode::Internal).with_address("extract diff")
                    })?,
                    &self.signing_key,
                )?;
                let diffs = extracts_root.join("diffs");
                std::fs::create_dir_all(&diffs).map_err(|_| {
                    CrucibleError::new(ErrorCode::Io).with_address("extract: the diffs directory")
                })?;
                let name = format!(
                    "{}.{}.json",
                    extracted.extract_hash.to_hex(),
                    Hash::from_b3(previous_hash)?.to_hex()
                );
                crucible_ledger::fsutil::atomic_write(&diffs.join(&name), &sealed.to_bytes()?)?;
                Some(json!({
                    "previous": previous_hash,
                    "diff_hash": sealed.artifact_hash.to_b3(),
                    "path": format!("extracts/diffs/{name}"),
                    "added": diff.totals.added,
                    "removed": diff.totals.removed,
                    "changed": diff.totals.changed,
                    "unchanged": diff.totals.unchanged,
                    "unkeyed_objects": diff.objects.iter().filter(|object| !object.keyed).count(),
                }))
            }
        };
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::ExtractWritten,
                json!({ "extract": extracted.extract_hash.to_b3(), "job": job_id }),
                json!({
                    "job_id": job_id,
                    "extract_hash": extracted.extract_hash.to_b3(),
                    "manifest": manifest_hash.to_b3(),
                    "profile": extracted.manifest.source.profile,
                    "objects": totals.objects,
                    "rows": totals.rows,
                    "cells": totals.cells,
                    "blocks": totals.blocks,
                    "fingerprint": fingerprint.to_b3(),
                    "unencrypted": extracted.manifest.unencrypted,
                    "diff": diff,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::Indexing)
            .actor(actor.into()),
        )?;
        Ok(json!({
            "job_id": job_id,
            "extract_hash": extracted.extract_hash.to_b3(),
            "directory": extracted.directory.to_string_lossy(),
            "manifest_hash": manifest_hash.to_b3(),
            "fingerprint": fingerprint.to_b3(),
            "event_id": event.event_id,
            "diff": diff,
            "totals": {
                "objects": totals.objects,
                "rows": totals.rows,
                "cells": totals.cells,
                "blocks": totals.blocks,
            },
        }))
    }

    /// Seals the manifest of a published extract with the installation key.
    ///
    /// The seal adds only the `signature` field, which `extract_hash` ignores
    /// like every artifact of docs/20 §0.1: the content of the extract does
    /// not change (IMPLEMENTATION_NOTES.md D-54).
    fn seal_extract(&self, directory: &Path) -> Result<Hash> {
        let path = directory.join("manifest.json");
        let bytes = std::fs::read(&path)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("extract manifest"))?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("extract manifest")
        })?;
        let sealed = manifest::seal(value, &self.signing_key)?;
        crucible_ledger::fsutil::atomic_write(&path, &sealed.to_bytes()?)?;
        Ok(sealed.artifact_hash)
    }

    /// The next `job_<n>` of a project: the number of jobs the project chain
    /// already recorded, plus one (docs/20 §0.2).
    fn next_job_id(&self, project_id: &str) -> Result<String> {
        let used = run::events(&self.data_root, project_id)?
            .iter()
            .filter(|event| event.subject.get("job").is_some())
            .count() as u64;
        Ok(format!("job_{}", used + 1))
    }

    /// `run.create`: assigns `run_<n>`, pins the run to one extract and to the
    /// engine version, and records `RUN_CREATED` (docs/22 §2.1, H-174).
    fn run_create(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Run)?;
        let file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("run: the project does not exist")
        })?;
        if file.state != ProjectState::Open {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("run: the project is CLOSED"));
        }
        let extract_text = string_param(params, "extract")?;
        let extract_hash = Hash::from_b3(&extract_text).map_err(|_| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_reason(ReasonCode::ExtractMismatch)
                .with_address("run: --extract is not a digest")
        })?;
        let scope = optional_string(params, "scope").unwrap_or_else(|| "full".to_string());
        if scope != "full" {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                "run: --scope delta needs the extract diff of docs/22 §4.2 (Phase 7)",
            ));
        }
        let parent_run = optional_string(params, "parent_run");
        if let Some(parent) = &parent_run {
            run::find(&self.data_root, &project_id, parent)?;
        }

        // The extract must be one of this project and intact: a run is pinned
        // to it for its whole life (docs/22 §2.3).
        let directory = goto::extract_dir(&self.data_root, &project_id, &extract_hash);
        if !directory.exists() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_reason(ReasonCode::ExtractMismatch)
                .with_address(format!(
                    "run: extract {extract_text} is not an extract of project {project_id}"
                )));
        }
        extract::verify_extract(&directory)?;

        let number = run::next_run_number(&self.data_root, &project_id)?;
        let id = run::format_id(number);
        std::fs::create_dir_all(run::run_dir(&self.data_root, &project_id, &id))
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("run: its directory"))?;
        // The state machine of the run (docs/22 §2): it is born ACTIVE, pinned
        // to the extract, and every gate asks it before it runs.
        let machine = crate::machine::RunMachine::new(&project_id, &id, &extract_text);
        self.machine_save(&project_id, &id, &machine)?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::RunCreated,
                json!({ "run": id }),
                json!({
                    "run_id": id,
                    "extract_hash": extract_text,
                    "parent_run": parent_run,
                    "scope": scope,
                    "engine_version": crate::ENGINE_VERSION,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .gate(GateId::Preconditions)
            .actor(actor.into()),
        )?;
        Ok(json!({
            "run_id": id,
            "extract_hash": extract_text,
            "parent_run": parent_run,
            "scope": scope,
            "engine_version": crate::ENGINE_VERSION,
            "state": "ACTIVE",
            "event_id": event.event_id,
        }))
    }

    /// `run.list`: the runs of a project, from its chain.
    fn run_list(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Board)?;
        let runs = run::runs(&self.data_root, &project_id)?;
        Ok(json!({ "runs": runs }))
    }

    /// Reads the portfolio, derives the state of every study again and records
    /// each change as `STUDY_STATE_CHANGED` in the `portfolio` chain and in the
    /// project's chain (docs/24 §2.4, §3.6). The host does this, not a method:
    /// a read of the portfolio is where the cache is brought up to date.
    fn portfolio_refreshed(
        &self,
        actor: &Actor,
    ) -> Result<(crate::portfolio::PortfolioFile, crate::portfolio::Derived)> {
        let mut file = crate::portfolio::read(&self.data_root, &self.signing_key)?;
        let now = crucible_core::timefmt::now_unix_ms();
        let derived = crate::portfolio::refresh(&self.data_root, &mut file, now)?;
        if !derived.changes.is_empty() {
            let file_hash = crate::portfolio::write(&self.data_root, &self.signing_key, &file)?;
            for change in &derived.changes {
                let data = json!({
                    "project_id": change.project_id,
                    "from": change.from,
                    "to": change.to,
                    "blocked_on": change.blocked_on,
                    "trigger_event": Value::Null,
                    "portfolio_hash": file_hash,
                });
                let subject = json!({ "project": change.project_id });
                let event = crate::portfolio::append(
                    &self.data_root,
                    &self.signing_key,
                    EventDraft::new(
                        EventKind::StudyStateChanged,
                        subject.clone(),
                        data.clone(),
                        now,
                    )
                    .actor(actor.into()),
                )?;
                self.append_project_event(
                    &change.project_id,
                    EventDraft::new(EventKind::StudyStateChanged, subject, data, now)
                        .actor(actor.into())
                        .caused_by(event.event_id),
                )?;
            }
        }
        Ok((file, derived))
    }

    /// `portfolio.add`: enqueues an existing project as a study (docs/24 §3.1,
    /// §10, H-232); `STUDY_ENQUEUED` in the `portfolio` chain.
    fn portfolio_add(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::PortfolioAdmin)?;
        let project_id = project_of(params)?;
        let project = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("portfolio.add: the project does not exist; project.create first")
        })?;
        let priority = portfolio_priority(params)?.unwrap_or(crate::portfolio::DEFAULT_PRIORITY);
        let wave = optional_string(params, "wave");
        let (mut file, _) = self.portfolio_refreshed(actor)?;
        if file
            .studies
            .iter()
            .any(|entry| entry.project_id == project_id)
        {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("portfolio.add: the study is already in the portfolio"));
        }
        let facts = crate::portfolio::project_facts(&self.data_root, &project_id)?;
        let state = crucible_core::portfolio::derive_state(&facts.facts);
        let source_profile = project.source_profile.name.as_str().to_string();
        file.studies.push(crate::portfolio::Entry {
            project_id: project_id.clone(),
            source_profile: source_profile.clone(),
            template: project.mapping_template.clone(),
            priority,
            wave: wave.clone(),
            depends_on: Vec::new(),
            target_cutover: None,
            hold: None,
            study_state: state.as_str().to_string(),
            blocked_from: None,
        });
        let file_hash = crate::portfolio::write(&self.data_root, &self.signing_key, &file)?;
        let event = crate::portfolio::append(
            &self.data_root,
            &self.signing_key,
            EventDraft::new(
                EventKind::StudyEnqueued,
                json!({ "project": project_id }),
                json!({
                    "project_id": project_id,
                    "source_profile": source_profile,
                    "template": project.mapping_template,
                    "priority": priority,
                    "wave": wave,
                    "study_state": state.as_str(),
                    "portfolio_hash": file_hash,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "study_state": state.as_str(),
            "priority": priority,
            "wave": wave,
            "portfolio_hash": file_hash,
            "event_id": event.event_id,
        }))
    }

    /// `portfolio.status`: the studies with their derived state; with
    /// `blocked`, the exception list only (docs/24 §2, §5, H-233).
    fn portfolio_status(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Board)?;
        let only_blocked = params.get("blocked").and_then(Value::as_bool) == Some(true);
        let wave = optional_string(params, "wave");
        let (file, derived) = self.portfolio_refreshed(actor)?;
        let readiness = crate::portfolio::readiness(&derived.studies);
        // An external sign-off past three days is an SLA risk (docs/24 §5).
        let exceptions = crucible_core::portfolio::exceptions(&derived.studies, 3 * 24 * 3600);
        let listed: std::collections::BTreeSet<&str> = exceptions
            .iter()
            .map(|exception| exception.project_id.as_str())
            .collect();
        let report = crucible_core::portfolio::report(&derived.studies, &exceptions)?;
        let studies: Vec<Value> = file
            .studies
            .iter()
            .zip(&derived.studies)
            .filter(|(entry, _)| wave.is_none() || entry.wave == wave)
            .filter(|(entry, _)| !only_blocked || listed.contains(entry.project_id.as_str()))
            .map(|(entry, study)| {
                let mut value = crate::portfolio::study_value(
                    entry,
                    study,
                    derived.facts.get(&entry.project_id),
                );
                value["readiness"] = json!(readiness
                    .get(&entry.project_id)
                    .map(|readiness| readiness.as_str()));
                value
            })
            .collect();
        Ok(json!({
            "studies": studies,
            "by_state": report.by_state,
            "exceptions": exceptions.iter().map(|exception| json!({
                "project_id": exception.project_id,
                "reason": exception.reason,
                "age_seconds": exception.age_seconds,
            })).collect::<Vec<_>>(),
            "capacity": file.capacity,
            "waves": file.waves,
        }))
    }

    /// `portfolio.plan`: the dry schedule — queue order with readiness and the
    /// next step of each study, the cutover dates inside the horizon and the
    /// wave calendar conflicts. No side effects: nothing is written.
    fn portfolio_plan(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Board)?;
        let horizon_days = params
            .get("horizon_days")
            .and_then(Value::as_u64)
            .unwrap_or(30);
        let mut file = crate::portfolio::read(&self.data_root, &self.signing_key)?;
        let now = crucible_core::timefmt::now_unix_ms();
        let derived = crate::portfolio::refresh(&self.data_root, &mut file, now)?;
        let readiness = crate::portfolio::readiness(&derived.studies);
        let entries: std::collections::BTreeMap<&str, &crate::portfolio::Entry> = file
            .studies
            .iter()
            .map(|entry| (entry.project_id.as_str(), entry))
            .collect();
        let queue: Vec<Value> = crucible_core::portfolio::queue_order(&derived.studies)
            .into_iter()
            .filter(|study| study.state != crucible_core::portfolio::StudyState::Closed)
            .filter_map(|study| {
                let entry = entries.get(study.project_id.as_str())?;
                let mut value = crate::portfolio::study_value(
                    entry,
                    study,
                    derived.facts.get(&study.project_id),
                );
                value["readiness"] = json!(readiness
                    .get(&study.project_id)
                    .map(|readiness| readiness.as_str()));
                Some(value)
            })
            .collect();
        let today = crucible_core::timefmt::iso8601_utc(now)
            .get(..10)
            .unwrap_or_default()
            .to_string();
        let horizon_ms = i64::try_from(horizon_days)
            .unwrap_or(i64::MAX / 86_400_000)
            .saturating_mul(86_400_000);
        let until = crucible_core::timefmt::iso8601_utc(now.saturating_add(horizon_ms))
            .get(..10)
            .unwrap_or_default()
            .to_string();
        let mut cutovers = Vec::new();
        let mut conflicts = Vec::new();
        for entry in &file.studies {
            if let Some(date) = &entry.target_cutover {
                if today.as_str() <= date.as_str() && date.as_str() <= until.as_str() {
                    cutovers
                        .push(json!({ "project_id": entry.project_id, "target_cutover": date }));
                }
                if date.as_str() < today.as_str() && entry.study_state != "CLOSED" {
                    conflicts.push(json!({
                        "project_id": entry.project_id,
                        "conflict": "the target cutover is past and the study is not closed",
                    }));
                }
            }
            if let Some(wave) = &entry.wave {
                let date = &entry.target_cutover;
                match file.waves.iter().find(|item| &item.wave == wave) {
                    None => conflicts.push(json!({
                        "project_id": entry.project_id,
                        "conflict": format!("the wave {wave} has no window"),
                    })),
                    Some(item) => {
                        if let Some(date) = date {
                            if date.as_str() < item.window.from.as_str()
                                || date.as_str() > item.window.to.as_str()
                            {
                                conflicts.push(json!({
                                    "project_id": entry.project_id,
                                    "conflict": format!(
                                        "the target cutover {date} is outside the window of {wave} ({} to {})",
                                        item.window.from, item.window.to
                                    ),
                                }));
                            }
                        }
                    }
                }
            }
        }
        Ok(json!({
            "horizon_days": horizon_days,
            "queue": queue,
            "cutovers_in_horizon": cutovers,
            "conflicts": conflicts,
            "capacity": file.capacity,
            // What a dry schedule of the design also gives and this build
            // does not compute, because it has no scheduler (docs/24 §3.2–§3.4).
            "not_computed": [
                "capacity forecast per work unit",
                "loader budget per study"
            ],
        }))
    }

    /// `portfolio.set`: priority, wave, dependency, target cutover, hold or
    /// release of a study; a capacity key; a wave window. Each change is a
    /// `CONFIG_CHANGED` of the `portfolio` chain with the old and new value
    /// (docs/24 §3.6). The state of a study cannot be set.
    fn portfolio_set(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::PortfolioAdmin)?;
        if params.get("study_state").is_some() || params.get("state").is_some() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                "portfolio.set: the state of a study is derived from its chain and cannot be set",
            ));
        }
        let invalid =
            |address: String| CrucibleError::new(ErrorCode::InvalidArgument).with_address(address);
        let (mut file, _) = self.portfolio_refreshed(actor)?;
        let mut changes: Vec<(String, Option<String>, Value, Value)> = Vec::new();
        if let Some(capacity) = params.get("capacity").and_then(Value::as_object) {
            for (key, value) in capacity {
                let (old, new) = crate::portfolio::set_capacity(&mut file.capacity, key, value)?;
                changes.push((format!("capacity.{key}"), None, old, new));
            }
        }
        if let Some(window) = params.get("wave_window") {
            let wave = window
                .get("wave")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let from = window
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let to = window.get("to").and_then(Value::as_str).unwrap_or_default();
            if wave.trim().is_empty()
                || !crate::portfolio::is_date(from)
                || !crate::portfolio::is_date(to)
                || from > to
            {
                return Err(invalid(
                    "portfolio.set: wave_window is { wave, from, to } with from <= to, dates YYYY-MM-DD"
                        .to_string(),
                ));
            }
            let new = crate::portfolio::Wave {
                wave: wave.to_string(),
                window: crate::portfolio::Window {
                    from: from.to_string(),
                    to: to.to_string(),
                },
            };
            let old = file.waves.iter().position(|item| item.wave == wave);
            let old_value = old
                .map(|index| json!(file.waves[index].window))
                .unwrap_or(Value::Null);
            match old {
                Some(index) => file.waves[index] = new.clone(),
                None => file.waves.push(new.clone()),
            }
            file.waves.sort_by(|left, right| left.wave.cmp(&right.wave));
            changes.push((format!("waves.{wave}"), None, old_value, json!(new.window)));
        }
        let study_fields = [
            "priority",
            "wave",
            "depends_on",
            "target_cutover",
            "hold",
            "release",
        ];
        if study_fields
            .iter()
            .any(|field| params.get(*field).is_some())
        {
            let project_id = project_of(params)?;
            let known: Vec<String> = file
                .studies
                .iter()
                .map(|entry| entry.project_id.clone())
                .collect();
            let index = file
                .studies
                .iter()
                .position(|entry| entry.project_id == project_id)
                .ok_or_else(|| {
                    invalid(
                        "portfolio.set: the study is not in the portfolio; portfolio.add first"
                            .to_string(),
                    )
                })?;
            let entry = &mut file.studies[index];
            let mut change = |field: &str, old: Value, new: Value| {
                if old != new {
                    changes.push((field.to_string(), Some(project_id.clone()), old, new));
                }
            };
            if let Some(priority) = portfolio_priority(params)? {
                change("priority", json!(entry.priority), json!(priority));
                entry.priority = priority;
            }
            if let Some(wave) = params.get("wave") {
                let wave = match wave {
                    Value::Null => None,
                    Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
                    _ => return Err(invalid("portfolio.set: wave is a name or null".to_string())),
                };
                change("wave", json!(entry.wave), json!(wave));
                entry.wave = wave;
            }
            if let Some(date) = params.get("target_cutover") {
                let date = match date {
                    Value::Null => None,
                    Value::String(text) if crate::portfolio::is_date(text) => Some(text.clone()),
                    _ => {
                        return Err(invalid(
                            "portfolio.set: target_cutover is YYYY-MM-DD or null".to_string(),
                        ))
                    }
                };
                change("target_cutover", json!(entry.target_cutover), json!(date));
                entry.target_cutover = date;
            }
            if let Some(list) = params.get("depends_on") {
                let list = list
                    .as_array()
                    .ok_or_else(|| invalid("portfolio.set: depends_on is a list".to_string()))?;
                let mut dependencies = Vec::new();
                for item in list {
                    let other = item
                        .get("project_id")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let state = item
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    crate::portfolio::parse_state(state)?;
                    if other == project_id || !known.iter().any(|id| id == other) {
                        return Err(invalid(format!(
                            "portfolio.set: depends_on {other}: another study of the portfolio"
                        )));
                    }
                    dependencies.push(crate::portfolio::Dependency {
                        project_id: other.to_string(),
                        state: state.to_string(),
                    });
                }
                change("depends_on", json!(entry.depends_on), json!(dependencies));
                entry.depends_on = dependencies;
            }
            if let Some(reason) = params.get("hold") {
                let reason = reason
                    .as_str()
                    .filter(|text| !text.trim().is_empty())
                    .ok_or_else(|| invalid("portfolio.set: hold names its reason".to_string()))?;
                let hold = crate::portfolio::Hold {
                    reason: reason.to_string(),
                };
                change("hold", json!(entry.hold), json!(hold));
                entry.hold = Some(hold);
            }
            if params.get("release").and_then(Value::as_bool) == Some(true) {
                change("hold", json!(entry.hold), Value::Null);
                entry.hold = None;
            }
        }
        if changes.is_empty() {
            return Err(invalid("portfolio.set: nothing to change".to_string()));
        }
        let file_hash = crate::portfolio::write(&self.data_root, &self.signing_key, &file)?;
        let now = crucible_core::timefmt::now_unix_ms();
        let mut event_ids = Vec::new();
        for (field, project, old, new) in &changes {
            let event = crate::portfolio::append(
                &self.data_root,
                &self.signing_key,
                EventDraft::new(
                    EventKind::ConfigChanged,
                    json!({ "portfolio": field, "project": project }),
                    json!({
                        "field": field,
                        "project_id": project,
                        "old": old,
                        "new": new,
                        "portfolio_hash": file_hash,
                    }),
                    now,
                )
                .actor(actor.into()),
            )?;
            event_ids.push(event.event_id);
        }
        // A hold or a dependency changes the derived state at once.
        let (_, derived) = self.portfolio_refreshed(actor)?;
        Ok(json!({
            "changed": changes.iter().map(|(field, project, old, new)| json!({
                "field": field, "project_id": project, "old": old, "new": new,
            })).collect::<Vec<_>>(),
            "state_changes": derived.changes.len(),
            "portfolio_hash": file_hash,
            "event_ids": event_ids,
        }))
    }

    /// `portfolio.report`: the signed portfolio report of a period (docs/24
    /// §9.4, H-235): studies per state, exceptions, lead time per state, the
    /// studies closed. `REPORT_SIGNED` in the `portfolio` chain.
    fn portfolio_report(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Report)?;
        let day = |name: &str| -> Result<Option<String>> {
            match optional_string(params, name) {
                None => Ok(None),
                Some(text) if crate::portfolio::is_date(&text) => Ok(Some(text)),
                Some(_) => Err(CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address(format!("portfolio.report: {name} is YYYY-MM-DD"))),
            }
        };
        let from = day("from")?;
        let to = day("to")?;
        let start_ms = |date: &str| -> i64 {
            let year = date[..4].parse::<i64>().unwrap_or(1970);
            let month = date[5..7].parse::<u32>().unwrap_or(1);
            let day = date[8..10].parse::<u32>().unwrap_or(1);
            crucible_core::timefmt::days_from_civil(year, month, day) * 86_400_000
        };
        let now = crucible_core::timefmt::now_unix_ms();
        let from_ms = from.as_deref().map(start_ms).unwrap_or(0);
        let to_ms = to
            .as_deref()
            .map(|date| start_ms(date) + 86_400_000)
            .unwrap_or(now)
            .min(now);
        if from_ms > to_ms {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("portfolio.report: from is after to"));
        }
        let (file, derived) = self.portfolio_refreshed(actor)?;
        let exceptions = crucible_core::portfolio::exceptions(&derived.studies, 3 * 24 * 3600);
        let summary = crucible_core::portfolio::report(&derived.studies, &exceptions)?;
        let events = crate::portfolio::events(&self.data_root)?;
        let lead_times = crate::portfolio::lead_times(&events, from_ms, to_ms);
        let closed: Vec<Value> = file
            .studies
            .iter()
            .filter(|entry| entry.study_state == "CLOSED")
            .map(|entry| {
                let act = std::fs::read(
                    self.data_root
                        .join("projects")
                        .join(&entry.project_id)
                        .join("close_act.json"),
                )
                .ok()
                .map(|bytes| crucible_core::hash::Hash::of(&bytes).to_b3());
                json!({ "project_id": entry.project_id, "close_act_hash": act })
            })
            .collect();
        let document = json!({
            "schema": crate::portfolio::PORTFOLIO_REPORT_SCHEMA,
            "engine_version": crucible_core::ENGINE_VERSION,
            "period": { "from": from, "to": to },
            "studies": file.studies.len(),
            "by_state": summary.by_state,
            "exceptions": exceptions.iter().map(|exception| json!({
                "project_id": exception.project_id,
                "reason": exception.reason,
            })).collect::<Vec<_>>(),
            "exception_rate_bp": summary.exception_rate_bp,
            "in_cutover": summary.in_cutover,
            "lead_time_ms": lead_times,
            "closed": closed,
            "not_measured": [
                "human time per study (no activity heartbeats are recorded)",
                "green-lane rate (no batch sign-off in this build)",
                "capacity use (no scheduler in this build)"
            ],
        });
        let sealed = manifest::seal(document, &self.signing_key)?;
        let bytes = sealed.to_bytes()?;
        let directory = crate::portfolio::directory(&self.data_root).join("reports");
        std::fs::create_dir_all(&directory).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("portfolio.report: the directory")
        })?;
        let mut sequence = 1u64;
        while directory.join(format!("{sequence}.json")).exists() {
            sequence += 1;
        }
        let path = directory.join(format!("{sequence}.json"));
        crucible_ledger::fsutil::atomic_write(&path, &bytes)?;
        let report_hash = sealed.artifact_hash.to_b3();
        let event = crate::portfolio::append(
            &self.data_root,
            &self.signing_key,
            EventDraft::new(
                EventKind::ReportSigned,
                json!({ "portfolio": "report" }),
                json!({
                    "report": "portfolio",
                    "report_hash": report_hash,
                    "path": format!("portfolio/reports/{sequence}.json"),
                }),
                now,
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "report": sealed.to_value()?,
            "report_hash": report_hash,
            "path": path.to_string_lossy(),
            "event_id": event.event_id,
        }))
    }

    /// `portfolio.run`: the scheduler that starts the automatic steps of the
    /// studies (docs/24 §3.3) is not part of this build. It is refused, so
    /// that nobody believes the steps run on their own.
    fn portfolio_run(&self, actor: &Actor) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::PortfolioAdmin)?;
        Err(CrucibleError::new(ErrorCode::PreconditionFailed).with_address(
            "portfolio.run: this build has no scheduler; start each study's steps from its own screen or with `crucible gate`",
        ))
    }

    /// `project.list`: every project of the data root, with its runs. Read
    /// only; it writes no event.
    fn project_list(&self, actor: &Actor) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Board)?;
        let projects = crate::evidence::projects(&self.data_root)?;
        Ok(json!({ "projects": projects }))
    }

    /// `evidence.get`: one evidence document of a project or of a run, by its
    /// name in the closed list of [`crate::evidence::names`]. Read only. The
    /// values a person typed in a row decision are withheld.
    fn evidence_get(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        let name = string_param(params, "name")?;
        self.roles.check(&actor.sid, Capability::Board)?;
        let run_id = match params.get("run_id") {
            None | Some(Value::Null) => None,
            Some(_) => {
                let run_id = string_param(params, "run_id")?;
                crucible_core::ids::validate_run_id(&run_id)?;
                Some(run_id)
            }
        };
        crate::evidence::document(&self.data_root, &project_id, run_id.as_deref(), &name)
    }

    /// `audit.events`: the events of the project's chain, in order. Read only.
    fn audit_events(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        self.roles.check(&actor.sid, Capability::Board)?;
        let events = run::events(&self.data_root, &project_id)?;
        Ok(json!({ "chain": "project", "events": events }))
    }

    /// `contract.snapshot`: freezes the contract of each identity in the run
    /// (docs/20 §7.2.3, docs/04 GATE 0 #6).
    fn contract_snapshot(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        self.roles.check(&actor.sid, Capability::Extract)?;
        crucible_core::ids::validate_run_id(&run_id)?;
        let mut file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("contract.snapshot: the project does not exist")
        })?;
        let record = run::find(&self.data_root, &project_id, &run_id)?;
        if record.state != RunState::Active {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("contract.snapshot: the run is not ACTIVE"));
        }

        let mut results = Vec::new();
        for which in ["prod", "test"] {
            if which == "test" && file.identity_test.is_none() {
                continue;
            }
            let (snapshot, artifact) =
                contract::snapshot(&self.data_root, &file, &run_id, which, &self.signing_key)?;
            // docs/20 §1.1 has no event kind for a contract snapshot: the
            // snapshot is recorded as the GATE 0 #6 check it satisfies
            // (IMPLEMENTATION_NOTES.md D-55).
            let event = self.append_project_event(
                &project_id,
                EventDraft::new(
                    EventKind::PreconditionChecked,
                    json!({ "project": project_id, "run": run_id, "identity": which }),
                    json!({
                        "contract": artifact.to_b3(),
                        "contract_hash": snapshot.contract_hash.to_b3(),
                        "identity_hash": snapshot.identity_hash.to_b3(),
                        "api_version": snapshot.api_version,
                        "casebook_version": snapshot.casebook_version,
                        "scope": "contract",
                    }),
                    crucible_core::timefmt::now_unix_ms(),
                )
                .gate(GateId::Preconditions)
                .actor(actor.into()),
            )?;
            file.contracts.accept(
                which,
                AcceptedContract {
                    contract_hash: snapshot.contract_hash,
                    run_id: run_id.clone(),
                    api_version: snapshot.api_version.clone(),
                    casebook_version: snapshot.casebook_version.clone(),
                    event_id: event.event_id.clone(),
                },
            )?;
            results.push(json!({
                "identity": which,
                "contract_hash": snapshot.contract_hash.to_b3(),
                "artifact": artifact.to_b3(),
                "api_version": snapshot.api_version,
                "casebook_version": snapshot.casebook_version,
                "event_id": event.event_id,
            }));
        }
        project::write(&self.data_root, &file)?;
        Ok(json!({
            "run_id": run_id,
            "contracts": results,
            "project_hash": file.artifact_hash()?.to_b3(),
        }))
    }

    /// `goto`: an address from `addr` or `key`, inside the extract the run is
    /// pinned to (docs/02 §B.7, §B.8).
    fn goto(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        self.roles.check(&actor.sid, Capability::Board)?;
        let record = run::find(&self.data_root, &project_id, &run_id)?;
        let extract_hash = Hash::from_b3(&record.extract_hash).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("run: its extract_hash is not a digest")
        })?;
        if let Some(addr) = optional_string(params, "addr") {
            return goto::resolve_address(&self.data_root, &project_id, &extract_hash, &addr);
        }
        if let Some(key) = optional_string(params, "key") {
            let project_key =
                keys::load_project_key(&self.data_root, &project_id)?.ok_or_else(|| {
                    CrucibleError::new(ErrorCode::PreconditionFailed)
                        .with_reason(ReasonCode::PreconditionFailed)
                        .with_address("goto: the project has no key")
                })?;
            return goto::resolve_key(
                &self.data_root,
                &project_id,
                &extract_hash,
                &project_key,
                &key,
            );
        }
        if optional_string(params, "remote_id").is_some() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("goto: --remote-id needs the identity ledger (Phase 7)"));
        }
        Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("goto: it needs --addr or --key"))
    }

    /// `decisions.list`: the open decision patterns of a run and the count
    /// of the decisions already recorded (docs/20 §7.2.3, docs/24 §5). Before
    /// GATE 3 there is no transformed run, and the answer says so.
    /// The steps a client sends: a list of operations tagged by `op`
    /// (docs/04 §2.11); anything else is refused before the plan is read.
    fn steps_param(
        params: &Value,
        method: &str,
    ) -> Result<Option<Vec<crucible_pipeline::transform::ops::Op>>> {
        match params.get("steps") {
            None | Some(Value::Null) => Ok(None),
            Some(steps) => serde_json::from_value(steps.clone())
                .map(Some)
                .map_err(|error| {
                    CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address(format!("{method}: steps: {error}"))
                }),
        }
    }

    /// `plan.preview_column`: the steps of a mapping over the rows of its
    /// source, without writing anything (docs/20 §7.2.3). It shows RAW values,
    /// so it needs `READ_PHI` and leaves a `CELL_VALUE_VIEWED` event.
    fn plan_preview_column(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::PlanPropose)?;
        self.roles.check(&actor.sid, Capability::ReadPhi)?;
        let mapping_id = string_param(params, "mapping_id")?;
        let steps = Self::steps_param(params, "plan.preview_column")?;
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(crate::gates::PREVIEW_ROWS, |limit| limit as usize);
        let (project_id, run_id, study, _machine) = self.gate_context(params)?;
        let answer = crate::gates::preview_column(&study, &mapping_id, steps, limit)?;
        let ordinals: Vec<u64> = answer["rows"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row["row_ordinal"].as_u64())
                    .collect()
            })
            .unwrap_or_default();
        if !ordinals.is_empty() {
            self.append_project_event(
                &project_id,
                EventDraft::new(
                    EventKind::CellValueViewed,
                    json!({ "project": project_id, "run": run_id }),
                    json!({
                        "method": "plan.preview_column",
                        "mapping_id": mapping_id,
                        "layer": "A_RAW",
                        "rows": ordinals,
                    }),
                    crucible_core::timefmt::now_unix_ms(),
                )
                .actor(actor.into()),
            )?;
        }
        Ok(answer)
    }

    /// `plan.edit_steps`: sets the steps of one mapping of a plan that is not
    /// signed (docs/20 §7.2.3); the plan must still compile.
    fn plan_edit_steps(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::PlanPropose)?;
        let mapping_id = string_param(params, "mapping_id")?;
        let steps = Self::steps_param(params, "plan.edit_steps")?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("plan.edit_steps: steps is required")
        })?;
        let (_, _, study, mut machine) = self.gate_context(params)?;
        let answer =
            crate::gates::edit_steps(&study, &mut machine, &actor.sid, &mapping_id, steps)?;
        self.record_stage(
            actor,
            &study,
            &mut machine,
            crate::machine::Stage::Planned,
            EventKind::OverrideRecorded,
            GateId::Evaluation,
            None,
        )?;
        Ok(answer)
    }

    fn decisions_list(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        self.roles.check(&actor.sid, Capability::Board)?;
        run::find(&self.data_root, &project_id, &run_id)?;
        let run_dir = crate::run::run_dir(&self.data_root, &project_id, &run_id);
        let recorded = crate::decisions::recorded_counts(&crate::decisions::load(&run_dir)?);
        let b_dir = run_dir.join("b");
        let cache_key = format!("{project_id}|{run_id}");
        let key = crate::bview::outcomes_key(&b_dir);
        let cached = match &key {
            Some(key) => self
                .b_views
                .lock()
                .map_err(|_| {
                    CrucibleError::new(ErrorCode::Internal).with_address("decisions.list: cache")
                })?
                .decisions
                .get(&cache_key)
                .filter(|(at, _)| at == key)
                .map(|(_, patterns)| patterns.clone()),
            None => None,
        };
        let patterns_of_b: Option<Value> = match (&key, cached) {
            (_, Some(patterns)) => Some(patterns),
            (None, None) => None,
            (Some(key), None) => {
                let bytes = crate::gates::read_b_file(&b_dir, "outcomes.json")?;
                let held = crate::bview::split_pairs(bytes)?.held_only()?;
                let patterns = Value::Array(crate::decisions::open_patterns(&held));
                self.b_views
                    .lock()
                    .map_err(|_| {
                        CrucibleError::new(ErrorCode::Internal)
                            .with_address("decisions.list: cache")
                    })?
                    .decisions
                    .insert(cache_key, (key.clone(), patterns.clone()));
                Some(patterns)
            }
        };
        let (source, patterns) = match patterns_of_b {
            Some(Value::Array(patterns)) => ("gate3", patterns),
            _ => ("none_before_gate3", Vec::new()),
        };
        let open_rows: u64 = patterns.iter().filter_map(|p| p["rows"].as_u64()).sum();
        Ok(json!({
            "source": source,
            "patterns": patterns,
            "open_patterns": patterns.len(),
            "open_rows": open_rows,
            "recorded": recorded,
        }))
    }

    /// `grid.page`: one page of the data grid of a run (docs/20 §7.2.3).
    ///
    /// It returns cell values, so it needs `BOARD` and `READ_PHI`, and every
    /// page that carries rows appends one `CELL_VALUE_VIEWED` event naming the
    /// pair and the row range, never a value (H-211).
    fn grid_page(&self, actor: &Actor, params: &Value) -> Result<Value> {
        let project_id = project_of(params)?;
        let run_id = string_param(params, "run_id")?;
        self.roles.check(&actor.sid, Capability::Board)?;
        self.roles.check(&actor.sid, Capability::ReadPhi)?;
        run::find(&self.data_root, &project_id, &run_id)?;
        let b_dir = crate::run::run_dir(&self.data_root, &project_id, &run_id).join("b");
        let no_b = || {
            CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("grid.page: the run has no transformed rows yet (GATE 3)")
        };
        let key = crate::bview::outcomes_key(&b_dir).ok_or_else(no_b)?;
        let wanted = optional_string(params, "pair").map(|name| name.replace("->", "→"));
        // The pair shown last is kept parsed: the next pages read it again.
        let cached = {
            let cache = self.b_views.lock().map_err(|_| {
                CrucibleError::new(ErrorCode::Internal).with_address("grid.page: cache")
            })?;
            cache.grid.as_ref().and_then(|(at, names, outcome)| {
                let same_pair = match &wanted {
                    Some(name) => *name == outcome.pair,
                    None => names.first() == Some(&outcome.pair),
                };
                (at == &key && same_pair).then(|| (names.clone(), outcome.clone()))
            })
        };
        let (names, outcome) = match cached {
            Some(found) => found,
            None => {
                let bytes =
                    crate::gates::read_b_file(&b_dir, "outcomes.json").map_err(|_| no_b())?;
                let split = crate::bview::split_pairs(bytes)?;
                let names = split.names();
                let outcome =
                    std::sync::Arc::new(split.pair(wanted.as_deref())?.ok_or_else(|| {
                        CrucibleError::new(ErrorCode::InvalidArgument)
                            .with_address("grid.page: the pair is not in this run")
                    })?);
                // Only one parsed pair is kept, whatever the run.
                self.b_views
                    .lock()
                    .map_err(|_| {
                        CrucibleError::new(ErrorCode::Internal).with_address("grid.page: cache")
                    })?
                    .grid = Some((key, names.clone(), outcome.clone()));
                (names, outcome)
            }
        };
        let number = |name: &str| -> Result<usize> {
            match params.get(name) {
                None | Some(Value::Null) => Ok(0),
                Some(Value::Number(n)) => n.as_u64().map(|n| n as usize).ok_or_else(|| {
                    CrucibleError::new(ErrorCode::InvalidArgument).with_address(name.to_string())
                }),
                Some(Value::String(text)) => text.parse().map_err(|_| {
                    CrucibleError::new(ErrorCode::InvalidArgument).with_address(name.to_string())
                }),
                Some(_) => {
                    Err(CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address(name.to_string()))
                }
            }
        };
        let request = crate::grid::PageRequest {
            pair: optional_string(params, "pair"),
            outcome: optional_string(params, "outcome").filter(|v| v != "all"),
            reason: optional_string(params, "reason_code").filter(|v| v != "all"),
            offset: number("cursor")?,
            limit: number("limit")?,
        };
        let answer = crate::grid::page(&names, &outcome, &request)?;
        let range = match (answer["first_row"].as_u64(), answer["last_row"].as_u64()) {
            (Some(first), Some(last)) => {
                let key = format!(
                    "{}|{project_id}|{run_id}|{}",
                    actor.sid,
                    answer["pair"].as_str().unwrap_or_default()
                );
                let mut views = self.grid_views.lock().map_err(|_| {
                    CrucibleError::new(ErrorCode::Internal).with_address("grid.page: views")
                })?;
                crate::grid::coalesce(&mut views, key, first, last)
            }
            _ => None,
        };
        if let Some((first, last)) = range {
            self.append_project_event(
                &project_id,
                EventDraft::new(
                    EventKind::CellValueViewed,
                    json!({ "project": project_id, "run": run_id }),
                    json!({
                        "method": "grid.page",
                        "pair": answer["pair"],
                        "layer": "A_RAW+B",
                        "first_row": first,
                        "last_row": last,
                    }),
                    crucible_core::timefmt::now_unix_ms(),
                )
                .actor(actor.into()),
            )?;
        }
        Ok(answer)
    }

    /// The project chain of a project, opened for appending.
    fn project_chain(&self, project_id: &str) -> Result<Chain> {
        let path = self
            .data_root
            .join("projects")
            .join(project_id)
            .join("audit")
            .join("chains")
            .join("project.jsonl");
        let (chain, torn) = Chain::open(&path, ChainName::Project, project_id, "")?;
        if let Some(torn) = torn {
            // The step that was writing the torn line is repeated: the tail is
            // set aside and CHAIN_TAIL_TORN records it (docs/01 §6.2).
            let mut chain = chain;
            let draft = crucible_ledger::chain::torn_tail_draft(
                &torn,
                "project",
                crucible_core::timefmt::now_unix_ms(),
            );
            chain.append_signed(draft, &self.signing_key)?;
            return Ok(chain);
        }
        Ok(chain)
    }

    /// `key.rotate`: rotates the project data key and re-encrypts every
    /// encrypted file of the project (W6, docs/14 §4.3).
    fn key_rotate(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::KeyRotate)?;
        let project_id = project_of(params)?;
        if project::read(&self.data_root, &project_id)?.is_none() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("key.rotate: the project does not exist"));
        }
        let outcome = crate::ops::rotate_project_data_key(&self.data_root, &project_id)?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::DataKeyRotated,
                json!({ "project": project_id }),
                json!({
                    "old_fingerprint": outcome.old_fingerprint,
                    "new_fingerprint": outcome.new_fingerprint,
                    "files": outcome.files,
                    "bytes": outcome.bytes,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "old_fingerprint": outcome.old_fingerprint,
            "new_fingerprint": outcome.new_fingerprint,
            "files": outcome.files,
            "bytes": outcome.bytes,
            "event_id": event.event_id,
        }))
    }

    /// `backup.create`: writes a backup archive of the data root with a signed,
    /// hashed manifest and records `BACKUP_TAKEN` in each project chain (W7).
    fn backup_create(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Backup)?;
        let output = optional_string(params, "output")
            .or_else(|| optional_string(params, "archive"))
            .or_else(|| optional_string(params, "path"))
            .or_else(|| optional_string(params, "target"))
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("backup.create: output (archive path) is required")
            })?;
        let outcome =
            crate::ops::create_backup(&self.data_root, Path::new(&output), &self.signing_key)?;
        let mut projects = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.data_root.join("projects")) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    if let Some(name) = entry.file_name().to_str() {
                        projects.push(name.to_string());
                    }
                }
            }
        }
        projects.sort();
        let chain_heads: BTreeMap<String, String> = projects
            .iter()
            .filter_map(|project_id| {
                let events = crate::run::events(&self.data_root, project_id).ok()?;
                let last = events.last()?;
                Some((project_id.clone(), last.hash().ok()?.to_b3()))
            })
            .collect();
        let mut events = Vec::new();
        for project_id in &projects {
            let event = self.append_project_event(
                project_id,
                EventDraft::new(
                    EventKind::BackupTaken,
                    json!({ "project": project_id }),
                    json!({
                        "project_id": project_id,
                        "manifest_hash": outcome.manifest_hash,
                        "files": outcome.files,
                        "bytes": outcome.bytes,
                        "chain_heads": chain_heads,
                    }),
                    crucible_core::timefmt::now_unix_ms(),
                )
                .actor(actor.into()),
            )?;
            events.push(event.event_id);
        }
        Ok(json!({
            "path": outcome.path,
            "manifest_hash": outcome.manifest_hash,
            "files": outcome.files,
            "bytes": outcome.bytes,
            "events": events,
        }))
    }

    /// `backup.restore`: verifies an archive and restores it into a new folder,
    /// verifying each restored project with `audit verify` (W7).
    fn backup_restore(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Backup)?;
        let archive = optional_string(params, "archive")
            .or_else(|| optional_string(params, "source"))
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("backup.restore: archive is required")
            })?;
        let target = optional_string(params, "target")
            .or_else(|| optional_string(params, "folder"))
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("backup.restore: target is required")
            })?;
        let outcome = crate::ops::restore_backup(
            Path::new(&archive),
            Path::new(&target),
            &crucible_ledger::Actor {
                sid: actor.sid.clone(),
                name: actor.name.clone(),
            },
            Some(&self.signing_key.verifying_key()),
        )?;
        Ok(json!({
            "target": outcome.target,
            "manifest_hash": outcome.manifest_hash,
            "files": outcome.files,
            "projects": outcome.projects,
            "events": outcome.events,
        }))
    }

    /// `purge.execute`: executes the purge the close act declares once the
    /// project is `CLOSED` and the purge hold has elapsed (docs/22 §6.4-§6.5).
    fn purge_execute(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Purge)?;
        let project_id = project_of(params)?;
        let file = project::read(&self.data_root, &project_id)?.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("purge: the project does not exist")
        })?;
        if file.state != ProjectState::Closed {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("purge: the project is not CLOSED (docs/22 §6.5)"));
        }
        let act_path = self
            .data_root
            .join("projects")
            .join(&project_id)
            .join("close_act.json");
        let act_bytes = std::fs::read(&act_path).map_err(|_| {
            CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("purge: the project has no close act")
        })?;
        let act_hash = Hash::of(&act_bytes).to_b3();
        let act: Value = serde_json::from_slice(&act_bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("purge: the close act is not JSON")
        })?;
        // The act that authorises the purge is the one that was signed and
        // closed: its signature must verify and its bytes must be the act hash
        // recorded in PROJECT_CLOSED. An edited close act never purges.
        let sealed_act = manifest::from_value(&act).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("purge: the close act is not a sealed document")
        })?;
        manifest::verify(&sealed_act, &self.signing_key.verifying_key()).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address("purge: the close act signature does not verify")
        })?;
        let events = crate::run::events(&self.data_root, &project_id)?;
        let closed_event = events
            .iter()
            .rev()
            .find(|event| event.kind == EventKind::ProjectClosed)
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address("purge: the project has no PROJECT_CLOSED event")
            })?;
        let recorded_hash = closed_event
            .data
            .get("act_hash")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if recorded_hash != act_hash.as_str() {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken).with_address(
                "purge: the close act on disk is not the act that was signed and closed",
            ));
        }
        let hold_days = act
            .get("purge_hold_days")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if hold_days > 0 {
            let closed_at = closed_event.ts_unix_ms;
            if closed_at <= 0 {
                return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("purge: PROJECT_CLOSED carries no timestamp"));
            }
            let elapsed_ms = crucible_core::timefmt::now_unix_ms().saturating_sub(closed_at);
            let hold_ms = i128::from(hold_days).saturating_mul(86_400_000);
            if i128::from(elapsed_ms) < hold_ms {
                return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "purge: the purge hold of {hold_days} days after PROJECT_CLOSED has not elapsed (docs/22 §6.4)"
                    )));
            }
        }
        let outcome = crate::ops::execute_purge(&self.data_root, &project_id)?;
        crate::ops::purge_tmp(&self.data_root)?;
        let event = self.append_project_event(
            &project_id,
            EventDraft::new(
                EventKind::PurgeExecuted,
                json!({ "project": project_id }),
                json!({
                    "act_hash": outcome.act_hash,
                    "extract_purged": outcome.extract_purged,
                    "deleted_count": outcome.deleted.len(),
                    "deleted_bytes": outcome.bytes,
                    "deleted": outcome.deleted,
                }),
                crucible_core::timefmt::now_unix_ms(),
            )
            .actor(actor.into()),
        )?;
        Ok(json!({
            "project_id": project_id,
            "act_hash": outcome.act_hash,
            "extract_purged": outcome.extract_purged,
            "deleted_count": outcome.deleted.len(),
            "deleted": outcome.deleted,
            "bytes": outcome.bytes,
            "event_id": event.event_id,
        }))
    }

    /// `log.rotate`: rotates the application log now (W7).
    fn log_rotate(&self, actor: &Actor) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::ConfigChange)?;
        self.log.rotate().map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("log.rotate: the sink cannot rotate")
        })?;
        Ok(json!({ "rotated": true }))
    }

    fn append_project_event(
        &self,
        project_id: &str,
        draft: EventDraft,
    ) -> Result<crucible_ledger::Event> {
        // Two requests of the same project may end at once: the chain is read,
        // extended and written by one of them at a time.
        static APPEND: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = APPEND
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut draft = draft;
        if let Some(stamp) = ACT_REAUTH.with(|slot| slot.borrow().clone()) {
            if draft.data.is_null() {
                draft.data = json!({});
            }
            if let Some(data) = draft.data.as_object_mut() {
                data.insert("reauth".to_string(), stamp);
            }
        }
        if let Some(stamp) = ACT_PERSONAL.with(|slot| slot.borrow().clone()) {
            if draft.data.is_null() {
                draft.data = json!({});
            }
            if let Some(data) = draft.data.as_object_mut() {
                data.insert("personal_signature".to_string(), stamp);
            }
        }
        let mut chain = self.project_chain(project_id)?;
        let event = chain.append_signed(draft, &self.signing_key)?;
        if let Some(head) = chain.head() {
            if let Ok(state) = self.state.lock() {
                let _ = state.set_chain_head(&head.chain, head.seq, &head.head.to_b3());
            }
        }
        Ok(event)
    }

    /// The path of the next artifact of a kind: `<n>.json`, `n` from 1 with no
    /// gaps. The file name carries the sequence; the manifest does not, so two
    /// runs of the same assertions produce byte-identical manifests.
    fn next_artifact_path(&self, project_id: &str, kind: &str) -> Result<PathBuf> {
        let directory = self.data_root.join("projects").join(project_id).join(kind);
        std::fs::create_dir_all(&directory)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("artifact directory"))?;
        let mut next = 1u64;
        if let Ok(entries) = std::fs::read_dir(&directory) {
            for entry in entries.flatten() {
                if let Some(stem) = entry.path().file_stem().and_then(|s| s.to_str()) {
                    if let Ok(value) = stem.parse::<u64>() {
                        next = next.max(value + 1);
                    }
                }
            }
        }
        Ok(directory.join(format!("{next}.json")))
    }
}

impl From<&Actor> for crucible_ledger::Actor {
    fn from(actor: &Actor) -> Self {
        crucible_ledger::Actor {
            sid: actor.sid.clone(),
            name: actor.name.clone(),
        }
    }
}

/// The `priority` parameter of a study: 1 (highest) to 9 (docs/24 §3.1).
fn portfolio_priority(params: &Value) -> Result<Option<u8>> {
    match params.get("priority") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|priority| (1..=9).contains(priority))
            .map(|priority| Some(priority as u8))
            .ok_or_else(|| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("priority: an integer from 1 (highest) to 9")
            }),
    }
}

fn project_of(params: &Value) -> Result<String> {
    let project = params
        .get("project_id")
        .and_then(Value::as_str)
        .ok_or_else(|| CrucibleError::new(ErrorCode::InvalidArgument).with_address("project_id"))?
        .to_string();
    validate_project_id(&project)?;
    Ok(project)
}

/// A required string parameter.
fn string_param(params: &Value, name: &str) -> Result<String> {
    params
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address(format!("{name}: it is required"))
        })
}

/// An optional string parameter.
fn optional_string(params: &Value, name: &str) -> Option<String> {
    params.get(name).and_then(Value::as_str).map(str::to_string)
}

/// A required path parameter.
fn path_param(params: &Value, name: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(string_param(params, name)?))
}

/// The digest of each identity's record of what was written, and the root over
/// both (docs/22 §3, §6.1, docs/20 §8.1).
///
/// This build writes no `project/ledger/<identity>/manifest.json` — the ledger
/// of docs/22 §3 belongs to a later block (IMPLEMENTATION_NOTES.md D-236) — so
/// the act binds the record the engine does write: the manifests of the
/// packages of each identity (`crucible_manifest.json`, docs/20 §11.4), which
/// name every file, its digest and the root the load was built from. The digest
/// of an identity is the Merkle root over the digests of its manifests in name
/// order; the `root` is the Merkle root over the identity roots. No field is
/// filled with a hash of a file nobody wrote.
fn ledger_digests(
    study: &crate::gates::Study,
) -> Result<std::collections::BTreeMap<String, String>> {
    let mut out = std::collections::BTreeMap::new();
    let mut identity_roots: Vec<(String, crucible_core::hash::Hash)> = Vec::new();
    for identity in ["prod", "test"] {
        let directory = study.run_dir.join("package").join(identity);
        let mut leaves: Vec<crucible_core::hash::Hash> = Vec::new();
        collect_manifests(&directory, &mut leaves)?;
        if leaves.is_empty() {
            continue;
        }
        leaves.sort();
        let root = crucible_pipeline::gate4::lineage::merkle_root(&leaves);
        out.insert(identity.to_string(), root.to_b3());
        identity_roots.push((identity.to_string(), root));
    }
    identity_roots.sort_by(|left, right| left.0.cmp(&right.0));
    let root = crucible_pipeline::gate4::lineage::merkle_root(
        &identity_roots
            .iter()
            .map(|(_, hash)| *hash)
            .collect::<Vec<_>>(),
    );
    out.insert("root".to_string(), root.to_b3());
    Ok(out)
}

/// Every `crucible_manifest.json` under a package directory, by digest.
fn collect_manifests(directory: &Path, leaves: &mut Vec<crucible_core::hash::Hash>) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_manifests(&path, leaves)?;
        } else if path
            .file_name()
            .is_some_and(|name| name == "crucible_manifest.json")
        {
            let bytes = std::fs::read(&path).map_err(|_| {
                CrucibleError::new(ErrorCode::Io)
                    .with_address("close: a package manifest cannot be read")
            })?;
            leaves.push(crucible_core::hash::Hash::of(&bytes));
        }
    }
    Ok(())
}

/// The digest of the **content** of the loss and exclusion register
/// (docs/23 §7, docs/22 §6.2 criterion 10): the columns of A the plan drops,
/// with their reason code, their outcome, their triage class and the digest of
/// their proof, exactly as the signed plan declares them, in JCS.
///
/// This build does not yet write the `crucible.loss_register.v1` document
/// (IMPLEMENTATION_NOTES.md D-236), so the act binds what the register has to
/// carry, derived from the signed plan, instead of a hash of a file nobody
/// wrote.
fn loss_register_digest(study: &crate::gates::Study) -> Option<String> {
    let text = std::fs::read_to_string(study.run_dir.join("plan.json")).ok()?;
    let plan: Value = serde_json::from_str(&text).ok()?;
    let mut entries: Vec<Value> = Vec::new();
    for object in plan.get("objects")?.as_array()? {
        for pair in object.get("pairs")?.as_array()? {
            let pair_name = pair.get("pair").and_then(Value::as_str).unwrap_or_default();
            for dropped in pair.get("dropped")?.as_array()? {
                entries.push(json!({
                    "pair": pair_name,
                    "source": dropped.get("source"),
                    "reason_code": dropped.get("reason_code"),
                    "outcome": dropped.get("outcome"),
                    "triage": dropped.get("triage"),
                    "proof_hash": dropped.get("proof_hash"),
                }));
            }
        }
    }
    entries.sort_by(|left, right| {
        left.to_string()
            .as_bytes()
            .cmp(right.to_string().as_bytes())
    });
    let bytes = crucible_core::jcs::jcs(&Value::Array(entries)).ok()?;
    Some(crucible_core::hash::Hash::of(&bytes).to_b3())
}

/// The digest of the legacy audit archive (docs/23 §6, docs/22 §6.2 criterion
/// 11).
///
/// **It is absent in this build.** The certified `crucible.audit_archive.v1`
/// — the legacy audit trail with its join-key index — is not written: there is
/// no `archive.write` method and no `AUDIT_ARCHIVED` event
/// (IMPLEMENTATION_NOTES.md D-236). The extract of A carries the ODM
/// `AuditRecord` **counts** in its manifest and no copy of the trail, so there
/// is no artifact whose digest the act could bind, and the field stays `null`
/// instead of naming a hash of something nobody wrote.
fn audit_archive_digest() -> Option<String> {
    None
}

/// The estimated size of A (GATE 0 #14): the size of every regular file of the
/// declared source directory.
///
/// Only sizes are read: **no byte of A is read** before GATE 0 is green
/// (H-178). The second value says whether the declared source cannot be listed.
fn source_estimate(config: &Config) -> (Option<u64>, bool) {
    let Some(path) = config.source.path.as_ref() else {
        return (None, false);
    };
    // A `generic_csv` source may be one file: a CSV or a workbook.
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.is_file() {
            return (Some(meta.len()), false);
        }
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return (None, true);
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    (Some(total), false)
}

/// The source fingerprint recorded at GATE 1: row counts per table and the
/// digest of every package file (docs/04 §1.0.3, H-187).
fn fingerprint_hash(manifest: &ExtractManifest) -> Result<Hash> {
    let files: Vec<Value> = manifest
        .source
        .package_files
        .iter()
        .map(|file| json!({ "path": file.path, "plain_b3": file.plain_b3 }))
        .collect();
    let value = json!({
        "rows": manifest.source.fingerprint_rows,
        "files": files,
    });
    let bytes = crucible_core::jcs::jcs(&value)
        .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("source fingerprint"))?;
    Ok(Hash::of(&bytes))
}

/// What a GATE 0 run wrote.
struct Gate0Outcome {
    manifest: PreflightManifest,
    sealed: crucible_ledger::Sealed,
    path: PathBuf,
    event_id: String,
}

/// What a refused GATE 0 reports in the JSON-RPC error data: the blocking
/// assertions that failed, by number and stable name, and one English sentence
/// naming them. No observed value is included.
struct Gate0Failure {
    detail: String,
    failed: Vec<RpcFailedAssertion>,
}

impl Gate0Failure {
    fn of(manifest: &PreflightManifest) -> Gate0Failure {
        let failed: Vec<RpcFailedAssertion> = manifest
            .assertions
            .iter()
            .filter(|assertion| assertion.blocking && assertion.status == preflight::Status::Fail)
            .map(|assertion| RpcFailedAssertion {
                id: assertion.number,
                name: assertion.name.clone(),
            })
            .collect();
        let detail = if failed.is_empty() {
            "GATE 0: a blocking assertion did not pass".to_string()
        } else {
            // The cause goes with the name: a source that cannot be listed is not
            // a disk without space.
            let names: Vec<String> = manifest
                .assertions
                .iter()
                .filter(|assertion| {
                    assertion.blocking && assertion.status == preflight::Status::Fail
                })
                .map(|assertion| match assertion.detail["reason"].as_str() {
                    Some(reason) => {
                        format!("#{} {} ({reason})", assertion.number, assertion.name)
                    }
                    None => format!("#{} {}", assertion.number, assertion.name),
                })
                .collect();
            format!(
                "GATE 0: {} blocking assertion{} failed: {}",
                failed.len(),
                if failed.len() == 1 { "" } else { "s" },
                names.join(", ")
            )
        };
        Gate0Failure { detail, failed }
    }
}

/// Loads `roles.toml` from under the data root; an absent file means that
/// nobody holds any role (docs/14 §1.3: being the host account grants no role).
pub fn load_roles(data_root: &Path) -> Result<Roles> {
    let path = data_root.join("config").join("roles.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => Roles::from_toml(&text),
        Err(_) => Ok(Roles::empty()),
    }
}

impl Response {
    /// Records the method that was not found, for the log.
    fn with_method(self, method: &str) -> Response {
        let _ = method;
        self
    }
}

/// The `preflight` and `audit verify` results, for the CLI's JSON output.
pub fn manifest_of(value: &Value) -> Option<PreflightManifest> {
    serde_json::from_value(value.get("manifest")?.clone()).ok()
}

/// The audit verification of a result, for the CLI's JSON output.
pub fn report_of(value: &Value) -> Option<AuditVerification> {
    serde_json::from_value(value.get("report")?.clone()).ok()
}

/// Hash of an artifact path, for the log.
pub fn hash_of_bytes(bytes: &[u8]) -> Hash {
    Hash::of(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{BitLocker, Probes, SignatureProfile, Wer};
    use crucible_core::log::MemorySink;

    struct TestProbes;

    impl Probes for TestProbes {
        fn data_root_is_synced(&self, _data_root: &str) -> bool {
            false
        }
        fn bitlocker(&self, _data_root: &str) -> BitLocker {
            BitLocker::Encrypted
        }
        fn signature_profile(&self, _publisher: Option<&str>) -> SignatureProfile {
            SignatureProfile::Unsigned
        }
        fn wer(&self, _executables: &[String]) -> Wer {
            Wer::Disabled
        }
        fn free_bytes(&self, _path: &str) -> Option<u64> {
            Some(1 << 40)
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("crucible-host-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn make_host(root: &Path, roles_toml: Option<&str>) -> Host {
        if let Some(text) = roles_toml {
            let directory = root.join("config");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("roles.toml"), text).unwrap();
        }
        let mut config = Config::default();
        config.runtime.security.allow_dev_unsigned = true;
        config.runtime.security.reauth_bypass_for_tests = true;
        config.runtime.data_root = root.to_string_lossy().to_string();
        Host::new(
            config,
            root.to_path_buf(),
            Arc::new(TestProbes),
            Arc::new(MemorySink::new()),
        )
        .unwrap()
    }

    const OPERATOR: &str = r#"
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-1-1001"
roles = ["Operator"]
"#;

    const AUDITOR: &str = r#"
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-1-1002"
roles = ["Auditor"]
"#;

    fn actor(sid: &str) -> Actor {
        Actor {
            sid: sid.to_string(),
            name: format!("DOM\\{sid}"),
        }
    }

    #[test]
    fn session_hello_reports_the_actor_read_from_the_pipe() {
        let root = scratch("hello");
        let host = make_host(&root, Some(OPERATOR));
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "session.hello", json!({})),
        );
        let result = response.result.expect("a result");
        assert_eq!(result["actor"]["sid"], json!("S-1-5-21-1-1001"));
        assert_eq!(result["roles"], json!(["Operator"]));
        assert_eq!(result["signature_profile"], json!("dev_unsigned"));
        assert_eq!(
            result["engine_version"],
            json!(crucible_core::ENGINE_VERSION)
        );
    }

    #[test]
    fn preflight_needs_the_run_capability() {
        let root = scratch("capability");
        let host = make_host(&root, Some(AUDITOR));
        let response = host.dispatch(
            &actor("S-1-5-21-1-1002"),
            &Request::new(1, "preflight.run", json!({ "project_id": "prj_xp-301" })),
        );
        let error = response.error.expect("an error");
        assert_eq!(error.data.exit_code, 7);
        assert_eq!(error.data.reason_code.as_deref(), Some("CAPABILITY_DENIED"));
    }

    #[test]
    fn preflight_writes_a_sealed_manifest_and_an_event() {
        let root = scratch("preflight");
        let host = make_host(&root, Some(OPERATOR));
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "preflight.run", json!({ "project_id": "prj_xp-301" })),
        );
        let result = response.result.expect("a result");
        assert!(result["manifest_hash"].as_str().unwrap().starts_with("b3:"));
        assert_eq!(result["event_id"], json!("evt_project-1"));
        let path = PathBuf::from(result["path"].as_str().unwrap());
        assert!(path.exists());
        let manifest = manifest_of(&result).expect("a manifest");
        assert_eq!(manifest.schema, preflight::PREFLIGHT_SCHEMA);
        assert!(manifest.is_green());

        // The chain has the event, with the actor read from the pipe.
        let chain_file = root
            .join("projects")
            .join("prj_xp-301")
            .join("audit")
            .join("chains")
            .join("project.jsonl");
        let bytes = std::fs::read(&chain_file).unwrap();
        let event = crucible_ledger::Event::from_line(
            &bytes[..bytes.iter().position(|b| *b == b'\n').unwrap()],
        )
        .unwrap();
        assert_eq!(event.kind, EventKind::PreconditionChecked);
        assert_eq!(event.actor.unwrap().sid, "S-1-5-21-1-1001");
        assert_eq!(event.gate, Some(GateId::Preconditions));
    }

    #[test]
    fn two_preflights_write_byte_identical_manifests() {
        let root = scratch("determinism");
        let host = make_host(&root, Some(OPERATOR));
        let first = host
            .dispatch(
                &actor("S-1-5-21-1-1001"),
                &Request::new(1, "preflight.run", json!({ "project_id": "prj_xp-301" })),
            )
            .result
            .expect("a result");
        let second = host
            .dispatch(
                &actor("S-1-5-21-1-1001"),
                &Request::new(2, "preflight.run", json!({ "project_id": "prj_xp-301" })),
            )
            .result
            .expect("a result");
        assert_ne!(first["path"], second["path"]);
        let a = std::fs::read(PathBuf::from(first["path"].as_str().unwrap())).unwrap();
        let b = std::fs::read(PathBuf::from(second["path"].as_str().unwrap())).unwrap();
        assert_eq!(a, b, "two runs must produce byte-identical manifests");
        // The events differ: they carry time and their position in the chain.
        assert_eq!(first["event_id"], json!("evt_project-1"));
        assert_eq!(second["event_id"], json!("evt_project-2"));
    }

    #[test]
    fn audit_verify_needs_the_audit_capability_and_writes_a_report() {
        let root = scratch("audit");
        // docs/03 §12.3: AUDIT_VERIFY is held by the four roles, so a SID with
        // no role is the one that is refused.
        let host = make_host(&root, Some(OPERATOR));
        let denied = host.dispatch(
            &actor("S-1-5-21-9-9999"),
            &Request::new(1, "audit.verify", json!({ "project_id": "prj_xp-301" })),
        );
        assert_eq!(denied.error.expect("an error").data.exit_code, 7);

        // The project exists once its chain does; a preflight records its
        // first event and the sealed manifest audit.verify checks.
        let preflight = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "preflight.run", json!({ "project_id": "prj_xp-301" })),
        );
        assert!(
            preflight.error.is_none(),
            "preflight: {:?}",
            preflight.error
        );

        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(2, "audit.verify", json!({ "project_id": "prj_xp-301" })),
        );
        let result = response.result.expect("a result");
        let report = report_of(&result).expect("a report");
        assert!(report.is_ok());
        assert_eq!(report.schema, audit::AUDIT_VERIFICATION_SCHEMA);
    }

    #[test]
    fn an_unknown_method_is_refused() {
        let root = scratch("unknown");
        let host = make_host(&root, Some(OPERATOR));
        // `load.start` arrives with GATE 5 (Phase 7); a method that no phase
        // has opened yet is refused as unknown.
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "load.start", json!({})),
        );
        assert_eq!(
            response.error.expect("an error").code,
            CODE_METHOD_NOT_FOUND
        );
    }

    #[test]
    fn an_invalid_project_id_is_refused() {
        let root = scratch("project-id");
        let host = make_host(&root, Some(OPERATOR));
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "preflight.run", json!({ "project_id": "XP-301" })),
        );
        assert_eq!(
            response.error.expect("an error").code,
            crate::rpc::CODE_APPLICATION
        );
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "preflight.run", json!({})),
        );
        assert_eq!(
            response.error.expect("an error").code,
            crate::rpc::CODE_APPLICATION
        );
    }

    #[test]
    fn the_actor_cannot_be_typed_in_the_message() {
        // The parameters carry no actor field: adding one changes nothing.
        let root = scratch("no-actor");
        let host = make_host(&root, Some(OPERATOR));
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(
                1,
                "preflight.run",
                json!({ "project_id": "prj_xp-301", "actor": { "sid": "S-1-5-21-9-9999" } }),
            ),
        );
        let result = response.result.expect("a result");
        let chain_file = root
            .join("projects")
            .join("prj_xp-301")
            .join("audit")
            .join("chains")
            .join("project.jsonl");
        let bytes = std::fs::read(&chain_file).unwrap();
        let event = crucible_ledger::Event::from_line(
            &bytes[..bytes.iter().position(|b| *b == b'\n').unwrap()],
        )
        .unwrap();
        assert_eq!(event.actor.unwrap().sid, "S-1-5-21-1-1001");
        let _ = result;
    }

    #[test]
    fn without_roles_toml_nobody_holds_anything() {
        let root = scratch("no-roles");
        let host = make_host(&root, None);
        assert!(host.roles.is_empty());
        let response = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(1, "preflight.run", json!({ "project_id": "prj_xp-301" })),
        );
        assert_eq!(response.error.expect("an error").data.exit_code, 7);
    }

    #[test]
    fn a_gate0_failure_names_the_blocking_assertions_that_failed() {
        let manifest = PreflightManifest {
            schema: preflight::PREFLIGHT_SCHEMA.to_string(),
            engine_version: crate::ENGINE_VERSION.to_string(),
            project_id: "prj_xp-301".to_string(),
            gate: GateId::Preconditions,
            scope: "project".to_string(),
            profile: "dev_unsigned".to_string(),
            assertions: vec![
                preflight::Assertion {
                    number: 2,
                    name: "bitlocker_volume_encrypted".to_string(),
                    status: preflight::Status::Fail,
                    blocking: true,
                    detail: json!({}),
                },
                preflight::Assertion {
                    number: 5,
                    name: "project_key_unwrapped".to_string(),
                    status: preflight::Status::Pass,
                    blocking: true,
                    detail: json!({}),
                },
                preflight::Assertion {
                    number: 14,
                    name: "source_size_estimate".to_string(),
                    status: preflight::Status::Fail,
                    blocking: false,
                    detail: json!({}),
                },
            ],
            result: preflight::Status::Fail,
            exit_code: 8,
            reason_code: Some(ReasonCode::PreconditionFailed),
            config_hash: Hash::of(b"config"),
            data_root: String::new(),
        };
        let failure = Gate0Failure::of(&manifest);
        assert_eq!(
            failure.failed,
            vec![RpcFailedAssertion {
                id: 2,
                name: "bitlocker_volume_encrypted".to_string(),
            }],
            "only the blocking failed assertions are listed"
        );
        assert_eq!(
            failure.detail,
            "GATE 0: 1 blocking assertion failed: #2 bitlocker_volume_encrypted"
        );
    }

    const INTEGRITY_ROLES: &str = r#"
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-1-1001"
roles = ["Supervisor", "Release"]
"#;

    #[test]
    fn signoff_attach_hashes_the_document_and_refuses_a_wrong_declared_hash() {
        let root = scratch("signoff-hash");
        let host = make_host(&root, Some(INTEGRITY_ROLES));
        let document = root.join("evidence.txt");
        std::fs::write(&document, b"the signed evidence").unwrap();
        let wrong = Hash::of(b"another document").to_b3();
        let refused = host.dispatch(
            &actor("S-1-5-21-1-1001"),
            &Request::new(
                1,
                "signoff.attach",
                json!({
                    "project_id": "prj_w0",
                    "role": "sponsor_qa",
                    "reference": "UAT-1",
                    "document_path": document.to_string_lossy(),
                    "document_hash": wrong,
                }),
            ),
        );
        let error = refused.error.expect("a wrong declared hash is refused");
        assert_eq!(error.data.reason_code.as_deref(), Some("HASH_MISMATCH"));
        let right = Hash::of(b"the signed evidence").to_b3();
        let answer = host
            .dispatch(
                &actor("S-1-5-21-1-1001"),
                &Request::new(
                    2,
                    "signoff.attach",
                    json!({
                        "project_id": "prj_w0",
                        "role": "sponsor_qa",
                        "reference": "UAT-1",
                        "document_path": document.to_string_lossy(),
                        "document_hash": right,
                    }),
                ),
            )
            .result
            .expect("the right hash attaches");
        assert_eq!(answer["document_hash"], json!(right));
        let archived: Vec<_> = std::fs::read_dir(root.join("projects/prj_w0/signoffs"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(archived.len(), 1, "the evidence document is archived");
    }

    #[test]
    fn the_close_act_refuses_the_same_actor_unless_the_test_flag_is_set() {
        let root = scratch("close-same-actor");
        let host = make_host(&root, Some(INTEGRITY_ROLES));
        let project_id = "prj_w0";
        let actor = actor("S-1-5-21-1-1001");
        host.append_project_event(
            project_id,
            EventDraft::new(
                EventKind::CloseActSigned,
                json!({ "project": project_id }),
                json!({ "role": "Supervisor", "signatures": 1 }),
                1_765_010_040_000,
            ),
        )
        .unwrap();
        let directory = root.join("projects").join(project_id);
        std::fs::create_dir_all(&directory).unwrap();
        let bytes = b"{\"sequence\":1}";
        std::fs::write(directory.join("close_act.json"), bytes).unwrap();
        let hash = Hash::of(bytes).to_b3();
        let refused = host
            .sign_the_act_again(&actor, project_id, &directory, &hash, Some(&actor.sid))
            .expect_err("one identity cannot sign both approvals");
        assert_eq!(
            refused.reason_code,
            Some(ReasonCode::SameActorBothApprovals)
        );
        assert!(refused
            .address
            .unwrap_or_default()
            .contains("two identities"));
        // The explicit test flag allows it and the answer declares it.
        let mut test_host = host;
        test_host
            .config
            .runtime
            .security
            .allow_single_identity_close_for_tests = true;
        let allowed = test_host
            .sign_the_act_again(&actor, project_id, &directory, &hash, Some(&actor.sid))
            .expect("the test flag allows one identity");
        assert_eq!(allowed["same_actor_both_approvals"], json!(true));
        assert_eq!(allowed["single_identity_test_mode"], json!(true));
    }
}
