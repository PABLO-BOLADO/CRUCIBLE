//! Test 58, check 3 over the real pipe — a client without the capability gets
//! exit code 7 (docs/15 §4.2, H-69, H-127, H-174).
//!
//! > a client without the capability gets code 7
//!
//! The host-level refusal is asserted in `host.rs`; this file asserts it end
//! to end, against the **real engine host binary** over the well-known pipe
//! `\\.\pipe\crucible`, with a `roles.toml` that grants the caller's SID
//! nothing. Being the host account grants no role (docs/14 §1.3).
//!
//! It is a separate test binary on purpose: two hosts cannot own the pipe
//! name at the same time (`FILE_FLAG_FIRST_PIPE_INSTANCE`), and cargo runs
//! test binaries one after another.

use crucible_engine::pipe::{self, ClientPipe};
use crucible_engine::rpc::{self, Request, Response};
use crucible_engine::PIPE_NAME;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn scratch(name: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!("crucible-t58cap-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn write_config(root: &Path) -> PathBuf {
    let path = root.join("crucible.toml");
    let text = format!(
        r#"schema = "crucible.config.v1"

[semantics]
rows_per_block = 1000000
max_manual_review_records = 50
max_decisions_per_run = 120
tau_auto_bp = 3500
s_min_assign_bp = 4000
max_null_rate_required_bp = 500
v_sample_rows = 100000
unicode_version = "{unicode}"
tzdb_version = "2025b"

[source]
encoding = "utf-8"
timezone = "Europe/Madrid"

[runtime]
project = "prj_xp-301"
data_root = "{data_root}"
n_workers = 0
batch_rows = 65536
worker_mem_bytes = 2147483648
coordinator_mem_bytes = 1073741824
profile_mem_bytes = 1073741824
oom_max_halvings = 4
max_bytes_per_block = 268435456
min_free_disk_bytes = 21474836480
availability_mode = "hold"
inactivity_lock_minutes = 10

[runtime.security]
require_bitlocker = true
require_firewall_block = true
disallow_synced_data_root = true
allow_dev_unsigned = true
"#,
        unicode = crucible_core::UNICODE_VERSION,
        data_root = root.to_string_lossy().replace('\\', "\\\\"),
    );
    std::fs::write(&path, text).unwrap();
    path
}

struct HostProcess {
    child: Child,
}

impl Drop for HostProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_host(root: &Path) -> Option<HostProcess> {
    let image = env!("CARGO_BIN_EXE_crucible-engine");
    let config = write_config(root);
    let child = Command::new(image)
        .arg("--config")
        .arg(&config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    Some(HostProcess { child })
}

fn connect(image: &Path) -> Option<ClientPipe> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Ok(client) = ClientPipe::connect_verified(PIPE_NAME, image) {
            return Some(client);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn call(client: &mut ClientPipe, method: &str, params: serde_json::Value) -> Response {
    let request = Request::new(1, method, params);
    let value = serde_json::to_value(&request).unwrap();
    rpc::write_frame(client.stream(), &value).expect("write");
    let message = rpc::read_frame(client.stream())
        .expect("read")
        .expect("a response");
    serde_json::from_value(message).expect("a response")
}

#[test]
fn a_client_without_the_capability_gets_exit_code_7() {
    let root = scratch("denied");
    let sid = pipe::current_process_sid().expect("the SID of this process");
    let image = PathBuf::from(env!("CARGO_BIN_EXE_crucible-engine"));

    // A roles.toml that grants this SID nothing: an empty actor list.
    let directory = root.join("config");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("roles.toml"),
        "schema = \"crucible.roles.v1\"\n",
    )
    .unwrap();

    let Some(_host) = start_host(&root) else {
        panic!("the engine host could not be started");
    };
    let mut client = connect(&image).expect("the host must accept a client");

    // The session is still established, and it carries no role.
    let hello = call(&mut client, "session.hello", json!({}));
    let result = hello.result.expect("session.hello must succeed");
    assert_eq!(result["actor"]["sid"], json!(sid));
    assert_eq!(result["roles"], json!([]));

    // `preflight.run` needs RUN, which this SID does not hold.
    let refused = call(
        &mut client,
        "preflight.run",
        json!({ "project_id": "prj_xp-301" }),
    );
    let error = refused.error.expect("a client without RUN is refused");
    assert_eq!(error.data.exit_code, 7);
    assert_eq!(error.data.reason_code.as_deref(), Some("CAPABILITY_DENIED"));

    // `audit.verify` needs AUDIT_VERIFY: refused as well, and no report is
    // written.
    let refused = call(
        &mut client,
        "audit.verify",
        json!({ "project_id": "prj_xp-301" }),
    );
    let error = refused
        .error
        .expect("a client without AUDIT_VERIFY is refused");
    assert_eq!(error.data.exit_code, 7);
    assert_eq!(error.data.reason_code.as_deref(), Some("CAPABILITY_DENIED"));
    assert!(
        !root.join("projects").join("prj_xp-301").exists(),
        "a refused command writes nothing"
    );
}
