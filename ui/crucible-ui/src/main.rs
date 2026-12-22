//! The CRUCIBLE interface: a Tauri 2 client of the engine host (docs/10 §22).
//!
//! **What it is.** A window that talks to the single engine host of the
//! installation over the local named pipe `\\.\pipe\crucible`. When no
//! host answers, it starts the one installed next to it, hidden; closing the
//! window never stops a run (U9), so that host stays for the next window.
//!
//! **What it is not.** The screens of docs/10 are not all here: see
//! `crucible_ui_core::criteria`, which says, criterion by criterion, what is
//! enforced and what waits. The screens themselves are the static pages under
//! `ui/`; this shell only carries their calls to the host.
//!
//! **A long method never freezes the window.** The commands that reach the
//! host run off the main thread: a gate over a large study takes minutes, and
//! the window must stay responsive (and closable, U9) while the host works.
//!
//! **No value ever crosses into the shell.** The commands return view models
//! and results of methods; a result that may carry a cell value is only shown
//! to an actor that holds `READ_PHI`, and the view models carry ids, states
//! and digests (U10).

// `UiError` carries the host's whole refusal; see crucible-ui-core.
#![allow(clippy::result_large_err)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Mutex;

use crucible_ui_core::client::{EngineClient, PipeTransport, UiError};
use crucible_ui_core::criteria::CRITERIA;
use crucible_ui_core::model::{runs_from_result, SessionView};
use serde_json::{json, Value};
use tauri::State;

/// The connection with the host, if any.
#[derive(Debug, Default)]
struct App {
    client: Mutex<Option<EngineClient<PipeTransport>>>,
}

/// The image of the engine host the client accepts (docs/20 §7.1, H-174).
fn engine_image(explicit: Option<String>) -> PathBuf {
    if let Some(path) = explicit {
        return PathBuf::from(path);
    }
    if let Ok(path) = std::env::var("CRUCIBLE_ENGINE_IMAGE") {
        return PathBuf::from(path);
    }
    let mut path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    path.pop();
    path.join("crucible-engine.exe")
}

fn error_value(err: UiError) -> Value {
    match err {
        UiError::Rpc {
            code,
            message,
            exit_code,
            reason_code,
            reason,
            detail,
            failed,
        } => {
            let kind = if exit_code == 7 { "locked" } else { "error" };
            let mut value = json!({
                "kind": kind,
                "message": message,
                "code": code,
                "exit_code": exit_code,
            });
            if let Some(text) = reason_code {
                value["reason_code"] = json!(text);
            }
            if let Some(text) = reason {
                value["reason"] = json!(text);
            }
            if let Some(text) = detail {
                value["detail"] = json!(text);
            }
            let has_failed = match &failed {
                Value::Null => false,
                Value::Array(items) => !items.is_empty(),
                _ => true,
            };
            if has_failed {
                value["failed"] = failed;
            }
            value
        }
        other => json!({
            "kind": if other.is_capability_denied() { "locked" } else { "error" },
            "message": other.message(),
        }),
    }
}

/// Starts the engine host from `image`, hidden and detached, so that a
/// double-click on the interface is the whole first start (portable contract,
/// point c). The host finds its own configuration next to its executable.
/// It is not a child the interface stops: closing the window never stops a
/// run (U9), and the next interface reuses the same host.
#[cfg(windows)]
fn start_engine(image: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let mut command = std::process::Command::new(image);
    if let Some(directory) = image.parent() {
        command.current_dir(directory);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
fn start_engine(_image: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "the engine host runs on Windows only",
    ))
}

/// Connects to the running host; when none answers and the engine image is
/// installed next to the interface, starts it and waits for its pipe.
fn connect_or_start(image: &std::path::Path) -> Result<PipeTransport, UiError> {
    let first = match PipeTransport::connect_verified(image) {
        Ok(transport) => return Ok(transport),
        Err(err) => err,
    };
    if !image.is_file() || start_engine(image).is_err() {
        return Err(first);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        match PipeTransport::connect_verified(image) {
            Ok(transport) => return Ok(transport),
            Err(err) if std::time::Instant::now() >= deadline => return Err(err),
            Err(_) => {}
        }
    }
}

/// Connects to the host and answers with the Connection screen (§3).
#[tauri::command(async)]
fn connect(app: State<'_, App>, image: Option<String>) -> Value {
    let transport = match connect_or_start(&engine_image(image)) {
        Ok(transport) => transport,
        Err(err) => return error_value(err),
    };
    let mut client = EngineClient::new(transport);
    let hello = match client.call("session.hello", json!({})) {
        Ok(result) => result,
        Err(err) => return error_value(err),
    };
    let view = SessionView::from_result(&hello);
    *app.client.lock().expect("the connection") = Some(client);
    json!({
        "kind": "ready",
        "engine_version": view.engine_version,
        "unicode_version": view.unicode_version,
        "actor_sid": view.actor_sid,
        "actor_name": view.actor_name,
        "roles": view.roles,
        "capabilities": view.capabilities,
        "signature_profile": view.signature_profile,
    })
}

/// Calls one method of the host and answers with its result.
#[tauri::command(async)]
fn call(app: State<'_, App>, method: String, params: Value) -> Value {
    let mut guard = app.client.lock().expect("the connection");
    let Some(client) = guard.as_mut() else {
        return error_value(UiError::NotConnected("not connected".to_string()));
    };
    // The personal signature comes first, so the re-authentication binds the
    // parameters that carry it (docs/14 §1.3).
    let params = if crucible_engine::personal::required(&method) {
        match signed_personally(client, &method, params) {
            Ok(params) => params,
            Err(err) => return error_value(err),
        }
    } else {
        params
    };
    let answer = if crucible_engine::reauth::required(&method) {
        reauthenticated(client, &method, params)
    } else {
        client.call(&method, params)
    };
    match answer {
        Ok(result) => json!({"kind": "ready", "result": result}),
        Err(err) => error_value(err),
    }
}

/// A sign-off of a person with an enrolled key: the key in their Windows
/// profile signs the host's challenge for this act and these parameters.
fn signed_personally(
    client: &mut EngineClient<PipeTransport>,
    method: &str,
    params: Value,
) -> Result<Value, UiError> {
    let status = client.call("signer.status", json!({}))?;
    if status.get("enrolled").and_then(Value::as_bool) != Some(true) {
        // The host decides whether an act without a key is accepted.
        return Ok(params);
    }
    let challenge = client.call(
        "signer.challenge",
        json!({ "method": method, "params": params }),
    )?;
    let refused = |message: &str| UiError::Rpc {
        code: 0,
        message: message.to_string(),
        exit_code: 7,
        reason_code: None,
        reason: Some("PERSONAL_SIGNATURE_FAILED".to_string()),
        detail: None,
        failed: Value::Null,
    };
    let id = challenge
        .get("challenge_id")
        .and_then(Value::as_str)
        .ok_or_else(|| refused("The host gave no challenge to sign."))?
        .to_string();
    let text = challenge
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| refused("The host gave no text to sign."))?
        .to_string();
    let signature = crucible_engine::personal::UserKey::open_or_create()
        .and_then(|key| key.sign(text.as_bytes()))
        .map_err(|_| refused("Your personal signing key could not sign this act."))?;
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
    Ok(act)
}

/// An act of the reauth list: the person types their Windows credentials in
/// the system prompt, and the host verifies them before the act (docs/14 §1.3).
#[cfg(windows)]
fn reauthenticated(
    client: &mut EngineClient<PipeTransport>,
    method: &str,
    params: Value,
) -> Result<Value, UiError> {
    let refused = |message: &str| UiError::Rpc {
        code: 0,
        message: message.to_string(),
        exit_code: 7,
        reason_code: None,
        reason: Some("REAUTH_FAILED".to_string()),
        detail: None,
        failed: Value::Null,
    };
    let credentials = crucible_engine::reauth::prompt_credentials(
        "CRUCIBLE: confirm it is you",
        &format!(
            "This act is signed in your name ({method}). Type the password of your Windows account."
        ),
    )
    .map_err(|_| refused("The Windows credential prompt could not be shown."))?
    .ok_or_else(|| refused("The re-authentication was cancelled; nothing was signed."))?;
    let mut initiator = credentials
        .initiator()
        .map_err(|_| refused("Windows did not accept these credentials."))?;
    drop(credentials);
    client.call_reauthenticated(method, params, &mut initiator)
}

#[cfg(not(windows))]
fn reauthenticated(
    client: &mut EngineClient<PipeTransport>,
    method: &str,
    params: Value,
) -> Result<Value, UiError> {
    client.call(method, params)
}

/// The runs of a project, as view models.
#[tauri::command(async)]
fn runs(app: State<'_, App>, project_id: String) -> Value {
    let mut guard = app.client.lock().expect("the connection");
    let Some(client) = guard.as_mut() else {
        return error_value(UiError::NotConnected("not connected".to_string()));
    };
    match client
        .call("run.list", json!({ "project_id": project_id }))
        .and_then(|result| runs_from_result(&result))
    {
        Ok(runs) => json!({"kind": "ready", "runs": runs}),
        Err(err) => error_value(err),
    }
}

/// The inventory of the acceptance criteria (docs/10 §33).
#[tauri::command]
fn criteria() -> Value {
    let items: Vec<Value> = CRITERIA
        .iter()
        .map(|criterion| {
            json!({
                "id": criterion.id,
                "text": criterion.text,
                "status": match criterion.status {
                    crucible_ui_core::criteria::CriterionStatus::Enforced => "enforced",
                    crucible_ui_core::criteria::CriterionStatus::NeedsEngineMethod => "waits",
                    crucible_ui_core::criteria::CriterionStatus::NotStarted => "not_started",
                },
                "evidence": criterion.evidence,
            })
        })
        .collect();
    json!({ "criteria": items })
}

/// The engine version this interface was built against.
#[tauri::command]
fn version() -> Value {
    json!({
        "engine_version": crucible_core::ENGINE_VERSION,
        "unicode_version": crucible_core::UNICODE_VERSION,
    })
}

fn main() {
    tauri::Builder::default()
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            connect, call, runs, criteria, version
        ])
        .run(tauri::generate_context!())
        .expect("the interface starts");
}
