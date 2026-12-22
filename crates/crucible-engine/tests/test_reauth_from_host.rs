//! Re-authentication at signature time, verified by the host (docs/14 §1.3,
//! docs/03 §12.3, H-198).
//!
//! A host **without** the test bypass serves an act of the reauth list only
//! with a session it verified itself: the SSPI Negotiate exchange of
//! `auth.begin` / `auth.step` must authenticate the same SID as the caller,
//! and the session is bound to the method and the parameters and spent once.
//! The client side here uses the credentials of the current logon (there is no
//! one to type a password); the host side is the product's.

#![cfg(windows)]

mod common;

use std::sync::Arc;

use common::*;
use crucible_core::config::Config;
use crucible_core::log::MemorySink;
use crucible_engine::auth::Actor;
use crucible_engine::host::Host;
use crucible_engine::reauth::{run_exchange, Initiator, StepAnswer};
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};

const PROJECT: &str = "prj_reauth";

fn call(host: &Host, who: &Actor, method: &str, params: Value) -> Response {
    host.dispatch(who, &Request::new(1, method, params))
}

fn ok(response: &Response, what: &str) -> Value {
    assert!(response.error.is_none(), "{what}: {:?}", response.error);
    response.result.clone().expect("a result")
}

fn refusal(response: &Response) -> String {
    let error = response.error.as_ref().expect("a refusal");
    serde_json::to_string(error).expect("the error serialises")
}

/// The account that runs the test, with every role: SSPI authenticates it.
fn me() -> Actor {
    let sid = crucible_engine::pipe::current_process_sid().expect("the SID of the test");
    Actor {
        name: format!("LOCAL\\{sid}"),
        sid,
    }
}

/// A host whose installation configuration has no bypass.
fn strict_host(name: &str) -> (std::path::PathBuf, Host) {
    let root = scratch(name);
    let directory = root.join("config");
    std::fs::create_dir_all(&directory).expect("the config directory");
    std::fs::write(directory.join("roles.toml"), ROLES.replace(SID, &me().sid))
        .expect("roles.toml");
    let mut config = Config::default();
    config.runtime.security.allow_dev_unsigned = true;
    config.runtime.data_root = root.to_string_lossy().to_string();
    assert!(!config.runtime.security.reauth_bypass_for_tests);
    let host = Host::new(
        config,
        root.clone(),
        Arc::new(TestProbes::default()),
        Arc::new(MemorySink::new()),
    )
    .expect("the host is built");
    (root, host)
}

/// A project with one run whose contract is snapshotted.
fn fixture(name: &str) -> (std::path::PathBuf, Host) {
    let (root, host) = strict_host(name);
    let source = root.join("source");
    std::fs::create_dir_all(&source).expect("the source directory");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, PROJECT, &source, &cde, true, 1000);
    ok(
        &call(
            &host,
            &me(),
            "project.create",
            json!({ "project_id": PROJECT, "config_path": config.to_string_lossy() }),
        ),
        "project.create",
    );
    let key = project_key(&root, PROJECT);
    let extract = build_extract(&root, PROJECT, key, 1000);
    ok(
        &call(
            &host,
            &me(),
            "run.create",
            json!({ "project_id": PROJECT, "extract": extract.to_b3() }),
        ),
        "run.create",
    );
    ok(
        &call(
            &host,
            &me(),
            "contract.snapshot",
            json!({ "project_id": PROJECT, "run_id": "run_1" }),
        ),
        "contract.snapshot",
    );
    (root, host)
}

/// Opens a session for `method` with `params` and completes the exchange
/// with the credentials of the current logon. Returns the session id.
fn reauthenticate(host: &Host, who: &Actor, method: &str, params: &Value) -> String {
    let begun = ok(
        &call(
            host,
            who,
            "auth.begin",
            json!({ "method": method, "params": params }),
        ),
        "auth.begin",
    );
    assert_eq!(begun["package"], json!("Negotiate"));
    let auth_id = begun["auth_id"].as_str().expect("a session").to_string();
    let mut initiator = Initiator::new(None).expect("the credentials of the logon");
    run_exchange(&mut initiator, |token| {
        let answer = call(
            host,
            who,
            "auth.step",
            json!({
                "auth_id": auth_id,
                "token": crucible_core::b64::base64url_nopad(token),
            }),
        );
        let result = answer.result.ok_or_else(|| {
            crucible_core::error::CrucibleError::new(
                crucible_core::error::ErrorCode::PreconditionFailed,
            )
        })?;
        Ok(StepAnswer {
            token: crucible_core::b64::base64url_nopad_decode(
                result["token"].as_str().unwrap_or_default(),
            )
            .unwrap_or_default(),
            done: result["done"].as_bool().unwrap_or(false),
        })
    })
    .expect("the host verifies the logon");
    auth_id
}

fn decision() -> Value {
    json!({
        "project_id": PROJECT,
        "run_id": "run_1",
        "policy": { "id": "POL-1", "kind": "sentinel" },
    })
}

fn project_events(root: &std::path::Path) -> Vec<Value> {
    let path = root
        .join("projects")
        .join(PROJECT)
        .join("audit")
        .join("chains")
        .join("project.jsonl");
    std::fs::read_to_string(path)
        .expect("the project chain")
        .lines()
        .map(|line| serde_json::from_str(line).expect("an event"))
        .collect()
}

#[test]
fn an_act_without_a_verified_session_is_refused_before_anything_is_written() {
    let (root, host) = fixture("reauth-refused");
    let before = project_events(&root).len();
    let refused = call(&host, &me(), "policy.decide", decision());
    assert!(
        refusal(&refused).contains("needs re-authentication"),
        "{}",
        refusal(&refused)
    );
    // A session opened but never verified is not enough either.
    let begun = ok(
        &call(
            &host,
            &me(),
            "auth.begin",
            json!({ "method": "policy.decide", "params": decision() }),
        ),
        "auth.begin",
    );
    let mut act = decision();
    act["reauth"] = begun["auth_id"].clone();
    let refused = call(&host, &me(), "policy.decide", act);
    assert!(
        refusal(&refused).contains("not verified"),
        "{}",
        refusal(&refused)
    );
    assert_eq!(project_events(&root).len(), before, "nothing was written");
    // A read never needs it.
    ok(
        &call(
            &host,
            &me(),
            "run.state",
            json!({ "project_id": PROJECT, "run_id": "run_1" }),
        ),
        "run.state",
    );
}

#[test]
fn a_verified_session_serves_its_act_once_and_the_event_records_it() {
    let (root, host) = fixture("reauth-served");
    let who = me();
    let auth_id = reauthenticate(&host, &who, "policy.decide", &decision());

    // The session is bound to the parameters: another policy is refused and
    // spends it.
    let mut other = decision();
    other["policy"]["id"] = json!("POL-2");
    other["reauth"] = json!(auth_id);
    let refused = call(&host, &who, "policy.decide", other);
    assert!(
        refusal(&refused).contains("other parameters"),
        "{}",
        refusal(&refused)
    );

    // Bound to the method.
    let auth_id = reauthenticate(&host, &who, "policy.decide", &decision());
    let mut amendment = json!({
        "project_id": PROJECT, "run_id": "run_1", "amendment": { "id": "AM-1" },
    });
    amendment["reauth"] = json!(auth_id);
    let refused = call(&host, &who, "amendment.apply", amendment);
    assert!(
        refusal(&refused).contains("another method"),
        "{}",
        refusal(&refused)
    );

    // Bound to the caller: another account cannot use it.
    let auth_id = reauthenticate(&host, &who, "policy.decide", &decision());
    let mut act = decision();
    act["reauth"] = json!(auth_id);
    let stranger = Actor {
        sid: "S-1-5-21-1-4004".to_string(),
        name: "DOM\\stranger".to_string(),
    };
    let refused = call(&host, &stranger, "policy.decide", act);
    assert!(
        refusal(&refused).contains("another account"),
        "{}",
        refusal(&refused)
    );

    // The right act: served, and its event says how the person was verified.
    let auth_id = reauthenticate(&host, &who, "policy.decide", &decision());
    let mut act = decision();
    act["reauth"] = json!(auth_id);
    ok(
        &call(&host, &who, "policy.decide", act.clone()),
        "policy.decide",
    );
    let events = project_events(&root);
    let last = events.last().expect("an event");
    assert_eq!(last["data"]["reauth"]["method"], json!("sspi/Negotiate"));
    assert_eq!(last["data"]["reauth"]["sid"], json!(who.sid));
    assert_eq!(last["data"]["reauth"]["auth_id"], json!(auth_id));
    // The session id is not part of what the decision recorded.
    assert!(!serde_json::to_string(&last["subject"])
        .unwrap()
        .contains(&auth_id));

    // Once only.
    let replay = call(&host, &who, "policy.decide", act);
    assert!(
        refusal(&replay).contains("was used"),
        "{}",
        refusal(&replay)
    );
}

#[test]
fn a_session_cannot_be_completed_by_another_account_than_the_caller() {
    let (_root, host) = fixture("reauth-other-sid");
    // The caller claims another SID than the logon the credentials prove.
    let caller = Actor {
        sid: "S-1-5-21-1-1001".to_string(),
        name: "DOM\\someone".to_string(),
    };
    let begun = call(
        &host,
        &caller,
        "auth.begin",
        json!({ "method": "policy.decide", "params": decision() }),
    );
    let auth_id = ok(&begun, "auth.begin")["auth_id"]
        .as_str()
        .expect("a session")
        .to_string();
    let mut initiator = Initiator::new(None).expect("the credentials of the logon");
    let mut last_refusal = String::new();
    let outcome = run_exchange(&mut initiator, |token| {
        let answer = call(
            &host,
            &caller,
            "auth.step",
            json!({
                "auth_id": auth_id,
                "token": crucible_core::b64::base64url_nopad(token),
            }),
        );
        match answer.result {
            Some(result) => Ok(StepAnswer {
                token: crucible_core::b64::base64url_nopad_decode(
                    result["token"].as_str().unwrap_or_default(),
                )
                .unwrap_or_default(),
                done: result["done"].as_bool().unwrap_or(false),
            }),
            None => {
                last_refusal = refusal(&answer);
                Err(crucible_core::error::CrucibleError::new(
                    crucible_core::error::ErrorCode::PreconditionFailed,
                ))
            }
        }
    });
    assert!(outcome.is_err());
    assert!(
        last_refusal.contains("not those of the account that calls"),
        "{last_refusal}"
    );
}
