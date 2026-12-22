//! Test 118 — the delivery package (docs/15 §2.5, H-252).
//!
//! The package must be written from the implemented system: the sources, the
//! guides and statements written by hand in `delivery/`, the inventory
//! generated from what the source exposes, and a manifest whose digests match
//! the files. It must not contain data.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-xtask-delivery-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn deliver(out: &Path, with_docs: bool) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
    command
        .arg("deliver")
        .arg("--out")
        .arg(out)
        .current_dir(workspace_root());
    if with_docs {
        command.arg("--with-docs");
    }
    let output = command.output().expect("xtask runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn manifest(out: &Path) -> BTreeMap<String, (u64, String)> {
    let text = std::fs::read_to_string(out.join("MANIFEST.json")).expect("the manifest");
    let value: serde_json::Value = serde_json::from_str(&text).expect("the manifest is JSON");
    assert_eq!(value["schema"], "crucible.delivery.v1");
    value["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| {
            (
                file["path"].as_str().unwrap().to_string(),
                (
                    file["bytes"].as_u64().unwrap(),
                    file["hash"].as_str().unwrap().to_string(),
                ),
            )
        })
        .collect()
}

fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Every file under `dir`, as (relative path with `/`, bytes).
fn files_under(root: &Path, dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in std::fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((relative, std::fs::read(&path).unwrap()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn the_package_has_every_item_of_the_hand_written_delivery_and_a_manifest_that_matches() {
    let out = scratch("items");
    deliver(&out, false);

    assert!(
        out.join("MANIFEST.json").exists(),
        "MANIFEST.json is missing"
    );
    assert!(out.join("INVENTORY.md").exists(), "INVENTORY.md is missing");

    // Every hand-written file under `delivery/` is shipped at the same
    // relative path, byte for byte. The test asks for nothing that is not in
    // `delivery/` today.
    let delivery = workspace_root().join("delivery");
    assert!(
        delivery.is_dir(),
        "delivery/ is missing from the repository"
    );
    let written = files_under(&delivery, &delivery);
    assert!(!written.is_empty(), "delivery/ is empty");
    let files = manifest(&out);
    for (relative, content) in written {
        let shipped = out.join(&relative);
        assert!(shipped.exists(), "{relative} is missing");
        assert_eq!(
            std::fs::read(&shipped).unwrap(),
            content,
            "{relative} was not copied as written"
        );
        assert!(
            files.contains_key(&relative),
            "{relative} is not in the manifest"
        );
    }

    for item in [
        "source/Cargo.toml",
        "source/Cargo.lock",
        "source/rust-toolchain.toml",
        "source/crates/crucible-engine/src/host.rs",
        "source/ui/crucible-ui/src/main.rs",
        "source/verifier-py/README.md",
        "source/schemas/close_act.v1.json",
        "source/tests/vectors/ops.jsonl",
    ] {
        assert!(out.join(item).exists(), "{item} is missing");
    }

    // The sources never carry the delivery folder twice.
    for path in files.keys() {
        assert!(!path.starts_with("source/delivery"), "{path}");
    }

    assert!(files.len() > 100, "the package is suspiciously small");
    for (path, (bytes, hash)) in &files {
        let full = out.join(path);
        assert!(full.exists(), "{path} is in the manifest and not on disk");
        let content = std::fs::read(&full).unwrap();
        assert_eq!(content.len() as u64, *bytes, "{path} size");
        assert_eq!(blake3_hex(&content), *hash, "{path} digest");
    }
}

#[test]
fn the_package_carries_no_data_and_no_build_output() {
    let out = scratch("nodata");
    deliver(&out, false);
    let files = manifest(&out);
    for path in files.keys() {
        assert!(!path.contains("/target/"), "{path}");
        assert!(!path.contains("__pycache__"), "{path}");
        assert!(!path.contains("testdata/work"), "{path}");
        assert!(!path.ends_with(".pyc"), "{path}");
        // Of each test set the package ships its definition (seed, expected
        // figures, template, decisions) and never the data made from it.
        for set in ["A_control", "B_poor", "C_massive", "N_nhanes", "V_vault"] {
            let root = format!("testdata/{set}/");
            assert!(!path.contains(&format!("{root}source/")), "{path}");
            assert!(!path.contains(&format!("{root}upstream/")), "{path}");
        }
        for data in [".db", ".xpt", ".parquet", ".sqlite"] {
            assert!(!path.ends_with(data), "{path}");
        }
    }
    // The largest **source** is a generator asset or a test vector, not a
    // database; the guide of the package carries its own video.
    let biggest = files
        .iter()
        .filter(|(path, _)| path.starts_with("source/"))
        .max_by_key(|(_, (bytes, _))| *bytes)
        .map(|(path, _)| path.clone())
        .unwrap();
    assert!(
        biggest.contains("testdata/gen") || biggest.contains("tests/vectors"),
        "{biggest}"
    );
}

#[test]
fn the_inventory_is_generated_from_what_the_system_exposes() {
    let out = scratch("inventory");
    deliver(&out, false);
    let inventory = std::fs::read_to_string(out.join("INVENTORY.md")).unwrap();
    for method in [
        "session.hello",
        "preflight.run",
        "audit.verify",
        "project.create",
        "project.get",
        "evidence.get",
        "extract.start",
        "run.create",
        "run.list",
        "contract.snapshot",
        "goto",
        "gate.plan",
        "gate.check",
        "gate.signoff2",
    ] {
        assert!(
            inventory.contains(&format!("`{method}`")),
            "the inventory does not list {method}"
        );
    }
    // The connectors and the sinks come from the source, not from the plan.
    for connector in [
        "xpt-v5",
        "csv-rfc4180",
        "sqlite",
        "parquet",
        "odm-1.3.2",
        "excel",
        "odbc",
    ] {
        assert!(
            inventory.contains(connector),
            "the inventory does not list {connector}"
        );
    }
    assert!(inventory.contains("sink_edc_api"));
    assert!(inventory.contains("sink_vault_objects"));
    assert!(inventory.contains("## Acceptance criteria of the interface"));
    assert!(inventory.contains("criteria are inventoried"));
    assert!(inventory.contains("## Decisions recorded while building"));
    // The gaps this session recorded are in the delivery.
    assert!(
        inventory.contains("D-154"),
        "the engine-method gap is not listed"
    );
    assert!(
        inventory.contains("D-156"),
        "the SQLCipher gap is not listed"
    );
    assert!(
        inventory.contains("D-152"),
        "the interface graph decision is not listed"
    );

    // The hand-written statements are shipped as written.
    assert!(out.join("statements/KNOWN_LIMITATIONS.md").exists());
    assert!(out.join("guides/USER_GUIDE.md").exists());
}

#[test]
fn the_plan_documents_are_not_part_of_the_delivery_unless_asked() {
    let out = scratch("docs");
    deliver(&out, false);
    assert!(!out.join("docs").exists());
    deliver(&out, true);
    assert!(out.join("docs/README.md").exists());
    let marker = std::fs::read_to_string(out.join("docs/README.md")).unwrap();
    assert!(marker.contains("design history"));
}

/// The command empties its output folder first, so it must only ever empty a
/// package it wrote: anything else is somebody's work.
#[test]
fn a_folder_that_is_not_a_package_is_never_emptied() {
    let out = scratch("not-a-package");
    let kept = out.join("notes.md");
    std::fs::write(&kept, "written by hand").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("deliver")
        .arg("--out")
        .arg(&out)
        .current_dir(workspace_root())
        .output()
        .expect("xtask runs");
    assert!(!output.status.success(), "the command refuses the folder");
    assert_eq!(
        std::fs::read_to_string(&kept).expect("the file is still there"),
        "written by hand"
    );
    let _ = std::fs::remove_dir_all(&out);
}
