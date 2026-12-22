//! `cargo xtask bundle`: the portable, self-contained bundle folder (H-261).
//!
//! **What this does.** It assembles a folder from executables that were
//! already built and from the files the implemented product reads off the
//! repository at run time, and writes the example configuration, the install
//! note and the manifest. It builds nothing and changes nothing on the
//! machine: no service, no firewall rule, no registry value, no certificate.
//!
//! **What the product expects at run time** (read from the source, see the
//! audit):
//!
//! * the CLI, the interface and the engine's own table all look for
//!   `crucible-engine.exe` (the interface lives in `bin\` next to it and
//!   still honours `CRUCIBLE_ENGINE_IMAGE`);
//! * the installation layout is: `bin\`, `config\crucible.toml`,
//!   `runtime\python\python.exe` (optional embedded interpreter) and
//!   `share\verifier-py` / `share\vaultsim`. The host finds
//!   `<exe dir>\..\config\crucible.toml`; Auditor 2 finds the interpreter and
//!   the package next to the executable when the environment variables are
//!   unset;
//! * the simulated target (`vaultsim`) is configured through the study TOML,
//!   not by executable location; see `INSTALL.md` for `target_python`;
//! * the JSON Schemas are embedded with `include_str!` at build time and are
//!   not read from the repository at run time, so they are not copied.

use std::path::{Path, PathBuf};

use crate::deliver::blake3_hex;

/// Name of the engine host the CLI, the interface and the WER table use.
pub const ENGINE_HOST_NAME: &str = "crucible-engine.exe";
/// Name of the command line.
pub const CLI_NAME: &str = "crucible-cli.exe";
/// Name of the interface executable in the bundle.
pub const UI_NAME: &str = "crucible-ui.exe";
/// Name of the bundle manifest.
pub const MANIFEST_NAME: &str = "BUNDLE.json";
/// Schema tag of the manifest.
pub const BUNDLE_SCHEMA: &str = "crucible.bundle.v1";

/// What the caller passes to `bundle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleOptions {
    /// Directory that holds the compiled `crucible-engine.exe` and
    /// `crucible-cli.exe` (and `crucible-ui.exe` unless given separately).
    pub bin_dir: PathBuf,
    /// Path of the compiled interface executable, when it is elsewhere.
    pub ui_exe: Option<PathBuf>,
    /// Do not fail when the interface executable is absent.
    pub allow_missing_ui: bool,
    /// Prepared Python interpreter directory (with its site-packages) copied
    /// to `runtime\python`; when absent the bundle is still written and
    /// `BUNDLE.json` records `"python_runtime": false`.
    pub python_runtime: Option<PathBuf>,
}

/// What the bundle wrote, for the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleReport {
    /// Files listed in `BUNDLE.json`.
    pub files: usize,
    /// Sum of their sizes in bytes.
    pub bytes: u64,
    /// Engine version written in the manifest.
    pub engine_version: String,
    /// Whether the interface executable was included.
    pub ui_included: bool,
    /// Whether an embedded Python runtime was included.
    pub python_runtime: bool,
}

/// Builds the bundle into `out`.
pub fn bundle(root: &Path, out: &Path, options: &BundleOptions) -> Result<BundleReport, String> {
    let bin_dir = &options.bin_dir;
    if !bin_dir.is_dir() {
        return Err(format!(
            "the binary directory {} does not exist: pass --bin-dir <dir> with the compiled executables",
            bin_dir.display()
        ));
    }
    let host_src = bin_dir.join(ENGINE_HOST_NAME);
    if !host_src.is_file() {
        return Err(format!(
            "the required engine host {} is missing in {} (built binary name: {ENGINE_HOST_NAME})",
            host_src.display(),
            bin_dir.display()
        ));
    }
    let cli_src = bin_dir.join(CLI_NAME);
    if !cli_src.is_file() {
        return Err(format!(
            "the required command line {} is missing in {} (built binary name: {CLI_NAME})",
            cli_src.display(),
            bin_dir.display()
        ));
    }
    let ui_src: Option<PathBuf> = match &options.ui_exe {
        Some(path) => {
            if !path.is_file() {
                return Err(format!(
                    "the interface named by --ui-exe does not exist: {}",
                    path.display()
                ));
            }
            Some(path.clone())
        }
        None => {
            let candidate = bin_dir.join(UI_NAME);
            if candidate.is_file() {
                Some(candidate)
            } else if options.allow_missing_ui {
                None
            } else {
                return Err(format!(
                    "the interface {UI_NAME} is missing in {}: build it, pass --ui-exe <path>, or pass --allow-missing-ui",
                    bin_dir.display()
                ));
            }
        }
    };

    let install_dir = root.join("delivery").join("install");
    let install_md = read_template(&install_dir, "INSTALL.md")?;
    let config_template = read_template(&install_dir, "crucible.example.toml")?;
    let roles_template = read_template(&install_dir, "roles.example.toml")?;
    let script_template = read_template(&install_dir, "machine-steps.ps1")?;
    validate_config_toml(&config_template)
        .map_err(|err| format!("delivery/install/crucible.example.toml: {err}"))?;
    validate_roles_toml(&roles_template)
        .map_err(|err| format!("delivery/install/roles.example.toml: {err}"))?;

    let verifier = root.join("verifier-py");
    if !verifier.is_dir() {
        return Err(format!(
            "verifier-py/ is missing from {}: Auditor 2 is part of the product",
            root.display()
        ));
    }
    if let Some(python) = &options.python_runtime {
        if !python.is_dir() {
            return Err(format!(
                "the Python runtime directory named by --python-runtime does not exist: {}",
                python.display()
            ));
        }
    }

    guard_output(root, bin_dir, out)?;
    if out.exists() {
        std::fs::remove_dir_all(out)
            .map_err(|err| format!("cannot clean {}: {err}", out.display()))?;
    }
    std::fs::create_dir_all(out)
        .map_err(|err| format!("cannot create {}: {err}", out.display()))?;

    // 1. The executables under the names the product looks for.
    copy_file(&host_src, &out.join("bin").join(ENGINE_HOST_NAME))?;
    copy_file(&cli_src, &out.join("bin").join(CLI_NAME))?;
    if let Some(ui) = &ui_src {
        copy_file(ui, &out.join("bin").join(UI_NAME))?;
    }

    // 1b. The optional embedded Python interpreter (prepared beforehand).
    if let Some(python) = &options.python_runtime {
        copy_tree(python, &out.join("runtime").join("python"))?;
    }

    // 2. The data the product reads off the repository at run time.
    copy_tree(&verifier, &out.join("share").join("verifier-py"))?;
    let vaultsim = root.join("testdata").join("vaultsim");
    if vaultsim.is_dir() {
        copy_tree(&vaultsim, &out.join("share").join("vaultsim"))?;
    }
    let guides = root.join("delivery").join("guides");
    if guides.is_dir() {
        copy_tree(&guides, &out.join("share").join("guides"))?;
    }
    let statements = root.join("delivery").join("statements");
    if statements.is_dir() {
        copy_tree(&statements, &out.join("share").join("statements"))?;
    }

    // 3. Generated configuration examples, install note and machine script.
    write_text(
        &out.join("config").join("crucible.example.toml"),
        &config_template,
    )?;
    write_text(
        &out.join("config").join("roles.example.toml"),
        &roles_template,
    )?;
    write_text(&out.join("INSTALL.md"), &install_md)?;
    write_text(
        &out.join("scripts").join("machine-steps.ps1"),
        &script_template,
    )?;

    // 4. The manifest: every file with its size and digests.
    let mut entries = Vec::new();
    collect(out, out, &mut entries)?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut files = Vec::new();
    let mut total_bytes = 0u64;
    for (relative, path) in &entries {
        if relative == MANIFEST_NAME {
            continue;
        }
        let bytes =
            std::fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        total_bytes += bytes.len() as u64;
        files.push(serde_json::json!({
            "path": relative,
            "bytes": bytes.len() as u64,
            "sha256": sha256_hex(&bytes),
            "blake3": blake3_hex(&bytes),
        }));
    }
    let engine_version = env!("CARGO_PKG_VERSION").to_string();
    let python_runtime = options.python_runtime.is_some();
    let document = serde_json::json!({
        "schema": BUNDLE_SCHEMA,
        "engine_version": engine_version,
        "python_runtime": python_runtime,
        "files": files,
    });
    let mut serialized = serde_json::to_string_pretty(&document)
        .map_err(|err| format!("cannot serialize {MANIFEST_NAME}: {err}"))?;
    serialized.push('\n');
    write_text(&out.join(MANIFEST_NAME), &serialized)?;

    Ok(BundleReport {
        files: files.len(),
        bytes: total_bytes,
        engine_version,
        ui_included: ui_src.is_some(),
        python_runtime,
    })
}

fn read_template(directory: &Path, name: &str) -> Result<String, String> {
    let path = directory.join(name);
    std::fs::read_to_string(&path)
        .map_err(|err| format!("template {} cannot be read: {err}", path.display()))
}

/// Refuses an output directory that would wipe the repository or the binaries.
fn guard_output(root: &Path, bin_dir: &Path, out: &Path) -> Result<(), String> {
    let same = |a: &Path, b: &Path| -> bool {
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => a == b,
        }
    };
    if same(out, root) || same(out, bin_dir) {
        return Err(format!(
            "refusing to use {} as the output directory: it is the repository or the binary directory",
            out.display()
        ));
    }
    let absolute_out = if out.is_absolute() {
        out.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| format!("cannot resolve the current directory: {err}"))?
            .join(out)
    };
    for protected in [root, bin_dir] {
        let absolute = if protected.is_absolute() {
            protected.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|err| format!("cannot resolve the current directory: {err}"))?
                .join(protected)
        };
        if absolute.starts_with(&absolute_out) && absolute != absolute_out {
            return Err(format!(
                "refusing to write into {}: it contains {}",
                out.display(),
                protected.display()
            ));
        }
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    std::fs::copy(from, to)
        .map_err(|err| format!("cannot copy {} to {}: {err}", from.display(), to.display()))?;
    Ok(())
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    std::fs::write(path, text.as_bytes())
        .map_err(|err| format!("cannot write {}: {err}", path.display()))
}

fn should_skip(name: &str) -> bool {
    name == "__pycache__"
        || name == ".venv"
        || name == ".git"
        || name == "target"
        || name.ends_with(".pyc")
        || name.ends_with(".pyo")
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|err| format!("cannot create {}: {err}", to.display()))?;
    let entries =
        std::fs::read_dir(from).map_err(|err| format!("cannot list {}: {err}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("cannot read {}: {err}", from.display()))?;
        let name = entry.file_name().to_string_lossy().to_string();
        if should_skip(&name) {
            continue;
        }
        let path = entry.path();
        let target = to.join(&name);
        if path.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            copy_file(&path, &target)?;
        }
    }
    Ok(())
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries =
        std::fs::read_dir(dir).map_err(|err| format!("cannot list {}: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("cannot read {}: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out)?;
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((relative, path));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Template validation against the real parsers' shapes
// ---------------------------------------------------------------------------

fn section<'a>(
    root: &'a toml::map::Map<String, toml::Value>,
    name: &str,
) -> Result<&'a toml::map::Map<String, toml::Value>, String> {
    root.get(name)
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("missing section [{name}]"))
}

fn check_keys(
    map: &toml::map::Map<String, toml::Value>,
    section: &str,
    required: &[&str],
    allowed: &[&str],
) -> Result<(), String> {
    for key in required {
        if !map.contains_key(*key) {
            return Err(format!("[{section}] is missing required key `{key}`"));
        }
    }
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "[{section}] has unknown key `{key}` (unknown keys are refused by the parser)"
            ));
        }
    }
    Ok(())
}

/// Checks `crucible.example.toml` against the fields and unknown-key rules of
/// `crucible_core::config::Config` (`deny_unknown_fields` everywhere) without
/// linking the crate: `xtask` is not allowed to depend on it.
pub fn validate_config_toml(text: &str) -> Result<(), String> {
    let value: toml::Value =
        toml::from_str(text).map_err(|err| format!("not valid TOML: {err}"))?;
    let root = value
        .as_table()
        .ok_or_else(|| "the file is not a TOML document".to_string())?;
    check_keys(
        root,
        "root",
        &["semantics", "source", "runtime"],
        &[
            "schema",
            "semantics",
            "source",
            "runtime",
            "project",
            "study",
        ],
    )?;
    if let Some(schema) = root.get("schema") {
        if schema.as_str() != Some("crucible.config.v1") {
            return Err("schema must be `crucible.config.v1`".to_string());
        }
    }

    let semantics = section(root, "semantics")?;
    check_keys(
        semantics,
        "semantics",
        &[
            "rows_per_block",
            "max_manual_review_records",
            "max_decisions_per_run",
            "tau_auto_bp",
            "s_min_assign_bp",
            "max_null_rate_required_bp",
            "v_sample_rows",
            "unicode_version",
            "tzdb_version",
        ],
        &[
            "rows_per_block",
            "max_manual_review_records",
            "max_decisions_per_run",
            "tau_auto_bp",
            "s_min_assign_bp",
            "max_null_rate_required_bp",
            "v_sample_rows",
            "unicode_version",
            "tzdb_version",
            "rule_coverage_min_bp",
            "max_new_items_per_study",
        ],
    )?;
    for key in ["unicode_version", "tzdb_version"] {
        if semantics.get(key).and_then(toml::Value::as_str).is_none() {
            return Err(format!("semantics.{key} must be a string"));
        }
    }

    let source = section(root, "source")?;
    check_keys(
        source,
        "source",
        &["encoding", "timezone"],
        &[
            "encoding",
            "timezone",
            "connector",
            "isolation",
            "path",
            "csv_dialect",
            "sort_key",
            "source_freeze_ref",
            "excel",
            "odbc",
        ],
    )?;
    for key in ["encoding", "timezone"] {
        if source.get(key).and_then(toml::Value::as_str).is_none() {
            return Err(format!("source.{key} must be a string"));
        }
    }

    let runtime = section(root, "runtime")?;
    check_keys(
        runtime,
        "runtime",
        &[
            "project",
            "data_root",
            "n_workers",
            "batch_rows",
            "worker_mem_bytes",
            "coordinator_mem_bytes",
            "profile_mem_bytes",
            "oom_max_halvings",
            "max_bytes_per_block",
            "min_free_disk_bytes",
            "availability_mode",
            "inactivity_lock_minutes",
            "security",
        ],
        &[
            "project",
            "data_root",
            "n_workers",
            "batch_rows",
            "worker_mem_bytes",
            "coordinator_mem_bytes",
            "profile_mem_bytes",
            "oom_max_halvings",
            "max_bytes_per_block",
            "min_free_disk_bytes",
            "availability_mode",
            "inactivity_lock_minutes",
            "security",
        ],
    )?;
    let security = runtime
        .get("security")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "missing section [runtime.security]".to_string())?;
    let security_keys = [
        "require_bitlocker",
        "require_firewall_block",
        "disallow_synced_data_root",
        "allow_dev_unsigned",
    ];
    check_keys(security, "runtime.security", &security_keys, &security_keys)?;

    if let Some(project_value) = root.get("project") {
        let project = project_value
            .as_table()
            .ok_or_else(|| "project is not a table".to_string())?;
        check_keys(
            project,
            "project",
            &[
                "idempotency_domain",
                "target_application",
                "sink",
                "source_profile",
                "source_profile_version",
                "mapping_template",
                "identity_prod",
            ],
            &[
                "idempotency_domain",
                "target_application",
                "sink",
                "source_profile",
                "source_profile_version",
                "mapping_template",
                "identity_prod",
                "identity_test",
                "required_external_signoffs",
            ],
        )?;
        let sinks = [
            "sink_edc_migrator_package",
            "sink_edc_api",
            "sink_edc_internal",
            "sink_vault_objects",
            "sink_file",
            "sink_sql",
            "sink_generic",
        ];
        let sink = project
            .get("sink")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| "project.sink must be a string".to_string())?;
        if !sinks.contains(&sink) {
            return Err(format!("project.sink `{sink}` is not a declared sink"));
        }
        let profiles = ["rave", "inform", "generic_odm", "generic_csv"];
        let profile = project
            .get("source_profile")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| "project.source_profile must be a string".to_string())?;
        if !profiles.contains(&profile) {
            return Err(format!(
                "project.source_profile `{profile}` is not a source profile"
            ));
        }
        let mapping = project
            .get("mapping_template")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| "project.mapping_template must be a string".to_string())?;
        let (template_profile, rest) = mapping.split_once('/').ok_or_else(|| {
            "project.mapping_template must be <profile>/<name>@<version>".to_string()
        })?;
        let (name, version) = rest.split_once('@').ok_or_else(|| {
            "project.mapping_template must be <profile>/<name>@<version>".to_string()
        })?;
        let valid_version = version
            .parse::<u32>()
            .map(|number| number > 0)
            .unwrap_or(false);
        if template_profile != profile || name.is_empty() || !valid_version {
            return Err(
                "project.mapping_template must have the source profile and a positive version"
                    .to_string(),
            );
        }
        if project
            .get("source_profile_version")
            .and_then(toml::Value::as_integer)
            .is_none_or(|version| version < 1)
        {
            return Err("project.source_profile_version starts at 1".to_string());
        }
        let identity_keys = [
            "kind",
            "dsn",
            "schema",
            "api_version",
            "remote_id",
            "hosts",
            "extra",
        ];
        for (name, required) in [("identity_prod", true), ("identity_test", false)] {
            let Some(identity_value) = project.get(name) else {
                if required {
                    return Err("project.identity_prod is required".to_string());
                }
                continue;
            };
            let identity = identity_value
                .as_table()
                .ok_or_else(|| format!("project.{name} is not a table"))?;
            check_keys(
                identity,
                &format!("project.{name}"),
                &["kind", "hosts"],
                &identity_keys,
            )?;
            let kind = identity
                .get("kind")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("project.{name}.kind must be a string"))?;
            if !matches!(kind, "File" | "Sql" | "Http") {
                return Err(format!(
                    "project.{name}.kind `{kind}` is not File, Sql or Http"
                ));
            }
            if identity
                .get("hosts")
                .and_then(toml::Value::as_array)
                .is_none()
            {
                return Err(format!("project.{name}.hosts must be an array"));
            }
        }
    }
    Ok(())
}

/// Checks `roles.example.toml` against `crucible_engine::auth::RolesFile`.
pub fn validate_roles_toml(text: &str) -> Result<(), String> {
    let value: toml::Value =
        toml::from_str(text).map_err(|err| format!("not valid TOML: {err}"))?;
    let root = value
        .as_table()
        .ok_or_else(|| "the file is not a TOML document".to_string())?;
    check_keys(root, "root", &["schema", "actor"], &["schema", "actor"])?;
    if root.get("schema").and_then(toml::Value::as_str) != Some("crucible.roles.v1") {
        return Err("schema must be `crucible.roles.v1`".to_string());
    }
    let actors = root
        .get("actor")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "actor must be an array of tables ([[actor]])".to_string())?;
    if actors.is_empty() {
        return Err("at least one [[actor]] entry is needed".to_string());
    }
    let roles = ["Operator", "Supervisor", "Auditor", "Release"];
    for (index, actor) in actors.iter().enumerate() {
        let entry = actor
            .as_table()
            .ok_or_else(|| format!("actor #{index} is not a table"))?;
        check_keys(
            entry,
            &format!("actor #{index}"),
            &["sid", "roles"],
            &["sid", "roles"],
        )?;
        let sid = entry
            .get("sid")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        if sid.trim().is_empty() {
            return Err(format!("actor #{index}.sid is empty"));
        }
        let list = entry
            .get("roles")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| format!("actor #{index}.roles must be an array"))?;
        for role in list {
            let name = role
                .as_str()
                .ok_or_else(|| format!("actor #{index}.roles must hold strings"))?;
            if !roles.contains(&name) {
                return Err(format!(
                    "actor #{index} has unknown role `{name}` (Operator, Supervisor, Auditor, Release)"
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// SHA-256 (FIPS 180-4), in house: xtask may not add a dependency, and the
// manifest asks for SHA-256 while deliver.rs uses BLAKE3.
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `bytes`, in lowercase hexadecimal.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(bytes.len() + 72);
    padded.extend_from_slice(bytes);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (index, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[index] = u32::from_be_bytes(*word);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_reference_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn the_example_configs_validate() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let install = root.join("delivery").join("install");
        let config = std::fs::read_to_string(install.join("crucible.example.toml")).unwrap();
        validate_config_toml(&config).unwrap();
        let roles = std::fs::read_to_string(install.join("roles.example.toml")).unwrap();
        validate_roles_toml(&roles).unwrap();
    }

    #[test]
    fn an_unknown_key_in_a_config_is_refused() {
        let bad = "[semantics]\nrows_per_block = 10\nunknown = 1\n";
        assert!(validate_config_toml(bad).is_err());
    }

    #[test]
    fn an_unknown_role_is_refused() {
        let bad =
            "schema = \"crucible.roles.v1\"\n[[actor]]\nsid = \"S-1-2\"\nroles = [\"Admin\"]\n";
        assert!(validate_roles_toml(bad).is_err());
    }
}
