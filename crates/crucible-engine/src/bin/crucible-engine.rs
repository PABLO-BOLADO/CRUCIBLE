//! The engine host executable.
//!
//! It is started by the user (MVP, H-174) or by the installer (Phase 7), stays
//! alive when every client closes, has no stdout and opens no socket.
//!
//! Configuration is resolved, in order: `--config <path>`, the
//! `CRUCIBLE_CONFIG` environment variable, `<exe dir>/config/crucible.toml`,
//! `<exe dir>/../config/crucible.toml` (the bundle layout) and the repository
//! layout `<exe dir>/../../config/crucible.toml` and above.
//!
//! `[runtime].data_root` may use `%VAR%` references and may be relative; a
//! relative root is taken from the configuration file's folder.

use crucible_core::config::Config;
use crucible_core::log::{FileLogSink, Level, LogRecord, LogSink, RecordKind};
use crucible_engine::host::Host;
use crucible_engine::panic;
use crucible_engine::pipe::{self, ServerPipe};
use crucible_engine::serve;
use crucible_engine::{MAX_CLIENTS, PIPE_NAME};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn main() {
    let code = run();
    std::process::exit(code);
}

fn run() -> i32 {
    let mut config_path: Option<PathBuf> = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--config" => {
                config_path = arguments.next().map(PathBuf::from);
            }
            "--version" => {
                println!("crucible-engine {}", crucible_engine::ENGINE_VERSION);
                return 0;
            }
            other => {
                eprintln!("crucible-engine: unknown argument {other}");
                return 1;
            }
        }
    }

    let path = config_path
        .or_else(|| std::env::var("CRUCIBLE_CONFIG").ok().map(PathBuf::from))
        .or_else(default_config_path);
    let Some(path) = path else {
        eprintln!("crucible-engine: no configuration found");
        return 1;
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            eprintln!("crucible-engine: cannot read {}", path.display());
            return 1;
        }
    };
    let mut config = match Config::from_toml(&text) {
        Ok(config) => config,
        Err(_) => {
            eprintln!("crucible-engine: invalid configuration {}", path.display());
            return 1;
        }
    };
    // `%VAR%` references and a relative data root are resolved against the
    // configuration's own folder, so an unzipped bundle runs from anywhere.
    if let Err(err) = crucible_engine::install::resolve_runtime_paths(&mut config, &path) {
        eprintln!("crucible-engine: {}: {err}", path.display());
        return 1;
    }
    if let Err(err) = config.check_versions() {
        eprintln!("crucible-engine: {err}");
        return 8;
    }

    let data_root = PathBuf::from(&config.runtime.data_root);
    let log: Arc<dyn LogSink> = Arc::new(FileLogSink::new(
        data_root.join("logs").join("app").join("engine.log"),
    ));
    panic::install(log.clone());

    let host_sid = match pipe::current_process_sid() {
        Ok(sid) => sid,
        Err(err) => {
            eprintln!("crucible-engine: {err}");
            return 10;
        }
    };
    // First start: a data root without roles gives the four roles to the
    // account that started the host; an existing roles.toml is never touched.
    match crucible_engine::install::ensure_first_start_roles(&data_root, &host_sid) {
        Ok(true) => log.append(
            &LogRecord::new(Level::Info, RecordKind::ArtifactWritten).id("config/roles.toml"),
        ),
        Ok(false) => {}
        Err(_) => {
            eprintln!("crucible-engine: cannot write the first-start roles.toml");
            return 10;
        }
    }

    let host = match Host::new(
        config,
        data_root.clone(),
        Arc::new(pipe_probes()),
        log.clone(),
    ) {
        Ok(host) => Arc::new(host),
        Err(err) => {
            eprintln!("crucible-engine: {err}");
            return 10;
        }
    };

    let sddl = pipe::pipe_sddl(&host.roles.sids(), &host_sid);

    let mut server = match ServerPipe::create(PIPE_NAME, &sddl, true) {
        Ok(server) => server,
        Err(_) => {
            eprintln!("crucible-engine: another engine host is already listening on {PIPE_NAME}");
            return 10;
        }
    };

    log.append(&LogRecord::new(Level::Info, RecordKind::HostStarted).id(PIPE_NAME));

    // First start, once this host owns the pipe: an empty data root gets the
    // project the installation's configuration declares (the demo study of
    // the portable package). A failure is logged and the host still serves.
    let account = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(user)) => format!("{domain}\\{user}"),
        _ => host_sid.clone(),
    };
    let actor = crucible_engine::auth::Actor::host(host_sid.clone(), account);
    let config_file = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
    match host.first_start_project(&config_file, &actor) {
        Ok(Some(project)) => log.append(
            &LogRecord::new(Level::Info, RecordKind::ArtifactWritten)
                .id(format!("projects/{project}/project.json")),
        ),
        Ok(None) => {}
        Err(err) => log.append(
            &LogRecord::new(Level::Warn, RecordKind::MethodRefused)
                .id(format!("first start: {}", err.code.as_str())),
        ),
    }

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

fn pipe_probes() -> crucible_engine::platform::WindowsProbes {
    crucible_engine::platform::WindowsProbes
}

fn default_config_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let directory = exe.parent()?;
    crucible_engine::install::find_config(directory, &|path| path.exists())
}
