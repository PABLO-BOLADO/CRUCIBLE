//! Personal signatures of the sign-off acts, checked by the host (docs/14
//! §1.3, target model with the CNG software key provider).
//!
//! A Supervisor enrols a person's public key (`signer.enroll`), and
//! `SIGNER_ENROLLED` is written to the chain of every open project. From then
//! on a sign-off act of that person is served only with their signature over
//! a challenge the host issued for that act and those parameters, once. The
//! person's key here is an ephemeral CNG key: the tests never store a key in
//! the profile of the account that runs them.

#![cfg(windows)]

mod common;

use std::sync::Arc;

use common::*;
use crucible_core::config::Config;
use crucible_core::log::MemorySink;
use crucible_engine::auth::Actor;
use crucible_engine::host::Host;
use crucible_engine::personal::UserKey;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};

const PROJECT: &str = "prj_signer";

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

/// An account that holds no Supervisor role.
fn operator() -> Actor {
    Actor {
        sid: "S-1-5-21-1-2002".to_string(),
        name: "DOM\\operator".to_string(),
    }
}

const ROLES_WITH_OPERATOR: &str = r#"
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-1-1001"
roles = ["Operator", "Supervisor", "Auditor", "Release"]

[[actor]]
sid = "S-1-5-21-1-2002"
roles = ["Operator"]
"#;

fn host_with(name: &str, require_for_everyone: bool) -> (std::path::PathBuf, Host) {
    let root = scratch(name);
    let directory = root.join("config");
    std::fs::create_dir_all(&directory).expect("the config directory");
    std::fs::write(directory.join("roles.toml"), ROLES_WITH_OPERATOR).expect("roles.toml");
    let mut config = Config::default();
    config.runtime.security.allow_dev_unsigned = true;
    config.runtime.security.reauth_bypass_for_tests = true;
    config.runtime.security.require_personal_signature = require_for_everyone;
    config.runtime.data_root = root.to_string_lossy().to_string();
    let host = Host::new(
        config,
        root.clone(),
        Arc::new(TestProbes::default()),
        Arc::new(MemorySink::new()),
    )
    .expect("the host is built");
    (root, host)
}

fn with_project(name: &str) -> (std::path::PathBuf, Host) {
    let (root, host) = host_with(name, false);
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
            &actor(),
            "project.create",
            json!({ "project_id": PROJECT, "config_path": config.to_string_lossy() }),
        ),
        "project.create",
    );
    (root, host)
}

fn enrol(host: &Host, key: &UserKey) -> Value {
    let public = key.public_key().expect("the public key");
    ok(
        &call(
            host,
            &actor(),
            "signer.enroll",
            json!({
                "sid": SID,
                "name": format!("DOM\\{SID}"),
                "public_key": crucible_core::b64::base64url_nopad(&public),
            }),
        ),
        "signer.enroll",
    )
}

/// The parameters of a sign-off whose run does not exist: the personal check
/// comes before the act, so an accepted signature is followed by the act's own
/// refusal (the run is unknown), never by a signature refusal.
fn signoff() -> Value {
    json!({ "project_id": PROJECT, "run_id": "run_9", "plan_hash": "b3:none" })
}

fn signed_by(host: &Host, key: &UserKey, method: &str, params: &Value) -> Value {
    let challenge = ok(
        &call(
            host,
            &actor(),
            "signer.challenge",
            json!({ "method": method, "params": params }),
        ),
        "signer.challenge",
    );
    let text = challenge["text"].as_str().expect("a text");
    let signature = key.sign(text.as_bytes()).expect("signed");
    let mut act = params.clone();
    act["personal_signature"] = json!({
        "challenge_id": challenge["challenge_id"],
        "signature": crucible_core::b64::base64url_nopad(&signature),
    });
    act
}

#[test]
fn a_supervisor_enrols_a_key_and_the_open_project_records_it() {
    let (root, host) = with_project("signer-enrol");
    let key = UserKey::ephemeral().expect("a key");
    let refused = call(
        &host,
        &operator(),
        "signer.enroll",
        json!({ "sid": SID, "name": "DOM\\x", "public_key": "AAAA" }),
    );
    assert!(
        refusal(&refused).contains("Supervisor"),
        "{}",
        refusal(&refused)
    );

    let status = ok(&call(&host, &actor(), "signer.status", json!({})), "status");
    assert_eq!(status["enrolled"], json!(false));
    let answer = enrol(&host, &key);
    assert_eq!(answer["recorded"].as_array().expect("recorded").len(), 1);
    let status = ok(&call(&host, &actor(), "signer.status", json!({})), "status");
    assert_eq!(status["enrolled"], json!(true));
    assert_eq!(status["key_id"], answer["key_id"]);
    assert!(root.join("config").join("signers.toml").exists());

    let chain = std::fs::read_to_string(
        root.join("projects")
            .join(PROJECT)
            .join("audit")
            .join("chains")
            .join("project.jsonl"),
    )
    .expect("the chain");
    let enrolled: Vec<Value> = chain
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("an event"))
        .filter(|event| event["kind"] == json!("SIGNER_ENROLLED"))
        .collect();
    assert_eq!(enrolled.len(), 1);
    assert_eq!(enrolled[0]["data"]["key_id"], answer["key_id"]);
    assert!(enrolled[0]["signature"].is_string(), "the event is signed");

    // A key that is not a P-256 point is refused before it is written.
    let mut off = key.public_key().expect("the public key");
    off[63] ^= 1;
    let refused = call(
        &host,
        &actor(),
        "signer.enroll",
        json!({ "sid": SID, "name": "DOM\\x", "public_key": crucible_core::b64::base64url_nopad(&off) }),
    );
    assert!(refused.error.is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_enrolled_person_signs_each_sign_off_once_with_their_own_key() {
    let (root, host) = with_project("signer-act");
    let key = UserKey::ephemeral().expect("a key");
    enrol(&host, &key);

    // Without the signature the act is refused before it runs.
    let unsigned = call(&host, &actor(), "gate.signoff1", signoff());
    assert!(
        refusal(&unsigned).contains("needs the person's signature"),
        "{}",
        refusal(&unsigned)
    );

    // Signed: the personal check passes and the act itself answers.
    let act = signed_by(&host, &key, "gate.signoff1", &signoff());
    let answered = call(&host, &actor(), "gate.signoff1", act.clone());
    let text = answered
        .error
        .as_ref()
        .map(|_| refusal(&answered))
        .unwrap_or_default();
    assert!(
        !text.contains("personal signature"),
        "the signature was accepted: {text}"
    );

    // The same signature again: the challenge was spent.
    let replay = call(&host, &actor(), "gate.signoff1", act);
    assert!(
        refusal(&replay).contains("was used"),
        "{}",
        refusal(&replay)
    );

    // A challenge of one act does not sign another.
    let other_act = signed_by(&host, &key, "gate.signoff1", &signoff());
    let moved = call(&host, &actor(), "gate.signoff2", other_act);
    assert!(
        refusal(&moved).contains("another act"),
        "{}",
        refusal(&moved)
    );

    // Other parameters than the challenge's.
    let mut changed = signed_by(&host, &key, "gate.signoff1", &signoff());
    changed["plan_hash"] = json!("b3:other");
    let refused = call(&host, &actor(), "gate.signoff1", changed);
    assert!(
        refusal(&refused).contains("other parameters"),
        "{}",
        refusal(&refused)
    );

    // Another key than the enrolled one.
    let impostor = UserKey::ephemeral().expect("another key");
    let forged = signed_by(&host, &impostor, "gate.signoff1", &signoff());
    let refused = call(&host, &actor(), "gate.signoff1", forged);
    assert!(
        refusal(&refused).contains("does not verify"),
        "{}",
        refusal(&refused)
    );

    // Only sign-off acts have challenges.
    let refused = call(
        &host,
        &actor(),
        "signer.challenge",
        json!({ "method": "policy.decide", "params": {} }),
    );
    assert!(refusal(&refused).contains("not a sign-off act"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_installation_can_require_a_key_from_everyone() {
    let (root, host) = host_with("signer-required", true);
    let refused = call(&host, &actor(), "gate.signoff1", signoff());
    assert!(
        refusal(&refused).contains("no enrolled key"),
        "{}",
        refusal(&refused)
    );
    // Without the requirement, a person with no key acts as before.
    let (root_open, open) = host_with("signer-open", false);
    let answered = call(&open, &actor(), "gate.signoff1", signoff());
    let text = answered
        .error
        .as_ref()
        .map(|_| refusal(&answered))
        .unwrap_or_default();
    assert!(!text.contains("personal signature"), "{text}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&root_open);
}
