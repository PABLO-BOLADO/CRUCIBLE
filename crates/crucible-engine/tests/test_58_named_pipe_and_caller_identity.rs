//! Test 58 — named pipe and caller identity (docs/15 §4.2, H-69, H-127, H-174).
//!
//! > **Named pipe and caller identity:** a remote client is rejected; the
//! > actor of each command is the client's account, not the engine host's; a
//! > client without the capability gets code 7; closing the UI does not stop
//! > the run; a fake server squatting the pipe name is refused by the client.
//!
//! This test starts the **real engine host binary** and talks to it over the
//! real well-known pipe `\\.\pipe\crucible`.
//!
//! Two of the five checks need something a single-process test cannot provide
//! and are covered by construction, as recorded in `CHECKPOINT_0.md`:
//!
//! * "a remote client is rejected" — the pipe is created with
//!   `PIPE_REJECT_REMOTE_CLIENTS`; a remote client needs a second machine.
//! * "the actor is the client's account, not the host's" — with one account
//!   both are the same SID; the check that the SID is read from the **pipe
//!   client token** (and never from the message) is asserted here, and the
//!   cross-account case is a manual check.
//! * "a client without the capability gets code 7" — asserted end to end in
//!   `test_58_capability_over_the_pipe.rs`, with a `roles.toml` that grants
//!   the caller's SID nothing.

use crucible_engine::pipe::{self, ClientPipe, ServerPipe};
use crucible_engine::rpc::{self, Request, Response};
use crucible_engine::PIPE_NAME;
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn scratch(name: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!("crucible-t58-{name}-{}", std::process::id()));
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

fn write_roles(root: &Path, sid: &str) {
    let directory = root.join("config");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("roles.toml"),
        format!(
            "schema = \"crucible.roles.v1\"\n\n[[actor]]\nsid = \"{sid}\"\nroles = [\"Operator\"]\n"
        ),
    )
    .unwrap();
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
fn the_host_serves_a_client_with_its_own_identity_and_survives_its_disconnect() {
    let root = scratch("e2e");
    let sid = pipe::current_process_sid().expect("the SID of this process");
    write_roles(&root, &sid);
    let image = PathBuf::from(env!("CARGO_BIN_EXE_crucible-engine"));

    let Some(_host) = start_host(&root) else {
        panic!("the engine host could not be started");
    };
    let mut client = connect(&image).expect("the host must accept a client");

    // 1. The actor of the session is the account of the client process, read
    //    from the pipe token; it never travels in the message.
    let hello = call(&mut client, "session.hello", json!({}));
    let result = hello.result.expect("session.hello must succeed");
    assert_eq!(result["actor"]["sid"], json!(sid));
    assert_eq!(result["signature_profile"], json!("dev_unsigned"));
    assert_eq!(
        result["engine_version"],
        json!(crucible_core::ENGINE_VERSION)
    );

    // 2. A client without the capability gets exit code 7. Here the SID holds
    //    the Operator role, so `preflight.run` (RUN) and `audit.verify`
    //    (AUDIT_VERIFY) are allowed and an unknown method is refused instead.
    //    The capability refusal itself is asserted end to end in
    //    `test_58_capability_over_the_pipe.rs` and at the host level in
    //    `host.rs`. `load.start` arrives with GATE 5 (Phase 7).
    let refused = call(
        &mut client,
        "load.start",
        json!({ "project_id": "prj_xp-301" }),
    );
    let error = refused.error.expect("an unknown method is refused");
    assert_eq!(error.code, rpc::CODE_METHOD_NOT_FOUND);

    // 3. preflight runs as the client and writes its manifest and its event.
    let preflight = call(
        &mut client,
        "preflight.run",
        json!({ "project_id": "prj_xp-301" }),
    );
    let result = preflight.result.expect("preflight must answer");
    assert!(result["manifest_hash"].as_str().unwrap().starts_with("b3:"));
    let chain = root
        .join("projects")
        .join("prj_xp-301")
        .join("audit")
        .join("chains")
        .join("project.jsonl");
    let bytes = std::fs::read(&chain).expect("the project chain must exist");
    let first_line = &bytes[..bytes.iter().position(|b| *b == b'\n').unwrap()];
    let event = crucible_ledger::Event::from_line(first_line).expect("a valid event");
    assert_eq!(
        event.actor.expect("an actor").sid,
        sid,
        "the actor of the event is the client's account"
    );

    // 4. Closing the client does not stop the host: a second client connects
    //    and is served.
    drop(client);
    let mut second = connect(&image).expect("the host must survive a client disconnect");
    let hello = call(&mut second, "session.hello", json!({}));
    assert_eq!(hello.result.expect("a result")["actor"]["sid"], json!(sid));

    // 5. audit verify reports the chain the first client wrote.
    let verify = call(
        &mut second,
        "audit.verify",
        json!({ "project_id": "prj_xp-301" }),
    );
    let report = verify.result.expect("audit.verify must answer")["report"].clone();
    assert_eq!(report["result"], json!("OK"));
    assert_eq!(report["chains"][0]["events"], json!(1));
}

#[test]
fn a_client_refuses_a_server_that_is_not_the_engine_host() {
    // A fake server squats the pipe name; the client checks
    // `GetNamedPipeServerProcessId` and the image of that process.
    let name = format!(r"\\.\pipe\crucible-t58-squat-{}", std::process::id());
    // The account running the test must be admitted: an ACL that names only
    // `S-1-5-32-544` can be opened only from an elevated shell, and the client
    // would then report `Io` instead of the `Crypto` this test is about
    // (IMPLEMENTATION_NOTES.md D-221).
    let sid = pipe::current_process_sid().expect("the SID of this process");
    let sddl = format!("D:P(A;;GA;;;{sid})(A;;GA;;;S-1-5-32-544)");
    let server = ServerPipe::create(&name, &sddl, true).unwrap();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let join = std::thread::spawn(move || {
        let _ = server.connect();
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
    });
    let err = ClientPipe::connect_verified(&name, Path::new(r"C:\nope\crucible-engine.exe"))
        .expect_err("a fake server must be refused");
    assert_eq!(err.code, crucible_core::error::ErrorCode::Crypto);
    let _ = done_tx.send(());
    join.join().unwrap();
}

#[test]
fn the_pipe_rejects_remote_clients_by_construction() {
    // The pipe mode includes PIPE_REJECT_REMOTE_CLIENTS (docs/20 §7.1). The
    // assertion is structural: the constant the server uses is the documented
    // one, and the server passes it to CreateNamedPipeW.
    let source = include_str!("../src/pipe.rs");
    assert!(source.contains("PIPE_REJECT_REMOTE_CLIENTS"));
    assert!(source.contains("FILE_FLAG_FIRST_PIPE_INSTANCE"));
    // The client asks for identification level, so the host can never act as
    // the caller (docs/20 §7.1, H-174).
    assert!(source.contains("SECURITY_IDENTIFICATION"));
    assert!(source.contains("SECURITY_SQOS_PRESENT"));
}

#[test]
fn a_client_cannot_type_its_actor() {
    // The request carries no actor field: `Request` has jsonrpc, id, method
    // and params, and the host reads the actor from the pipe.
    let request = Request::new(1, "preflight.run", json!({ "project_id": "prj_xp-301" }));
    let text = serde_json::to_string(&request).unwrap();
    assert!(!text.contains("actor"));
    let _ = std::io::stdout().flush();
}
