//! `cargo xtask deliver`: the delivery package of Phase 12 (docs/15 §2.5,
//! H-252).
//!
//! **What goes to the vendor is the delivered folder, not the plan.** It is
//! written from the implemented and tested system: the sources at the release,
//! the guides and statements written by hand from the implemented system and
//! kept in `delivery/`, the inventory generated from what the source exposes
//! at packaging time (the methods of the host, the connectors, the sinks, the
//! acceptance criteria of the interface, and the decisions recorded while
//! building), and the manifest with the digest of every file.
//!
//! The hand-written files under `delivery/` are copied preserving their
//! relative path (`delivery/guides/USER_GUIDE.md` becomes
//! `<out>/guides/USER_GUIDE.md`) and are never generated here: a guide that is
//! not in `delivery/` is not in the package.
//!
//! **The plan documents are not part of the delivery** unless the owner asks
//! for them with `--with-docs`, and then they are marked *design history*.

use std::collections::BTreeMap;
use std::path::Path;

/// What the delivery contains, for the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryReport {
    /// Files written, in the manifest.
    pub files: usize,
    /// Bytes written.
    pub bytes: u64,
    /// Methods of the host found in the source.
    pub methods: Vec<String>,
    /// Connectors found in the source.
    pub connectors: Vec<String>,
    /// Sinks found in the source.
    pub sinks: Vec<String>,
    /// Acceptance criteria of the interface found in the source.
    pub criteria: usize,
    /// Limitations listed from the notes.
    pub limitations: usize,
}

/// The directories copied into `source/`.
const SOURCE_DIRS: [&str; 9] = [
    "crates",
    "ui",
    "verifier-py",
    "schemas",
    "tests",
    "tools",
    "ci",
    "config",
    "testdata",
];

/// The files copied into `source/`.
const SOURCE_FILES: [&str; 7] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "compat.toml",
    "deny.toml",
    "README.md",
    "IMPLEMENTATION_NOTES.md",
];

/// The directories of `testdata` that hold **generators**, not data. `work`
/// is scratch and never shipped.
const TESTDATA_GENERATORS: [&str; 3] = ["gen", "tests", "vaultsim"];

/// The four sets. Of each, the delivery ships its **definition** (seed,
/// manifest, expected figures, rulepack, template, decisions, variants and
/// the lock of its public inputs), which the rebuild of `delivery/REBUILD.md`
/// §2 needs; never the data generated from it.
const TESTDATA_SETS: [&str; 5] = ["A_control", "B_poor", "C_massive", "N_nhanes", "V_vault"];

/// The files of the root of `testdata` the rebuild needs.
const TESTDATA_FILES: [&str; 5] = [
    "README.txt",
    "pytest.ini",
    "requirements.lock",
    ".python-version",
    "RESIDENT_EXPECTED.json",
];

/// Generated data inside `testdata` (its `.gitignore`, docs/25 §6.1): the
/// source packages, the downloaded public inputs, the databases a run or an
/// inspection wrote and the scratch reports of the test double.
fn is_generated_testdata(name: &str) -> bool {
    matches!(name, "source" | "upstream" | "ct" | "work" | ".venv")
        || name.ends_with(".db")
        || name.starts_with("report_load")
}

/// A file above this size is not source: the delivery refuses it rather than
/// shipping data by accident.
const MAX_SOURCE_BYTES: u64 = 64 * 1024 * 1024;

fn should_skip(relative: &str) -> bool {
    relative.starts_with(".git")
        || relative.contains("/target/")
        || relative.contains("\\target\\")
        || relative.ends_with("/target")
        || relative.contains("node_modules")
        || relative.contains("__pycache__")
        || relative.ends_with(".pyc")
        || relative.ends_with(".tmp")
        // `tools/e2e` is the development harness of the interface: it is not
        // part of the product and names paths of the machine it runs on.
        || relative.ends_with("tools/e2e")
        || relative.ends_with("tools\\e2e")
}

fn copy_tree(from: &Path, to: &Path, report: &mut (usize, u64)) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let relative = path.to_string_lossy().to_string();
        if should_skip(&relative) || should_skip(&name) {
            continue;
        }
        if (relative.contains("/testdata/") || relative.contains("\\testdata\\"))
            && is_generated_testdata(&name)
        {
            continue;
        }
        let target = to.join(&name);
        if path.is_dir() {
            copy_tree(&path, &target, report)?;
        } else {
            let bytes = std::fs::read(&path)?;
            if bytes.len() as u64 > MAX_SOURCE_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{} is not source: {} bytes", path.display(), bytes.len()),
                ));
            }
            std::fs::write(&target, &bytes)?;
            report.0 += 1;
            report.1 += bytes.len() as u64;
        }
    }
    Ok(())
}

/// Extracts the methods of the host from its dispatch table.
fn methods_of(root: &Path) -> Vec<String> {
    let path = root.join("crates/crucible-engine/src/host.rs");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                let name = &rest[..end];
                // A dispatch arm of the host: `"<method>" => self.<handler>(`.
                if !name.is_empty()
                    && name.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'
                    })
                    && rest[end..].contains("=> self.")
                {
                    out.push(name.to_string());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Extracts the connector names of the source-type table.
fn connectors_of(root: &Path) -> Vec<String> {
    let path = root.join("crates/crucible-pipeline/src/source/mapping.rs");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Connector::") {
            if let Some(end) = rest.find('"') {
                let name = &rest[end + 1..];
                if let Some(close) = name.find('"') {
                    let value = &name[..close];
                    if !value.is_empty()
                        && value.chars().all(|c| {
                            c.is_ascii_lowercase() || c == '-' || c == '.' || c.is_ascii_digit()
                        })
                    {
                        out.push(value.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Extracts the declared sinks.
fn sinks_of(root: &Path) -> Vec<String> {
    let path = root.join("crates/crucible-load/src/sinks.rs");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("kind: SinkKind::") {
            let name = rest.trim_end_matches(',').trim();
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()) {
                out.push(format!("sink_{}", to_snake(name)));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn to_snake(name: &str) -> String {
    let mut out = String::new();
    for (index, character) in name.chars().enumerate() {
        if character.is_ascii_uppercase() {
            if index > 0 {
                out.push('_');
            }
            out.push(character.to_ascii_lowercase());
        } else {
            out.push(character);
        }
    }
    out
}

/// Counts the acceptance criteria of the interface in the source.
fn criteria_of(root: &Path) -> usize {
    let path = root.join("ui/crucible-ui-core/src/criteria.rs");
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0;
    };
    text.lines()
        .filter(|line| line.trim_start().starts_with("id: \"U"))
        .count()
}

/// The limitations listed in the notes: every `G-`, `Q-` and `D-` row.
fn limitations_of(root: &Path) -> Vec<(String, String)> {
    let path = root.join("IMPLEMENTATION_NOTES.md");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.starts_with("| ") {
            continue;
        }
        let mut cells = line.split('|').map(str::trim);
        let _ = cells.next();
        let Some(id) = cells.next() else { continue };
        if !(id.starts_with("G-") || id.starts_with("Q-") || id.starts_with("D-")) {
            continue;
        }
        let Some(decision) = cells.next() else {
            continue;
        };
        out.push((id.to_string(), decision.to_string()));
    }
    out
}

/// `true` when `out` may be emptied: it holds nothing, or a package this
/// command wrote before.
fn is_empty_or_package(out: &Path) -> std::io::Result<bool> {
    if !out.is_dir() {
        return Ok(false);
    }
    if std::fs::read_dir(out)?.next().is_none() {
        return Ok(true);
    }
    let manifest = std::fs::read(out.join("MANIFEST.json")).unwrap_or_default();
    Ok(serde_json::from_slice::<serde_json::Value>(&manifest)
        .is_ok_and(|value| value["schema"] == "crucible.delivery.v1"))
}

/// Writes the delivery package into `out`.
pub fn deliver(root: &Path, out: &Path, with_docs: bool) -> std::io::Result<DeliveryReport> {
    if out.exists() {
        if !is_empty_or_package(out)? {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "{} has content and is not a delivery package: it is not emptied",
                    out.display()
                ),
            ));
        }
        std::fs::remove_dir_all(out)?;
    }
    std::fs::create_dir_all(out)?;
    let mut counts = (0usize, 0u64);

    // 1. The sources at the release.
    for name in SOURCE_DIRS {
        let from = root.join(name);
        if !from.exists() {
            continue;
        }
        if name == "testdata" {
            // The generators and the definition of each set, never the
            // generated data.
            for generator in TESTDATA_GENERATORS.into_iter().chain(TESTDATA_SETS) {
                let path = from.join(generator);
                if path.exists() {
                    copy_tree(
                        &path,
                        &out.join("source/testdata").join(generator),
                        &mut counts,
                    )?;
                }
            }
            for file in TESTDATA_FILES {
                let path = from.join(file);
                if path.exists() {
                    let bytes = std::fs::read(&path)?;
                    let target = out.join("source/testdata").join(file);
                    std::fs::create_dir_all(target.parent().unwrap())?;
                    std::fs::write(&target, &bytes)?;
                    counts.0 += 1;
                    counts.1 += bytes.len() as u64;
                }
            }
            continue;
        }
        copy_tree(&from, &out.join("source").join(name), &mut counts)?;
    }
    for name in SOURCE_FILES {
        let from = root.join(name);
        if !from.exists() {
            continue;
        }
        let bytes = std::fs::read(&from)?;
        let target = out.join("source").join(name);
        std::fs::create_dir_all(target.parent().unwrap())?;
        std::fs::write(&target, &bytes)?;
        counts.0 += 1;
        counts.1 += bytes.len() as u64;
    }
    // The `CHECKPOINT_*.md` and `COORDINATION.md` files of the root are working
    // files of the implementation (they name paths of the machine they were
    // written on): they are not source and are not shipped.

    // 2. The plan documents, only by decision of the owner.
    if with_docs {
        copy_tree(&root.join("docs"), &out.join("docs"), &mut counts)?;
        std::fs::write(
            out.join("docs/README.md"),
            "# Design history\n\nThese documents are the **design history** of CRUCIBLE. They are not the\ndelivery: the delivered system is described by the guides and by the source.\n",
        )?;
        counts.0 += 1;
    }

    // 3. The guides and statements, written by hand in `delivery/`.
    copy_delivery(&root.join("delivery"), out, &mut counts)?;

    // 4. The inventory, generated from what the source exposes.
    let methods = methods_of(root);
    let connectors = connectors_of(root);
    let sinks = sinks_of(root);
    let criteria = criteria_of(root);
    let limitations = limitations_of(root);
    let text = inventory(&methods, &connectors, &sinks, criteria, &limitations);
    std::fs::write(out.join("INVENTORY.md"), &text)?;
    counts.0 += 1;
    counts.1 += text.len() as u64;

    // 5. The manifest: every file with its digest.
    let mut manifest: BTreeMap<String, (u64, String)> = BTreeMap::new();
    collect(out, out, &mut manifest)?;
    let document = serde_json::json!({
        "schema": "crucible.delivery.v1",
        "files": manifest
            .iter()
            .map(|(path, (bytes, hash))| serde_json::json!({
                "path": path,
                "bytes": bytes,
                "hash": hash,
            }))
            .collect::<Vec<serde_json::Value>>(),
    });
    let serialized = serde_json::to_string_pretty(&document).unwrap_or_default();
    std::fs::write(out.join("MANIFEST.json"), &serialized)?;
    counts.0 += 1;
    counts.1 += serialized.len() as u64;

    Ok(DeliveryReport {
        files: counts.0,
        bytes: counts.1,
        methods,
        connectors,
        sinks,
        criteria,
        limitations: limitations.len(),
    })
}

/// Copies the hand-written files of `delivery/` to the root of the package,
/// preserving their relative path. Nothing is generated here: a guide that is
/// not in `delivery/` is not in the package.
fn copy_delivery(from: &Path, to: &Path, counts: &mut (usize, u64)) -> std::io::Result<()> {
    if !from.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "{} is missing: the guides and statements are written by hand in delivery/",
                from.display()
            ),
        ));
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            copy_delivery(&path, &to.join(&name), counts)?;
        } else {
            let bytes = std::fs::read(&path)?;
            std::fs::write(to.join(&name), &bytes)?;
            counts.0 += 1;
            counts.1 += bytes.len() as u64;
        }
    }
    Ok(())
}

/// The inventory: what the source exposes, read from the source at packaging
/// time.
fn inventory(
    methods: &[String],
    connectors: &[String],
    sinks: &[String],
    criteria: usize,
    limitations: &[(String, String)],
) -> String {
    let mut out = String::from(
        "# Inventory\n\nWhat the source exposes, read from the source at packaging time.\n\n",
    );
    out.push_str(&format!(
        "## Methods of the host\n\n{}\n\n",
        bullets(methods)
    ));
    out.push_str(&format!(
        "## Connectors of the source\n\n{}\n\n",
        bullets(connectors)
    ));
    out.push_str(&format!("## Sinks\n\n{}\n\n", bullets(sinks)));
    out.push_str(&format!(
        "## Acceptance criteria of the interface\n\n{criteria} criteria are inventoried in `ui/crucible-ui-core/src/criteria.rs`.\n\n"
    ));
    out.push_str("## Decisions recorded while building\n\n| Id | What it says |\n| --- | --- |\n");
    for (id, decision) in limitations {
        out.push_str(&format!(
            "| {id} | {} |\n",
            decision
                .replace('|', "\\|")
                .chars()
                .take(400)
                .collect::<String>()
        ));
    }
    out
}

/// A list of names as markdown bullets, or a dash when the source has none.
fn bullets(names: &[String]) -> String {
    if names.is_empty() {
        "_None found in the source._".to_string()
    } else {
        names
            .iter()
            .map(|name| format!("- `{name}`"))
            .collect::<Vec<String>>()
            .join("\n")
    }
}

fn collect(
    root: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, (u64, String)>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out)?;
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if relative == "MANIFEST.json" {
                continue;
            }
            let bytes = std::fs::read(&path)?;
            out.insert(relative, (bytes.len() as u64, blake3_hex(&bytes)));
        }
    }
    Ok(())
}

/// BLAKE3 of `bytes`, in lowercase hexadecimal. Shared with `bundle.rs`.
pub(crate) fn blake3_hex(bytes: &[u8]) -> String {
    let hash = blake3::hash(bytes);
    hash.to_hex().to_string()
}
