//! The new-study wizard of the interface: `fs.list` and `project.draft`.
//!
//! Before this module, registering a study meant writing its `.toml` by hand
//! and typing its full path into the interface. The wizard asks for the
//! study's inputs instead (the legacy source and its profile, the mapping
//! template, the rulepack, the target design, the sites and the target
//! database), picked with an in-app file browser:
//!
//! * `fs.list` lists one folder, read-only: names, kinds and sizes. It never
//!   opens a file. Without a path it lists the drives of the workstation.
//! * `project.draft` checks every answer on its own (each file exists and is
//!   what it claims to be: the template's source profile is the study's, the
//!   design reads as a design, the time zone is in the pinned table) and,
//!   when every check passes, writes `<data_root>\studies\<project_id>.toml`
//!   from the **installation's own configuration**: `[semantics]` and
//!   `[runtime]` are copied, never re-typed, so a study registered through
//!   the wizard runs under the same rules as the installation. A failed check
//!   is an answer, not an error: the interface shows each one next to its
//!   field and nothing is written.
//!
//! `project.create` then registers the written file unchanged, through the
//! same path and the same checks as a hand-written one.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crucible_core::config::Config;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::ids::validate_project_id;
use crucible_core::taxonomy::{Capability, SourceProfile};

use crate::auth::Actor;
use crate::host::Host;
use crate::project;

/// The most entries one `fs.list` answer carries; a larger folder is cut and
/// marked `truncated`.
const MAX_ENTRIES: usize = 2000;

/// The source profiles this build has a reader for.
const READABLE_PROFILES: [SourceProfile; 2] = [SourceProfile::GenericOdm, SourceProfile::Rave];

/// One check of the wizard: which answer, whether it holds, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The parameter the check is about (`source_path`, `template`, …).
    pub field: String,
    /// Whether the answer holds.
    pub ok: bool,
    /// What was found, in words an operator reads.
    pub detail: String,
}

impl Check {
    fn ok(field: &str, detail: impl Into<String>) -> Self {
        Check {
            field: field.to_string(),
            ok: true,
            detail: detail.into(),
        }
    }

    fn fail(field: &str, detail: impl Into<String>) -> Self {
        Check {
            field: field.to_string(),
            ok: false,
            detail: detail.into(),
        }
    }

    fn to_json(&self) -> Value {
        json!({ "field": self.field, "ok": self.ok, "detail": self.detail })
    }
}

/// The wizard's answers.
#[derive(Debug, Clone, Default)]
pub struct DraftInput {
    /// `prj_…`.
    pub project_id: String,
    /// `generic_odm`, `rave`, …
    pub source_profile: String,
    /// The legacy study: a file or a folder, read-only.
    pub source_path: String,
    /// Declared encoding of the source.
    pub encoding: String,
    /// Declared time zone of the source.
    pub timezone: String,
    /// The mapping template (`crucible.mapping_template.v1`).
    pub template: String,
    /// The rulepack directory.
    pub rulepack: Option<String>,
    /// The rulepack seed, when there is no rulepack directory.
    pub rulepack_seed: Option<String>,
    /// The study bindings.
    pub bindings: Option<String>,
    /// The target design (`cde.json`).
    pub design: String,
    /// The site table (`sites.csv`).
    pub sites: Option<String>,
    /// The approved design changes.
    pub design_changes: Option<String>,
    /// The database of the simulated target.
    pub target_db: String,
    /// Study × target vault; defaults to `<project_id> x <target file name>`.
    pub idempotency_domain: Option<String>,
    /// The interpreter of the simulated target, when the installation names none.
    pub target_python: Option<String>,
    /// The package directory of the simulated target, when the installation names none.
    pub target_pythonpath: Option<String>,
}

impl DraftInput {
    /// Reads the answers from the parameters of `project.draft`.
    pub fn from_params(params: &Value) -> Self {
        let text = |name: &str| {
            params
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default()
                .to_string()
        };
        let optional = |name: &str| {
            params
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        DraftInput {
            project_id: text("project_id"),
            source_profile: text("source_profile"),
            source_path: text("source_path"),
            encoding: optional("encoding").unwrap_or_else(|| "utf-8".to_string()),
            timezone: text("timezone"),
            template: text("template"),
            rulepack: optional("rulepack"),
            rulepack_seed: optional("rulepack_seed"),
            bindings: optional("bindings"),
            design: text("design"),
            sites: optional("sites"),
            design_changes: optional("design_changes"),
            target_db: text("target_db"),
            idempotency_domain: optional("idempotency_domain"),
            target_python: optional("target_python"),
            target_pythonpath: optional("target_pythonpath"),
        }
    }
}

/// Where the simulated target's interpreter and package come from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetRuntime {
    /// The interpreter, absolute.
    pub python: Option<String>,
    /// The package directory, absolute.
    pub pythonpath: Option<String>,
}

/// The outcome of `project.draft`.
#[derive(Debug, Clone)]
pub struct Draft {
    /// One check per answer, in the order of the wizard.
    pub checks: Vec<Check>,
    /// The configuration, when every check holds.
    pub config: Option<Config>,
}

fn path_check(field: &str, value: &str, want_dir: Option<bool>, what: &str) -> Check {
    if value.is_empty() {
        return Check::fail(field, format!("Choose {what}."));
    }
    let path = Path::new(value);
    if !path.is_absolute() {
        return Check::fail(
            field,
            format!("{what} must be a full path (it starts with a drive letter)."),
        );
    }
    match std::fs::metadata(path) {
        Err(_) => Check::fail(field, format!("Nothing is found at {value}.")),
        Ok(meta) if want_dir == Some(true) && !meta.is_dir() => {
            Check::fail(field, format!("{value} is a file; {what} is a folder."))
        }
        Ok(meta) if want_dir == Some(false) && !meta.is_file() => {
            Check::fail(field, format!("{value} is a folder; {what} is a file."))
        }
        Ok(meta) if meta.is_dir() => Check::ok(field, "Folder found."),
        Ok(meta) => Check::ok(
            field,
            format!("File found ({} bytes).", thousands(meta.len())),
        ),
    }
}

/// `1204224` -> `1,204,224`.
fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Checks the answers and, when they all hold, builds the study's
/// configuration from the installation's.
pub fn draft(base: &Config, data_root: &Path, input: &DraftInput, target: &TargetRuntime) -> Draft {
    let mut checks = Vec::new();

    // The study id.
    match validate_project_id(&input.project_id) {
        Err(_) => checks.push(Check::fail(
            "project_id",
            "The study id starts with prj_ and continues with 1 to 32 lowercase letters, digits or hyphens.",
        )),
        Ok(()) => match project::read(data_root, &input.project_id) {
            Ok(Some(_)) => checks.push(Check::fail(
                "project_id",
                format!("A study {} is already registered in this installation.", input.project_id),
            )),
            Ok(None) => checks.push(Check::ok("project_id", "The id is free.")),
            Err(_) => checks.push(Check::fail("project_id", "The registry of studies cannot be read.")),
        },
    }

    // The source profile and the source.
    let profile = SourceProfile::parse(&input.source_profile);
    match profile {
        None => checks.push(Check::fail(
            "source_profile",
            "Choose the legacy system: generic_odm (CDISC ODM export) or rave (Medidata Rave ODM).",
        )),
        Some(profile) if !READABLE_PROFILES.contains(&profile) => checks.push(Check::fail(
            "source_profile",
            format!("This build has no reader for the {profile} profile."),
        )),
        Some(profile) => checks.push(Check::ok("source_profile", format!("Profile {profile}."))),
    }
    checks.push(path_check(
        "source_path",
        &input.source_path,
        None,
        "the legacy study export",
    ));
    let source = crucible_core::config::SourceDecl {
        encoding: input.encoding.clone(),
        timezone: input.timezone.clone(),
        path: Some(input.source_path.clone()),
        ..Default::default()
    };
    match crucible_core::encoding::Encoding::parse(&input.encoding) {
        Ok(_) => checks.push(Check::ok(
            "encoding",
            format!("Encoding {}.", input.encoding),
        )),
        Err(_) => checks.push(Check::fail(
            "encoding",
            format!("{} is not an encoding this build reads.", input.encoding),
        )),
    }
    if input.timezone.is_empty() || input.timezone.eq_ignore_ascii_case("auto") {
        checks.push(Check::fail(
            "timezone",
            "Declare the time zone the legacy dates were entered in (for example Europe/London).",
        ))
    } else if crucible_core::tz::is_known(&input.timezone) {
        checks.push(Check::ok(
            "timezone",
            format!("Time zone {}.", input.timezone),
        ))
    } else {
        checks.push(Check::fail(
            "timezone",
            format!("{} is not in the pinned time zone table.", input.timezone),
        ))
    }

    // The mapping template: its profile must be the study's.
    let template_check = path_check(
        "template",
        &input.template,
        Some(false),
        "the mapping template",
    );
    let mut mapping_template = None;
    if template_check.ok {
        match crucible_pipeline::gate2::template::load(Path::new(&input.template)) {
            Err(_) => checks.push(Check::fail(
                "template",
                "The file is not a CRUCIBLE mapping template (crucible.mapping_template.v1).",
            )),
            Ok(template) => {
                let id = template.id();
                match profile {
                    Some(profile) if template.source_profile != profile.as_str() => {
                        checks.push(Check::fail(
                            "template",
                            format!(
                                "The template {id} is written for the {} profile, not {profile}.",
                                template.source_profile
                            ),
                        ))
                    }
                    _ => {
                        checks.push(Check::ok(
                            "template",
                            format!("Template {id}, {} mapping entries.", template.entries.len()),
                        ));
                        mapping_template = Some(id);
                    }
                }
            }
        }
    } else {
        checks.push(template_check);
    }

    // The rulepack: a directory, or a seed, or the template's own seed.
    if let Some(rulepack) = &input.rulepack {
        checks.push(path_check("rulepack", rulepack, Some(true), "the rulepack"));
    }
    if let Some(seed) = &input.rulepack_seed {
        checks.push(path_check(
            "rulepack_seed",
            seed,
            Some(false),
            "the rulepack seed",
        ));
    }
    if let Some(bindings) = &input.bindings {
        checks.push(path_check(
            "bindings",
            bindings,
            Some(false),
            "the study bindings",
        ));
    }

    // The target: its design, its sites, its database.
    let design_check = path_check("design", &input.design, Some(false), "the target design");
    if design_check.ok {
        match crucible_load::cde::read_cde_file(Path::new(&input.design)) {
            Ok(_) => checks.push(Check::ok("design", "The target design reads.")),
            Err(_) => checks.push(Check::fail(
                "design",
                "The file is not a target design this build reads (cde.json).",
            )),
        }
    } else {
        checks.push(design_check);
    }
    if let Some(sites) = &input.sites {
        checks.push(path_check("sites", sites, Some(false), "the site table"));
    }
    if let Some(changes) = &input.design_changes {
        checks.push(path_check(
            "design_changes",
            changes,
            Some(true),
            "the design changes",
        ));
    }
    checks.push(path_check(
        "target_db",
        &input.target_db,
        Some(false),
        "the target database",
    ));

    // The simulated target's interpreter and package.
    let python = input
        .target_python
        .clone()
        .or_else(|| target.python.clone());
    let pythonpath = input
        .target_pythonpath
        .clone()
        .or_else(|| target.pythonpath.clone());
    match &python {
        None => checks.push(Check::fail(
            "target_python",
            "This installation names no interpreter for the simulated target; give its full path.",
        )),
        Some(python) => checks.push(path_check(
            "target_python",
            python,
            Some(false),
            "the target's interpreter",
        )),
    }
    match &pythonpath {
        None => checks.push(Check::fail(
            "target_pythonpath",
            "This installation names no package folder for the simulated target; give its full path.",
        )),
        Some(path) => checks.push(path_check("target_pythonpath", path, Some(true), "the target's package folder")),
    }

    if checks.iter().any(|check| !check.ok) {
        return Draft {
            checks,
            config: None,
        };
    }

    let config = build(
        base,
        data_root,
        input,
        source,
        mapping_template,
        python,
        pythonpath,
    );
    match config {
        Ok(config) => Draft {
            checks,
            config: Some(config),
        },
        Err(error) => {
            checks.push(Check::fail(
                "configuration",
                format!(
                    "The configuration does not hold: {}.",
                    error.address.as_deref().unwrap_or("unknown field")
                ),
            ));
            Draft {
                checks,
                config: None,
            }
        }
    }
}

fn build(
    base: &Config,
    data_root: &Path,
    input: &DraftInput,
    source: crucible_core::config::SourceDecl,
    mapping_template: Option<String>,
    python: Option<String>,
    pythonpath: Option<String>,
) -> Result<Config> {
    let invalid = |address: &str| {
        CrucibleError::new(ErrorCode::InvalidArgument).with_address(address.to_string())
    };
    let target_name = Path::new(&input.target_db)
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "target".to_string());
    let declared = base.project.as_ref();
    let identity = |environment: Option<&str>| {
        let mut extra = serde_json::Map::new();
        extra.insert("study".to_string(), json!(input.project_id));
        if let Some(environment) = environment {
            extra.insert("environment".to_string(), json!(environment));
        }
        extra.insert("cde_file".to_string(), json!(input.design));
        json!({
            "kind": "File",
            "dsn": input.target_db,
            "api_version": declared
                .and_then(|project| project.identity_prod.api_version.clone())
                .unwrap_or_else(|| "26.1".to_string()),
            "hosts": [],
            "extra": extra,
        })
    };
    let project = json!({
        "idempotency_domain": input
            .idempotency_domain
            .clone()
            .unwrap_or_else(|| format!("{} x {}", input.project_id, target_name)),
        "target_application": declared.map(|p| p.target_application.clone()).unwrap_or_else(|| "vault-edc".to_string()),
        "sink": declared.map(|p| p.sink.as_str()).unwrap_or("sink_edc_migrator_package"),
        "source_profile": input.source_profile,
        "source_profile_version": 1,
        "mapping_template": mapping_template.ok_or_else(|| invalid("project.mapping_template"))?,
        "identity_prod": identity(None),
        "identity_test": identity(Some("test")),
    });
    let mut study = json!({
        "template": input.template,
        "design": input.design,
        "target_kind": "simulated",
        "target_module": "vaultsim",
        "target_db": input.target_db,
    });
    let set = |study: &mut Value, key: &str, value: &Option<String>| {
        if let Some(value) = value {
            study[key] = json!(value);
        }
    };
    set(&mut study, "rulepack", &input.rulepack);
    set(&mut study, "rulepack_seed", &input.rulepack_seed);
    set(&mut study, "bindings", &input.bindings);
    set(&mut study, "sites", &input.sites);
    set(&mut study, "design_changes", &input.design_changes);
    set(&mut study, "target_python", &python);
    set(&mut study, "target_pythonpath", &pythonpath);

    let mut runtime = base.runtime.clone();
    runtime.project = input.project_id.clone();
    runtime.data_root = data_root.to_string_lossy().to_string();

    let value = json!({
        "schema": base.schema,
        "semantics": serde_json::to_value(&base.semantics).map_err(|_| invalid("semantics"))?,
        "source": serde_json::to_value(&source).map_err(|_| invalid("source"))?,
        "runtime": serde_json::to_value(&runtime).map_err(|_| invalid("runtime"))?,
        "project": project,
        "study": study,
    });
    let config: Config = serde_json::from_value(value).map_err(|_| invalid("config"))?;
    // The file is read back exactly as `project.create` will read it.
    let reread = Config::from_toml(&config.to_toml()?)?;
    reread.validate()?;
    Ok(reread)
}

/// Where the written configuration of a study lives.
pub fn study_config_path(data_root: &Path, project_id: &str) -> PathBuf {
    data_root.join("studies").join(format!("{project_id}.toml"))
}

/// The simulated target's runtime as the installation names it: the
/// `[study]` of the installation's configuration (its relative paths resolved
/// against that file), else the bundle layout.
pub fn installation_target(base: &Config) -> TargetRuntime {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let config_dir = exe_dir
        .as_deref()
        .and_then(|directory| crate::install::find_config(directory, &|path| path.is_file()))
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let absolute = |value: &str| {
        let path = Path::new(value);
        if path.is_absolute() {
            Some(value.to_string())
        } else {
            config_dir
                .as_ref()
                .map(|directory| directory.join(path).to_string_lossy().to_string())
        }
    };
    let declared = base.study.as_ref();
    let mut python = declared
        .and_then(|study| study.target_python.as_deref())
        .and_then(absolute);
    let mut pythonpath = declared
        .and_then(|study| study.target_pythonpath.as_deref())
        .and_then(absolute);
    if let Some(directory) = exe_dir.as_deref() {
        if python.is_none() {
            let candidate = crate::install::installed_python(directory);
            if candidate.is_file() {
                python = Some(candidate.to_string_lossy().to_string());
            }
        }
        if pythonpath.is_none() {
            let candidate = directory.join("..").join("share").join("vaultsim");
            if candidate.is_dir() {
                pythonpath = Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    TargetRuntime { python, pythonpath }
}

/// One folder, listed for the in-app file browser.
pub fn list_folder(path: Option<&str>, extensions: &[String]) -> Result<Value> {
    let Some(path) = path.filter(|path| !path.trim().is_empty()) else {
        let drives: Vec<Value> = ('A'..='Z')
            .map(|letter| format!("{letter}:\\"))
            .filter(|drive| Path::new(drive).is_dir())
            .map(|drive| json!({ "name": drive, "path": drive, "kind": "dir" }))
            .collect();
        return Ok(json!({ "path": null, "parent": null, "entries": drives, "truncated": false }));
    };
    let folder = Path::new(path);
    if !folder.is_absolute() {
        return Err(
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("path: it is a full path")
        );
    }
    let reader = std::fs::read_dir(folder).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("path: the folder cannot be read")
    })?;
    let wanted = |name: &str| {
        extensions.is_empty()
            || extensions.iter().any(|extension| {
                name.to_ascii_lowercase().ends_with(&format!(
                    ".{}",
                    extension.trim_start_matches('.').to_ascii_lowercase()
                ))
            })
    };
    let mut entries: Vec<(bool, String, Value)> = Vec::new();
    for entry in reader.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('$') {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let full = entry.path().to_string_lossy().to_string();
        if meta.is_dir() {
            entries.push((
                true,
                name.to_lowercase(),
                json!({ "name": name, "path": full, "kind": "dir" }),
            ));
        } else if wanted(&name) {
            entries.push((
                false,
                name.to_lowercase(),
                json!({ "name": name, "path": full, "kind": "file", "bytes": meta.len() }),
            ));
        }
    }
    // Folders first, then files, each by name.
    entries.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    let truncated = entries.len() > MAX_ENTRIES;
    let entries: Vec<Value> = entries
        .into_iter()
        .take(MAX_ENTRIES)
        .map(|(_, _, value)| value)
        .collect();
    let parent = folder
        .parent()
        .map(|parent| parent.to_string_lossy().to_string());
    Ok(json!({
        "path": folder.to_string_lossy(),
        "parent": parent,
        "entries": entries,
        "truncated": truncated,
    }))
}

impl Host {
    /// `fs.list`: one folder of the workstation, read-only.
    pub(crate) fn fs_list(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let extensions: Vec<String> = params
            .get("extensions")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        list_folder(params.get("path").and_then(Value::as_str), &extensions)
    }

    /// `project.draft`: the wizard's answers checked and, when they all hold,
    /// written as the study's configuration file.
    pub(crate) fn project_draft(&self, actor: &Actor, params: &Value) -> Result<Value> {
        self.roles.check(&actor.sid, Capability::Run)?;
        let input = DraftInput::from_params(params);
        let target = installation_target(&self.config);
        let outcome = draft(&self.config, &self.data_root, &input, &target);
        let checks: Vec<Value> = outcome.checks.iter().map(Check::to_json).collect();
        let Some(config) = outcome.config else {
            return Ok(json!({ "ready": false, "checks": checks }));
        };
        let text = format!(
            "# Written by the new-study wizard of CRUCIBLE for {}.\n# project.create registers this file unchanged.\n\n{}",
            input.project_id,
            config.to_toml()?
        );
        let path = study_config_path(&self.data_root, &input.project_id);
        crucible_pipeline::atomic::write_atomic(&path, text.as_bytes())?;
        Ok(json!({
            "ready": true,
            "checks": checks,
            "config_path": path.to_string_lossy(),
            "config_text": text,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "crucible-study-draft-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    /// The generated test sets: `CRUCIBLE_TESTDATA` when set (a worktree
    /// holds only the committed part of `testdata`), else this checkout's.
    fn testdata() -> PathBuf {
        let root = std::env::var_os("CRUCIBLE_TESTDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("..")
                    .join("..")
                    .join("testdata")
            });
        // `project::read_config` resolves the paths it reads; compare against the same form.
        root.canonicalize().unwrap_or(root)
    }

    #[test]
    fn sizes_are_written_with_thousands_separators() {
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(1204224), "1,204,224");
    }

    #[test]
    fn a_folder_lists_folders_first_and_only_the_wanted_files() {
        let directory = scratch("list");
        std::fs::create_dir(directory.join("zeta")).unwrap();
        std::fs::write(directory.join("a.json"), b"{}").unwrap();
        std::fs::write(directory.join("b.txt"), b"x").unwrap();
        std::fs::write(directory.join(".hidden.json"), b"{}").unwrap();
        let listing = list_folder(directory.to_str(), &["json".to_string()]).unwrap();
        let names: Vec<&str> = listing["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["zeta", "a.json"]);
        assert_eq!(listing["entries"][1]["bytes"], json!(2));
        assert!(list_folder(Some("relative\\path"), &[]).is_err());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn every_wrong_answer_is_reported_and_nothing_is_built() {
        let data_root = scratch("wrong");
        let input = DraftInput {
            project_id: "XP".to_string(),
            source_profile: "sas".to_string(),
            timezone: "Mars/Olympus".to_string(),
            encoding: "utf-8".to_string(),
            ..Default::default()
        };
        let outcome = draft(
            &Config::default(),
            &data_root,
            &input,
            &TargetRuntime::default(),
        );
        assert!(outcome.config.is_none());
        let failed: Vec<&str> = outcome
            .checks
            .iter()
            .filter(|check| !check.ok)
            .map(|check| check.field.as_str())
            .collect();
        for field in [
            "project_id",
            "source_profile",
            "source_path",
            "timezone",
            "template",
            "design",
            "target_db",
            "target_python",
            "target_pythonpath",
        ] {
            assert!(failed.contains(&field), "{field} not reported: {failed:?}");
        }
        let _ = std::fs::remove_dir_all(&data_root);
    }

    #[test]
    fn the_answers_for_a_control_build_a_configuration_project_create_accepts() {
        let root = testdata();
        let set = root.join("A_control");
        let vault = root.join("V_vault");
        if !set.join("source").is_dir() || !vault.join("cde.json").is_file() {
            eprintln!("A_control or V_vault is not generated here; skipped");
            return;
        }
        let data_root = scratch("good");
        let target_db = data_root.join("vault.db");
        std::fs::write(&target_db, b"").unwrap();
        let python = std::env::current_exe().unwrap();
        let text = |path: PathBuf| path.to_string_lossy().to_string();
        let input = DraftInput {
            project_id: "prj_wizard-a".to_string(),
            source_profile: "generic_odm".to_string(),
            source_path: text(set.join("source")),
            encoding: "utf-8".to_string(),
            timezone: "Europe/London".to_string(),
            template: text(set.join("template").join("mapping_template.json")),
            bindings: Some(text(set.join("template").join("study_bindings.json"))),
            design: text(vault.join("cde.json")),
            target_db: text(target_db.clone()),
            target_python: Some(text(python)),
            target_pythonpath: Some(text(root.clone())),
            ..Default::default()
        };
        let base = Config::default();
        let outcome = draft(&base, &data_root, &input, &TargetRuntime::default());
        let failed: Vec<&Check> = outcome.checks.iter().filter(|check| !check.ok).collect();
        assert!(failed.is_empty(), "{failed:?}");
        let config = outcome.config.unwrap();
        assert_eq!(config.runtime.project, "prj_wizard-a");
        assert_eq!(config.semantics, base.semantics);
        let declared = config.project.as_ref().unwrap();
        assert_eq!(declared.source_profile, SourceProfile::GenericOdm);
        assert_eq!(
            declared.mapping_template,
            "generic_odm/cdiscpilot-control@2"
        );
        assert_eq!(declared.identity_prod.extra["cde_file"], input.design);
        let study = config.study.as_ref().unwrap();
        assert_eq!(study.target_kind, "simulated");
        assert_eq!(study.target_db.as_deref(), Some(input.target_db.as_str()));
        // `project.create` reads the file through `project::read_config`.
        let path = study_config_path(&data_root, "prj_wizard-a");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, config.to_toml().unwrap()).unwrap();
        let read = project::read_config(&path).unwrap();
        assert_eq!(read, config);
        let _ = std::fs::remove_dir_all(&data_root);
    }
}
