//! TEST HOST FOR THE END-TO-END HARNESS — NOT DISTRIBUTED.
//!
//! **This is a test example, not the product.** Cargo examples are never part
//! of the bundle. The engine host of the product is the binary
//! `crates/crucible-engine/src/bin/crucible-engine.rs`; this example exists
//! only so that the end-to-end UI harness (`tools/e2e/`) can walk a complete
//! migration on a workstation where the real machine probes of GATE 0 fail
//! (for example an unelevated shell where `manage-bde` cannot prove BitLocker,
//! or Windows Error Reporting enabled for the executables).
//!
//! **The machine preconditions of GATE 0 are scripted here**, with the same
//! answers as `TestProbes::default()` of
//! `crates/crucible-engine/tests/common/mod.rs`:
//!   * data root not under a synced folder;
//!   * data volume BitLocker-encrypted;
//!   * executables unsigned (accepted with `[runtime.security].allow_dev_unsigned`);
//!   * Windows Error Reporting disabled;
//!   * free disk space 1 TiB.
//!
//! **Everything else is the real engine code**: the same `Host` (roles,
//! capability checks, project key and signatures, audit chains, GATE 1 to the
//! close act), the same named pipe `\\.\pipe\crucible` with the same SDDL, the
//! same JSON-RPC framing, and the same caller identification from the pipe's
//! Windows token (`pipe::caller_identity`). Nothing in the product is changed
//! or bypassed beyond the five machine probe answers.
//!
//! The service loop is the library's [`crucible_engine::serve`] module, shared
//! with the compiled host `src/bin/crucible-engine.rs`.

use crucible_core::config::Config;
use crucible_core::log::{FileLogSink, Level, LogRecord, LogSink, RecordKind};
use crucible_engine::host::Host;
use crucible_engine::panic;
use crucible_engine::pipe::{self, ServerPipe};
use crucible_engine::platform::{BitLocker, Probes, SignatureProfile, Wer};
use crucible_engine::serve;
use crucible_engine::{MAX_CLIENTS, PIPE_NAME};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The scripted machine preconditions of GATE 0 (equivalent to
/// `TestProbes::default()` of the engine tests).
struct ScriptedProbes;

impl Probes for ScriptedProbes {
    fn data_root_is_synced(&self, _data_root: &str) -> bool {
        false
    }

    fn bitlocker(&self, _data_root: &str) -> BitLocker {
        BitLocker::Encrypted
    }

    fn signature_profile(&self, _publisher_thumbprint: Option<&str>) -> SignatureProfile {
        SignatureProfile::Unsigned
    }

    fn wer(&self, _executables: &[String]) -> Wer {
        Wer::Disabled
    }

    fn free_bytes(&self, _path: &str) -> Option<u64> {
        Some(1 << 40)
    }
}

fn main() {
    let code = run();
    std::process::exit(code);
}

fn run() -> i32 {
    println!("TEST HOST: machine preconditions are scripted");
    let _ = std::io::stdout().flush();

    let mut config_path: Option<PathBuf> = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--config" => {
                config_path = arguments.next().map(PathBuf::from);
            }
            other => {
                eprintln!("e2e_host: unknown argument {other}");
                return 1;
            }
        }
    }
    let Some(path) =
        config_path.or_else(|| std::env::var("CRUCIBLE_CONFIG").ok().map(PathBuf::from))
    else {
        eprintln!("e2e_host: no configuration (--config <path>)");
        return 1;
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            eprintln!("e2e_host: cannot read {}", path.display());
            return 1;
        }
    };
    let config = match Config::from_toml(&text) {
        Ok(config) => config,
        Err(_) => {
            eprintln!("e2e_host: invalid configuration {}", path.display());
            return 1;
        }
    };
    if let Err(err) = config.check_versions() {
        eprintln!("e2e_host: {err}");
        return 8;
    }

    let data_root = PathBuf::from(&config.runtime.data_root);
    let log_dir = data_root.join("logs").join("app");
    let _ = std::fs::create_dir_all(&log_dir);
    let log: Arc<dyn LogSink> = Arc::new(FileLogSink::new(log_dir.join("engine.log")));
    panic::install(log.clone());

    let host = match Host::new(
        config,
        data_root.clone(),
        Arc::new(ScriptedProbes),
        log.clone(),
    ) {
        Ok(host) => Arc::new(host),
        Err(err) => {
            eprintln!("e2e_host: {err}");
            return 10;
        }
    };

    let host_sid = match pipe::current_process_sid() {
        Ok(sid) => sid,
        Err(err) => {
            eprintln!("e2e_host: {err}");
            return 10;
        }
    };
    let sddl = pipe::pipe_sddl(&host.roles.sids(), &host_sid);

    let mut server = match ServerPipe::create(PIPE_NAME, &sddl, true) {
        Ok(server) => server,
        Err(_) => {
            eprintln!("e2e_host: another engine host is already listening on {PIPE_NAME}");
            return 10;
        }
    };

    log.append(&LogRecord::new(Level::Info, RecordKind::HostStarted).id(PIPE_NAME));

    let active = Arc::new(AtomicUsize::new(0));
    loop {
        let next = match ServerPipe::create(PIPE_NAME, &sddl, false) {
            Ok(next) => next,
            Err(_) => break,
        };
        if server.connect().is_err() {
            break;
        }
        let current = std::mem::replace(&mut server, next);
        let host = host.clone();
        let log = log.clone();
        let active = active.clone();
        std::thread::spawn(move || {
            let count = active.fetch_add(1, Ordering::SeqCst) + 1;
            let over_limit = count > MAX_CLIENTS;
            if let Ok(mut stream) = current.into_stream() {
                serve::serve(&host, &mut stream, over_limit);
            }
            active.fetch_sub(1, Ordering::SeqCst);
            log.append(&LogRecord::new(Level::Info, RecordKind::ClientDisconnected));
        });
    }
    log.append(&LogRecord::new(Level::Info, RecordKind::HostStopped));
    0
}
