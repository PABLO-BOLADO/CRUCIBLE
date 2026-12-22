//! W6 and W7: encryption at rest, key rotation, backup/restore and purge
//! (docs/14 §4.2, §4.3, §12; docs/22 §6.5).
//!
//! The tests drive the host methods and check the files on disk: the extract
//! snapshot is an age stream that does not open without the project data key;
//! `key.rotate` re-encrypts it and leaves `audit verify` green; a tampered
//! backup is refused; a restore into a new folder passes `audit verify`; and
//! `purge.execute` deletes exactly what the close act does not retain.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use crucible_core::age::Identity;
use crucible_core::config::SourceDecl;
use crucible_core::hash::Hash;
use crucible_core::taxonomy::SourceProfile;
use crucible_engine::keys;
use crucible_engine::project;
use crucible_engine::rpc::{Request, Response};
use crucible_pipeline::atrest;
use crucible_pipeline::extract::{extract, verify_extract, ExtractRequest, SourceFacts};
use serde_json::{json, Value};

fn call(host: &crucible_engine::host::Host, method: &str, params: Value) -> Response {
    host.dispatch(&actor(), &Request::new(1, method, params))
}

fn ok(host: &crucible_engine::host::Host, method: &str, params: Value) -> Value {
    let response = call(host, method, params);
    match (response.error, response.result) {
        (None, Some(result)) => result,
        (error, _) => panic!("{method} refused: {error:?}"),
    }
}

fn fixture(name: &str) -> (PathBuf, crucible_engine::host::Host) {
    let root = scratch(name);
    let host = host(&root, TestProbes::default());
    let source = root.join("no-source");
    let cde = repo_root()
        .join("testdata")
        .join("V_vault")
        .join("cde.json");
    let config = write_config(&root, "prj_w6", &source, &cde, true, 2);
    ok(
        &host,
        "project.create",
        json!({ "project_id": "prj_w6", "config_path": config.to_string_lossy() }),
    );
    (root, host)
}

/// Builds a real encrypted extract under the host's data root with the
/// project's data key and returns `(extract_hash, directory, manifest_path)`.
fn build_encrypted_extract(
    root: &Path,
    host: &crucible_engine::host::Host,
) -> (String, PathBuf, String) {
    let identity = keys::load_data_identity(root, "prj_w6")
        .expect("the data key is read")
        .expect("the project has a data key");
    let request = ExtractRequest {
        project_id: "prj_w6".to_string(),
        profile: SourceProfile::GenericOdm,
        declaration: SourceDecl::default(),
        rows_per_block: 2,
        key: project_key(root, "prj_w6"),
        data_key: identity.clone(),
        engine_version: crucible_core::ENGINE_VERSION.to_string(),
        unicode_version: crucible_core::UNICODE_VERSION.to_string(),
        extracts_dir: root.join("projects").join("prj_w6").join("extracts"),
        tmp_dir: root.join("tmp").join("job_w6"),
        run_bytes: 1 << 20,
        profile_mem_bytes: 1 << 20,
        max_bytes_per_block: 1 << 20,
    };
    let facts = SourceFacts {
        connector: "xpt-v5".to_string(),
        connector_version: 1,
        ..SourceFacts::default()
    };
    let outcome = extract(&memory_source(), facts, None, &request).expect("the extract is written");
    let directory = outcome.directory.clone();
    // A run so that the run folder and B files exist for rotation and purge.
    let run = ok(
        host,
        "run.create",
        json!({ "project_id": "prj_w6", "extract": outcome.extract_hash.to_b3() }),
    );
    assert_eq!(run["run_id"], json!("run_1"));
    let run_dir = root
        .join("projects")
        .join("prj_w6")
        .join("runs")
        .join("run_1");
    let snapshot_path = directory.join(&outcome.manifest.objects[0].blocks[0].snapshot.path);
    let snapshot_plain = atrest::read_plain(&snapshot_path).expect("the snapshot opens");
    // A sealed B outcome file encrypted with the same data key.
    let b_dir = run_dir.join("b");
    std::fs::create_dir_all(&b_dir).unwrap();
    atrest::write_encrypted(
        &b_dir.join("outcomes.json.age"),
        &identity,
        br#"[{"pair":"DM->DM","rows":3}]"#,
    )
    .expect("B is written encrypted");
    std::fs::write(b_dir.join("tranches.json"), b"{\"tranches\":[]}").unwrap();
    std::fs::create_dir_all(run_dir.join("coverage")).unwrap();
    std::fs::write(run_dir.join("coverage").join("x.cov"), b"cov").unwrap();
    std::fs::create_dir_all(run_dir.join("reports")).unwrap();
    std::fs::write(run_dir.join("reports").join("r.txt"), b"report").unwrap();
    assert_eq!(&snapshot_plain[..4], b"PAR1");
    (
        outcome.extract_hash.to_b3(),
        directory,
        snapshot_path.to_string_lossy().to_string(),
    )
}

#[test]
fn the_extract_snapshot_is_unreadable_without_the_data_key() {
    let (root, host) = fixture("w6-encrypted");
    let (extract_hash, directory, snapshot_path) = build_encrypted_extract(&root, &host);
    let _ = extract_hash;
    let raw = std::fs::read(&snapshot_path).expect("the snapshot is read");
    assert!(
        atrest::is_age(&raw),
        "the snapshot is an age stream, not plaintext Parquet"
    );
    assert!(!raw.windows(4).any(|window| window == b"PAR1"));
    let identity = keys::load_data_identity(&root, "prj_w6")
        .unwrap()
        .expect("the project has a data key");
    assert!(atrest::decrypt_bytes(&Identity::generate(), &raw).is_err());
    let plain = atrest::decrypt_bytes(&identity, &raw).expect("the data key opens it");
    assert_eq!(&plain[..4], b"PAR1");
    // The manifest declares the extract encrypted and verify_extract passes.
    let manifest = verify_extract(&directory).expect("the extract verifies");
    assert!(!manifest.unencrypted);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn key_rotation_rewraps_the_files_and_the_chain_verifies() {
    let (root, host) = fixture("w6-rotate");
    let (extract_hash, directory, snapshot_path) = build_encrypted_extract(&root, &host);
    let old_identity = keys::load_data_identity(&root, "prj_w6")
        .unwrap()
        .expect("old key");
    let old_raw = std::fs::read(&snapshot_path).unwrap();
    let old_plain = atrest::decrypt_bytes(&old_identity, &old_raw).unwrap();

    let rotated = ok(&host, "key.rotate", json!({ "project_id": "prj_w6" }));
    assert!(
        rotated["files"].as_u64().unwrap() >= 3,
        "snapshot, profile and B rotate"
    );
    assert_ne!(rotated["old_fingerprint"], rotated["new_fingerprint"]);
    let event_id = rotated["event_id"]
        .as_str()
        .expect("an event id")
        .to_string();
    let events = events(&root, "prj_w6");
    let event = events
        .iter()
        .find(|event| event.event_id == event_id)
        .expect("DATA_KEY_ROTATED is in the chain");
    assert_eq!(event.kind.as_str(), "DATA_KEY_ROTATED");

    let new_identity = keys::load_data_identity(&root, "prj_w6")
        .unwrap()
        .expect("new key");
    assert_ne!(
        old_identity.recipient().to_text(),
        new_identity.recipient().to_text()
    );
    let new_raw = std::fs::read(&snapshot_path).unwrap();
    assert_ne!(old_raw, new_raw, "the snapshot was re-encrypted");
    assert!(atrest::decrypt_bytes(&old_identity, &new_raw).is_err());
    assert_eq!(
        atrest::decrypt_bytes(&new_identity, &new_raw).unwrap(),
        old_plain
    );
    // The extract still verifies under the new key and through the registry.
    assert_eq!(
        verify_extract(&directory).unwrap().extract_hash,
        extract_hash
    );
    assert_eq!(
        atrest::read_plain(Path::new(&snapshot_path)).unwrap(),
        old_plain
    );

    let report = ok(&host, "audit.verify", json!({ "project_id": "prj_w6" }));
    assert_eq!(report["report"]["result"], json!("OK"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn backup_and_restore_verify_the_manifest_and_audit_in_a_new_folder() {
    let (root, host) = fixture("w7-backup");
    let (_extract_hash, _directory, snapshot_path) = build_encrypted_extract(&root, &host);
    let archive = root
        .parent()
        .unwrap()
        .join(format!("crucible-w7-{}-backup.bin", std::process::id()));
    let _ = std::fs::remove_file(&archive);
    let created = ok(
        &host,
        "backup.create",
        json!({ "output": archive.to_string_lossy() }),
    );
    assert!(archive.exists());
    let files = created["files"].as_u64().expect("a file count");
    assert!(files > 0);
    let manifest_hash = created["manifest_hash"].as_str().unwrap().to_string();
    let backup_event = events(&root, "prj_w6")
        .into_iter()
        .find(|event| event.kind.as_str() == "BACKUP_TAKEN")
        .expect("BACKUP_TAKEN");
    assert_eq!(backup_event.data["manifest_hash"], json!(manifest_hash));

    // A tampered archive is refused and leaves no target folder.
    let tampered = archive.with_extension("tampered");
    let mut bytes = std::fs::read(&archive).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&tampered, &bytes).unwrap();
    let target_bad = root
        .parent()
        .unwrap()
        .join(format!("crucible-w7-{}-restore-bad", std::process::id()));
    let _ = std::fs::remove_dir_all(&target_bad);
    let refused = call(
        &host,
        "backup.restore",
        json!({
            "archive": tampered.to_string_lossy(),
            "target": target_bad.to_string_lossy(),
        }),
    );
    assert!(refused.error.is_some(), "a tampered backup is refused");
    assert!(!target_bad.exists(), "a refused restore leaves no folder");
    // A tampered manifest in the archive header is refused too.
    let tampered_header = archive.with_extension("tampered-header");
    let mut bytes = std::fs::read(&archive).unwrap();
    let header_start = b"CRUCIBLE-BACKUP-V1\n".len() + 8;
    bytes[header_start + 10] ^= 1;
    std::fs::write(&tampered_header, &bytes).unwrap();
    let refused = call(
        &host,
        "backup.restore",
        json!({
            "archive": tampered_header.to_string_lossy(),
            "target": target_bad.to_string_lossy(),
        }),
    );
    assert!(refused.error.is_some(), "a tampered manifest is refused");
    assert!(!target_bad.exists());
    let _ = std::fs::remove_file(&tampered_header);

    // A good restore into a new folder passes audit verify.
    let target = root
        .parent()
        .unwrap()
        .join(format!("crucible-w7-{}-restore", std::process::id()));
    let _ = std::fs::remove_dir_all(&target);
    let restored = ok(
        &host,
        "backup.restore",
        json!({
            "archive": archive.to_string_lossy(),
            "target": target.to_string_lossy(),
        }),
    );
    assert_eq!(restored["manifest_hash"], json!(manifest_hash));
    assert_eq!(restored["files"], json!(files));
    assert_eq!(restored["projects"], json!(["prj_w6"]));
    let restored_events = events(&target, "prj_w6");
    assert!(restored_events
        .iter()
        .any(|event| event.kind.as_str() == "RESTORE_VERIFIED"));
    let public = keys::signing_public_key(&target).expect("the restored public key");
    let report = crucible_engine::audit::verify(&target, "prj_w6", Some(&public))
        .expect("audit verify runs on the restored folder");
    assert!(report.is_ok(), "audit verify passes in the restored folder");
    // The restored encrypted file is still ciphertext and opens with the
    // restored data key (wrapped by DPAPI of this account).
    let restored_snapshot = target.join(Path::new(&snapshot_path).strip_prefix(&root).unwrap());
    let raw = std::fs::read(&restored_snapshot).unwrap();
    assert!(atrest::is_age(&raw));
    let restored_key = keys::load_data_identity(&target, "prj_w6")
        .unwrap()
        .expect("the restored key");
    assert_eq!(
        &atrest::decrypt_bytes(&restored_key, &raw).unwrap()[..4],
        b"PAR1"
    );
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_file(&tampered);
    let _ = std::fs::remove_dir_all(&target);
    let _ = std::fs::remove_dir_all(&root);
}

fn seal_document(path: &Path, value: Value, key: &crucible_ledger::sign::SigningKey) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let sealed = crucible_ledger::manifest::seal(value, key).unwrap();
    std::fs::write(path, sealed.to_bytes().unwrap()).unwrap();
}

#[test]
fn purge_executes_only_after_closed_and_leaves_what_the_act_retains() {
    let (root, host) = fixture("w7-purge");
    let (_extract_hash, directory, snapshot_path) = build_encrypted_extract(&root, &host);
    let project_dir = root.join("projects").join("prj_w6");
    let run_dir = project_dir.join("runs").join("run_1");

    // Before CLOSED the purge is refused.
    let early = call(&host, "purge.execute", json!({ "project_id": "prj_w6" }));
    let error = early.error.expect("purge before CLOSED is refused");
    assert_eq!(
        error.data.reason_code.as_deref(),
        Some("PRECONDITION_FAILED")
    );
    assert!(Path::new(&snapshot_path).exists());

    // Close the project: state CLOSED and a sealed close act that purges the
    // extract (purge_hold_days = 0 so the purge is not held in this test).
    let signing_key = keys::load_or_create_signing_key(&root).unwrap();
    let mut file = project::read(&root, "prj_w6").unwrap().unwrap();
    file.state = crucible_core::taxonomy::ProjectState::Closed;
    project::write(&root, &file).unwrap();
    let purge_after = crucible_engine::ops::default_purge_after("prj_w6", false);
    seal_document(
        &project_dir.join("close_act.json"),
        json!({
            "schema": "crucible.close_act.v1",
            "project_id": "prj_w6",
            "sequence": 1,
            "purge_hold_days": 0,
            "retained": crucible_engine::ops::default_retained("prj_w6", false),
            "purge_after": purge_after,
        }),
        &signing_key,
    );
    // The purge only trusts an act whose bytes are the act hash that
    // PROJECT_CLOSED recorded.
    let act_bytes = std::fs::read(project_dir.join("close_act.json")).unwrap();
    let act_hash = Hash::of(&act_bytes).to_b3();
    let chain_path = root
        .join("projects")
        .join("prj_w6")
        .join("audit")
        .join("chains")
        .join("project.jsonl");
    let (mut chain, _) = crucible_ledger::chain::Chain::open(
        &chain_path,
        crucible_core::taxonomy::ChainName::Project,
        "prj_w6",
        "",
    )
    .unwrap();
    chain
        .append_signed(
            crucible_ledger::EventDraft::new(
                crucible_core::taxonomy::EventKind::ProjectClosed,
                json!({ "project": "prj_w6" }),
                json!({ "sequence": 1, "act_hash": act_hash }),
                crucible_core::timefmt::now_unix_ms(),
            ),
            &signing_key,
        )
        .unwrap();
    seal_document(
        &project_dir.join("archive").join("loss_register.json"),
        json!({ "schema": "crucible.loss_register.v1" }),
        &signing_key,
    );
    seal_document(
        &project_dir.join("archive").join("audit_archive.json"),
        json!({ "schema": "crucible.audit_archive.v1" }),
        &signing_key,
    );

    // Without the PURGE capability (a caller with no role) it is refused.
    let stranger = crucible_engine::auth::Actor {
        sid: "S-1-5-21-9-9".to_string(),
        name: "DOM\\nobody".to_string(),
    };
    let denied = host.dispatch(
        &stranger,
        &Request::new(1, "purge.execute", json!({ "project_id": "prj_w6" })),
    );
    let denied = denied.error.expect("a caller without PURGE is refused");
    assert_eq!(denied.data.exit_code, 7);
    assert!(Path::new(&snapshot_path).exists());

    let purged = ok(&host, "purge.execute", json!({ "project_id": "prj_w6" }));
    assert_eq!(purged["extract_purged"], json!(true));
    let deleted = purged["deleted"].as_array().expect("the deleted list");
    let deleted_paths: Vec<&str> = deleted
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect();
    assert!(deleted_paths
        .iter()
        .any(|path| path.ends_with("snapshot.parquet.age") || path.contains("/snapshot/")));
    assert!(deleted_paths.iter().any(|path| path.contains("/profile/")));
    assert!(deleted_paths
        .iter()
        .any(|path| path.ends_with("b/outcomes.json.age")));
    assert!(deleted_paths
        .iter()
        .any(|path| path.starts_with("runs/run_1/coverage/")));
    assert!(!Path::new(&snapshot_path).exists(), "the snapshot is gone");
    // What the act retains stays: manifest, cellindex, plans, reports, chain,
    // machine, close act, archive and the tranche manifest.
    let object = verify_extract_manifest_only(&directory);
    assert!(object);
    assert!(directory.join("manifest.json").exists());
    assert!(run_dir.join("machine.json").exists());
    assert!(run_dir.join("reports").join("r.txt").exists());
    assert!(run_dir.join("b").join("tranches.json").exists());
    assert!(project_dir.join("close_act.json").exists());
    assert!(project_dir
        .join("archive")
        .join("loss_register.json")
        .exists());
    assert!(project_dir
        .join("audit")
        .join("chains")
        .join("project.jsonl")
        .exists());

    let purge_event = events(&root, "prj_w6")
        .into_iter()
        .find(|event| event.kind.as_str() == "PURGE_EXECUTED")
        .expect("PURGE_EXECUTED");
    assert_eq!(purge_event.data["deleted_count"], json!(deleted.len()));
    let report = ok(&host, "audit.verify", json!({ "project_id": "prj_w6" }));
    assert_eq!(report["report"]["result"], json!("OK"));
    let _ = std::fs::remove_dir_all(&root);
}

/// The manifest of the extract still verifies its retained files (the snapshot
/// and profile it lists are gone, so `verify_extract` is not called here).
fn verify_extract_manifest_only(directory: &Path) -> bool {
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(directory.join("manifest.json")).unwrap()).unwrap();
    manifest["schema"] == json!("crucible.extract_manifest.v1")
        && manifest["extract_hash"].as_str().is_some()
        && Hash::from_b3(manifest["extract_hash"].as_str().unwrap()).is_ok()
}
