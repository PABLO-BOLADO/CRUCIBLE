//! Tests of `cargo xtask bundle` with false executables (H-261).
//!
//! Nothing here builds the product or touches the machine: the binaries are
//! small fake files in a temporary directory.

use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "crucible-xtask-bundle-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fake_bin(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = scratch(name);
    for (file, bytes) in files {
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    dir
}

fn run_bundle(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("bundle")
        .args(args)
        .current_dir(workspace_root())
        .output()
        .expect("xtask runs")
}

const ENGINE_BYTES: &[u8] = b"abc";
const ENGINE_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn the_bundle_has_the_expected_structure_and_a_matching_manifest() {
    let bin = fake_bin(
        "structure-bin",
        &[
            ("crucible-engine.exe", ENGINE_BYTES),
            ("crucible-cli.exe", b"fake-cli-binary"),
        ],
    );
    let ui_dir = scratch("structure-ui");
    let ui = ui_dir.join("whatever-ui.exe");
    std::fs::write(&ui, b"fake-ui-binary").unwrap();
    let out = scratch("structure-out");

    let output = run_bundle(&[
        "--out",
        out.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
        "--ui-exe",
        ui.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Executables under the names the product looks for: one host name only.
    assert_eq!(
        std::fs::read(out.join("bin/crucible-engine.exe")).unwrap(),
        ENGINE_BYTES
    );
    assert!(!out.join("bin/crucible-host.exe").exists());
    assert_eq!(
        std::fs::read(out.join("bin/crucible-cli.exe")).unwrap(),
        b"fake-cli-binary"
    );
    assert_eq!(
        std::fs::read(out.join("bin/crucible-ui.exe")).unwrap(),
        b"fake-ui-binary"
    );

    // Data the product reads from the repository at run time.
    assert!(out
        .join("share/verifier-py/crucible_verifier/__init__.py")
        .is_file());
    assert!(out.join("share/guides/OPERATOR_GUIDE.md").is_file());
    assert!(out.join("share/statements/KNOWN_LIMITATIONS.md").is_file());
    assert!(out.join("share/vaultsim/vaultsim/__main__.py").is_file());
    // The schemas are embedded at build time and never read at run time.
    assert!(!out.join("schemas").exists());

    // Generated documents.
    assert!(out.join("INSTALL.md").is_file());
    assert!(out.join("config/crucible.example.toml").is_file());
    assert!(out.join("config/roles.example.toml").is_file());
    assert!(out.join("scripts/machine-steps.ps1").is_file());
    let install = std::fs::read_to_string(out.join("INSTALL.md")).unwrap();
    for needle in [
        "What a production installation adds",
        "NOT included",
        "WebView2",
        "BitLocker",
        "CRUCIBLE_VERIFIER_PY",
    ] {
        assert!(install.contains(needle), "INSTALL.md lacks {needle}");
    }

    // The example configuration and roles parse as TOML and carry no developer
    // path.
    let config_text = std::fs::read_to_string(out.join("config/crucible.example.toml")).unwrap();
    let config: toml::Value = toml::from_str(&config_text).expect("config is TOML");
    assert_eq!(config["schema"].as_str(), Some("crucible.config.v1"));
    assert!(config["semantics"].is_table());
    assert!(config["source"].is_table());
    assert!(config["runtime"].is_table());
    assert!(config["runtime"]["security"].is_table());
    assert!(config["project"].is_table());
    // The current account name is read from the environment at run time; no
    // account name is written in this file.
    let account = std::env::var("USERNAME").unwrap_or_default();
    if !account.is_empty() {
        assert!(!config_text.contains(&account));
    }
    assert!(!config_text.contains("C:\\Users\\"));
    let roles_text = std::fs::read_to_string(out.join("config/roles.example.toml")).unwrap();
    let roles: toml::Value = toml::from_str(&roles_text).expect("roles is TOML");
    assert_eq!(roles["schema"].as_str(), Some("crucible.roles.v1"));
    assert!(!roles["actor"].as_array().unwrap().is_empty());
    if !account.is_empty() {
        assert!(!roles_text.contains(&account));
    }

    // The manifest: sorted paths, size and SHA-256 (plus BLAKE3).
    let manifest_text = std::fs::read_to_string(out.join("BUNDLE.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest_text).unwrap();
    assert_eq!(manifest["schema"], "crucible.bundle.v1");
    assert_eq!(manifest["engine_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest["python_runtime"], false);
    assert!(!out.join("runtime").exists());
    let files = manifest["files"].as_array().unwrap();
    let mut previous: Option<String> = None;
    let mut engine_sha = None;
    for file in files {
        let path = file["path"].as_str().unwrap();
        if let Some(previous) = &previous {
            assert!(previous.as_str() < path, "files are not sorted");
        }
        previous = Some(path.to_string());
        assert_ne!(path, "BUNDLE.json");
        assert!(!path.contains("__pycache__"));
        let full = out.join(path);
        assert!(full.is_file(), "{path} is in the manifest and not on disk");
        let bytes = std::fs::read(&full).unwrap();
        assert_eq!(file["bytes"].as_u64().unwrap(), bytes.len() as u64);
        let sha = file["sha256"].as_str().unwrap();
        assert_eq!(sha.len(), 64);
        assert!(sha.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(
            file["blake3"].as_str().unwrap(),
            blake3::hash(&bytes).to_hex().to_string()
        );
        if path == "bin/crucible-engine.exe" {
            engine_sha = Some(sha.to_string());
            assert_eq!(sha, ENGINE_SHA256);
        }
    }
    assert_eq!(engine_sha.as_deref(), Some(ENGINE_SHA256));
    assert!(files
        .iter()
        .all(|file| file["path"] != "bin/crucible-host.exe"));
    assert!(files
        .iter()
        .any(|file| file["path"] == "bin/crucible-ui.exe"));
}

#[test]
fn a_prepared_python_runtime_is_copied_and_recorded_in_the_manifest() {
    let bin = fake_bin(
        "python-bin",
        &[
            ("crucible-engine.exe", ENGINE_BYTES),
            ("crucible-cli.exe", b"cli"),
            ("crucible-ui.exe", b"ui"),
        ],
    );
    let python = scratch("python-runtime");
    std::fs::create_dir_all(python.join("Lib/site-packages")).unwrap();
    std::fs::write(python.join("python.exe"), b"fake-python").unwrap();
    std::fs::write(python.join("python312._pth"), b"python312.zip\n").unwrap();
    std::fs::write(python.join("Lib/site-packages/mod.py"), b"x = 1\n").unwrap();
    let out = scratch("python-out");
    let output = run_bundle(&[
        "--out",
        out.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
        "--python-runtime",
        python.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read(out.join("runtime/python/python.exe")).unwrap(),
        b"fake-python"
    );
    assert!(out.join("runtime/python/python312._pth").is_file());
    assert!(out
        .join("runtime/python/Lib/site-packages/mod.py")
        .is_file());
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("BUNDLE.json")).unwrap()).unwrap();
    assert_eq!(manifest["python_runtime"], true);
    assert!(manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|file| file["path"] == "runtime/python/python.exe"));
}

#[test]
fn a_missing_engine_host_fails_with_a_clear_message() {
    let bin = fake_bin("missing-host-bin", &[("crucible-cli.exe", b"cli")]);
    let out = scratch("missing-host-root").join("out");
    let output = run_bundle(&[
        "--out",
        out.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
        "--allow-missing-ui",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("crucible-engine.exe"), "{stderr}");
    assert!(
        !out.exists(),
        "the output was created although the host is missing"
    );
}

#[test]
fn the_interface_is_required_unless_explicitly_allowed_missing() {
    let bin = fake_bin(
        "no-ui-bin",
        &[
            ("crucible-engine.exe", ENGINE_BYTES),
            ("crucible-cli.exe", b"cli"),
        ],
    );
    let out = scratch("no-ui-out");
    let output = run_bundle(&[
        "--out",
        out.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("crucible-ui.exe"), "{stderr}");

    let output = run_bundle(&[
        "--out",
        out.to_str().unwrap(),
        "--bin-dir",
        bin.to_str().unwrap(),
        "--allow-missing-ui",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!out.join("bin/crucible-ui.exe").exists());
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("BUNDLE.json")).unwrap()).unwrap();
    assert!(!manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|file| file["path"] == "bin/crucible-ui.exe"));
}

#[test]
fn the_manifest_is_deterministic() {
    let bin = fake_bin(
        "deterministic-bin",
        &[
            ("crucible-engine.exe", ENGINE_BYTES),
            ("crucible-cli.exe", b"cli"),
            ("crucible-ui.exe", b"ui"),
        ],
    );
    let first = scratch("deterministic-out-a");
    let second = scratch("deterministic-out-b");
    for out in [&first, &second] {
        let output = run_bundle(&[
            "--out",
            out.to_str().unwrap(),
            "--bin-dir",
            bin.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let a = std::fs::read_to_string(first.join("BUNDLE.json")).unwrap();
    let b = std::fs::read_to_string(second.join("BUNDLE.json")).unwrap();
    assert_eq!(a, b, "the same inputs must give the same BUNDLE.json");
    assert!(!a.contains("2026-"), "the manifest carries no date");
}
