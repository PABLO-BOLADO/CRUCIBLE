//! The CRUCIBLE command line (docs/14 §1, docs/15 §2).
//!
//! Phase 0 exposed **only** `preflight` and `audit verify` (H-50); Phase 2
//! adds the project, extract, run, contract and `goto` commands of the single
//! CLI table of docs/14 §1. Every other command arrives with the phase that
//! needs it.
//!
//! * The CLI is a **client of the named pipe** of the engine host, the same as
//!   the UI: it runs nothing in process and passes no keys (docs/01 §3.7).
//! * **There is no `--actor`**: the actor is the Windows account of the client
//!   process, which the host reads from the pipe (docs/14 §1.2).
//! * **If no host is listening**, the CLI starts it as a detached process and
//!   connects to it; the host keeps running when every client closes
//!   (docs/14 §1.2, H-174). The host finds its own configuration through
//!   `--config`, `CRUCIBLE_CONFIG` or the layout next to the executable; the
//!   `--config` of `project create` and `extract` is the **project's**
//!   configuration (docs/14 §1).
//! * Every command emits JSON on stdout with `--json`, with the same schema as
//!   the `result` of the JSON-RPC method (docs/14 §1.2).
//! * Before sending anything, the client verifies the server
//!   (`GetNamedPipeServerProcessId` and the image of that process, docs/20
//!   §7.1).

#![deny(unsafe_code)]

use clap::{Parser, Subcommand};
use crucible_core::taxonomy::ExitCode;
use crucible_engine::pipe::ClientPipe;
use crucible_engine::rpc::{self, Request, Response};
use crucible_engine::PIPE_NAME;
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "crucible",
    version,
    about = "CRUCIBLE: a deterministic, auditable migration factory",
    long_about = "Phase 2 surface (docs/15 §2): project, run, extract, contract and address commands, project-level GATE 0 and audit verification."
)]
struct Cli {
    /// Emit the JSON of the method result on stdout (docs/14 §1.2).
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// GATE 0: project level, or run level with `--run` (docs/04 GATE 0).
    Preflight {
        /// Project the assertions are evaluated for.
        #[arg(long)]
        project: String,
        /// Run, for the run-level assertions (#6, #9, #10, #15, #16).
        #[arg(long)]
        run: Option<String>,
    },
    /// Verify chains, anchors and signatures (docs/14 §1).
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    /// The project (docs/22 §1).
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// GATE 1: the extract, index and profiles of A (docs/04 §1).
    Extract {
        /// Project the extract belongs to.
        #[arg(long)]
        project: String,
        /// The project's configuration file.
        #[arg(long)]
        config: String,
        /// The extract this one replaces: the diff by key is written with it.
        #[arg(long)]
        previous: Option<String>,
    },
    /// The runs of a project.
    Runs {
        /// Project to list.
        #[arg(long)]
        project: String,
    },
    /// The run (docs/22 §2).
    Run {
        #[command(subcommand)]
        command: RunCommand,
    },
    /// The contract of each identity (docs/05 §1).
    Contract {
        #[command(subcommand)]
        command: ContractCommand,
    },
    /// An address from `--addr` or `--key` inside the run's extract.
    Goto {
        /// Project the run belongs to.
        #[arg(long)]
        project: String,
        /// The run, which pins the extract.
        #[arg(long)]
        run: String,
        /// `DM!C3105` or `b3:…/DM!C3105`.
        #[arg(long)]
        addr: Option<String>,
        /// `<object>.<Column>=<literal>`.
        #[arg(long)]
        key: Option<String>,
        /// The identity's remote id; needs the ledger (Phase 7).
        #[arg(long)]
        remote_id: Option<String>,
    },
    /// Rotate the project data key and re-encrypt its files (W6).
    Key {
        #[command(subcommand)]
        command: KeyCommand,
    },
    /// Backup and restore of a data root (W7).
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
    /// Execute the purge the close act declares (W7).
    Purge {
        /// Project to purge.
        #[arg(long)]
        project: String,
    },
    /// Rotate the application log (W7).
    Log {
        #[command(subcommand)]
        command: LogCommand,
    },
    /// One step of a run through the gates (docs/04, docs/22 §2). The human
    /// steps still need a person with their role: sign-off 1, sign-off 2 and
    /// the cutover go/no-go are signed by the caller's own account.
    Gate {
        #[command(subcommand)]
        command: GateCommand,
    },
    /// The evidence sign-off 1 requires (docs/04 §2.16).
    Evidence {
        #[command(subcommand)]
        command: EvidenceCommand,
    },
    /// The portfolio of the installation (docs/24 §10).
    Portfolio {
        #[command(subcommand)]
        command: PortfolioCommand,
    },
    /// Personal signing keys of the sign-offs (docs/14 §1.3).
    Signer {
        #[command(subcommand)]
        command: SignerCommand,
    },
}

/// A run of a project: the two arguments every gate step takes.
#[derive(clap::Args, Debug)]
struct RunRef {
    /// Project the run belongs to.
    #[arg(long)]
    project: String,
    /// The run.
    #[arg(long)]
    run: String,
}

#[derive(Subcommand, Debug)]
enum GateCommand {
    /// GATE 2: run-level GATE 0, then the plan.
    Plan(RunRef),
    /// Sign-off 1 of the plan (Supervisor).
    Signoff1 {
        #[command(flatten)]
        run: RunRef,
        /// The hash of the plan being signed, as `gate plan` printed it.
        #[arg(long)]
        plan_hash: String,
    },
    /// GATE 3: the transformation and the two auditors.
    Transform(RunRef),
    /// GATE 4: the checks of B.
    Check(RunRef),
    /// GATE 4.5: the rehearsal in the test identity and its readback.
    Rehearse(RunRef),
    /// Sign-off 2 with the loss register (Release).
    Signoff2(RunRef),
    /// The cutover declaration and go/no-go (Release). The declaration is a
    /// JSON file with `freeze_declared_by`, `freeze_reference`, `window_from`,
    /// `window_to`, `go` and the other fields of docs/22 §3.
    Cutover {
        #[command(flatten)]
        run: RunRef,
        /// The declaration file.
        #[arg(long)]
        declaration: String,
    },
    /// GATE 5: the load into the production identity.
    Load(RunRef),
    /// GATE 5.5: the readback of production.
    Verify(RunRef),
    /// The final report of the run.
    Report(RunRef),
    /// Closes the run.
    Close(RunRef),
}

#[derive(Subcommand, Debug)]
enum EvidenceCommand {
    /// The evidence items sign-off 1 requires for a plan.
    Required {
        #[command(flatten)]
        run: RunRef,
        /// The plan.
        #[arg(long)]
        plan_hash: String,
    },
    /// Acknowledge one required evidence item (Supervisor).
    Ack {
        #[command(flatten)]
        run: RunRef,
        /// The plan.
        #[arg(long)]
        plan_hash: String,
        /// The item, as `evidence required` listed it.
        #[arg(long)]
        item: String,
        /// Its hash, as `evidence required` listed it.
        #[arg(long)]
        evidence_hash: String,
    },
}

#[derive(Subcommand, Debug)]
enum PortfolioCommand {
    /// Enqueue an existing project as a study.
    Add {
        /// The study's project.
        #[arg(long)]
        project: String,
        /// 1 (highest) to 9; 5 when omitted.
        #[arg(long)]
        priority: Option<u8>,
        /// The wave it belongs to.
        #[arg(long)]
        wave: Option<String>,
    },
    /// The studies and their derived state; exceptions only with `--blocked`.
    Status {
        /// Only the studies that need a person.
        #[arg(long)]
        blocked: bool,
        /// Only one wave.
        #[arg(long)]
        wave: Option<String>,
    },
    /// The dry schedule: queue order, cutovers in the horizon, conflicts.
    Plan {
        /// Days ahead (default 30).
        #[arg(long)]
        horizon_days: Option<u64>,
    },
    /// Change a study's queue fields, a capacity key or a wave window.
    Set {
        /// The study, for its queue fields.
        #[arg(long)]
        project: Option<String>,
        /// 1 (highest) to 9.
        #[arg(long)]
        priority: Option<u8>,
        /// The wave.
        #[arg(long)]
        wave: Option<String>,
        /// `<project>:<state>`; repeat it for several. Replaces the list.
        #[arg(long)]
        depends_on: Vec<String>,
        /// `YYYY-MM-DD`.
        #[arg(long)]
        target_cutover: Option<String>,
        /// Put the study on hold, with the reason.
        #[arg(long, conflicts_with = "release")]
        hold: Option<String>,
        /// Release the hold.
        #[arg(long)]
        release: bool,
        /// `<key>=<value>`; repeat it for several.
        #[arg(long)]
        capacity: Vec<String>,
        /// `<wave>=<from>..<to>`, dates `YYYY-MM-DD`.
        #[arg(long)]
        wave_window: Option<String>,
    },
    /// The signed portfolio report of a period.
    Report {
        /// First day, `YYYY-MM-DD`.
        #[arg(long)]
        from: Option<String>,
        /// Last day, `YYYY-MM-DD`.
        #[arg(long)]
        to: Option<String>,
    },
    /// Start the scheduler. This build has none and refuses it.
    Run,
}

#[derive(Subcommand, Debug)]
enum SignerCommand {
    /// Print the public key of your personal signing key, creating it in your
    /// Windows profile the first time. A Supervisor enrols what it prints.
    Key,
    /// Whether your account has an enrolled key.
    Status,
    /// Enrol a person's public key (Supervisor).
    Enroll {
        /// The person's Windows SID.
        #[arg(long)]
        sid: String,
        /// The person's `DOMAIN\user`.
        #[arg(long)]
        name: String,
        /// The public key `crucible signer key` printed (base64url).
        #[arg(long)]
        public_key: String,
    },
}

#[derive(Subcommand, Debug)]
enum KeyCommand {
    /// Rotate the project's data key and re-encrypt its files.
    Rotate {
        /// Project whose key is rotated.
        #[arg(long)]
        project: String,
    },
}

#[derive(Subcommand, Debug)]
enum BackupCommand {
    /// Write a backup archive with a hashed manifest.
    Create {
        /// Archive file to write.
        #[arg(long)]
        output: String,
    },
    /// Restore a backup archive into a new folder and verify it.
    Restore {
        /// Archive file to restore.
        #[arg(long)]
        archive: String,
        /// New folder to restore into.
        #[arg(long)]
        target: String,
    },
}

#[derive(Subcommand, Debug)]
enum LogCommand {
    /// Rotate the application log now.
    Rotate,
}

#[derive(Subcommand, Debug)]
enum AuditCommand {
    /// Verify the audit chains, the external anchors and the signatures.
    Verify {
        /// Project to verify.
        #[arg(long)]
        project: String,
    },
}

#[derive(Subcommand, Debug)]
enum ProjectCommand {
    /// Create the project and record its declarations in `project.json`.
    Create {
        /// Project identifier, `prj_<name>`.
        #[arg(long)]
        project: String,
        /// The project's configuration file.
        #[arg(long)]
        config: String,
    },
    /// Sign the close act of the project (docs/22 §6).
    Close {
        /// Project to close.
        #[arg(long)]
        project: String,
        /// The correction window of the purge hold, in days (default 30).
        #[arg(long)]
        correction_window_days: Option<u32>,
        /// Keep the extract after the purge hold. The first signature needs
        /// this or `--purge-extract`.
        #[arg(long, conflicts_with = "purge_extract")]
        retain_extract: bool,
        /// Purge the extract after the purge hold.
        #[arg(long)]
        purge_extract: bool,
        /// Why the records of the rehearsals stay in the test destination. The
        /// first signature needs it when a run was rehearsed.
        #[arg(long)]
        test_records_reason: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum RunCommand {
    /// Create a run on an extract; the host assigns `run_<n>`.
    New {
        /// Project the run belongs to.
        #[arg(long)]
        project: String,
        /// The extract the run is pinned to.
        #[arg(long)]
        extract: String,
        /// The run whose plan and decisions this one starts from.
        #[arg(long)]
        parent_run: Option<String>,
        /// `full` or `delta`; `delta` needs the extract diff (Phase 7).
        #[arg(long)]
        scope: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum ContractCommand {
    /// Freeze the contract of each identity in the run.
    Snapshot {
        /// Project the run belongs to.
        #[arg(long)]
        project: String,
        /// The run.
        #[arg(long)]
        run: String,
    },
}

fn main() {
    let cli = Cli::parse();
    let code = run(&cli);
    std::process::exit(code);
}

fn run(cli: &Cli) -> i32 {
    if let Command::Signer {
        command: SignerCommand::Key,
    } = &cli.command
    {
        return print_own_key();
    }
    let (method, params) = match &cli.command {
        Command::Preflight { project, run } => (
            "preflight.run",
            json!({ "project_id": project, "run_id": run }),
        ),
        Command::Audit { command } => match command {
            AuditCommand::Verify { project } => ("audit.verify", json!({ "project_id": project })),
        },
        Command::Project { command } => match command {
            ProjectCommand::Create { project, config } => (
                "project.create",
                json!({ "project_id": project, "config_path": absolute(config) }),
            ),
            ProjectCommand::Close {
                project,
                correction_window_days,
                retain_extract,
                purge_extract,
                test_records_reason,
            } => (
                "project.close",
                json!({
                    "project_id": project,
                    "correction_window_days": correction_window_days,
                    // Neither flag is not a decision: the host asks for it.
                    "retain_extract": (*retain_extract || *purge_extract).then_some(*retain_extract),
                    "test_records_reason": test_records_reason,
                }),
            ),
        },
        Command::Extract {
            project,
            config,
            previous,
        } => (
            "extract.start",
            json!({
                "project_id": project,
                "config_path": absolute(config),
                "previous": previous,
            }),
        ),
        Command::Runs { project } => ("run.list", json!({ "project_id": project })),
        Command::Run { command } => match command {
            RunCommand::New {
                project,
                extract,
                parent_run,
                scope,
            } => (
                "run.create",
                json!({
                    "project_id": project,
                    "extract": extract,
                    "parent_run": parent_run,
                    "scope": scope,
                }),
            ),
        },
        Command::Contract { command } => match command {
            ContractCommand::Snapshot { project, run } => (
                "contract.snapshot",
                json!({ "project_id": project, "run_id": run }),
            ),
        },
        Command::Goto {
            project,
            run,
            addr,
            key,
            remote_id,
        } => (
            "goto",
            json!({
                "project_id": project,
                "run_id": run,
                "addr": addr,
                "key": key,
                "remote_id": remote_id,
            }),
        ),
        Command::Gate { command } => {
            let base = |run: &RunRef| json!({ "project_id": run.project, "run_id": run.run });
            match command {
                GateCommand::Plan(run) => ("gate.plan", base(run)),
                GateCommand::Signoff1 { run, plan_hash } => {
                    let mut params = base(run);
                    params["plan_hash"] = json!(plan_hash);
                    ("gate.signoff1", params)
                }
                GateCommand::Transform(run) => ("gate.transform", base(run)),
                GateCommand::Check(run) => ("gate.check", base(run)),
                GateCommand::Rehearse(run) => ("gate.rehearse", base(run)),
                GateCommand::Signoff2(run) => ("gate.signoff2", base(run)),
                GateCommand::Cutover { run, declaration } => {
                    let text = match std::fs::read_to_string(declaration) {
                        Ok(text) => text,
                        Err(_) => {
                            eprintln!("crucible: the declaration {declaration} cannot be read");
                            return ExitCode::ConfigOrArgument.code() as i32;
                        }
                    };
                    let mut params = match serde_json::from_str::<Value>(&text) {
                        Ok(value @ Value::Object(_)) => value,
                        _ => {
                            eprintln!(
                                "crucible: the declaration {declaration} is not a JSON object"
                            );
                            return ExitCode::ConfigOrArgument.code() as i32;
                        }
                    };
                    params["project_id"] = json!(run.project);
                    params["run_id"] = json!(run.run);
                    ("gate.cutover", params)
                }
                GateCommand::Load(run) => ("gate.load", base(run)),
                GateCommand::Verify(run) => ("gate.verify", base(run)),
                GateCommand::Report(run) => ("gate.report", base(run)),
                GateCommand::Close(run) => ("gate.close", base(run)),
            }
        }
        Command::Evidence { command } => match command {
            EvidenceCommand::Required { run, plan_hash } => (
                "evidence.required",
                json!({ "project_id": run.project, "run_id": run.run, "plan_hash": plan_hash }),
            ),
            EvidenceCommand::Ack {
                run,
                plan_hash,
                item,
                evidence_hash,
            } => (
                "evidence.ack",
                json!({
                    "project_id": run.project,
                    "run_id": run.run,
                    "plan_hash": plan_hash,
                    "item": item,
                    "evidence_hash": evidence_hash,
                }),
            ),
        },
        Command::Portfolio { command } => match command {
            PortfolioCommand::Add {
                project,
                priority,
                wave,
            } => (
                "portfolio.add",
                json!({ "project_id": project, "priority": priority, "wave": wave }),
            ),
            PortfolioCommand::Status { blocked, wave } => (
                "portfolio.status",
                json!({ "blocked": blocked, "wave": wave }),
            ),
            PortfolioCommand::Plan { horizon_days } => {
                ("portfolio.plan", json!({ "horizon_days": horizon_days }))
            }
            PortfolioCommand::Set {
                project,
                priority,
                wave,
                depends_on,
                target_cutover,
                hold,
                release,
                capacity,
                wave_window,
            } => match portfolio_set_params(
                project.as_deref(),
                *priority,
                wave.as_deref(),
                depends_on,
                target_cutover.as_deref(),
                hold.as_deref(),
                *release,
                capacity,
                wave_window.as_deref(),
            ) {
                Ok(params) => ("portfolio.set", params),
                Err(message) => {
                    eprintln!("crucible: {message}");
                    return ExitCode::ConfigOrArgument.code() as i32;
                }
            },
            PortfolioCommand::Report { from, to } => {
                ("portfolio.report", json!({ "from": from, "to": to }))
            }
            PortfolioCommand::Run => ("portfolio.run", json!({})),
        },
        Command::Key { command } => match command {
            KeyCommand::Rotate { project } => ("key.rotate", json!({ "project_id": project })),
        },
        Command::Backup { command } => match command {
            BackupCommand::Create { output } => {
                ("backup.create", json!({ "output": absolute(output) }))
            }
            BackupCommand::Restore { archive, target } => (
                "backup.restore",
                json!({ "archive": absolute(archive), "target": absolute(target) }),
            ),
        },
        Command::Purge { project } => ("purge.execute", json!({ "project_id": project })),
        Command::Log { command } => match command {
            LogCommand::Rotate => ("log.rotate", json!({})),
        },
        Command::Signer { command } => match command {
            SignerCommand::Key => unreachable!("answered before the host is called"),
            SignerCommand::Status => ("signer.status", json!({})),
            SignerCommand::Enroll {
                sid,
                name,
                public_key,
            } => (
                "signer.enroll",
                json!({ "sid": sid, "name": name, "public_key": public_key }),
            ),
        },
    };

    // When the command received `--config`, the host it starts gets the same
    // file; without it the host discovers its configuration next to itself.
    let host_config: Option<String> = match &cli.command {
        Command::Project {
            command: ProjectCommand::Create { config, .. },
        } => Some(config.clone()),
        Command::Extract { config, .. } => Some(config.clone()),
        _ => None,
    };
    let response = match call(method, params, host_config.as_deref()) {
        Ok(response) => response,
        Err(message) => {
            eprintln!("crucible: {message}");
            return ExitCode::Internal.code() as i32;
        }
    };

    let mut exit = response.exit_code();
    // GATE 0 succeeds as a method so that its manifest reaches the caller; the
    // gate's own exit code is part of the result (docs/04 GATE 0).
    if let Some(result) = &response.result {
        if let Some(code) = result.get("exit_code").and_then(Value::as_u64) {
            if let Some(candidate) = ExitCode::ALL
                .iter()
                .copied()
                .find(|candidate| u64::from(candidate.code()) == code)
            {
                exit = candidate;
            }
        }
    }
    if cli.json {
        let payload = match (&response.result, &response.error) {
            (Some(result), _) => result.clone(),
            (None, Some(error)) => json!({ "error": error }),
            (None, None) => Value::Null,
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else if let Some(result) = &response.result {
        print_human(method, result);
    } else if let Some(error) = &response.error {
        eprintln!(
            "crucible: {} (exit {}, reason {})",
            error.message,
            error.data.exit_code,
            error.data.reason_code.as_deref().unwrap_or("-")
        );
        if let Some(address) = &error.data.address {
            eprintln!("  {address}");
        }
    }
    exit.code() as i32
}

/// The parameters of `portfolio.set`; only what was given is sent.
#[allow(clippy::too_many_arguments)]
fn portfolio_set_params(
    project: Option<&str>,
    priority: Option<u8>,
    wave: Option<&str>,
    depends_on: &[String],
    target_cutover: Option<&str>,
    hold: Option<&str>,
    release: bool,
    capacity: &[String],
    wave_window: Option<&str>,
) -> Result<Value, String> {
    let mut params = serde_json::Map::new();
    if let Some(project) = project {
        params.insert("project_id".into(), json!(project));
    }
    if let Some(priority) = priority {
        params.insert("priority".into(), json!(priority));
    }
    if let Some(wave) = wave {
        params.insert("wave".into(), json!(wave));
    }
    if !depends_on.is_empty() {
        let mut list = Vec::new();
        for item in depends_on {
            let (other, state) = item
                .split_once(':')
                .ok_or_else(|| format!("--depends-on {item}: it is <project>:<state>"))?;
            list.push(json!({ "project_id": other, "state": state }));
        }
        params.insert("depends_on".into(), Value::Array(list));
    }
    if let Some(date) = target_cutover {
        params.insert("target_cutover".into(), json!(date));
    }
    if let Some(reason) = hold {
        params.insert("hold".into(), json!(reason));
    }
    if release {
        params.insert("release".into(), json!(true));
    }
    if !capacity.is_empty() {
        let mut keys = serde_json::Map::new();
        for item in capacity {
            let (key, value) = item
                .split_once('=')
                .ok_or_else(|| format!("--capacity {item}: it is <key>=<value>"))?;
            keys.insert(key.to_string(), json!(value));
        }
        params.insert("capacity".into(), Value::Object(keys));
    }
    if let Some(window) = wave_window {
        let (wave, range) = window
            .split_once('=')
            .and_then(|(wave, range)| range.split_once("..").map(|(from, to)| (wave, (from, to))))
            .ok_or_else(|| format!("--wave-window {window}: it is <wave>=<from>..<to>"))?;
        params.insert(
            "wave_window".into(),
            json!({ "wave": wave, "from": range.0, "to": range.1 }),
        );
    }
    if params.is_empty() {
        return Err("portfolio set: nothing to change".to_string());
    }
    if params.keys().any(|key| {
        matches!(
            key.as_str(),
            "priority" | "wave" | "depends_on" | "target_cutover" | "hold" | "release"
        )
    }) && project.is_none()
    {
        return Err("portfolio set: a study field needs --project".to_string());
    }
    Ok(Value::Object(params))
}

/// The absolute form of a path, so that the host reads the file the client
/// meant whatever its own working directory is.
fn absolute(path: &str) -> String {
    std::path::absolute(PathBuf::from(path))
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_else(|_| path.to_string())
}

fn print_human(method: &str, result: &Value) {
    match method {
        "preflight.run" => {
            let manifest = result.get("manifest").cloned().unwrap_or(Value::Null);
            let result_field = manifest
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or("?");
            let profile = manifest
                .get("profile")
                .and_then(Value::as_str)
                .unwrap_or("?");
            let scope = manifest.get("scope").and_then(Value::as_str).unwrap_or("?");
            println!("GATE 0 ({scope} level): {result_field}");
            println!("signature profile: {profile}");
            if let Some(assertions) = manifest.get("assertions").and_then(Value::as_array) {
                for assertion in assertions {
                    let number = assertion.get("number").and_then(Value::as_u64).unwrap_or(0);
                    let name = assertion.get("name").and_then(Value::as_str).unwrap_or("?");
                    let status = assertion
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("?");
                    let blocking = assertion
                        .get("blocking")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    println!(
                        "  #{number:<2} {name:<28} {status:<14} {}",
                        if blocking { "blocking" } else { "" }
                    );
                }
            }
            if let Some(hash) = result.get("manifest_hash").and_then(Value::as_str) {
                println!("manifest: {hash}");
            }
        }
        "audit.verify" => {
            let report = result.get("report").cloned().unwrap_or(Value::Null);
            println!(
                "audit verify: {}",
                report.get("result").and_then(Value::as_str).unwrap_or("?")
            );
            if let Some(chains) = report.get("chains").and_then(Value::as_array) {
                for chain in chains {
                    println!(
                        "  {:<10} events={:<6} status={}",
                        chain.get("chain").and_then(Value::as_str).unwrap_or("?"),
                        chain.get("events").and_then(Value::as_u64).unwrap_or(0),
                        chain.get("status").and_then(Value::as_str).unwrap_or("?")
                    );
                }
            }
            if let Some(root) = report.get("global_root").and_then(Value::as_str) {
                println!("global root: {root}");
            }
            if let Some(code) = report.get("short_code").and_then(Value::as_str) {
                println!("short code: {code}");
            }
        }
        "project.create" => {
            println!(
                "project created: {}",
                result
                    .get("project")
                    .and_then(|project| project.get("project_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("?")
            );
            if let Some(hash) = result.get("project_hash").and_then(Value::as_str) {
                println!("project.json: {hash}");
            }
            if let Some(event) = result.get("event_id").and_then(Value::as_str) {
                println!("event: {event}");
            }
        }
        // The close act of the project (docs/22 §6.1): the runs it names, the
        // rows by outcome, the sign-offs and the chain root, so that the root
        // can be written down off the machine (docs/04 §4.5.1).
        "project.close" => {
            println!(
                "project close: {} ({}, {} of 2 signatures)",
                result
                    .get("project_id")
                    .and_then(Value::as_str)
                    .unwrap_or("?"),
                result.get("state").and_then(Value::as_str).unwrap_or("?"),
                result
                    .get("signatures")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            );
            let act = result.get("act").cloned().unwrap_or(Value::Null);
            println!(
                "  runs={} sign-offs={} sequence={}",
                act.get("runs")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0),
                act.get("external_signoffs")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0),
                act.get("sequence").and_then(Value::as_u64).unwrap_or(0)
            );
            if let Some(outcomes) = act.get("row_outcomes") {
                println!(
                    "  LOADED={} NO_INFORMATION={} SPONSOR_DECLINED={} QUARANTINED={}",
                    outcomes.get("LOADED").and_then(Value::as_u64).unwrap_or(0),
                    outcomes
                        .get("NO_INFORMATION")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    outcomes
                        .get("SPONSOR_DECLINED")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    outcomes
                        .get("QUARANTINED")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                );
            }
            if let Some(pairs) = act.get("final_row_status").and_then(Value::as_object) {
                for (pair, counts) in pairs {
                    let count = |name: &str| counts.get(name).and_then(Value::as_u64).unwrap_or(0);
                    println!(
                        "  {pair} created={} updated={} unchanged={} rejected={} held={} not_sent={}",
                        count("LOADED_CREATED"),
                        count("LOADED_UPDATED"),
                        count("LOADED_UNCHANGED"),
                        count("DEST_REJECTED"),
                        count("HELD"),
                        count("NOT_SENT"),
                    );
                }
            }
            if let Some(root) = act.get("chain_root").and_then(Value::as_str) {
                println!("  chain root: {root}");
            }
            if let Some(hash) = result.get("act_hash").and_then(Value::as_str) {
                println!("  close_act.json: {hash}");
            }
        }
        "extract.start" => {
            println!(
                "extract: {}",
                result
                    .get("extract_hash")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
            );
            if let Some(totals) = result.get("totals") {
                println!(
                    "  objects={} rows={} cells={} blocks={}",
                    totals.get("objects").and_then(Value::as_u64).unwrap_or(0),
                    totals.get("rows").and_then(Value::as_u64).unwrap_or(0),
                    totals.get("cells").and_then(Value::as_u64).unwrap_or(0),
                    totals.get("blocks").and_then(Value::as_u64).unwrap_or(0),
                );
            }
            if let Some(job) = result.get("job_id").and_then(Value::as_str) {
                println!("  job: {job}");
            }
            if let Some(event) = result.get("event_id").and_then(Value::as_str) {
                println!("  event: {event}");
            }
        }
        "run.create" => {
            println!(
                "run created: {} on extract {}",
                result.get("run_id").and_then(Value::as_str).unwrap_or("?"),
                result
                    .get("extract_hash")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
            );
            if let Some(event) = result.get("event_id").and_then(Value::as_str) {
                println!("  event: {event}");
            }
        }
        "run.list" => {
            let runs = result
                .get("runs")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if runs.is_empty() {
                println!("no runs");
            }
            for run in runs {
                println!(
                    "  {:<8} {:<10} {}",
                    run.get("run_id").and_then(Value::as_str).unwrap_or("?"),
                    run.get("state").and_then(Value::as_str).unwrap_or("?"),
                    run.get("extract_hash")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                );
            }
        }
        "contract.snapshot" => {
            println!(
                "contract snapshot of {}",
                result.get("run_id").and_then(Value::as_str).unwrap_or("?")
            );
            if let Some(contracts) = result.get("contracts").and_then(Value::as_array) {
                for contract in contracts {
                    println!(
                        "  {:<5} {} (casebook {}, api {})",
                        contract
                            .get("identity")
                            .and_then(Value::as_str)
                            .unwrap_or("?"),
                        contract
                            .get("contract_hash")
                            .and_then(Value::as_str)
                            .unwrap_or("?"),
                        contract
                            .get("casebook_version")
                            .and_then(Value::as_str)
                            .unwrap_or("?"),
                        contract
                            .get("api_version")
                            .and_then(Value::as_str)
                            .unwrap_or("?"),
                    );
                }
            }
        }
        "goto" => {
            println!(
                "{}",
                result.get("address").and_then(Value::as_str).unwrap_or("?")
            );
            println!(
                "  block {}  row {}  column {}",
                result.get("block").and_then(Value::as_str).unwrap_or("?"),
                result.get("row").and_then(Value::as_u64).unwrap_or(0),
                result.get("column").and_then(Value::as_str).unwrap_or("?"),
            );
        }
        "key.rotate" => {
            println!(
                "data key rotated for {}: {} -> {} ({} files, {} bytes)",
                result
                    .get("project_id")
                    .and_then(Value::as_str)
                    .unwrap_or("?"),
                result
                    .get("old_fingerprint")
                    .and_then(Value::as_str)
                    .unwrap_or("?"),
                result
                    .get("new_fingerprint")
                    .and_then(Value::as_str)
                    .unwrap_or("?"),
                result.get("files").and_then(Value::as_u64).unwrap_or(0),
                result.get("bytes").and_then(Value::as_u64).unwrap_or(0)
            );
        }
        "backup.create" => {
            println!(
                "backup written: {} ({} files, {} bytes)",
                result.get("path").and_then(Value::as_str).unwrap_or("?"),
                result.get("files").and_then(Value::as_u64).unwrap_or(0),
                result.get("bytes").and_then(Value::as_u64).unwrap_or(0)
            );
            if let Some(hash) = result.get("manifest_hash").and_then(Value::as_str) {
                println!("  manifest: {hash}");
            }
        }
        "backup.restore" => {
            println!(
                "backup restored to {} ({} files)",
                result.get("target").and_then(Value::as_str).unwrap_or("?"),
                result.get("files").and_then(Value::as_u64).unwrap_or(0)
            );
            if let Some(projects) = result.get("projects").and_then(Value::as_array) {
                for project in projects {
                    println!("  audit verify OK: {}", project.as_str().unwrap_or("?"));
                }
            }
        }
        "purge.execute" => {
            println!(
                "purge executed for {}: {} files, {} bytes (extract purged: {})",
                result
                    .get("project_id")
                    .and_then(Value::as_str)
                    .unwrap_or("?"),
                result
                    .get("deleted_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                result.get("bytes").and_then(Value::as_u64).unwrap_or(0),
                result
                    .get("extract_purged")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            );
        }
        "log.rotate" => println!("log rotated"),
        method if method.starts_with("gate.") => {
            println!(
                "{method}: {} is at {}",
                result.get("run_id").and_then(Value::as_str).unwrap_or("?"),
                result.get("stage").and_then(Value::as_str).unwrap_or("?")
            );
        }
        "portfolio.status" | "portfolio.plan" => {
            let key = if method == "portfolio.plan" {
                "queue"
            } else {
                "studies"
            };
            if let Some(by_state) = result.get("by_state").and_then(Value::as_object) {
                let counts: Vec<String> = by_state
                    .iter()
                    .filter(|(_, count)| count.as_u64().unwrap_or(0) > 0)
                    .map(|(state, count)| format!("{state} {count}"))
                    .collect();
                println!("PORTFOLIO · {}", counts.join(" · "));
            }
            for study in result
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let text = |name: &str| {
                    study
                        .get(name)
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                        .to_string()
                };
                println!(
                    "  {:<24} {:<13} {:<11} p{} {:<20} next: {}",
                    text("project_id"),
                    text("study_state"),
                    text("blocked_on"),
                    study.get("priority").and_then(Value::as_u64).unwrap_or(0),
                    text("readiness"),
                    text("next_step"),
                );
            }
            for conflict in result
                .get("conflicts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                println!(
                    "  conflict: {} {}",
                    conflict
                        .get("project_id")
                        .and_then(Value::as_str)
                        .unwrap_or("?"),
                    conflict
                        .get("conflict")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                );
            }
        }
        "portfolio.report" => println!(
            "portfolio report signed: {} ({})",
            result
                .get("report_hash")
                .and_then(Value::as_str)
                .unwrap_or("?"),
            result.get("path").and_then(Value::as_str).unwrap_or("?")
        ),
        _ => println!(
            "{}",
            serde_json::to_string_pretty(result).unwrap_or_default()
        ),
    }
}

/// Sends one request over the pipe, starting the host if nobody is listening.
fn call(method: &str, params: Value, host_config: Option<&str>) -> Result<Response, String> {
    let expected_image = engine_image()?;
    let mut client = match ClientPipe::connect_verified(PIPE_NAME, &expected_image) {
        Ok(client) => client,
        Err(_) => {
            start_host(host_config)?;
            connect_with_retry(&expected_image)?
        }
    };
    // The personal signature comes first, so the re-authentication binds the
    // parameters that carry it.
    let params = if crucible_engine::personal::required(method) {
        match sign_personally(&mut client, method, params)? {
            Ok(params) => params,
            Err(refusal) => return Ok(refusal),
        }
    } else {
        params
    };
    let params = if crucible_engine::reauth::required(method) {
        match reauthenticate(&mut client, method, params)? {
            Ok(params) => params,
            Err(refusal) => return Ok(refusal),
        }
    } else {
        params
    };
    exchange(&mut client, 1, method, params)
}

/// `crucible signer key`: the public key of the caller's personal key.
fn print_own_key() -> i32 {
    match crucible_engine::personal::UserKey::open_or_create().and_then(|key| key.public_key()) {
        Ok(public) => {
            let answer = json!({
                "public_key": crucible_core::b64::base64url_nopad(&public),
                "key_id": crucible_engine::personal::key_id(&public),
                "algorithm": crucible_engine::personal::ALGORITHM,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&answer).unwrap_or_default()
            );
            0
        }
        Err(error) => {
            eprintln!(
                "crucible: the personal key cannot be read: {}",
                error.address.unwrap_or_default()
            );
            1
        }
    }
}

/// The personal signature of a sign-off act (docs/14 §1.3): when the caller
/// has an enrolled key, the host issues a challenge for this act and these
/// parameters, and the key in the caller's profile signs it. Answers the
/// parameters of the act, or the host's refusal.
fn sign_personally(
    client: &mut ClientPipe,
    method: &str,
    params: Value,
) -> Result<std::result::Result<Value, Response>, String> {
    let status = exchange(client, 10, "signer.status", json!({}))?;
    let Some(result) = status.result.clone() else {
        return Ok(Err(status));
    };
    if result.get("enrolled").and_then(Value::as_bool) != Some(true) {
        // The host decides whether an act without a key is accepted.
        return Ok(Ok(params));
    }
    let challenge = exchange(
        client,
        11,
        "signer.challenge",
        json!({ "method": method, "params": params }),
    )?;
    let Some(result) = challenge.result.clone() else {
        return Ok(Err(challenge));
    };
    let id = result
        .get("challenge_id")
        .and_then(Value::as_str)
        .ok_or("signer.challenge gave no challenge")?
        .to_string();
    let text = result
        .get("text")
        .and_then(Value::as_str)
        .ok_or("signer.challenge gave no text")?
        .to_string();
    eprintln!("{text}");
    let signature = crucible_engine::personal::UserKey::open_or_create()
        .and_then(|key| key.sign(text.as_bytes()))
        .map_err(|_| "your personal key could not sign the act".to_string())?;
    let mut act = params;
    if let Some(object) = act.as_object_mut() {
        object.insert(
            "personal_signature".to_string(),
            json!({
                "challenge_id": id,
                "signature": crucible_core::b64::base64url_nopad(&signature),
            }),
        );
    }
    Ok(Ok(act))
}

/// One request and its answer over an open connection.
fn exchange(
    client: &mut ClientPipe,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Response, String> {
    let request = Request::new(id, method, params);
    let value = serde_json::to_value(&request).map_err(|_| "cannot serialize the request")?;
    rpc::write_frame(client.stream(), &value).map_err(|_| "cannot write to the host")?;
    let message = rpc::read_frame(client.stream())
        .map_err(|_| "cannot read from the host")?
        .ok_or_else(|| "the host closed the connection".to_string())?;
    serde_json::from_value(message).map_err(|_| "the host sent an invalid response".to_string())
}

/// The re-authentication of an act of the reauth list (docs/14 §1.3,
/// H-198): the person types their Windows credentials in the system prompt,
/// the host verifies them through SSPI, and the act names the session. The
/// password never reaches the host. Answers the parameters of the act, or the
/// host's refusal.
#[cfg(windows)]
fn reauthenticate(
    client: &mut ClientPipe,
    method: &str,
    params: Value,
) -> Result<std::result::Result<Value, Response>, String> {
    let begun = exchange(
        client,
        2,
        "auth.begin",
        json!({ "method": method, "params": params }),
    )?;
    let Some(result) = begun.result.clone() else {
        return Ok(Err(begun));
    };
    let auth_id = result
        .get("auth_id")
        .and_then(Value::as_str)
        .ok_or("auth.begin gave no session")?
        .to_string();
    let credentials = crucible_engine::reauth::prompt_credentials(
        "CRUCIBLE: confirm it is you",
        &format!("This act is signed in your name ({method}). Type the password of your Windows account."),
    )
    .map_err(|_| "the Windows credential prompt could not be shown".to_string())?
    .ok_or("the re-authentication was cancelled; nothing was signed")?;
    let mut initiator = credentials
        .initiator()
        .map_err(|_| "Windows did not accept these credentials".to_string())?;
    drop(credentials);
    let mut refusal: Option<Response> = None;
    let mut next_id = 3u64;
    let outcome = crucible_engine::reauth::run_exchange(&mut initiator, |token| {
        let answer = exchange(
            client,
            next_id,
            "auth.step",
            json!({
                "auth_id": auth_id,
                "token": crucible_core::b64::base64url_nopad(token),
            }),
        )
        .map_err(|error| {
            crucible_core::error::CrucibleError::new(crucible_core::error::ErrorCode::Io)
                .with_address(error)
        })?;
        next_id += 1;
        let Some(result) = answer.result.clone() else {
            refusal = Some(answer);
            return Err(crucible_core::error::CrucibleError::new(
                crucible_core::error::ErrorCode::PreconditionFailed,
            ));
        };
        Ok(crucible_engine::reauth::StepAnswer {
            token: result
                .get("token")
                .and_then(Value::as_str)
                .and_then(|text| crucible_core::b64::base64url_nopad_decode(text).ok())
                .unwrap_or_default(),
            done: result.get("done").and_then(Value::as_bool).unwrap_or(false),
        })
    });
    if let Some(refusal) = refusal {
        return Ok(Err(refusal));
    }
    if let Err(error) = outcome {
        return Err(format!(
            "re-authentication failed: {}",
            error
                .address
                .unwrap_or_else(|| "the exchange did not complete".to_string())
        ));
    }
    let mut act = params;
    if let Some(object) = act.as_object_mut() {
        object.insert("reauth".to_string(), json!(auth_id));
    }
    Ok(Ok(act))
}

#[cfg(not(windows))]
fn reauthenticate(
    _client: &mut ClientPipe,
    _method: &str,
    params: Value,
) -> Result<std::result::Result<Value, Response>, String> {
    Ok(Ok(params))
}

fn connect_with_retry(expected: &std::path::Path) -> Result<ClientPipe, String> {
    // The host is a detached process: give it a bounded time to create the pipe.
    for _ in 0..40 {
        if let Ok(client) = ClientPipe::connect_verified(PIPE_NAME, expected) {
            return Ok(client);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err("the engine host did not start".to_string())
}

/// The image the client expects the server to be: the engine host executable
/// next to this one.
fn engine_image() -> Result<std::path::PathBuf, String> {
    let mut candidate = std::env::current_exe().map_err(|_| "cannot locate the executable")?;
    candidate.pop();
    for name in ["crucible-engine.exe", "crucible-engine"] {
        let path = candidate.join(name);
        if path.exists() {
            return Ok(path);
        }
    }
    Ok(candidate.join("crucible-engine.exe"))
}

/// Starts the engine host as a detached process (docs/14 §1.2, H-174).
///
/// When this invocation received `--config`, the host gets the same file as
/// `--config`; otherwise the host resolves its own configuration
/// (`CRUCIBLE_CONFIG` or the layout next to the executable). The client never
/// passes a key or an actor.
fn start_host(host_config: Option<&str>) -> Result<(), String> {
    let image = engine_image()?;
    let mut command = std::process::Command::new(&image);
    if let Some(config) = host_config {
        command.arg("--config").arg(absolute(config));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        command.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
        .spawn()
        .map(|_| ())
        .map_err(|_| format!("cannot start {}", image.display()))
}
