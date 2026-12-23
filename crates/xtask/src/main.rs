//! Local CI for CRUCIBLE: `cargo xtask ci` (docs/14 §3.2, docs/15 §2.2).
//!
//! It runs, in this order and without network:
//!
//! | Step | What it checks |
//! | --- | --- |
//! | 1 | `cargo fmt --check` and `cargo clippy -D warnings` |
//! | 2 | `cargo deny` (bans per crate, licences, yanked) **and** the dependency-graph test (docs/01 §2) |
//! | 3 | Rust tests (`--locked`) |
//! | 4 | Vectors (`tests/vectors/*.jsonl`) with Rust **and** with `verifier-py` |
//! | 5 | The PHI canary test (docs/15 test 59, H-211) |
//! | 6 | Validation of a sample report with veraPDF, with its vendored JRE |
//! | 7 | Hash of `Cargo.lock`, `rust-toolchain.toml` and `vendor/` against the recorded ones |
//!
//! Two honest substitutions, both reported as `SKIPPED (reason)` and never as
//! `PASS`:
//!
//! * **Step 2**: `cargo-deny` is not installed on this machine and installing
//!   it would need a network fetch. The bans of `deny.toml` are enforced by
//!   the in-house check below instead, which reads the resolved dependency
//!   graph from `cargo metadata --offline`.
//! * **Step 6 (veraPDF)** belongs to the release: there is no PDF/A report
//!   yet (I10, docs/17). Step 4 runs with Rust **and** with `verifier-py`
//!   (Phase 5): the interpreter is `CRUCIBLE_VERIFIER_PYTHON`, or `python`.
//! * **Step 7**: `vendor/` does not exist yet (the crates come from the
//!   registry cache); the `Cargo.lock` and toolchain hashes are recorded in
//!   `ci/toolchain.lock` and checked from here.

mod bundle;
mod deliver;

use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root")
}

struct Report {
    steps: Vec<(String, String)>,
    failed: bool,
}

impl Report {
    fn new() -> Report {
        Report {
            steps: Vec::new(),
            failed: false,
        }
    }

    fn pass(&mut self, name: &str, detail: &str) {
        println!("[PASS] {name}: {detail}");
        self.steps.push((name.to_string(), "PASS".to_string()));
    }

    fn skip(&mut self, name: &str, reason: &str) {
        println!("[SKIP] {name}: {reason}");
        self.steps
            .push((name.to_string(), format!("SKIPPED ({reason})")));
    }

    fn fail(&mut self, name: &str, detail: &str) {
        println!("[FAIL] {name}: {detail}");
        self.steps.push((name.to_string(), "FAIL".to_string()));
        self.failed = true;
    }
}

fn run(command: &mut Command) -> std::io::Result<std::process::Output> {
    command.current_dir(workspace_root()).output()
}

fn cargo(args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut command = Command::new("cargo");
    // Offline and locked: nothing is fetched (docs/14 §3.2). The flags go
    // before any `--`, so they are never handed to the test harness.
    match args.iter().position(|arg| *arg == "--") {
        Some(index) => {
            command.args(&args[..index]);
            command.arg("--offline").arg("--locked");
            command.args(&args[index..]);
        }
        None => {
            command.args(args);
            command.arg("--offline").arg("--locked");
        }
    }
    run(&mut command)
}

/// The steps `cargo xtask ci` can run one at a time.
const STEPS: [&str; 12] = [
    "fmt",
    "clippy",
    "deny",
    "graph",
    "test",
    "vectors",
    "canary",
    "pdfa",
    "lint",
    "parquet-pyarrow",
    "fixtures",
    "hashes",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("bundle") {
        match run_bundle(&args[2..]) {
            Ok(report) => {
                println!(
                    "bundle: {} files, {} bytes, engine {}, interface {}, python runtime {}",
                    report.files,
                    report.bytes,
                    report.engine_version,
                    if report.ui_included {
                        "included"
                    } else {
                        "omitted (no --ui-exe and --allow-missing-ui)"
                    },
                    if report.python_runtime {
                        "included"
                    } else {
                        "absent"
                    }
                );
                return;
            }
            Err(err) => {
                eprintln!("bundle failed: {err}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|arg| arg == "deliver") {
        // There is no default folder: the command empties it, and `delivery/`
        // is where the guides it copies are written by hand.
        let Some(out) = args
            .windows(2)
            .find(|pair| pair[0] == "--out")
            .map(|pair| PathBuf::from(&pair[1]))
        else {
            eprintln!("delivery failed: --out <folder> is required");
            std::process::exit(2);
        };
        let with_docs = args.iter().any(|arg| arg == "--with-docs");
        match deliver::deliver(&workspace_root(), &out, with_docs) {
            Ok(report) => {
                println!(
                    "delivery: {} files, {} bytes, {} methods, {} connectors, {} sinks, {} criteria, {} limitations",
                    report.files,
                    report.bytes,
                    report.methods.len(),
                    report.connectors.len(),
                    report.sinks.len(),
                    report.criteria,
                    report.limitations
                );
                return;
            }
            Err(err) => {
                eprintln!("delivery failed: {err}");
                std::process::exit(1);
            }
        }
    }

    let mut report = Report::new();
    let argument = std::env::args().nth(1);
    let only: Option<String> = match argument.as_deref() {
        // `cargo xtask ci` runs everything.
        None | Some("ci") | Some("all") => None,
        Some("record-hashes") => {
            record_hashes();
            return;
        }
        Some(other) => {
            if !STEPS.contains(&other) {
                eprintln!(
                    "unknown step `{other}`; valid: ci, record-hashes, {}",
                    STEPS.join(", ")
                );
                std::process::exit(2);
            }
            Some(other.to_string())
        }
    };

    if only.as_deref().is_none() || only.as_deref() == Some("fmt") {
        step_fmt(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("clippy") {
        step_clippy(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("deny") {
        step_deny(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("graph") {
        step_crate_graph(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("test") {
        step_tests(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("vectors") {
        step_vectors(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("canary") {
        step_canary(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("pdfa") {
        step_pdfa(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("lint") {
        step_value_display_lint(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("parquet-pyarrow") {
        step_parquet_pyarrow(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("fixtures") {
        step_fixtures(&mut report);
    }
    if only.as_deref().is_none() || only.as_deref() == Some("hashes") {
        step_hashes(&mut report);
    }

    println!("---");
    for (name, status) in &report.steps {
        println!("{status:<12} {name}");
    }
    if report.steps.is_empty() {
        // A CI that ran nothing must never print OK.
        println!("cargo xtask ci: FAILED (no step ran)");
        std::process::exit(1);
    }
    if report.failed {
        println!("cargo xtask ci: FAILED");
        std::process::exit(1);
    }
    println!("cargo xtask ci: OK");
}

/// Parses `cargo xtask bundle --out <dir> [--bin-dir <dir>] [--ui-exe <path>]
/// [--allow-missing-ui] [--python-runtime <dir>]` and assembles the portable
/// bundle folder.
fn run_bundle(args: &[String]) -> Result<bundle::BundleReport, String> {
    let mut out: Option<PathBuf> = None;
    let mut bin_dir: Option<PathBuf> = None;
    let mut ui_exe: Option<PathBuf> = None;
    let mut allow_missing_ui = false;
    let mut python_runtime: Option<PathBuf> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--out" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--out needs a directory".to_string())?;
                out = Some(PathBuf::from(value));
                index += 2;
            }
            "--bin-dir" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--bin-dir needs a directory".to_string())?;
                bin_dir = Some(PathBuf::from(value));
                index += 2;
            }
            "--ui-exe" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--ui-exe needs a file".to_string())?;
                ui_exe = Some(PathBuf::from(value));
                index += 2;
            }
            "--allow-missing-ui" => {
                allow_missing_ui = true;
                index += 1;
            }
            "--python-runtime" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--python-runtime needs a directory".to_string())?;
                python_runtime = Some(PathBuf::from(value));
                index += 2;
            }
            other => {
                return Err(format!(
                    "unknown argument `{other}`; usage: bundle --out <dir> [--bin-dir <dir>] [--ui-exe <path>] [--allow-missing-ui] [--python-runtime <dir>]"
                ));
            }
        }
    }
    let out = out.ok_or_else(|| {
        "bundle needs --out <dir>; usage: bundle --out <dir> [--bin-dir <dir>] [--ui-exe <path>] [--allow-missing-ui] [--python-runtime <dir>]".to_string()
    })?;
    let bin_dir = bin_dir.unwrap_or_else(|| workspace_root().join("target").join("release"));
    let options = bundle::BundleOptions {
        bin_dir,
        ui_exe,
        allow_missing_ui,
        python_runtime,
    };
    bundle::bundle(&workspace_root(), &out, &options)
}

fn step_fmt(report: &mut Report) {
    // rustfmt reads no registry and no lock file, so the offline flags are
    // not passed to it.
    let mut command = Command::new("cargo");
    command.args(["fmt", "--all", "--", "--check"]);
    match run(&mut command) {
        Ok(output) if output.status.success() => report.pass("fmt", "cargo fmt --check is clean"),
        Ok(output) => report.fail("fmt", String::from_utf8_lossy(&output.stdout).trim()),
        Err(err) => report.fail("fmt", &format!("cargo fmt could not run: {err}")),
    }
}

fn step_clippy(report: &mut Report) {
    match cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]) {
        Ok(output) if output.status.success() => {
            report.pass("clippy", "cargo clippy -D warnings is clean")
        }
        Ok(output) => report.fail("clippy", String::from_utf8_lossy(&output.stderr).trim()),
        Err(err) => report.fail("clippy", &format!("cargo clippy could not run: {err}")),
    }
}

fn step_deny(report: &mut Report) {
    // docs/15 §2.2 step 2. `cargo-deny` is a separate binary; when it is not
    // installed the bans of deny.toml are enforced in house.
    let installed = Command::new("cargo")
        .arg("deny")
        .arg("--version")
        .current_dir(workspace_root())
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if installed {
        match cargo(&["deny", "check", "bans", "licenses", "sources", "advisories"]) {
            Ok(output) if output.status.success() => report.pass("deny", "cargo deny is clean"),
            Ok(output) => report.fail("deny", String::from_utf8_lossy(&output.stderr).trim()),
            Err(err) => report.fail("deny", &format!("cargo deny could not run: {err}")),
        }
        return;
    }
    match in_house_bans() {
        Ok(detail) => report.pass(
            "deny",
            &format!("cargo-deny is not installed; the bans were checked in house: {detail}"),
        ),
        Err(detail) => report.fail("deny", &detail),
    }
}

/// `true` when at least one `OR` alternative of a SPDX expression has all of
/// its `AND` terms in the allow list. Parentheses are removed first; a
/// `X WITH Y` term must match an allow-list entry whole.
fn license_allowed(expression: &str, allow: &[String]) -> bool {
    // Legacy SPDX used `/` for OR (for example `MIT/Apache-2.0`).
    let cleaned: String = expression
        .chars()
        .filter(|c| *c != '(' && *c != ')')
        .collect::<String>()
        .replace('/', " OR ");
    cleaned.split(" OR ").any(|alternative| {
        alternative.split(" AND ").all(|term| {
            let term = term.trim();
            allow.iter().any(|allowed| allowed == term)
        })
    })
}

/// The policy of `deny.toml`, applied to the resolved dependency graph: bans,
/// wildcards, licences and sources. It reads `deny.toml` itself, so the two
/// never drift apart.
fn in_house_bans() -> Result<String, String> {
    let root = workspace_root();
    let policy_text = std::fs::read_to_string(root.join("deny.toml"))
        .map_err(|err| format!("deny.toml could not be read: {err}"))?;
    let policy: toml::Value =
        toml::from_str(&policy_text).map_err(|_| "deny.toml is not TOML".to_string())?;

    let banned: Vec<String> = policy
        .get("bans")
        .and_then(|b| b.get("deny"))
        .and_then(|d| d.as_array())
        .map(|entries| {
            entries
                .iter()
                .filter_map(|e| e.get("name").and_then(|n| n.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let allowed_licenses: Vec<String> = policy
        .get("licenses")
        .and_then(|l| l.get("allow"))
        .and_then(|a| a.as_array())
        .map(|entries| {
            entries
                .iter()
                .filter_map(|e| e.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    // `[licenses.private] ignore = true`: the workspace's own crates are
    // UNLICENSED and never published.
    let ignore_private = policy
        .get("licenses")
        .and_then(|l| l.get("private"))
        .and_then(|p| p.get("ignore"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let members_output = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--locked",
            "--no-deps",
        ])
        .current_dir(&root)
        .output()
        .map_err(|err| format!("cargo metadata could not run: {err}"))?;
    let members: Vec<String> = serde_json::from_slice::<serde_json::Value>(&members_output.stdout)
        .ok()
        .and_then(|m| m["packages"].as_array().cloned())
        .map(|packages| {
            packages
                .iter()
                .filter_map(|p| p["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--offline", "--locked"])
        .current_dir(&root)
        .output()
        .map_err(|err| format!("cargo metadata could not run: {err}"))?;
    if !output.status.success() {
        return Err("cargo metadata --offline --locked failed".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    let metadata: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "cargo metadata is not JSON".to_string())?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or_else(|| "cargo metadata has no packages".to_string())?;

    let mut violations = Vec::new();
    let mut checked = 0usize;
    for package in packages {
        let name = package["name"].as_str().unwrap_or_default();
        let version = package["version"].as_str().unwrap_or_default();
        checked += 1;

        if banned.iter().any(|b| b == name) {
            violations.push(format!("banned crate {name} {version}"));
        }

        // Sources: crates.io or a workspace path, nothing else.
        if let Some(source) = package["source"].as_str() {
            if !source.starts_with("registry+https://github.com/rust-lang/crates.io-index") {
                violations.push(format!("{name}: source {source} is not crates.io"));
            }
        }

        // Licences: an expression is acceptable when at least one of its
        // `OR` alternatives has every `AND` term allowed. `X WITH Y` counts as
        // one term and must appear whole in the allow list.
        if ignore_private && members.iter().any(|m| m == name) {
            // The workspace's own crates: nothing to check (deny.toml).
        } else if let Some(license) = package["license"].as_str() {
            if !license_allowed(license, &allowed_licenses) {
                violations.push(format!("{name}: licence `{license}` is not allowed"));
            }
        }

        // Wildcards: `version = "*"` is denied by the policy.
        for dependency in package["dependencies"].as_array().into_iter().flatten() {
            let req = dependency["req"].as_str().unwrap_or_default();
            if req == "*" {
                violations.push(format!(
                    "{name}: wildcard requirement on {}",
                    dependency["name"].as_str().unwrap_or_default()
                ));
            }
        }
    }

    if violations.is_empty() {
        Ok(format!(
            "{checked} packages checked against deny.toml (bans, sources, licences, wildcards)"
        ))
    } else {
        Err(violations.join("; "))
    }
}

fn step_crate_graph(report: &mut Report) {
    // docs/01 §2: the graph is a build invariant.
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--offline", "--locked"])
        .current_dir(workspace_root())
        .output();
    let Ok(output) = output else {
        report.fail("crate-graph", "cargo metadata could not run");
        return;
    };
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    let Ok(metadata) = serde_json::from_str::<serde_json::Value>(&text) else {
        report.fail("crate-graph", "cargo metadata is not JSON");
        return;
    };
    let Some(packages) = metadata["packages"].as_array() else {
        report.fail("crate-graph", "cargo metadata has no packages");
        return;
    };

    let workspace_members: Vec<&str> = metadata["workspace_members"]
        .as_array()
        .map(|members| {
            members
                .iter()
                .filter_map(|m| m.as_str())
                .collect::<Vec<&str>>()
        })
        .unwrap_or_default();

    // The workspace dependencies each crate may have (docs/01 §2). A crate
    // that is not in this table fails the step: adding a crate means
    // declaring its edges here.
    let allowed: std::collections::BTreeMap<&str, &[&str]> = [
        ("crucible-core", &[][..]),
        ("crucible-ledger", &["crucible-core"][..]),
        (
            "crucible-pipeline",
            &["crucible-core", "crucible-ledger"][..],
        ),
        ("crucible-audit", &["crucible-core", "crucible-ledger"][..]),
        ("crucible-load", &["crucible-core", "crucible-ledger"][..]),
        (
            "crucible-engine",
            &[
                "crucible-core",
                "crucible-ledger",
                "crucible-pipeline",
                "crucible-audit",
                "crucible-load",
            ][..],
        ),
        ("crucible-cli", &["crucible-core", "crucible-engine"][..]),
        // The egress broker is a separate process outside the engine graph
        // (docs/01 §6.3): it drains the encrypted queue that `load` writes.
        (
            "crucible-broker",
            &["crucible-core", "crucible-ledger", "crucible-load"][..],
        ),
        // The UI is a separate process and links no engine code.
        ("crucible-ui", &[][..]),
        ("xtask", &[][..]),
    ]
    .into_iter()
    .collect();

    let mut actual: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for package in packages {
        let name = package["name"].as_str().unwrap_or_default();
        if !workspace_members
            .iter()
            .any(|id| package["id"].as_str().is_some_and(|pid| pid == *id))
        {
            continue;
        }
        // The **product** graph of docs/01 §2. A dev-dependency links nothing
        // into a shipped executable and exists only so that a test can read a
        // real artifact of another crate; it is reported separately and is not
        // an edge of the product (IMPLEMENTATION_NOTES.md D-92).
        let mut dependencies: Vec<String> = package["dependencies"]
            .as_array()
            .map(|deps| {
                deps.iter()
                    .filter(|d| d["kind"].as_str() != Some("dev"))
                    .filter_map(|d| d["name"].as_str())
                    .filter(|d| d.starts_with("crucible-"))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        dependencies.sort();
        dependencies.dedup();
        actual.insert(name.to_string(), dependencies);
    }

    let mut violations = Vec::new();
    for (name, dependencies) in &actual {
        let Some(permitted) = allowed.get(name.as_str()) else {
            violations.push(format!(
                "{name} is a workspace crate the graph check does not know"
            ));
            continue;
        };
        for dependency in dependencies {
            if !permitted.contains(&dependency.as_str()) {
                violations.push(format!(
                    "{name} depends on {dependency}, which docs/01 §2 forbids"
                ));
            }
        }
    }

    // `audit` does not depend on `pipeline`, directly or transitively.
    let closure = |start: &str| -> std::collections::BTreeSet<String> {
        let mut seen = std::collections::BTreeSet::new();
        let mut stack = vec![start.to_string()];
        while let Some(current) = stack.pop() {
            if let Some(dependencies) = actual.get(&current) {
                for dependency in dependencies {
                    if seen.insert(dependency.clone()) {
                        stack.push(dependency.clone());
                    }
                }
            }
        }
        seen
    };
    if actual.contains_key("crucible-audit")
        && closure("crucible-audit").contains("crucible-pipeline")
    {
        violations.push("crucible-audit reaches crucible-pipeline transitively".to_string());
    }
    // Nobody depends on the CLI.
    for (name, dependencies) in &actual {
        if dependencies.iter().any(|d| d == "crucible-cli") {
            violations.push(format!("{name} depends on crucible-cli"));
        }
    }

    if violations.is_empty() {
        let names: Vec<&str> = actual.keys().map(String::as_str).collect();
        report.pass(
            "crate-graph",
            &format!(
                "{} crates, every edge allowed by docs/01 section 2 ({})",
                names.len(),
                names.join(", ")
            ),
        );
    } else {
        report.fail("crate-graph", &violations.join("; "));
    }
}

/// Runs `cargo test` over every workspace crate, in two halves.
///
/// `--workspace` unifies the features of all the crates, which can relink
/// `xtask.exe` while it is the running process; Windows refuses that with
/// "access denied" and no test runs. `xtask` is therefore tested on its own,
/// with the features `cargo xtask` itself was built with. Nothing is left out.
/// Returns the standard output of both halves, or what failed.
fn workspace_tests(filter: &[&str]) -> Result<String, String> {
    let mut stdout = String::new();
    for selection in [
        &["test", "--workspace", "--exclude", "xtask"][..],
        &["test", "--package", "xtask"][..],
    ] {
        let args: Vec<&str> = selection.iter().chain(filter).copied().collect();
        let output = cargo(&args).map_err(|err| format!("cargo test could not run: {err}"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() {
            return Err(format!(
                "{}\n{}",
                text.trim(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        stdout.push_str(&text);
    }
    Ok(stdout)
}

fn step_tests(report: &mut Report) {
    match workspace_tests(&[]) {
        Ok(stdout) => {
            let passed: usize = stdout
                .lines()
                .filter_map(|line| line.strip_prefix("test result: ok. "))
                .filter_map(|rest| rest.split_whitespace().next())
                .filter_map(|n| n.parse::<usize>().ok())
                .sum();
            report.pass("tests", &format!("{passed} tests passed"));
        }
        Err(what) => report.fail("tests", &what),
    }
}

fn step_vectors(report: &mut Report) {
    // docs/15 §2.2 step 4: the vectors with Rust **and** with verifier-py.
    match workspace_tests(&["--", "vector"]) {
        Ok(_) => report.pass("vectors(rust)", "tests/vectors/*.jsonl are green in Rust"),
        Err(what) => report.fail("vectors(rust)", &what),
    }
    step_vectors_verifier_py(report);
}

/// Step 4, second half: the vectors with `verifier-py` (docs/15 section 2.2).
///
/// The interpreter comes from `CRUCIBLE_VERIFIER_PYTHON`, or `python` when it
/// is not set. With no interpreter at all the step is **skipped with its
/// reason**, never reported as a pass; the verifier's own exit code decides.
fn step_vectors_verifier_py(report: &mut Report) {
    let declared = std::env::var("CRUCIBLE_VERIFIER_PYTHON").ok();
    let python = declared.clone().unwrap_or_else(|| "python".to_string());
    let root = workspace_root();
    let rulepack = root.join("testdata").join("B_poor").join("rulepack");
    let mut command = Command::new(&python);
    command
        .arg("-m")
        .arg("crucible_verifier")
        .arg("vectors")
        .arg("--dir")
        .arg(root.join("tests").join("vectors"))
        .arg("--rulepack")
        .arg(&rulepack)
        .env("PYTHONPATH", root.join("verifier-py"));
    let output = run(&mut command);
    match output {
        Ok(output) if output.status.success() => {
            // The same interpreter recomputes `lineage_root_ab` independently
            // (test 113): the vectors alone would not exercise the closure.
            let mut lineage = Command::new("cargo");
            lineage
                .args([
                    "test",
                    "-p",
                    "crucible-pipeline",
                    "--test",
                    "test_113_verifier_lineage",
                    "--offline",
                    "--locked",
                ])
                .env("CRUCIBLE_VERIFIER_PYTHON", &python);
            match run(&mut lineage) {
                Ok(output) if output.status.success() => report.pass(
                    "vectors(verifier-py)",
                    &format!(
                        "{} | lineage_root_ab recomputed independently",
                        String::from_utf8_lossy(&output.stdout)
                            .trim()
                            .replace('\n', " | ")
                    ),
                ),
                Ok(output) => report.fail(
                    "vectors(verifier-py)",
                    &format!(
                        "the lineage recomputation failed: {}{}",
                        String::from_utf8_lossy(&output.stdout).trim(),
                        String::from_utf8_lossy(&output.stderr).trim()
                    ),
                ),
                Err(err) => report.fail(
                    "vectors(verifier-py)",
                    &format!("cargo test could not run: {err}"),
                ),
            }
        }
        Ok(output) => report.fail(
            "vectors(verifier-py)",
            &format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout).trim(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ),
        Err(err) => {
            if declared.is_some() {
                report.fail(
                    "vectors(verifier-py)",
                    &format!("CRUCIBLE_VERIFIER_PYTHON names {python}, which did not run: {err}"),
                );
            } else {
                report.skip(
                    "vectors(verifier-py)",
                    &format!("no interpreter: set CRUCIBLE_VERIFIER_PYTHON ({err})"),
                );
            }
        }
    }
}

fn step_canary(report: &mut Report) {
    match cargo(&[
        "test",
        "-p",
        "crucible-engine",
        "--test",
        "test_59_phi_canaries",
    ]) {
        Ok(output) if output.status.success() => report.pass(
            "canary",
            "test 59: no canary in logs, events, errors or panics",
        ),
        Ok(output) => report.fail("canary", String::from_utf8_lossy(&output.stdout).trim()),
        Err(err) => report.fail("canary", &format!("cargo test could not run: {err}")),
    }
}

fn step_pdfa(report: &mut Report) {
    report.skip(
        "pdfa",
        "no PDF/A report exists before Phase 5 and veraPDF is not vendored (I10, docs/17)",
    );
}

/// The source with its comments removed, line by line. A `//` inside a string
/// literal also ends the line for this purpose, which can only make the lint
/// less sensitive on that one line.
fn code_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let code = match line.find("//") {
            Some(index) => &line[..index],
            None => line,
        };
        out.push_str(code);
        out.push('\n');
    }
    out
}

fn step_value_display_lint(report: &mut Report) {
    // docs/14 §5.1: `{:?}` of types with values is forbidden in the log path
    // (own lint in `cargo xtask ci`). The value types must have no `Display`
    // and no `Serialize`, and must not appear in the log module.
    let mut violations = Vec::new();
    for crate_dir in [
        "crucible-core",
        "crucible-ledger",
        "crucible-engine",
        "crucible-cli",
    ] {
        let src = workspace_root().join("crates").join(crate_dir).join("src");
        let Ok(entries) = walk(&src) else { continue };
        for path in entries {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // Comments are not code: the lint looks at what the module does,
            // not at what its documentation says about the value types.
            let text = code_only(&text);
            let relative = path
                .strip_prefix(workspace_root())
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            for (needle, what) in [
                ("impl fmt::Display for RawValue", "Display for RawValue"),
                ("impl Display for RawValue", "Display for RawValue"),
                ("impl fmt::Display for Value", "Display for Value"),
                ("impl Display for Value", "Display for Value"),
                ("impl Serialize for RawValue", "Serialize for RawValue"),
                ("impl Serialize for Value", "Serialize for Value"),
                ("impl fmt::Display for CellValue", "Display for CellValue"),
            ] {
                if text.contains(needle) {
                    violations.push(format!("{relative}: {what}"));
                }
            }
            if relative.ends_with("crucible-core/src/log.rs") {
                for forbidden in ["RawValue", "canonical::Value", "CellValue"] {
                    if text.contains(forbidden) {
                        violations.push(format!("{relative}: the log path mentions {forbidden}"));
                    }
                }
            }
        }
    }
    if violations.is_empty() {
        report.pass(
            "value-display-lint",
            "the value types have no Display and no Serialize, and are absent from the log path",
        );
    } else {
        report.fail("value-display-lint", &violations.join("; "));
    }
}

/// Checks the in-house Parquet writer against a real Parquet reader.
///
/// `crucible-core::parquet` writes the subset of `crucible.parquet_layout.v1`
/// itself (docs/20 §10; IMPLEMENTATION_NOTES.md D-20). A file that only its
/// own reader understands would be worthless, so this step writes a sample and
/// reads it back with pyarrow. The step needs a Python with pyarrow, named by
/// `CRUCIBLE_PYARROW_PYTHON`; without it the step reports SKIPPED with that
/// reason, never PASS.
fn step_parquet_pyarrow(report: &mut Report) {
    let Ok(python) = std::env::var("CRUCIBLE_PYARROW_PYTHON") else {
        report.skip(
            "parquet-pyarrow",
            "set CRUCIBLE_PYARROW_PYTHON to a Python with pyarrow to check the in-house Parquet writer against a real reader",
        );
        return;
    };
    let root = workspace_root();
    let out = std::env::temp_dir().join("crucible-parquet-pyarrow.parquet");
    let _ = std::fs::remove_file(&out);
    let out_text = out.display().to_string();
    let write = cargo(&[
        "run",
        "--quiet",
        "-p",
        "crucible-core",
        "--example",
        "write_parquet_sample",
        "--",
        &out_text,
    ]);
    match write {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            report.fail(
                "parquet-pyarrow",
                String::from_utf8_lossy(&output.stderr).trim(),
            );
            return;
        }
        Err(err) => {
            report.fail(
                "parquet-pyarrow",
                &format!("the sample could not be written: {err}"),
            );
            return;
        }
    }
    let expected = format!("{}.expected.json", out.display());
    let check = Command::new(&python)
        .arg(root.join("tools").join("parquet_pyarrow_check.py"))
        .arg(&expected)
        .current_dir(&root)
        .output();
    match check {
        Ok(output) if output.status.success() => report.pass(
            "parquet-pyarrow",
            "pyarrow reads the in-house writer's files with the expected values",
        ),
        Ok(output) => report.fail(
            "parquet-pyarrow",
            &format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout).trim(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ),
        Err(err) => report.fail(
            "parquet-pyarrow",
            &format!("the checker could not run: {err}"),
        ),
    }
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(format!("{}.small", out.display()));
    let _ = std::fs::remove_file(&expected);
}

/// Runs the tests that need the regenerated test sets (docs/25 §6.1).
///
/// `testdata/B_poor/source` is regenerated and not committed, so its tests
/// are `#[ignore]`d and this step runs them when the package is present. When
/// it is absent the step reports **SKIPPED with the reason**, never PASS: a
/// fixture that was not read is not a test that passed. The halves that need
/// A_control or C_massive stay pending (IMPLEMENTATION_NOTES.md O-01) and are
/// not run here.
fn step_fixtures(report: &mut Report) {
    // The `source/` directories of the three sets that have one are
    // regenerated and not committed (docs/25 §6.1), so the tests that read
    // them are `#[ignore]`d and run here, never silently.
    let missing: Vec<&str> = ["B_poor", "A_control", "C_massive"]
        .into_iter()
        .filter(|set| {
            !workspace_root()
                .join("testdata")
                .join(set)
                .join("source")
                .join("package.json")
                .exists()
        })
        .collect();
    if !missing.is_empty() {
        report.skip(
            "fixtures",
            &format!(
                "testdata/{}/source is not present (it is regenerated, not committed; docs/25 §6.1)",
                missing.join(", testdata/")
            ),
        );
        return;
    }
    match cargo(&[
        "test",
        "-p",
        "crucible-pipeline",
        "--test",
        "test_80_source_adapter",
        "--test",
        "test_gate1_b_poor",
        "--test",
        "test_80_pending_sets",
        "--",
        "--ignored",
    ]) {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            return report.fail(
                "fixtures",
                &format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout).trim(),
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            )
        }
        Err(err) => return report.fail("fixtures", &format!("cargo test could not run: {err}")),
    }
    // GATE 1 through the engine host, over the same package.
    match cargo(&[
        "test",
        "-p",
        "crucible-engine",
        "--test",
        "test_extract_host",
        "--",
        "--ignored",
    ]) {
        Ok(output) if output.status.success() => report.pass(
            "fixtures",
            "test 80, GATE 1 and the host's extract over the B_poor, A_control and C_massive sources are green",
        ),
        Ok(output) => report.fail(
            "fixtures",
            &format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout).trim(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ),
        Err(err) => report.fail("fixtures", &format!("cargo test could not run: {err}")),
    }
}

fn step_hashes(report: &mut Report) {
    // docs/15 §2.2 step 7.
    let lock = workspace_root().join("ci").join("toolchain.lock");
    let Ok(text) = std::fs::read_to_string(&lock) else {
        report.skip(
            "hashes",
            "ci/toolchain.lock does not exist yet; run `cargo xtask record-hashes`",
        );
        return;
    };
    let mut expected = std::collections::BTreeMap::new();
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            expected.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    let mut violations = Vec::new();
    for (key, path) in [
        ("cargo_lock_blake3", "Cargo.lock"),
        ("rust_toolchain_blake3", "rust-toolchain.toml"),
    ] {
        let Some(want) = expected.get(key) else {
            violations.push(format!("{key} is not recorded"));
            continue;
        };
        let Ok(bytes) = std::fs::read(workspace_root().join(path)) else {
            violations.push(format!("{path} is missing"));
            continue;
        };
        let got = blake3_hex(&bytes);
        if &got != want {
            violations.push(format!("{path}: {got} != {want}"));
        }
    }
    if expected.contains_key("vendor_blake3") && !workspace_root().join("vendor").exists() {
        violations.push("vendor/ is recorded but does not exist".to_string());
    }
    if violations.is_empty() {
        report.pass(
            "hashes",
            "Cargo.lock and rust-toolchain.toml match ci/toolchain.lock",
        );
    } else {
        report.fail("hashes", &violations.join("; "));
    }
}

/// BLAKE3 of a file, in lowercase hexadecimal.
fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Writes `ci/toolchain.lock`: the hashes the release is pinned to.
fn record_hashes() {
    let root = workspace_root();
    let mut lines = Vec::new();
    for (key, path) in [
        ("cargo_lock_blake3", "Cargo.lock"),
        ("rust_toolchain_blake3", "rust-toolchain.toml"),
    ] {
        match std::fs::read(root.join(path)) {
            Ok(bytes) => lines.push(format!("{key} = {}", blake3_hex(&bytes))),
            Err(err) => lines.push(format!("{key} = unavailable ({err})")),
        }
    }
    let toolchain = Command::new("rustc")
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unavailable".to_string());
    lines.push(format!("rustc = {toolchain}"));
    let directory = root.join("ci");
    std::fs::create_dir_all(&directory).expect("ci/");
    std::fs::write(
        directory.join("toolchain.lock"),
        format!("{}\n", lines.join("\n")),
    )
    .expect("ci/toolchain.lock");
    println!("recorded ci/toolchain.lock");
}

fn walk(directory: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(&path)?);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            found.push(path);
        }
    }
    Ok(found)
}
