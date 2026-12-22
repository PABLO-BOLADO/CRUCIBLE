//! The driver of the gates of a run (docs/22 §8, docs/04 GATE 2 – GATE 5.5).
//!
//! The host methods call these functions; every one of them asks the run's
//! [`crate::machine::RunMachine`] first, writes what it produced under the run
//! directory and returns the artifacts the machine records. A gate reads the
//! **extract**, never A again (docs/04 §1.1).
//!
//! | Function | Gate | What it writes |
//! | --- | --- | --- |
//! | [`gate2`] | GATE 2 | `plan.json`, the diff against the template, the warnings |
//! | [`gate3`] | GATE 3 + 3.2 | B per pair, the event table, the coverage, the two auditors' reports |
//! | [`gate4`] | GATE 4 | the design checks, the report and the package of `identity_test` |
//! | [`gate45`] | GATE 4.5 | the rehearsal: load into the test target, extract, value-level readback |
//! | [`gate5`] | GATE 5 | the package of `identity_prod` and its load |
//! | [`gate55`] | GATE 5.5 | the readback against the prod target and the closure A→B→V |
//!
//! The destination of the test sets is the **double** `vaultsim`
//! (`target_kind = simulated`, docs/25 §2.9); a real Vault destination is
//! refused here, because nothing in this repository verifies the real API
//! (docs/15 §1, H-260).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crucible_core::close::{CloseAct, CloseRun, ExternalSignoff, RowOutcomes};
use crucible_core::config::{Config, StudyDecl};
use crucible_core::cutover::{
    CalendarCheck, ChecklistItem, CutoverFreezeRef, CutoverRecord, LoadWindow,
};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::extract::ExtractManifest;
use crucible_pipeline::gate2::build::{self, BuildRequest};
use crucible_pipeline::gate2::design_sink;
use crucible_pipeline::gate2::template;
use crucible_pipeline::gate3::{audit, coverage, events, transform};
use crucible_pipeline::gate4::{checks, lineage, package, readback};
use crucible_pipeline::plan::compile::{compile, Approvals, CompiledPlan};
use crucible_pipeline::plan::model::PlanInputs;
use crucible_pipeline::plan::view;
use crucible_pipeline::transform::ops::Tables;
use crucible_pipeline::transform::rulepack::Rulepack;
use serde_json::{json, Value};

use crate::auditor2;
use crate::final_status;
use crate::machine::{Artifacts, RunMachine, Stage};

/// Does a design change carry at least one addition the reviewer approved?
///
/// A change whose every addition is `SPONSOR_DECLINED` applies nothing; the
/// host records it and the run goes on (docs/04 §2.17.5).
fn carries_approved_addition(request: &serde_json::Value) -> bool {
    let approved = |entry: &serde_json::Value| {
        entry
            .get("review")
            .and_then(|review| review.get("decision"))
            .and_then(serde_json::Value::as_str)
            == Some("APPROVED")
    };
    for key in ["items", "codelist_extensions", "new_forms"] {
        if request
            .get(key)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|entries| entries.iter().any(approved))
        {
            return true;
        }
    }
    false
}

/// What a run's gates read, resolved from the project's configuration.
#[derive(Debug, Clone)]
pub struct Study {
    /// The configuration file.
    pub config_path: PathBuf,
    /// The `[study]` section.
    pub decl: StudyDecl,
    /// The whole parsed configuration: `[semantics]` enters the plan
    /// (`config_hash`, docs/14 §2) and `[project]` declares the identities
    /// and the API version each one pins (docs/05 §1.1, H-203).
    pub config: Config,
    /// The directory of the run.
    pub run_dir: PathBuf,
    /// The directory of the extract.
    pub extract_dir: PathBuf,
    /// The manifest of the extract.
    pub manifest: ExtractManifest,
}

/// Everything a gate needs that is not in the extract.
struct Loaded {
    design: crucible_core::contract::StudyDesign,
    rulepack: Rulepack,
    /// The directory the rulepack was loaded from: `rulepack_hash` is the
    /// hash of its files (docs/20 §2).
    rulepack_dir: PathBuf,
    template: template::MappingTemplate,
    tables: Tables,
    site_zones: BTreeMap<String, String>,
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(what)
}

fn io(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(what)
}

/// Resolves a path of the `[study]` section against the configuration file.
fn resolve(config_path: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        config_path
            .parent()
            .map(|parent| parent.join(path))
            .unwrap_or_else(|| path.to_path_buf())
    }
}

/// Writes a JSON artifact and returns its digest.
fn write_json(path: &Path, value: &serde_json::Value) -> Result<String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| io("gate: the artifact directory"))?;
    }
    let bytes =
        crucible_core::jcs::jcs(value).map_err(|_| invalid("gate: the artifact is not JCS"))?;
    write_durable(path, &bytes).map_err(|_| io("gate: the artifact cannot be written"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// Writes a file so that a crash leaves either the old content or the new one,
/// never half of it: a sibling file, flushed to the disk, then renamed over the
/// target (D4).
pub(crate) fn write_durable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut name = path
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push(".tmp");
    let staging = path.with_file_name(name);
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&staging)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&staging, path)?;
        if let Some(parent) = path.parent() {
            // The rename itself must reach the volume when the platform
            // allows flushing a directory handle.
            let _ = crate::platform::sync_directory(parent);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    result
}

/// Reads a file of the sealed B of a run: the `.age` form when present
/// (docs/14 §4.1, W6), transparently decrypted with the project data key.
pub(crate) fn read_b_file(b_dir: &Path, name: &str) -> Result<Vec<u8>> {
    let encrypted = b_dir.join(format!("{name}.age"));
    let plain = b_dir.join(name);
    let path = if encrypted.exists() { encrypted } else { plain };
    crucible_pipeline::atrest::read_plain(&path).map_err(|_| io("gate: B cannot be read"))
}

impl Study {
    /// The study of a run, from its configuration.
    pub fn open(config_path: &Path, run_dir: &Path, extract_dir: &Path) -> Result<Study> {
        let config = Config::from_toml(
            &std::fs::read_to_string(config_path)
                .map_err(|_| invalid("study: the configuration cannot be read"))?,
        )?;
        let decl = config
            .study
            .clone()
            .ok_or_else(|| invalid("study: the configuration has no [study] section"))?;
        let manifest: ExtractManifest = serde_json::from_str(
            &std::fs::read_to_string(extract_dir.join("manifest.json"))
                .map_err(|_| io("study: the extract manifest cannot be read"))?,
        )
        .map_err(|_| invalid("study: the extract manifest is not a manifest"))?;
        Ok(Study {
            config_path: config_path.to_path_buf(),
            decl,
            config,
            run_dir: run_dir.to_path_buf(),
            extract_dir: extract_dir.to_path_buf(),
            manifest,
        })
    }

    /// The API version an identity pins (docs/05 §1.1, H-203); the empty
    /// string when the project declares no identity, which is what the
    /// contract hash of such a run binds.
    fn api_version(&self, identity: &str) -> String {
        let project = self.config.project.as_ref();
        let declared = match identity {
            "test" => project.and_then(|project| project.identity_test.as_ref()),
            _ => project.map(|project| &project.identity_prod),
        };
        declared
            .and_then(|identity| identity.api_version.clone())
            .unwrap_or_default()
    }

    /// `config_hash`: the `[semantics]` section only (docs/14 §2, H-107).
    fn config_hash(&self) -> Result<String> {
        Ok(self
            .config
            .config_hash()
            .map_err(|error| error.with_address("gate2: config_hash"))?
            .to_b3())
    }

    /// The design of the target, with every approved design change applied.
    ///
    /// The base is the design the target currently holds (the file the last
    /// applied change wrote) and only the changes that are not in
    /// `design/applied.json` are applied on top, so a resident run chains its
    /// three migrations on one design (docs/22 §2.3, H-253).
    fn design(&self) -> Result<crucible_core::contract::StudyDesign> {
        let mut design = crucible_load::cde::read_cde_file(&self.current_design_path()?)?;
        let mut applied = self.applied_design_changes();
        for file in self.design_change_files()? {
            let request: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(&file)
                    .map_err(|_| io("study: a design change cannot be read"))?,
            )
            .map_err(|_| invalid("study: a design change is not JSON"))?;
            let change_id = request
                .get("change_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            if applied.contains(&change_id) {
                continue;
            }
            // A change whose additions the sponsor declined applies nothing:
            // it is recorded, never silently applied and never an error
            // (docs/04 §2.17.5; B_poor's DC-B_poor-04).
            if !carries_approved_addition(&request) {
                continue;
            }
            let summary =
                design_sink::apply_request(&mut design, &request, &applied).map_err(|refusal| {
                    CrucibleError::new(ErrorCode::PreconditionFailed)
                        .with_reason(ReasonCode::PreconditionFailed)
                        .with_address(format!(
                            "study: the design change {} is refused: {}",
                            file.display(),
                            refusal.detail
                        ))
                })?;
            applied.insert(summary.change_id.clone());
        }
        Ok(design)
    }

    /// The design changes that carry no approved addition: the sponsor
    /// declined them, so they apply nothing.
    pub fn declined_design_changes(&self) -> Vec<String> {
        let mut out = Vec::new();
        for file in self.design_change_files().unwrap_or_default() {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let Ok(request) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            if carries_approved_addition(&request) {
                continue;
            }
            out.push(
                request
                    .get("change_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            );
        }
        out
    }

    /// The rulepack, the template and the tables of the study.
    fn load(&self) -> Result<Loaded> {
        let design = self.design()?;
        let template_path = resolve(&self.config_path, &self.decl.template);
        let mut template = template::load(&template_path)?;
        let mut rulepack_dir = match &self.decl.rulepack {
            Some(directory) => resolve(&self.config_path, directory),
            None => {
                let seed = self
                    .decl
                    .rulepack_seed
                    .as_ref()
                    .map(|seed| resolve(&self.config_path, seed))
                    .unwrap_or_else(|| {
                        template_path
                            .parent()
                            .map(|parent| parent.join("rulepack_seed.json"))
                            .unwrap_or_default()
                    });
                let work = self.run_dir.join("rulepack-from-seed");
                crucible_pipeline::transform::seed::expand(&seed, &work)?;
                work
            }
        };
        let rulepack = Rulepack::load(&rulepack_dir)?;
        // The directory is hashed as it is read; a relative path would make
        // the digest depend on the working directory.
        if rulepack_dir.is_relative() {
            rulepack_dir = std::fs::canonicalize(&rulepack_dir).unwrap_or(rulepack_dir);
        }
        template.bind(&rulepack);
        let mut tables = Tables {
            enums: template.enums_with(&rulepack.enums),
            parents_in_b: BTreeMap::new(),
            v_lookup: BTreeMap::new(),
        };
        let mut site_zones = BTreeMap::new();
        if let Some(bindings) = &self.decl.bindings {
            let path = resolve(&self.config_path, bindings);
            for (name, table) in template::study_binding_tables(&path)? {
                tables.enums.insert(name, table);
            }
            site_zones = template::site_zones_of(&path)?;
        }
        if let Some(sites) = &self.decl.sites {
            let path = resolve(&self.config_path, sites);
            for (site, zone) in crucible_core::sites::read_site_table(&path)?.zones() {
                site_zones.entry(site).or_insert(zone);
            }
        }
        Ok(Loaded {
            design,
            rulepack,
            rulepack_dir,
            template,
            tables,
            site_zones,
        })
    }

    /// The sink must be the double: nothing here verifies the real Vault API.
    fn double(&self) -> Result<(String, String, Option<String>)> {
        if self.decl.target_kind != "simulated" {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(
                    "study: target_kind is not simulated; the real Vault API is not verified by this build",
                ));
        }
        let python = self
            .decl
            .target_python
            .clone()
            .ok_or_else(|| invalid("study: [study].target_python is not declared"))?;
        // A relative path that names a file is resolved against the directory of
        // the configuration file, as `target_pythonpath` is, so that an installed
        // bundle can name `..\runtime\python\python.exe`; a bare command name is
        // left for the launcher to find on PATH.
        let python = {
            let path = Path::new(&python);
            let named = path
                .parent()
                .is_some_and(|parent| !parent.as_os_str().is_empty());
            if path.is_absolute() || !named {
                python
            } else {
                resolve(&self.config_path, &python)
                    .to_string_lossy()
                    .to_string()
            }
        };
        let module = self
            .decl
            .target_module
            .clone()
            .unwrap_or_else(|| "vaultsim".to_string());
        let pythonpath = self.decl.target_pythonpath.as_ref().map(|path| {
            resolve(&self.config_path, path)
                .to_string_lossy()
                .to_string()
        });
        Ok((python, module, pythonpath))
    }

    /// The directory of the project the run belongs to.
    pub fn project_dir(&self) -> PathBuf {
        self.run_dir
            .parent()
            .and_then(|runs| runs.parent())
            .map(|project| project.to_path_buf())
            .unwrap_or_else(|| self.run_dir.clone())
    }

    /// The design the target currently holds: the file this project's last
    /// applied design change wrote, else the design the **destination** holds,
    /// else the one the configuration declares.
    ///
    /// The destination is the record of the design version (docs/22 §2.3,
    /// H-253): a resident run migrates several studies into one vault, and each
    /// migration must map against the version the previous one left there. A
    /// project that applied no change of its own therefore reads the design out
    /// of the target, not out of its configuration.
    pub fn current_design_path(&self) -> Result<PathBuf> {
        let current = self.project_dir().join("design").join("current.json");
        if current.exists() {
            return Ok(current);
        }
        if let Some(target) = self.target_design_path()? {
            return Ok(target);
        }
        Ok(resolve(&self.config_path, &self.decl.design))
    }

    /// The design the destination holds, written into the project when it is
    /// **not** the one the configuration declares; `None` when the target is
    /// not a file-backed vault or it holds the configured design.
    ///
    /// A study migrated into a vault another study already advanced is mapped
    /// against that version, and a standalone run — whose vault copy is at the
    /// configured design — keeps reading the configured file byte for byte.
    fn target_design_path(&self) -> Result<Option<PathBuf>> {
        let db = self.target_db()?;
        if !db.exists() {
            return Ok(None);
        }
        let connection =
            rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|_| io("study: the destination design database cannot be opened"))?;
        let text: String = connection
            .query_row("SELECT value FROM meta WHERE key = 'cde_json'", [], |row| {
                row.get(0)
            })
            .map_err(|_| {
                CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_address("study: the destination declares no design (meta.cde_json)")
            })?;
        let configured = std::fs::read_to_string(resolve(&self.config_path, &self.decl.design))
            .map_err(|_| io("study: the configured target design cannot be read"))?;
        if text == configured {
            return Ok(None);
        }
        let path = self.project_dir().join("design").join("from-target.json");
        let same = match std::fs::read_to_string(&path) {
            Ok(existing) => existing == text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => {
                return Err(io(
                    "study: the design copied from the destination cannot be read",
                ))
            }
        };
        if !same {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|_| {
                    io("study: the design directory of the project cannot be created")
                })?;
            }
            write_durable(&path, text.as_bytes()).map_err(|_| {
                io("study: the design copied from the destination cannot be written")
            })?;
        }
        Ok(Some(path))
    }

    /// The design change files of the study, in name order.
    pub fn design_change_files(&self) -> Result<Vec<PathBuf>> {
        let Some(directory) = &self.decl.design_changes else {
            return Ok(Vec::new());
        };
        let directory = resolve(&self.config_path, directory);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&directory)
            .map_err(|_| io("study: the design changes cannot be listed"))?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        Ok(files)
    }

    /// The identifiers of the design changes already applied to the target.
    pub fn applied_design_changes(&self) -> BTreeSet<String> {
        let path = self.project_dir().join("design").join("applied.json");
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .map(|list| list.into_iter().collect())
            .unwrap_or_default()
    }

    /// The changes with an approved addition that the destination does not hold.
    pub fn unapplied_design_changes(&self) -> Result<Vec<String>> {
        let applied = self.applied_design_changes();
        let mut out = Vec::new();
        for file in self.design_change_files()? {
            let request: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(&file)
                    .map_err(|_| io("study: a design change cannot be read"))?,
            )
            .map_err(|_| invalid("study: a design change is not JSON"))?;
            let change_id = request
                .get("change_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            if carries_approved_addition(&request) && !applied.contains(change_id) {
                out.push(change_id.to_string());
            }
        }
        Ok(out)
    }

    /// The database of the destination.
    fn target_db(&self) -> Result<PathBuf> {
        self.decl
            .target_db
            .as_ref()
            .map(|path| resolve(&self.config_path, path))
            .ok_or_else(|| invalid("study: [study].target_db is not declared"))
    }
}

/// What GATE 3 keeps between the gates: the compiled plan, the outcomes and
/// the events. They are rebuilt from the run directory on every call.
struct Gate3State {
    design: crucible_core::contract::StudyDesign,
    #[allow(dead_code)]
    rulepack: Rulepack,
    #[allow(dead_code)]
    tables: Tables,
    #[allow(dead_code)]
    site_zones: BTreeMap<String, String>,
    compiled: CompiledPlan,
    outcomes: Vec<transform::PairOutcome>,
    events: events::EventTable,
}

/// The event table in a form `serde_json` can write: two of its indexes are
/// keyed by tuples, which a JSON object cannot hold.
#[derive(serde::Serialize, serde::Deserialize)]
struct SealedEvents {
    by_subject: Vec<((String, String), Vec<events::EventInstance>)>,
    fed_groups: BTreeSet<String>,
    #[serde(default)]
    fed_by_source: BTreeSet<String>,
    defects: Vec<events::EventDefect>,
    highest: Vec<((String, String, String), u32)>,
    /// The legacy record id of each row an instance was built from (docs/23
    /// §6.4): a run that reuses B writes the provenance of its events from it.
    #[serde(default)]
    records: Vec<((String, u64), String)>,
}

/// A writer that feeds every byte to a BLAKE3 hasher as it passes through
/// (`PlainHasher` | `Hash::of`): the digest of a file written as a stream is
/// the digest of its plaintext, taken while it is written (W0).
struct HashingWriter<'a, W: std::io::Write + ?Sized> {
    inner: &'a mut W,
    hasher: &'a mut crucible_core::hash::PlainHasher,
}

impl<W: std::io::Write + ?Sized> std::io::Write for HashingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // The bytes are written whole before they count: a short write must
        // not hash a byte that never reached the file.
        self.inner.write_all(buf)?;
        self.hasher.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn seal_events(table: &events::EventTable) -> Result<Vec<u8>> {
    let sealed = SealedEvents {
        by_subject: table
            .by_subject
            .iter()
            .map(|(key, instances)| (key.clone(), instances.clone()))
            .collect(),
        fed_groups: table.fed_groups.clone(),
        fed_by_source: table.fed_by_source.clone(),
        defects: table.defects.clone(),
        highest: table
            .highest
            .iter()
            .map(|(key, value)| (key.clone(), *value))
            .collect(),
        records: table
            .records
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    };
    serde_json::to_vec(&sealed).map_err(|_| invalid("gate3: the event table does not serialise"))
}

fn unseal_events(bytes: &[u8]) -> Result<events::EventTable> {
    let sealed: SealedEvents = serde_json::from_slice(bytes)
        .map_err(|_| invalid("gate: the event table is not readable"))?;
    Ok(events::EventTable {
        by_subject: sealed.by_subject.into_iter().collect(),
        fed_groups: sealed.fed_groups,
        fed_by_source: sealed.fed_by_source,
        defects: sealed.defects,
        highest: sealed.highest.into_iter().collect(),
        records: sealed.records.into_iter().collect(),
    })
}

/// The provenance of the records of a run (docs/23 §6.4, H-263): the five
/// migration fields are a function of the source package alone, so the engine
/// reads `package.json` and the audit trail of `odm.xml` and nothing else.
fn provenance_of(study: &Study) -> Result<crucible_pipeline::gate4::provenance::Provenance> {
    let source_type = study
        .config
        .study
        .as_ref()
        .map(|study| study.source_type.clone())
        .unwrap_or_else(|| "migration".to_string());
    if source_type.is_empty() {
        return Err(invalid("gate: the declared source_type is empty"));
    }
    let fallback = study
        .config
        .study
        .as_ref()
        .map(|study| study.source_system.clone())
        .unwrap_or_else(|| "CRUCIBLE".to_string());
    match study.config.source.path.as_deref() {
        Some(source) if std::path::Path::new(source).join("package.json").exists() => {
            Ok(crucible_pipeline::gate4::provenance::of_source_package(
                std::path::Path::new(source),
                &source_type,
                &fallback,
            )?)
        }
        _ => Ok(crucible_pipeline::gate4::provenance::Provenance::new(
            fallback,
            source_type,
            Default::default(),
        )),
    }
}

/// One load of a run's load plan, resolved (docs/10 §0.3.5, docs/23 §2.3).
struct ExecLoad {
    name: String,
    forms: Option<BTreeSet<String>>,
    events: bool,
    queries: bool,
    attributes: bool,
    inject: Option<PathBuf>,
    corrective: bool,
}

/// The loads of a run when it declares a load plan; `None` for the single
/// load of the whole package (A_control, B_poor).
///
/// The plan drives three things the single load does not: the **form set** and
/// the **side streams** each package carries, the destination **inject** of a
/// load, and the rows a load dependency **holds** with `PARENT_NOT_LOADED`
/// because the parent form its subject depends on will be rejected.
struct LoadExecution {
    loads: Vec<ExecLoad>,
    /// Rows of B whose form key the destination's inject rejects
    /// (`DEST_REJECTED`).
    rejected: BTreeSet<String>,
    /// Rows of B a load dependency holds (`HELD`, `PARENT_NOT_LOADED`).
    held: BTreeSet<String>,
}

impl LoadExecution {
    /// `true` when one load is the corrective load of a child run.
    fn corrective(&self) -> bool {
        self.loads.iter().any(|load| load.corrective)
    }

    /// `true` when **every** load is corrective: the child run whose whole
    /// purpose is to send what its parent could not load (docs/22 §6.2, H-250).
    ///
    /// A run may also carry a corrective load beside production ones (B_poor's
    /// third load, docs/25 §4.4): those loads still hold the casebooks the
    /// destination already has, so the two conditions are not the same.
    fn only_corrective(&self) -> bool {
        !self.loads.is_empty() && self.loads.iter().all(|load| load.corrective)
    }

    /// The rows of B that are not yet in the destination and must not be
    /// compared: the rejected forms and the held groups of a run that does not
    /// send them itself (a corrective run compares every row).
    fn pending(&self) -> BTreeSet<String> {
        if self.corrective() {
            BTreeSet::new()
        } else {
            self.rejected.union(&self.held).cloned().collect()
        }
    }
}

/// The form key of a row of B, as the destination names it in a load
/// (`site|subject|event_group|event_group_seq|event|form|form_seq`).
fn form_key_of(key: &transform::StructuralKey) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        key.site,
        key.subject,
        key.event_group,
        key.event_group_seq,
        key.event,
        key.form,
        key.form_seq
    )
}

/// Reads the `reject` list of a destination inject file.
fn inject_rejects(path: &Path) -> Result<BTreeSet<String>> {
    let text =
        std::fs::read_to_string(path).map_err(|_| io("gate: the inject file cannot be read"))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|_| invalid("gate: the inject is not JSON"))?;
    Ok(value
        .get("reject")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default())
}

/// Resolves the load plan of a run and the rows it holds (docs/10 §0.3.5).
fn load_execution(study: &Study, state: &Gate3State) -> Result<Option<LoadExecution>> {
    let decisions = crate::decisions::load(&study.run_dir)?;
    let Some(plan) = decisions.load_plan.clone() else {
        return Ok(None);
    };
    let mut loads = Vec::new();
    let mut reject_keys: BTreeSet<String> = BTreeSet::new();
    for spec in &plan.loads {
        let inject = match &spec.inject {
            Some(value) => {
                let path = Path::new(value);
                let path = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    study
                        .config_path
                        .parent()
                        .map(|dir| dir.join(path))
                        .unwrap_or_else(|| path.to_path_buf())
                };
                reject_keys.extend(inject_rejects(&path)?);
                Some(path)
            }
            None => None,
        };
        loads.push(ExecLoad {
            name: spec.name.clone(),
            forms: spec
                .forms
                .as_ref()
                .map(|forms| forms.iter().cloned().collect()),
            events: spec.events,
            queries: spec.queries,
            attributes: spec.attributes,
            inject,
            corrective: spec.corrective,
        });
    }
    // The rows the destination's inject rejects: the form key of the row is
    // one the inject names.
    let mut rejected: BTreeSet<String> = BTreeSet::new();
    if !reject_keys.is_empty() {
        for outcome in &state.outcomes {
            for row in &outcome.rows {
                if reject_keys.contains(&form_key_of(&row.key)) {
                    rejected.insert(row.b_id.clone());
                }
            }
        }
    }
    // The rows a load dependency holds: of a rejected subject, of the
    // dependency's form, with the declared item/value, and not the baseline
    // event group (its parent event already exists). A corrective run computes
    // the same sets from the inject it carries (it sends them, and does not
    // pass the inject to the destination).
    let mut held: BTreeSet<String> = BTreeSet::new();
    if !rejected.is_empty() {
        let rejected_subjects: BTreeSet<(String, String)> = state
            .outcomes
            .iter()
            .flat_map(|outcome| outcome.rows.iter())
            .filter(|row| rejected.contains(&row.b_id))
            .map(|row| (row.key.site.clone(), row.key.subject.clone()))
            .collect();
        for dependency in &decisions.load_dependencies {
            let dependent = &dependency.dependent;
            // The events the rejected rows of the **parent form** belong to: a
            // dependency that names the same event (`same_event`) holds only
            // the rows of that event, not every row of the subject (B_poor's
            // `DEP-LB-VS`: the LB item groups of the rejected VS form's own
            // event, docs/25 §4.4, H-253).
            let parent_events: BTreeSet<(String, String, String, u32, String)> = state
                .outcomes
                .iter()
                .flat_map(|outcome| outcome.rows.iter())
                .filter(|row| {
                    rejected.contains(&row.b_id)
                        && (dependency.depends_on.form.is_empty()
                            || row.key.form == dependency.depends_on.form)
                })
                .map(|row| {
                    (
                        row.key.site.clone(),
                        row.key.subject.clone(),
                        row.key.event_group.clone(),
                        row.key.event_group_seq,
                        row.key.event.clone(),
                    )
                })
                .collect();
            for outcome in &state.outcomes {
                for row in &outcome.rows {
                    if row.key.form != dependent.form {
                        continue;
                    }
                    if let Some(group) = &dependent.item_group {
                        if &row.key.item_group != group {
                            continue;
                        }
                    }
                    if dependency.depends_on.same_event {
                        let event = (
                            row.key.site.clone(),
                            row.key.subject.clone(),
                            row.key.event_group.clone(),
                            row.key.event_group_seq,
                            row.key.event.clone(),
                        );
                        if !parent_events.contains(&event) {
                            continue;
                        }
                    } else if !rejected_subjects
                        .contains(&(row.key.site.clone(), row.key.subject.clone()))
                    {
                        continue;
                    }
                    if let Some(excluded) = &dependent.exclude_event_group {
                        // "Post-baseline": the baseline group itself and every
                        // group the design orders before it are not held — a
                        // screening creatinine is collected before the baseline
                        // visit the dependency names, so it cannot depend on the
                        // baseline weight (docs/23 §2.3).
                        let order_of = |name: &str| {
                            state
                                .design
                                .event_groups
                                .iter()
                                .position(|group| group.name == name)
                        };
                        if let (Some(base), Some(row_group)) =
                            (order_of(excluded), order_of(&row.key.event_group))
                        {
                            if row_group <= base {
                                continue;
                            }
                        } else if &row.key.event_group == excluded {
                            continue;
                        }
                    }
                    if let Some(item) = &dependent.item {
                        let want = dependent.value.clone().unwrap_or_default();
                        if row.items.get(item) != Some(&want) {
                            continue;
                        }
                    }
                    held.insert(row.b_id.clone());
                }
            }
        }
    }
    Ok(Some(LoadExecution {
        loads,
        rejected,
        held,
    }))
}

/// Writes the package (or the packages of a load plan) of one identity.
/// Returns `(name, outcome)`; a single load is named `single`.
#[allow(clippy::too_many_arguments)]
fn write_packages(
    study: &Study,
    state: &Gate3State,
    machine: &RunMachine,
    side: &crate::sidestreams::Carried,
    identity: &str,
    base: &Path,
    existing: &BTreeSet<String>,
    exec: &Option<LoadExecution>,
) -> Result<Vec<(String, package::PackageOutcome)>> {
    let _ = std::fs::remove_dir_all(base);
    let provenance = provenance_of(study)?;
    let plan_hash = state.compiled.plan_hash.to_b3();
    // The contract of **this** identity (docs/23 §3.1): the canonical CDE, the
    // SDS hash and the API version the identity pins.
    let api_version = study.api_version(identity);
    let contract_hash = state
        .design
        .contract_hash(&api_version)
        .map_err(|error| error.with_address("gate: the contract hash of the package"))?
        .to_b3();
    // The root of the pairs' policy hashes, in pair byte order (docs/20 §11.4).
    let pair_policies: Vec<(&str, &Hash)> = state
        .compiled
        .order
        .iter()
        .filter_map(|name| {
            state
                .compiled
                .pair(name)
                .map(|pair| (name.as_str(), &pair.policy_hash))
        })
        .collect();
    let policy_hash = policy_root(&pair_policies)?;
    // The root of the exec hashes of the tranches the package includes, in
    // tranche-id byte order (docs/20 §11.4): the set GATE 3 sealed.
    let tranches = sealed_tranches(study)?;
    // Before sign-off 2 there is no approved tranche set: the package of the
    // rehearsal declares the root absent, never a placeholder (D-228).
    let signoff2_root = signoff2_root_of(study);
    let mut out = Vec::new();
    match exec {
        None => {
            let exec_hash = exec_root(&tranches)?;
            let request = package::PackageRequest {
                directory: base.to_path_buf(),
                project_id: machine.project_id.clone(),
                run_id: machine.run_id.clone(),
                identity: identity.to_string(),
                package: 1,
                load_number: 1,
                cumulative_bytes: 0,
                contract_hash: contract_hash.clone(),
                plan_hash: plan_hash.clone(),
                policy_hash: policy_hash.clone(),
                exec_hash: exec_hash.clone(),
                signoff2_root: signoff2_root.clone(),
                provenance: provenance.clone(),
                existing_casebooks: existing.clone(),
            };
            let written = package::write_package_with_side(
                &request,
                &state.design,
                &state.outcomes,
                Some(&state.events),
                Some(&side.rows),
            )?;
            verify_manifest_against_signed(
                &base.join("crucible_manifest.json"),
                &Signed {
                    contract_hash,
                    plan_hash,
                    policy_hash,
                    exec_hash,
                    signoff2_root,
                },
            )?;
            out.push(("single".to_string(), written));
        }
        Some(exec) => {
            for (index, load) in exec.loads.iter().enumerate() {
                let (only_rows, exclude_rows, casebooks) = if load.corrective {
                    // The corrective load sends exactly the rows the parent
                    // could not load, into casebooks the migration already
                    // wrote: they are never a destination collision.
                    (
                        Some(exec.rejected.union(&exec.held).cloned().collect()),
                        BTreeSet::new(),
                        BTreeSet::new(),
                    )
                } else {
                    (None, exec.held.clone(), existing.clone())
                };
                // The forms a load carries. A load that names its forms, or
                // that carries a side stream, carries only those: a load of
                // queries and attributes carries **no** form data, so the
                // forms its siblings already loaded are not sent again (a
                // second send of a rejected form would defeat the inject,
                // docs/10 §0.3.5). Only a load that declares nothing at all
                // carries everything.
                let forms = match &load.forms {
                    Some(forms) => Some(forms.iter().cloned().collect()),
                    None if load.events || load.queries || load.attributes => Some(BTreeSet::new()),
                    None => None,
                };
                // The tranches this load includes: those of the pairs whose
                // target form it carries. A load that declares nothing carries
                // every tranche; one that carries no form carries none.
                let included: Vec<crucible_pipeline::gate3::tranche::TrancheManifest> = tranches
                    .iter()
                    .filter(|tranche| match &forms {
                        None => true,
                        Some(forms) => {
                            let target = tranche.pair.split('\u{2192}').nth(1).unwrap_or_default();
                            forms.contains(target)
                        }
                    })
                    .cloned()
                    .collect();
                let exec_hash = exec_root(&included)?;
                let request = package::PackageRequest {
                    directory: base.join(&load.name),
                    project_id: machine.project_id.clone(),
                    run_id: machine.run_id.clone(),
                    identity: identity.to_string(),
                    package: 1,
                    load_number: (index + 1) as u32,
                    cumulative_bytes: 0,
                    contract_hash: contract_hash.clone(),
                    plan_hash: plan_hash.clone(),
                    policy_hash: policy_hash.clone(),
                    exec_hash: exec_hash.clone(),
                    signoff2_root: signoff2_root.clone(),
                    provenance: provenance.clone(),
                    existing_casebooks: casebooks,
                };
                let filter = package::PackageFilter {
                    forms,
                    include_events: load.events,
                    include_queries: load.queries,
                    include_attributes: load.attributes,
                    only_rows,
                    exclude_rows,
                };
                let written = package::write_package_with_filter(
                    &request,
                    &state.design,
                    &state.outcomes,
                    Some(&state.events),
                    Some(&side.rows),
                    &filter,
                )?;
                verify_manifest_against_signed(
                    &base.join(&load.name).join("crucible_manifest.json"),
                    &Signed {
                        contract_hash: contract_hash.clone(),
                        plan_hash: plan_hash.clone(),
                        policy_hash: policy_hash.clone(),
                        exec_hash,
                        signoff2_root: signoff2_root.clone(),
                    },
                )?;
                out.push((load.name.clone(), written));
            }
        }
    }
    // The data files of the package are encrypted at rest as soon as they are
    // written; only the manifests, which hold names, digests and counts, stay
    // readable (docs/14 §4.1). The load reads a plaintext copy staged under
    // `tmp\` for as long as the target double runs (`stage_package`).
    seal_package(base)?;
    Ok(out)
}

/// The files of a package that stay in clear: the manifests.
fn package_file_kept(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some("crucible_manifest.json")
}

/// Encrypts in place every data file of a package with the project data key.
fn seal_package(directory: &Path) -> Result<u64> {
    crucible_pipeline::atrest::seal_tree(directory, &package_file_kept)
}

/// The `tmp\` directory of the data root of a run.
fn data_tmp(study: &Study) -> PathBuf {
    study
        .run_dir
        .ancestors()
        .find(|path| path.file_name().and_then(|name| name.to_str()) == Some("projects"))
        .and_then(Path::parent)
        .map(|root| root.join("tmp"))
        .unwrap_or_else(|| study.run_dir.join("tmp"))
}

/// A plaintext copy of an encrypted package for the target double, removed
/// when the returned guard is dropped (docs/14 §4.2).
fn stage_package(study: &Study, directory: &Path) -> Result<crucible_pipeline::atrest::Staged> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let target = data_tmp(study).join(format!(
        "package-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    crucible_pipeline::atrest::stage_tree(directory, &target)
        .map_err(|error| error.with_address("gate: the package cannot be staged for the load"))
}

/// The `<dataset>.<column>` sources a run drops as `NO_INFORMATION`: the signed
/// column decisions of the run and the template's `INTENTIONAL_DROP` exclusions
/// (IMPLEMENTATION_NOTES.md D-209). B_poor's exclusions are all
/// `NO_TARGET_ITEM`, so the set is empty for every set but C_massive, whose
/// `DM.AGE` is an `INTENTIONAL_DROP` set by rule R01 in the target.
fn dropped_sources_of(study: &Study) -> Result<BTreeSet<String>> {
    // The template's `INTENTIONAL_DROP` exclusions are the stable, plan-time
    // statement (C_massive's `DM.AGE`). The run's column decisions are recorded
    // at different moments relative to GATE 2, so they are **not** used here:
    // the view must be the same at GATE 2 and at GATE 5.5.
    let loaded = study.load()?;
    let mut dropped: BTreeSet<String> = BTreeSet::new();
    for exclusion in &loaded.template.not_mapped {
        if exclusion.reason_code == ReasonCode::IntentionalDrop {
            dropped.insert(format!("{}.{}", exclusion.dataset, exclusion.column));
        }
    }
    Ok(dropped)
}

/// The contract view of the design, with the items whose source column is
/// dropped marked derived (D-209).
fn contract_view(
    study: &Study,
    design: &crucible_core::contract::StudyDesign,
) -> Result<crucible_pipeline::plan::contract::ContractView> {
    Ok(view::view_with_dropped(design, &dropped_sources_of(study)?))
}

/// The policies in force per source dataset, in the order they were decided
/// (docs/20 §3.1, H-102): the pair's `policy_hash` covers its ordered list.
///
/// The run's `policy.decide` and `amendment.apply` decisions are the overrides
/// in force; a decision that names no dataset is in force for no pair.
fn policies_of(study: &Study) -> Result<BTreeMap<String, Vec<String>>> {
    let decisions = crate::decisions::load(&study.run_dir)?;
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for policy in &decisions.policies {
        if let Some(dataset) = policy
            .scope
            .as_ref()
            .and_then(|scope| scope.dataset.clone())
        {
            out.entry(dataset).or_default().push(policy.id.clone());
        }
    }
    for amendment in &decisions.amendments {
        if let Some(dataset) = amendment
            .scope
            .as_ref()
            .and_then(|scope| scope.dataset.clone())
        {
            out.entry(dataset).or_default().push(amendment.id.clone());
        }
    }
    Ok(out)
}

/// `exec_hash` of the tranches of a pair (docs/20 §3.1):
/// `BLAKE3(JCS({"interventions": [hash of each intervention of the tranche, in
/// byte order], "parents": digest of the dispositions of the parent rows this
/// tranche references}))`.
///
/// The interventions of a tranche are the row decisions the transformation of
/// its pair reads (docs/11 §3.1: a `CORRECT` is an intervention on a row of B),
/// each hashed over its canonical form. The parents are the rows of B the pair
/// references through `resolve_ref`, as `parents_in_b` holds them; a pair that
/// references none has the root of an empty list (docs/20 §1.2.1).
fn tranche_exec_hash(
    study: &Study,
    state: &Gate3State,
    pair: &crucible_pipeline::plan::compile::CompiledPair,
) -> Result<String> {
    let decisions = crate::decisions::load(&study.run_dir)?;
    let mut interventions: Vec<String> = Vec::new();
    for decision in decisions.row_decisions.iter().filter(|decision| {
        decision.dataset == pair.table
            && decision
                .form
                .as_ref()
                .is_none_or(|form| *form == pair.target)
    }) {
        let value = crucible_core::jcs::to_value(decision)
            .map_err(|_| invalid("gate: a row decision does not serialise"))?;
        let bytes = crucible_core::jcs::jcs(&value)
            .map_err(|_| invalid("gate: a row decision is not JCS"))?;
        interventions.push(Hash::of(&bytes).to_b3());
    }
    interventions.sort_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
    // The parents the pair's mappings reference, as the dispositions of their
    // keys in B: `resolve_ref` names the object, `parents_in_b` holds the
    // comparison forms of the keys that exist.
    let mut parent_objects: BTreeSet<&str> = BTreeSet::new();
    for column in &pair.columns {
        for op in &column.ops {
            if let crucible_pipeline::transform::ops::Op::ResolveRef { parent_object, .. } = op {
                parent_objects.insert(parent_object.as_str());
            }
        }
    }
    let mut parents: Vec<Hash> = Vec::new();
    for object in parent_objects {
        if let Some(keys) = state.tables.parents_in_b.get(object) {
            for key in keys {
                parents.push(Hash::of(key.as_bytes()));
            }
        }
    }
    parents.sort();
    let value = json!({
        "interventions": interventions,
        "parents": lineage::merkle_root(&parents).to_b3(),
    });
    let bytes =
        crucible_core::jcs::jcs(&value).map_err(|_| invalid("gate: the exec hash is not JCS"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// The sealed tranche manifests of the run, in tranche-id byte order
/// (docs/20 §1.2.1, docs/04 §3.6). GATE 3.2 has sealed every tranche: both
/// auditors agreed on the transformation of its pair.
fn tranche_manifests(
    study: &Study,
    state: &Gate3State,
) -> Result<Vec<crucible_pipeline::gate3::tranche::TrancheManifest>> {
    // The block of a tranche is `row_ordinal / rows_per_block`, and the rows
    // per block is fixed in the extract (docs/04 §1.1).
    let rows_per_block = study.manifest.rows_per_block;
    let mut out = Vec::new();
    for (index, pair_name) in state.compiled.order.iter().enumerate() {
        let pair = state
            .compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate: a pair of the plan is not compiled"))?;
        let outcome = state
            .outcomes
            .get(index)
            .ok_or_else(|| invalid("gate: an outcome of the plan is missing"))?;
        let exec_hash = tranche_exec_hash(study, state, pair)?;
        let source_columns = study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .map_or(0, |object| object.columns.len() as u64);
        out.extend(crucible_pipeline::gate3::tranche::tranches_of(
            outcome,
            rows_per_block,
            &state.compiled.plan_hash.to_b3(),
            &pair.policy_hash.to_b3(),
            &exec_hash,
            source_columns,
        ));
    }
    out.sort_by(|left, right| left.tranche_id.as_bytes().cmp(right.tranche_id.as_bytes()));
    Ok(out)
}

/// `policy_hash` of a package: the Merkle root of the pairs' `policy_hash`
/// values, in pair byte order (docs/20 §11.4, §1.2.1).
fn policy_root(pairs: &[(&str, &Hash)]) -> Result<String> {
    let mut ordered: Vec<(&str, &Hash)> = pairs.to_vec();
    ordered.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    let leaves: Vec<Hash> = ordered.into_iter().map(|(_, hash)| *hash).collect();
    Ok(lineage::merkle_root(&leaves).to_b3())
}

/// `exec_hash` of a package: the Merkle root of the `exec_hash` of the tranches
/// it includes, in tranche-id byte order (docs/20 §11.4, §1.2.1).
fn exec_root(tranches: &[crucible_pipeline::gate3::tranche::TrancheManifest]) -> Result<String> {
    let leaves: Vec<Hash> = tranches
        .iter()
        .map(|tranche| {
            Hash::from_b3(&tranche.exec_hash)
                .map_err(|_| invalid("gate: the exec hash of a tranche is not a digest"))
        })
        .collect::<Result<Vec<Hash>>>()?;
    Ok(lineage::merkle_root(&leaves).to_b3())
}

/// The root of the tranche set sign-off 2 approved, when the run has signed
/// off 2 (docs/20 §11.4, §3.5). Before sign-off 2 there is none: the package of
/// the rehearsal declares it absent, never a placeholder.
fn signoff2_root_of(study: &Study) -> Option<String> {
    let text = std::fs::read_to_string(study.run_dir.join("signoff2.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value
        .get("tranche_set_root")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The tranche set GATE 3 sealed, read back from `b/tranches.json`: the
/// manifests in tranche-id byte order and the root over their hashes. A package
/// names the tranches of **this** set, never a recomputed one.
fn sealed_tranches(
    study: &Study,
) -> Result<Vec<crucible_pipeline::gate3::tranche::TrancheManifest>> {
    let text = std::fs::read_to_string(study.run_dir.join("b").join("tranches.json"))
        .map_err(|_| io("gate: the sealed tranche set cannot be read"))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| invalid("gate: the sealed tranche set is not JSON"))?;
    let entries = value
        .get("tranches")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("gate: the sealed tranche set has no tranches"))?;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let manifest: crucible_pipeline::gate3::tranche::TrancheManifest =
            serde_json::from_value(entry.clone())
                .map_err(|_| invalid("gate: a sealed tranche manifest is not readable"))?;
        out.push(manifest);
    }
    Ok(out)
}

/// The signed values a package manifest must carry (docs/20 §11.4).
struct Signed {
    contract_hash: String,
    plan_hash: String,
    policy_hash: String,
    exec_hash: String,
    signoff2_root: Option<String>,
}

/// Reads the manifest a package wrote and checks it against the signed
/// artifacts: the plan of sign-off 1, the tranche set of sign-off 2 and the
/// contract of the identity. A manifest that names another plan, another
/// policy set or another sign-off is refused.
fn verify_manifest_against_signed(manifest_path: &Path, signed: &Signed) -> Result<()> {
    let text = std::fs::read_to_string(manifest_path)
        .map_err(|_| io("gate: the manifest of the package cannot be read"))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| invalid("gate: the manifest of the package is not JSON"))?;
    let field = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_string);
    let expected = [
        ("contract_hash", Some(signed.contract_hash.clone())),
        ("plan_hash", Some(signed.plan_hash.clone())),
        ("policy_hash", Some(signed.policy_hash.clone())),
        ("exec_hash", Some(signed.exec_hash.clone())),
        ("signoff2_root", signed.signoff2_root.clone()),
    ];
    for (name, want) in expected {
        let got = field(name);
        if got != want {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate: the manifest of the package declares {name} = {:?} and the signed \
                     artifact says {:?}",
                    got.unwrap_or_else(|| "absent".to_string()),
                    want.unwrap_or_else(|| "absent".to_string())
                )));
        }
    }
    Ok(())
}

/// The side streams of the run, carried onto B (docs/23 §6.2–§6.3).
fn side_of(study: &Study, state: &Gate3State) -> Result<crate::sidestreams::Carried> {
    let streams = crate::sidestreams::read(&study.extract_dir)?;
    // The forms of the design the run is mapped against: a thread that names a
    // form the design does not have travels at event level (D-227).
    let forms: BTreeSet<String> = state
        .design
        .forms
        .iter()
        .map(|form| form.name.clone())
        .collect();
    Ok(crate::sidestreams::carry(
        &streams,
        &state.outcomes,
        &state.events,
        &state.compiled,
        &state.tables,
        &forms,
    ))
}

/// The plan file of the run.
fn read_plan(study: &Study) -> Result<crucible_pipeline::plan::model::Plan> {
    serde_json::from_str(
        &std::fs::read_to_string(study.run_dir.join("plan.json"))
            .map_err(|_| io("gate: the plan of the run cannot be read"))?,
    )
    .map_err(|_| invalid("gate: the plan of the run is not a plan"))
}

/// What sign-off 1 signed.
#[derive(serde::Deserialize)]
struct SignedPlan {
    plan_hash: String,
    plan_bindings: String,
}

/// Reads it back; a run with no signature has no signed plan to execute.
fn signed_plan(study: &Study) -> Result<SignedPlan> {
    let bytes = std::fs::read(study.run_dir.join("signoff1.json"))
        .map_err(|_| io("gate3: sign-off 1 of the run cannot be read"))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("gate3: sign-off 1 of the run is not readable; sign the plan again"))
}

fn not_what_was_signed(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(ReasonCode::PreconditionFailed)
        .with_address(format!(
            "gate3: {what} of the run changed after sign-off 1; nothing is executed that was not \
             signed"
        ))
}

/// A row decision that names a row the extract does not have decides nothing,
/// and whoever signed it believes that it did: it is refused.
fn check_row_decisions(study: &Study) -> Result<()> {
    for decision in &crate::decisions::load(&study.run_dir)?.row_decisions {
        let rows = study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == decision.dataset)
            .map_or(0, |object| object.rows);
        if decision.xpt_row == 0 || decision.xpt_row > rows {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate3: a decision names row {} of {}, which has {rows} rows",
                    decision.xpt_row, decision.dataset
                )));
        }
    }
    Ok(())
}

/// A `CORRECT` that names a column or an item nobody knows changes nothing,
/// and whoever signed it believes that it did: it is refused. So is a required
/// column of `required.toml` that the dataset does not have.
fn check_named_columns(
    study: &Study,
    compiled: &crucible_pipeline::plan::compile::CompiledPlan,
    rulepack: &crucible_pipeline::transform::rulepack::Rulepack,
    decisions: &crucible_pipeline::decisions::Decisions,
) -> Result<()> {
    const STRUCTURE: [&str; 5] = ["site", "subject", "event_group", "event", "event_date"];
    let columns = |dataset: &str| {
        study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == dataset)
            .map(|object| {
                object
                    .columns
                    .iter()
                    .map(|column| column.name.as_str())
                    .collect::<BTreeSet<&str>>()
            })
    };
    let refuse = |text: String| {
        Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(text))
    };
    for decision in &decisions.row_decisions {
        let known = columns(&decision.dataset).unwrap_or_default();
        for key in decision.value.keys() {
            let item = compiled
                .pairs
                .values()
                .filter(|pair| pair.table == decision.dataset)
                .any(|pair| transform::item_target_of(pair, key).is_some());
            if !item && !known.contains(key.as_str()) && !STRUCTURE.contains(&key.as_str()) {
                return refuse(format!(
                    "gate3: the decision on {}:{} names {key}, which is neither a column of the \
                     dataset nor an item it feeds",
                    decision.dataset, decision.xpt_row
                ));
            }
        }
    }
    for required in &rulepack.required {
        let Some((dataset, column)) = required.split_once('.') else {
            continue;
        };
        if columns(dataset).is_some_and(|known| !known.contains(column)) {
            return refuse(format!(
                "gate3: required.toml names {required}, and {dataset} has no such column"
            ));
        }
    }
    Ok(())
}

/// Compares what a plan was built from with what the run reads now: the
/// extract, the design, the rules and the semantics. A plan is signed over its
/// inputs, so an input that moved makes it a plan of something else.
fn check_plan_inputs(
    act: &str,
    study: &Study,
    loaded: &Loaded,
    plan: &crucible_pipeline::plan::model::Plan,
) -> Result<()> {
    let api_version = study.api_version("prod");
    let now = [
        (
            "the extract",
            &plan.inputs.extract_hash,
            study.manifest.extract_hash.clone(),
        ),
        (
            "the target design",
            &plan.inputs.contract_full_hash,
            loaded
                .design
                .contract_full_hash(&api_version)
                .map_err(|error| error.with_address("gate: contract_full_hash"))?
                .to_b3(),
        ),
        (
            "the rulepack",
            &plan.inputs.rulepack_hash,
            Rulepack::content_hash(&loaded.rulepack_dir)
                .map_err(|error| error.with_address("gate: rulepack_hash"))?
                .to_b3(),
        ),
        (
            "the [semantics] configuration",
            &plan.inputs.config_hash,
            study.config_hash()?,
        ),
    ];
    for (what, planned, current) in now {
        if *planned != current {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "{act}: {what} is not the one the plan was built from; plan the run again"
                )));
        }
    }
    Ok(())
}

fn gate3_state(study: &Study) -> Result<Gate3State> {
    gate3_state_with(study, false)
}

/// The state of GATE 3 **as a later gate reads it**: the sealed `b/` of the run
/// when GATE 3 has written it. A gate after GATE 3 reads B, never A again
/// (docs/04 §1.1); when `b/` is missing (a re-plan after a re-baseline) the
/// transformation is recomputed.
fn gate3_sealed(study: &Study) -> Result<Gate3State> {
    gate3_state_with(study, true)
}

fn gate3_state_with(study: &Study, from_b: bool) -> Result<Gate3State> {
    let loaded = study.load()?;
    let plan = read_plan(study)?;
    let signed = signed_plan(study)?;
    check_row_decisions(study)?;
    check_plan_inputs("gate3", study, &loaded, &plan)?;
    let mut tables = loaded.tables.clone();
    let bindings_path = study.run_dir.join("plan_bindings.json");
    {
        let bytes = std::fs::read(&bindings_path)
            .map_err(|_| io("gate3: the tables bound to the plan cannot be read"))?;
        if Hash::of(&bytes).to_b3() != signed.plan_bindings {
            return Err(not_what_was_signed("the tables bound to the plan"));
        }
        let bindings: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_slice(&bytes).map_err(|_| invalid("gate3: the enum bindings"))?;
        for (name, table) in bindings {
            tables.enums.insert(name, table);
        }
    }
    let contract = contract_view(study, &loaded.design)?;
    let compiled = compile(
        &plan,
        &contract,
        &loaded.rulepack,
        &tables,
        &study.config.semantics,
        &Approvals::default(),
    )
    .map_err(|error| error.to_crucible())?;
    if compiled.plan_hash.to_b3() != signed.plan_hash {
        return Err(not_what_was_signed("the plan"));
    }
    // The sealed B of the run.
    if from_b {
        let b_dir = study.run_dir.join("b");
        let outcomes_path = b_dir.join("outcomes.json");
        let outcomes_age = b_dir.join("outcomes.json.age");
        let events_path = b_dir.join("events.json");
        let events_age = b_dir.join("events.json.age");
        if (outcomes_path.exists() || outcomes_age.exists())
            && (events_path.exists() || events_age.exists())
        {
            let outcomes: Vec<transform::PairOutcome> =
                serde_json::from_slice(&read_b_file(&b_dir, "outcomes.json")?)
                    .map_err(|_| invalid("gate: B is not readable"))?;
            let events = unseal_events(&read_b_file(&b_dir, "events.json")?)?;
            return Ok(Gate3State {
                design: loaded.design,
                rulepack: loaded.rulepack,
                tables,
                site_zones: loaded.site_zones,
                compiled,
                outcomes,
                events,
            });
        }
    }

    // The signed decisions of the run (docs/07 §3, docs/11, H-249, H-250).
    let decisions = crate::decisions::load(&study.run_dir)?;
    check_named_columns(study, &compiled, &loaded.rulepack, &decisions)?;
    let without_events = transform::TransformRequest {
        directory: &study.extract_dir,
        manifest: &study.manifest,
        plan: &compiled,
        contract: &contract,
        design: &loaded.design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &loaded.rulepack,
            tables: &tables,
            source_zone: &study.manifest.source.timezone,
            site_zones: Some(&loaded.site_zones),
            row_site: None,
        },
        events: None,
        decisions: Some(&decisions),
    };
    let mut table = events::build_event_table(&without_events)?;
    // The declarations of the plan: the events that did not occur, and the
    // instances `assign_unscheduled` opens (docs/21 §0.7).
    events::apply_declarations(&without_events, &mut table);
    events::apply_unscheduled(&without_events, &mut table)?;
    let request = transform::TransformRequest {
        directory: &study.extract_dir,
        manifest: &study.manifest,
        plan: &compiled,
        contract: &contract,
        design: &loaded.design,
        context: crucible_pipeline::transform::ops::Context {
            rulepack: &loaded.rulepack,
            tables: &tables,
            source_zone: &study.manifest.source.timezone,
            site_zones: Some(&loaded.site_zones),
            row_site: None,
        },
        events: Some(&table),
        decisions: Some(&decisions),
    };
    // The sequences are assigned over the partitions of the structural key of
    // the **object** (docs/21 section 0.6), so an object with several pairs is
    // transformed once and its outcomes are handed out in the order of the
    // compiled plan: a pair never transforms its object a second time (two
    // pairs of one object would otherwise draft the whole object twice, in
    // memory).
    let mut pending: BTreeMap<String, transform::PairOutcome> = BTreeMap::new();
    let mut transformed: BTreeSet<String> = BTreeSet::new();
    let mut outcomes: Vec<transform::PairOutcome> = Vec::with_capacity(compiled.order.len());
    for pair_name in &compiled.order {
        let target = compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate3: a pair of the plan is not compiled"))?
            .target
            .clone();
        if transformed.insert(target.clone()) {
            for outcome in transform::transform_object(&request, &target)? {
                pending.insert(outcome.pair.clone(), outcome);
            }
        }
        outcomes.push(pending.remove(pair_name).ok_or_else(|| {
            CrucibleError::new(ErrorCode::NotFound)
                .with_address(format!("gate3: the pair {pair_name} produced no outcome"))
        })?);
    }
    Ok(Gate3State {
        design: loaded.design,
        rulepack: loaded.rulepack,
        tables,
        site_zones: loaded.site_zones,
        compiled,
        outcomes,
        events: table,
    })
}

/// GATE 2: the plan (docs/04 §2, docs/22 §8.2).
pub fn gate2(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    // GATE 2 runs on a new run, and again after a re-baseline of the contract
    // (docs/22 §2.3): the second time is a targeted re-plan of the same run.
    let replan = machine.stage == Stage::Planned;
    if !replan {
        machine.require(Stage::Created, "GATE 2")?;
    }
    let loaded = study.load()?;
    // A source column a signed `NO_INFORMATION` decision or an `INTENTIONAL_DROP`
    // template exclusion drops is not assigned an item, and its same-named item
    // is derived (docs/11 §3.2; C_massive's `DM.AGE`, D-209).
    let dropped_sources = dropped_sources_of(study)?;
    // The hashes of what the plan is built from (docs/20 §2): the contract of
    // the production identity and the full contract read here, the rulepack as
    // it was loaded and the `[semantics]` section of the configuration. None of
    // them is a label.
    let api_version = study.api_version("prod");
    let contract_hash = loaded
        .design
        .contract_hash(&api_version)
        .map_err(|error| error.with_address("gate2: contract_hash"))?
        .to_b3();
    let contract_full_hash = loaded
        .design
        .contract_full_hash(&api_version)
        .map_err(|error| error.with_address("gate2: contract_full_hash"))?
        .to_b3();
    let rulepack_hash = Rulepack::content_hash(&loaded.rulepack_dir)
        .map_err(|error| error.with_address("gate2: rulepack_hash"))?
        .to_b3();
    let config_hash = study.config_hash()?;
    let mut built = build::build(
        &study.extract_dir,
        &study.manifest,
        &loaded.design,
        &loaded.rulepack,
        Some(&loaded.template),
        &study.config.semantics,
        &BuildRequest {
            plan_id: "plan_1".to_string(),
            plan_version: 1,
            parents: Vec::new(),
            inputs: PlanInputs {
                extract_hash: study.manifest.extract_hash.clone(),
                contract_hash,
                contract_full_hash,
                v_sample_hash: None,
                v_lookup_hash: None,
                rulepack_hash,
                config_hash,
            },
            source_zone: study.manifest.source.timezone.clone(),
            dropped_sources: dropped_sources.clone(),
            policies: policies_of(study)?,
        },
    )?;
    // The step edits of the run (`plan.edit_steps`) survive a re-plan: each
    // applies again to the mapping of the same pair, sources and target.
    let unmatched_edits = apply_step_edits(&mut built.plan, &read_step_edits(study)?);
    // The enum tables bound to this study (`<table>@<mapping_id>`): the plan
    // names them, so they are written next to it and merged by every gate that
    // compiles the plan (IMPLEMENTATION_NOTES.md D-99).
    let mut tables = loaded.tables.clone();
    for (name, table) in &built.enum_bindings {
        tables.enums.insert(name.clone(), table.clone());
    }
    let bindings_value = serde_json::to_value(&built.enum_bindings)
        .map_err(|_| invalid("gate2: the enum bindings do not serialise"))?;
    let bindings_digest = write_json(&study.run_dir.join("plan_bindings.json"), &bindings_value)?;

    let contract = contract_view(study, &loaded.design)?;
    let compiled = compile(
        &built.plan,
        &contract,
        &loaded.rulepack,
        &tables,
        &study.config.semantics,
        &Approvals::default(),
    )
    .map_err(|error| error.to_crucible())?;

    let plan_value = crucible_core::jcs::to_value(&built.plan)
        .map_err(|_| invalid("gate2: the plan does not serialise"))?;
    let plan_digest = write_json(&study.run_dir.join("plan.json"), &plan_value)?;
    let mut artifacts = Artifacts::default();
    artifacts.file("plan.json", plan_digest);
    artifacts.file("plan_bindings.json", bindings_digest);
    // The columns that carry information and have no destination: sign-off 2
    // refuses while one of them has no decision (docs/04 §4.5.1).
    artifacts.file(
        UNDECIDED_FILE,
        write_json(
            &study.run_dir.join(UNDECIDED_FILE),
            &json!({
                "columns": built.undecided,
                "proven": built.proven_outside_plan,
            }),
        )?,
    );
    artifacts.count("undecided_columns", built.undecided.len() as u64);
    artifacts.digest("plan_hash", compiled.plan_hash.to_b3());
    artifacts.count("objects", built.plan.objects.len() as u64);
    artifacts.count("pairs", compiled.order.len() as u64);
    artifacts.count("event_sources", built.plan.event_sources.len() as u64);
    artifacts.count("new_items", built.new_items.len() as u64);
    artifacts.count("warnings", built.warnings.len() as u64);
    if !unmatched_edits.is_empty() {
        artifacts.count("step_edits_unmatched", unmatched_edits.len() as u64);
    }
    if replan {
        machine.replan(
            "GATE 2 (re-plan)",
            actor,
            artifacts.clone(),
            "the plan is proposed again after the re-baseline",
        )?;
    } else {
        machine.advance(
            Stage::Planned,
            "GATE 2",
            actor,
            artifacts.clone(),
            "the plan is proposed from the template",
        )?;
    }
    Ok(artifacts)
}

/// The rows `plan.preview_column` answers at most (docs/20 §7.2.3).
pub const PREVIEW_ROWS: usize = 20;

/// The step edits of a run, kept next to its plan so that a re-plan of GATE 2
/// applies them again (`plan.edit_steps`, docs/20 §7.2.3).
pub const STEP_EDITS_FILE: &str = "plan_step_edits.json";

/// One edit of the steps of a mapping: the mapping it was made on, named by
/// its sources and its target as well as by its id, and the steps it sets.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepEdit {
    /// The mapping id the edit was made on.
    pub mapping_id: String,
    /// The pair of the mapping.
    pub pair: String,
    /// Its source columns.
    pub source: Vec<String>,
    /// Its target item.
    pub target: String,
    /// The steps the edit sets, in order.
    pub ops: Vec<crucible_pipeline::transform::ops::Op>,
    /// Who made it.
    pub actor: String,
}

fn read_step_edits(study: &Study) -> Result<Vec<StepEdit>> {
    match std::fs::read(study.run_dir.join(STEP_EDITS_FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| invalid("plan: the step edits of the run are not step edits")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(io("plan: the step edits of the run cannot be read")),
    }
}

/// Applies the step edits to a plan: an edit applies to the mapping of the
/// same pair, sources and target, whatever id a re-plan gave it. Answers the
/// edits that found no mapping.
fn apply_step_edits(
    plan: &mut crucible_pipeline::plan::model::Plan,
    edits: &[StepEdit],
) -> Vec<String> {
    let mut unmatched = Vec::new();
    for edit in edits {
        let mut found = false;
        for object in &mut plan.objects {
            for pair in &mut object.pairs {
                if pair.pair != edit.pair {
                    continue;
                }
                for mapping in &mut pair.columns {
                    if mapping.source == edit.source && mapping.target == edit.target {
                        mapping.ops = edit.ops.clone();
                        mapping.lossy = crucible_pipeline::gate2::propose::losses_of(&edit.ops);
                        // An edited mapping is reviewed again: sign-off 1 asks
                        // for its evidence, which is now that of the edit.
                        mapping.status = crucible_core::taxonomy::MappingStatus::NeedsReview;
                        let evidence = json!({ "edited_steps": edit.ops, "by": "plan.edit_steps" });
                        mapping.evidence_hash =
                            Hash::of(&crucible_core::jcs::jcs(&evidence).unwrap_or_default())
                                .to_b3();
                        found = true;
                    }
                }
            }
        }
        if !found {
            unmatched.push(edit.mapping_id.clone());
        }
    }
    unmatched
}

/// The tables the plan of a run binds: those of the study and the enum tables
/// GATE 2 wrote next to the plan.
fn plan_tables(study: &Study, loaded: &Loaded) -> Result<Tables> {
    let mut tables = loaded.tables.clone();
    if let Ok(bytes) = std::fs::read(study.run_dir.join("plan_bindings.json")) {
        let bindings: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_slice(&bytes).map_err(|_| invalid("plan: the enum bindings"))?;
        for (name, table) in bindings {
            tables.enums.insert(name, table);
        }
    }
    Ok(tables)
}

/// The mapping of a plan with its pair.
fn mapping_of<'p>(
    plan: &'p crucible_pipeline::plan::model::Plan,
    mapping_id: &str,
) -> Result<(&'p str, &'p crucible_pipeline::plan::model::Mapping)> {
    plan.pairs()
        .into_iter()
        .find_map(|(_, pair)| {
            pair.columns
                .iter()
                .find(|mapping| mapping.mapping_id == mapping_id)
                .map(|mapping| (pair.pair.as_str(), mapping))
        })
        .ok_or_else(|| invalid(&format!("plan: the plan has no mapping {mapping_id}")))
}

/// `plan.preview_column`: what the steps of a mapping, or the steps being
/// edited, make of the rows of its source (docs/20 §7.2.3). The coverage is
/// exact, over every row; the rows shown are the first ones that a step flags
/// (up to half the limit) and then the first rows, in row order. Nothing is
/// written.
pub fn preview_column(
    study: &Study,
    mapping_id: &str,
    steps: Option<Vec<crucible_pipeline::transform::ops::Op>>,
    limit: usize,
) -> Result<Value> {
    use crucible_core::canonical::Value as Cell;
    let limit = limit.clamp(1, PREVIEW_ROWS);
    let loaded = study.load()?;
    let plan = read_plan(study)?;
    let (pair, mapping) = mapping_of(&plan, mapping_id)?;
    let ops = steps.unwrap_or_else(|| mapping.ops.clone());
    let dataset = mapping
        .source
        .first()
        .and_then(|source| source.split_once('.'))
        .map(|(dataset, _)| dataset.to_string())
        .ok_or_else(|| invalid(&format!("plan: mapping {mapping_id} has no source column")))?;
    let object = study
        .manifest
        .objects
        .iter()
        .find(|object| object.name == dataset)
        .ok_or_else(|| invalid(&format!("plan: the extract has no object {dataset}")))?;
    let ordinals: Vec<usize> = mapping
        .source
        .iter()
        .filter_map(|source| {
            let name = source.rsplit('.').next()?;
            object.columns.iter().position(|column| column.name == name)
        })
        .collect();
    let tables = plan_tables(study, &loaded)?;
    let ctx = crucible_pipeline::transform::ops::Context {
        rulepack: &loaded.rulepack,
        tables: &tables,
        source_zone: &study.manifest.source.timezone,
        site_zones: None,
        row_site: None,
    };

    let mut rows: u64 = 0;
    let mut ok: u64 = 0;
    let mut by_flag: BTreeMap<String, u64> = BTreeMap::new();
    let mut flagged_shown: Vec<Value> = Vec::new();
    let mut first_shown: Vec<Value> = Vec::new();
    let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&study.extract_dir, object);
    while let Some(row) = walk.next_row()? {
        let inputs: Vec<crucible_core::canonical::RawValue> = ordinals
            .iter()
            .filter_map(|ordinal| row.cells.get(*ordinal).cloned())
            .collect();
        let (value, reasons) =
            crucible_pipeline::gate2::propose::run_chain_inputs(&ops, &inputs, &ctx);
        rows += 1;
        let mut flags: Vec<String> = reasons.iter().map(|r| r.as_str().to_string()).collect();
        if value == Cell::Error && flags.is_empty() {
            flags.push(ReasonCode::PlanInadequate.as_str().to_string());
        }
        if flags.is_empty() {
            ok += 1;
        }
        for flag in &flags {
            *by_flag.entry(flag.clone()).or_insert(0) += 1;
        }
        let wanted = if flags.is_empty() {
            first_shown.len() < limit
        } else {
            flagged_shown.len() < limit / 2
        };
        if wanted {
            let result = if value == Cell::Error {
                Value::Null
            } else {
                transform::wire_encode(&value, None, false)
                    .map(Value::String)
                    .unwrap_or(Value::Null)
            };
            let entry = json!({
                "row_ordinal": row.row_ordinal,
                "address": format!("{dataset}!{}", row.row_ordinal),
                "raw": inputs.iter().map(events::raw_text).collect::<Vec<_>>(),
                "result": result,
                "flags": flags,
            });
            if flags.is_empty() {
                first_shown.push(entry);
            } else {
                flagged_shown.push(entry);
            }
        }
    }
    let keep = limit.saturating_sub(flagged_shown.len());
    first_shown.truncate(keep);
    let mut shown: Vec<Value> = flagged_shown.into_iter().chain(first_shown).collect();
    shown.sort_by_key(|entry| entry["row_ordinal"].as_u64().unwrap_or(u64::MAX));
    Ok(json!({
        "mapping_id": mapping_id,
        "pair": pair,
        "source": mapping.source,
        "target": mapping.target,
        "steps": ops,
        "rows": shown,
        "coverage": {
            "rows": rows,
            "ok": ok,
            "flagged": rows - ok,
            "by_flag": by_flag,
        },
    }))
}

/// `plan.edit_steps`: sets the steps of one mapping of a plan that is not
/// signed yet (docs/20 §7.2.3). The plan must still compile; the edit is kept
/// so that a re-plan applies it again, and the mapping goes back to review, so
/// sign-off 1 asks for it again with its new evidence.
pub fn edit_steps(
    study: &Study,
    machine: &mut RunMachine,
    actor: &str,
    mapping_id: &str,
    steps: Vec<crucible_pipeline::transform::ops::Op>,
) -> Result<Value> {
    machine.require(Stage::Planned, "plan.edit_steps")?;
    let loaded = study.load()?;
    let mut plan = read_plan(study)?;
    let (pair, mapping) = mapping_of(&plan, mapping_id)?;
    let edit = StepEdit {
        mapping_id: mapping_id.to_string(),
        pair: pair.to_string(),
        source: mapping.source.clone(),
        target: mapping.target.clone(),
        ops: steps.clone(),
        actor: actor.to_string(),
    };
    let previous_hash = machine
        .artifacts_of(Stage::Planned)
        .and_then(|artifacts| artifacts.digest_of("plan_hash"))
        .map(str::to_string);
    apply_step_edits(&mut plan, std::slice::from_ref(&edit));
    let tables = plan_tables(study, &loaded)?;
    let contract = contract_view(study, &loaded.design)?;
    let compiled = compile(
        &plan,
        &contract,
        &loaded.rulepack,
        &tables,
        &study.config.semantics,
        &Approvals::default(),
    )
    .map_err(|error| error.to_crucible())?;

    let mut edits = read_step_edits(study)?;
    edits.retain(|existing| {
        !(existing.pair == edit.pair
            && existing.source == edit.source
            && existing.target == edit.target)
    });
    edits.push(edit);
    let edits_value = serde_json::to_value(&edits).map_err(|_| invalid("plan: the step edits"))?;
    let edits_digest = write_json(&study.run_dir.join(STEP_EDITS_FILE), &edits_value)?;
    let plan_value = crucible_core::jcs::to_value(&plan)
        .map_err(|_| invalid("plan: the plan does not serialise"))?;
    let plan_digest = write_json(&study.run_dir.join("plan.json"), &plan_value)?;

    let mut artifacts = machine
        .artifacts_of(Stage::Planned)
        .cloned()
        .unwrap_or_default();
    artifacts.file("plan.json", plan_digest);
    artifacts.file(STEP_EDITS_FILE, edits_digest);
    artifacts.digest("plan_hash", compiled.plan_hash.to_b3());
    machine.replan(
        "plan.edit_steps",
        actor,
        artifacts,
        &format!("the steps of {mapping_id} are edited"),
    )?;
    Ok(json!({
        "mapping_id": mapping_id,
        "steps": steps,
        "previous_plan_hash": previous_hash,
        "plan_hash": compiled.plan_hash.to_b3(),
        "status": "DRAFT",
        "signoff1_invalidated": false,
    }))
}

/// One evidence item sign-off 1 requires acknowledged (docs/04 §2.16).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Signoff1Evidence {
    /// `<pair>#<mapping_id>`.
    pub item: String,
    /// The hash of the canonical evidence shown: the mapping's `evidence_hash`.
    pub evidence_hash: String,
    /// `date_column` or `required_item`.
    pub kind: String,
}

/// The evidence items sign-off 1 requires acknowledged: one per date column
/// (`parse_date` / `parse_timestamp` in its chain) and one per mapping of a
/// required target item (docs/04 §2.16, docs/10 §8, second audit item 6).
pub fn signoff1_evidence(study: &Study) -> Result<Vec<Signoff1Evidence>> {
    let plan = read_plan(study)?;
    let loaded = study.load()?;
    let contract = contract_view(study, &loaded.design)?;
    let mut out: Vec<Signoff1Evidence> = Vec::new();
    for (object, pair) in plan.pairs() {
        let contract_object = contract.object(&object.target);
        for mapping in &pair.columns {
            let date = mapping.ops.iter().any(|op| {
                matches!(
                    op,
                    crucible_pipeline::transform::ops::Op::ParseDate { .. }
                        | crucible_pipeline::transform::ops::Op::ParseTimestamp { .. }
                )
            });
            let target = mapping
                .target
                .strip_suffix(":unit")
                .unwrap_or(&mapping.target);
            let required = contract_object
                .and_then(|object| object.fields.get(target))
                .is_some_and(|field| {
                    (field.required || field.required_in_initial_state) && !field.derived
                });
            if date || required {
                out.push(Signoff1Evidence {
                    item: format!("{}#{}", pair.pair, mapping.mapping_id),
                    evidence_hash: mapping.evidence_hash.clone(),
                    kind: if date {
                        "date_column".to_string()
                    } else {
                        "required_item".to_string()
                    },
                });
            }
        }
    }
    out.sort_by(|left, right| left.item.cmp(&right.item));
    out.dedup_by(|left, right| left.item == right.item);
    Ok(out)
}

/// Sign-off 1: a Supervisor signs the plan (docs/04 §2.16, docs/22 §8.2).
pub fn signoff1(
    study: &Study,
    machine: &mut RunMachine,
    actor: &str,
    plan_hash: &str,
) -> Result<Artifacts> {
    machine.require(Stage::Planned, "SIGNOFF_1")?;
    let expected = machine
        .artifacts_of(Stage::Planned)
        .and_then(|artifacts| artifacts.digest_of("plan_hash"))
        .unwrap_or_default()
        .to_string();
    if plan_hash != expected {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "signoff1: the plan signed is {plan_hash} and the run's plan is {expected}"
            )));
    }
    // A plan may count on an approved design change the destination does not
    // hold yet: what is signed must be loadable (docs/04 §2.17.5, H-249).
    let unapplied = study.unapplied_design_changes()?;
    if !unapplied.is_empty() {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "signoff1: the design changes {} are approved and the destination does not hold \
                 them; apply them and plan the run again",
                unapplied.join(", ")
            )));
    }
    let bindings = std::fs::read(study.run_dir.join("plan_bindings.json"))
        .map(|bytes| Hash::of(&bytes).to_b3())
        .map_err(|_| io("signoff1: the tables bound to the plan cannot be read"))?;
    let plan = read_plan(study)?;
    let loaded = study.load()?;
    check_plan_inputs("signoff1", study, &loaded, &plan)?;
    // It cannot be signed off with `DEFERRED` mappings (docs/04 §2.16,
    // docs/10 §8, second audit item 6).
    let mut deferred: Vec<String> = Vec::new();
    for (_object, pair) in plan.pairs() {
        for mapping in &pair.columns {
            if mapping.disposition == crucible_core::taxonomy::Disposition::Deferred
                || mapping.status == crucible_core::taxonomy::MappingStatus::Deferred
            {
                deferred.push(format!("{}:{}", pair.pair, mapping.mapping_id));
            }
        }
    }
    if !deferred.is_empty() {
        deferred.sort();
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "signoff1: the plan has DEFERRED mappings: {}; decide them before signing",
                deferred.join(", ")
            )));
    }
    let mut artifacts = Artifacts::default();
    artifacts.digest("plan_hash", plan_hash);
    artifacts.file(
        "signoff1.json",
        write_json(
            &study.run_dir.join("signoff1.json"),
            &json!({
                "gate": 2,
                "plan_hash": plan_hash,
                "plan_bindings": bindings,
                "actor": actor,
            }),
        )?,
    );
    machine.advance(
        Stage::SignedOff1,
        "SIGNOFF_1",
        actor,
        artifacts.clone(),
        "sign-off 1 over the diff against the template",
    )?;
    Ok(artifacts)
}

/// The source columns GATE 2 left without a destination or a proof.
const UNDECIDED_FILE: &str = "undecided_columns.json";

/// Reads them back, and refuses a file that is not the one GATE 2 wrote.
fn undecided_columns(study: &Study, machine: &RunMachine) -> Result<Vec<String>> {
    Ok(columns_outside_plan(study, machine)?.columns)
}

/// What GATE 2 found of the columns no mapping reads.
#[derive(serde::Deserialize)]
struct OutsidePlan {
    /// They carry information and nobody decided on them.
    columns: Vec<String>,
    /// A proof leaves them out.
    proven: Vec<crucible_pipeline::gate2::build::DroppedOutsidePlan>,
}

fn columns_outside_plan(study: &Study, machine: &RunMachine) -> Result<OutsidePlan> {
    let recorded = machine
        .artifacts_of(Stage::Planned)
        .and_then(|artifacts| artifacts.files.get(UNDECIDED_FILE))
        .ok_or_else(|| {
            invalid("signoff2: GATE 2 recorded no list of undecided columns; plan the run again")
        })?;
    let bytes = std::fs::read(study.run_dir.join(UNDECIDED_FILE))
        .map_err(|_| io("signoff2: the list of undecided columns cannot be read"))?;
    if &Hash::of(&bytes).to_b3() != recorded {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address("signoff2: the list of undecided columns is not the one GATE 2 wrote"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("signoff2: the list of undecided columns is not readable"))
}

/// GATE 3 and GATE 3.2: B, the coverage and the two auditors (docs/04 §3).
pub fn gate3(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::SignedOff1, "GATE 3")?;
    let artifacts = transform_and_audit(study, &auditor_inputs_of(study)?)?;
    machine.advance(
        Stage::Transformed,
        "GATE 3",
        actor,
        artifacts.clone(),
        "B is written and the independent auditor agrees",
    )?;
    Ok(artifacts)
}

/// The inputs Auditor 2 reads, as the study resolves them.
pub fn auditor_inputs_of(study: &Study) -> Result<auditor2::AuditorInputs> {
    let design_changes = study
        .decl
        .design_changes
        .as_ref()
        .map(|directory| resolve(&study.config_path, directory));
    Ok(auditor2::AuditorInputs::of(
        &study.config_path,
        &study.run_dir,
        &study.extract_dir,
        &study.current_design_path()?,
        design_changes.as_deref(),
        &study.project_dir().join("design").join("applied.json"),
    ))
}

/// GATE 3 and GATE 3.2 without the stage transition: B, the coverage, the two
/// auditors and the sealed tranche set.
///
/// Auditor 1 is the engine's own transformation from the extract; Auditor 2 is
/// `verifier-py`, which starts **before** it and whose document is read only
/// after Auditor 1's verdicts exist, so the two run in parallel and the second
/// never learns the first's verdict from the fact of running (docs/04 §3.2.1).
pub fn transform_and_audit(study: &Study, inputs: &auditor2::AuditorInputs) -> Result<Artifacts> {
    // Auditor 2 starts first: both auditors always run, in parallel.
    let running = auditor2::start(inputs)?;
    // Auditor 1: the engine transforms **from the extract**; the sealed B does
    // not exist yet, and the two auditors must not read it.
    let state = gate3_state(study)?;
    let mut artifacts = Artifacts::default();

    let mut b_rows = 0u64;
    let mut held = 0u64;
    let mut b_cells = 0u64;
    let mut soft = 0u64;
    for outcome in &state.outcomes {
        b_rows += outcome.totals.b_rows;
        held += outcome.totals.held_rows;
        // The rows of B that carry a defect nobody decided (T4): an accepted or
        // corrected cell leaves none (docs/06 §2, H-192).
        soft += outcome
            .rows
            .iter()
            .filter(|row| !row.defects.is_empty())
            .count() as u64;
        b_cells += outcome.totals.b_cells;
    }
    artifacts.count("pairs", state.outcomes.len() as u64);
    artifacts.count("b_rows", b_rows);
    artifacts.count("b_cells", b_cells);
    artifacts.count("held_rows", held);
    artifacts.count("undecided_soft_rows", soft);
    artifacts.digest(
        "decisions_applied",
        crate::decisions::load(&study.run_dir)?.applied_digest()?,
    );
    artifacts.count(
        "event_rows_without_event",
        event_rows_open(&state).len() as u64,
    );
    artifacts.count("events", state.events.all().len() as u64);
    artifacts.count(
        "event_dates",
        state
            .events
            .all()
            .iter()
            .filter(|instance| instance.event_date.is_some())
            .count() as u64,
    );
    artifacts.digest(
        "events_digest",
        Hash::of(&seal_events(&state.events)?).to_b3(),
    );

    // The coverage of every pair: no cell of A without an outcome (D16).
    for (index, pair_name) in state.compiled.order.iter().enumerate() {
        let pair = state
            .compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate3: a pair of the plan is not compiled"))?;
        let object = study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .ok_or_else(|| invalid("gate3: an object of the plan is not in the extract"))?;
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        let origins = coverage::origins_of_pair(pair);
        coverage::coverage_of(
            &state.outcomes[index],
            object.rows,
            &columns,
            &consumed,
            &origins,
        )
        .map_err(|error| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!("gate3: the coverage of {pair_name}: {error:?}"))
        })?;
    }

    // The sealed tranche set: every tranche of the run now has a verdict from
    // both auditors, so its manifest is sealed (docs/04 §3.2, §3.6).
    let tranches = tranche_manifests(study, &state)?;

    // GATE 3.2: Auditor 2's document is read **now**, after Auditor 1 has
    // everything it needs; the two reports then go through the commitment
    // protocol, and any hash discrepancy refuses the run (level 1 of
    // docs/04 §3.2.4: no discussion).
    let (document, document_path) = running.finish()?;
    let document_bytes = std::fs::read(&document_path).map_err(|_| io("gate3: the document"))?;
    artifacts.file("auditor2/document.json", Hash::of(&document_bytes).to_b3());
    artifacts.digest("auditor2_extract_hash", document.extract_hash.clone());
    artifacts.digest("auditor2_plan_hash", document.plan_hash.clone());
    // The auditor declares what it read: the extract and the plan of this run.
    if document.extract_hash != study.manifest.extract_hash {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate3.2: Auditor 2 read the extract {} and the run's extract is {}",
                document.extract_hash, study.manifest.extract_hash
            )));
    }
    if document.plan_hash != state.compiled.plan_hash.to_b3() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate3.2: Auditor 2 read the plan {} and the run's plan is {}",
                document.plan_hash,
                state.compiled.plan_hash.to_b3()
            )));
    }
    compare_with_auditor2(&state, &tranches, &document)?;

    let verdict = match document.verdict.as_str() {
        "PASS" => audit::Verdict::Pass,
        _ => audit::Verdict::Fail,
    };
    let mut reports = 0u64;
    let mut any_fail = verdict == audit::Verdict::Fail;
    for (first, other) in state.outcomes.iter().zip(document.pairs.iter()) {
        let nonce = Hash::of(first.pair.as_bytes()).as_bytes().to_vec();
        let mut coordinator = audit::Coordinator::start(&first.pair, nonce.clone());
        // Auditor 1's verdict is computed from its own results, never a
        // constant (second audit item 13): the commitment binds the real one.
        let verdict_one = if transform::result_reconciles(first) {
            audit::Verdict::Pass
        } else {
            audit::Verdict::Fail
        };
        if verdict_one == audit::Verdict::Fail {
            any_fail = true;
        }
        let report_one = audit::Report::new(&first.pair, verdict_one, Vec::new());
        let report_two = audit::Report::new(&other.pair, verdict, Vec::new());
        let commitment = coordinator.deliver_a1(report_one.clone());
        coordinator.deliver_a2(report_two.clone());
        // `arbitrate` returns the arbitration **only** when the two reports
        // differ; agreement is `None`.
        if let Some(arbitration) = audit::arbitrate(&report_one, &report_two) {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate3.2: the auditors disagree on {}: {arbitration:?}",
                    first.pair
                )));
        }
        // Auditor 2 has spoken: Auditor 1's verdict is revealed and checked
        // against the commitment that was published before it (docs/04 §3.2.1).
        let (revealed, _nonce) = coordinator.reveal(&nonce).map_err(|error| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate3.2: the reveal of {} is refused: {error:?}",
                    first.pair
                ))
        })?;
        if revealed.digest != report_one.digest {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate3.2: the revealed verdict of {} does not match its commitment",
                    first.pair
                )));
        }
        artifacts.digest(
            format!("auditor1:{}", first.pair),
            audit::report_digest(&report_one),
        );
        artifacts.digest(
            format!("auditor2:{}", other.pair),
            audit::report_digest(&report_two),
        );
        artifacts.digest(format!("commitment:{}", first.pair), commitment);
        artifacts.digest(format!("reveal:{}", first.pair), revealed.digest.clone());
        reports += 1;
    }
    artifacts.count("auditor_reports", reports);
    if any_fail {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(
                "gate3.2: an auditor failed its own results; nothing is sealed or loaded",
            ));
    }

    // B is sealed here: the outcomes of every pair and the event table. Every
    // later gate reads these files and never A again (docs/04 §1.1).
    let b_dir = study.run_dir.join("b");
    std::fs::create_dir_all(&b_dir).map_err(|_| io("gate3: the B directory"))?;
    // B carries cell values: it is encrypted at rest with the project data key
    // (docs/14 §4.1, §4.2, W6). The artifact hashes are over the plaintext
    // (docs/20 §0). The outcomes are serialised straight into the age stream
    // of the file and hashed as they pass (W0): the JSON of B on C_massive is
    // about 1 GB and is never held whole in memory beside the outcomes.
    let mut outcomes_hash = crucible_core::hash::PlainHasher::new();
    crucible_pipeline::atrest::write_atrest_streaming(&b_dir.join("outcomes.json"), |out| {
        let mut hashing = HashingWriter {
            inner: out,
            hasher: &mut outcomes_hash,
        };
        serde_json::to_writer(&mut hashing, &state.outcomes)
            .map_err(|_| invalid("gate3: the outcomes do not serialise"))
    })
    .map_err(|_| io("gate3: the outcomes cannot be written"))?;
    let events_bytes = seal_events(&state.events)?;
    crucible_pipeline::atrest::write_atrest(&b_dir.join("events.json"), &events_bytes)
        .map_err(|_| io("gate3: the event table cannot be written"))?;
    artifacts.file("b/outcomes.json", outcomes_hash.finish().to_b3());
    artifacts.file("b/events.json", Hash::of(&events_bytes).to_b3());
    // What waits for a person, by the address a decision uses.
    let worklist = crate::worklist::build(
        &study.extract_dir,
        &study.manifest,
        &state.outcomes,
        &event_rows_open(&state),
    )?;
    artifacts.file(
        "worklist.json",
        write_json(&study.run_dir.join(crate::worklist::FILE), &worklist)?,
    );
    // Sign-off 2 approves this set and the package names its root (docs/20 §11.4).
    let leaves: Vec<Hash> = tranches
        .iter()
        .map(|tranche| {
            Hash::from_b3(&tranche.manifest_hash)
                .map_err(|_| invalid("gate3: the hash of a tranche manifest is not a digest"))
        })
        .collect::<Result<Vec<Hash>>>()?;
    let tranche_set_root = lineage::merkle_root(&leaves).to_b3();
    let set = json!({
        "tranches": tranches,
        "root": tranche_set_root,
    });
    let set_digest = write_json(&b_dir.join("tranches.json"), &set)?;
    artifacts.file("b/tranches.json", set_digest);
    artifacts.digest("tranche_set_root", tranche_set_root.clone());
    artifacts.count("tranches", tranches.len() as u64);
    artifacts.digest("auditor2_implementation", document.implementation.clone());
    artifacts.digest("auditor2_independent", "true");

    Ok(artifacts)
}

/// The hard comparison of GATE 3.2: every digest Auditor 2 recomputed from the
/// extract must be the engine's own, byte for byte (docs/04 §3.2.4, level 1).
///
/// A difference in one value changes the digest of its row, the digest of its
/// tranche and the digest of its pair: the run is refused, never discussed.
fn compare_with_auditor2(
    state: &Gate3State,
    tranches: &[crucible_pipeline::gate3::tranche::TrancheManifest],
    document: &auditor2::Auditor2Document,
) -> Result<()> {
    let disagree = |pair: &str, what: &str, mine: &str, theirs: &str| {
        CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate3.2: the independent auditor disagrees on {pair}: {what} {mine} != {theirs}"
            ))
    };
    if document.pairs.len() != state.outcomes.len() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate3.2: the independent auditor transformed {} pairs and the plan has {}",
                document.pairs.len(),
                state.outcomes.len()
            )));
    }
    for (outcome, other) in state.outcomes.iter().zip(document.pairs.iter()) {
        let pair = outcome.pair.as_str();
        if pair != other.pair {
            return Err(disagree(pair, "the pair", pair, &other.pair));
        }
        if outcome.rows_digest != other.rows_digest {
            return Err(disagree(
                pair,
                "rows_digest",
                &outcome.rows_digest,
                &other.rows_digest,
            ));
        }
        let held_digest = crucible_pipeline::gate3::transform::held_digest_of(outcome);
        if held_digest != other.held_digest {
            return Err(disagree(
                pair,
                "held_digest",
                &held_digest,
                &other.held_digest,
            ));
        }
        let totals = &outcome.totals;
        let theirs = &other.totals;
        for (what, mine, found) in [
            ("a_rows", totals.a_rows, theirs.a_rows),
            ("a_cells", totals.a_cells, theirs.a_cells),
            ("b_rows", totals.b_rows, theirs.b_rows),
            ("b_cells", totals.b_cells, theirs.b_cells),
            ("held_rows", totals.held_rows, theirs.held_rows),
            ("skipped_rows", totals.skipped_rows, theirs.skipped_rows),
            (
                "manual_review_count",
                totals.manual_review_count,
                theirs.manual_review_count,
            ),
        ] {
            if mine != found {
                return Err(disagree(pair, what, &mine.to_string(), &found.to_string()));
            }
        }
        if outcome.by_profile != other.by_profile {
            return Err(disagree(
                pair,
                "by_profile",
                &format!("{:?}", outcome.by_profile),
                &format!("{:?}", other.by_profile),
            ));
        }
        // The digests of B per block and profile.
        let mine: BTreeMap<&str, &crucible_pipeline::gate3::tranche::TrancheManifest> = tranches
            .iter()
            .filter(|tranche| tranche.pair == outcome.pair)
            .map(|tranche| (tranche.tranche_id.as_str(), tranche))
            .collect();
        if mine.len() != other.tranches.len() {
            return Err(disagree(
                pair,
                "the number of tranches",
                &mine.len().to_string(),
                &other.tranches.len().to_string(),
            ));
        }
        for tranche in &other.tranches {
            let Some(mine) = mine.get(tranche.tranche_id.as_str()) else {
                return Err(disagree(pair, "the tranche", "none", &tranche.tranche_id));
            };
            if mine.rows_digest != tranche.rows_digest {
                return Err(disagree(
                    pair,
                    &format!("the rows_digest of {}", tranche.tranche_id),
                    &mine.rows_digest,
                    &tranche.rows_digest,
                ));
            }
            if mine.totals.b_rows != tranche.b_rows || mine.totals.b_cells != tranche.b_cells {
                return Err(disagree(
                    pair,
                    &format!("the totals of {}", tranche.tranche_id),
                    &format!("{} rows, {} cells", mine.totals.b_rows, mine.totals.b_cells),
                    &format!("{} rows, {} cells", tranche.b_rows, tranche.b_cells),
                ));
            }
        }
    }
    Ok(())
}

/// GATE 4: the checks, the report and the package of `identity_test`
/// (docs/04 §4, docs/23 §5.1).
pub fn gate4(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Transformed, "GATE 4")?;
    let state = gate3_sealed(study)?;
    let mut artifacts = Artifacts::default();

    // The design checks of docs/04 §4.2.
    let contract = contract_view(study, &state.design)?;
    let mut coverage_inputs: BTreeMap<String, (u64, Vec<String>, BTreeSet<String>)> =
        BTreeMap::new();
    let mut origins: BTreeMap<String, BTreeMap<String, coverage::BCellOrigin>> = BTreeMap::new();
    let mut dropped: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    for pair_name in &state.compiled.order {
        let pair = state
            .compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate4: a pair of the plan is not compiled"))?;
        origins.insert(pair_name.clone(), coverage::origins_of_pair(pair));
        let object = study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .ok_or_else(|| invalid("gate4: an object of the plan is not in the extract"))?;
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        coverage_inputs.insert(pair_name.clone(), (object.rows, columns, consumed));
        dropped.insert(
            pair_name.clone(),
            pair.dropped
                .iter()
                .map(|entry| {
                    (
                        entry.source.clone(),
                        entry.outcome.map(|outcome| outcome.as_str().to_string()),
                    )
                })
                .collect(),
        );
    }
    let outcome = checks::check(
        &state.design,
        &contract,
        &state.outcomes,
        &coverage_inputs,
        &origins,
        &dropped,
    );
    artifacts.count("design_check_rows", outcome.rows);
    artifacts.count("design_check_cells", outcome.cells);
    artifacts.count("design_check_defects", outcome.defects.len() as u64);
    artifacts.count(
        "design_coverage_failures",
        outcome.coverage_failures.len() as u64,
    );
    for defect in &outcome.defects {
        artifacts.digest(format!("design_defect:{:?}", defect), "");
    }
    if !outcome.defects.is_empty() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate4: {} design checks fail",
                outcome.defects.len()
            )));
    }

    // The package of the rehearsal.
    let side = side_of(study, &state)?;
    artifacts.count("package_queries", side.counts.queries_carried);
    artifacts.count("package_query_messages", side.counts.query_messages);
    artifacts.count(
        "queries_not_transferable",
        side.counts.queries_not_transferable,
    );
    artifacts.count("queries_orphaned", side.counts.queries_orphaned);
    artifacts.count("package_attributes", side.counts.attribute_rows);
    artifacts.count("signatures", side.counts.signatures);
    artifacts.count("attributes_orphaned", side.counts.attributes_orphaned);
    // What the side streams leave behind, one by one: the loss register of the
    // close lists it (docs/23 §7).
    let record =
        serde_json::to_value(side.record()).map_err(|_| invalid("gate4: the side streams"))?;
    artifacts.file(
        CARRY_FILE,
        write_json(&study.run_dir.join(CARRY_FILE), &record)?,
    );
    let directory = study.run_dir.join("package").join("test");
    let _ = std::fs::remove_dir_all(&directory);
    // The rehearsal loads into a copy of the production target, so the
    // casebooks the destination already holds are the same ones (a row whose
    // casebook exists is held with `DEST_COLLISION`, never overwritten).
    let rehearsal_work = study.run_dir.join("rehearsal");
    std::fs::create_dir_all(&rehearsal_work).map_err(|_| io("gate4: the rehearsal directory"))?;
    let existing = existing_casebooks(study, &study.target_db()?, &rehearsal_work)?;
    let exec = load_execution(study, &state)?;
    let held_casebooks = collision_casebooks(&exec, &existing, &state.outcomes);
    let packages = write_packages(
        study, &state, machine, &side, "test", &directory, &existing, &exec,
    )?;
    let written = packages
        .first()
        .map(|(_, written)| written.clone())
        .ok_or_else(|| invalid("gate4: the package is empty"))?;
    let collisions: u64 = packages
        .iter()
        .map(|(_, written)| written.collisions.len() as u64)
        .sum();
    artifacts.count("collisions", collisions);
    // The figures of the package: the item groups and the events it writes.
    let b_rows: u64 = state
        .outcomes
        .iter()
        .map(|outcome| outcome.rows.len() as u64)
        .sum();
    artifacts.count("package_item_groups", b_rows.saturating_sub(collisions));
    let written_events = state
        .events
        .all()
        .into_iter()
        .filter(|instance| {
            !held_casebooks.contains(&format!("{}|{}", instance.site, instance.subject))
        })
        .collect::<Vec<_>>();
    // An event a form row needs that no source declares (a group no source
    // feeds, `LOGS` in B_poor) is written by the package as well.
    let declared: BTreeSet<(String, String, String, u32, String)> = written_events
        .iter()
        .map(|instance| {
            (
                instance.site.clone(),
                instance.subject.clone(),
                instance.event_group.clone(),
                instance.event_group_seq,
                instance.event.clone(),
            )
        })
        .collect();
    let implicit: BTreeSet<(String, String, String, u32, String)> = state
        .outcomes
        .iter()
        .flat_map(|outcome| outcome.rows.iter())
        .filter(|row| !held_casebooks.contains(&format!("{}|{}", row.key.site, row.key.subject)))
        .map(|row| {
            (
                row.key.site.clone(),
                row.key.subject.clone(),
                row.key.event_group.clone(),
                row.key.event_group_seq,
                row.key.event.clone(),
            )
        })
        .filter(|key| !declared.contains(key))
        .collect();
    // The event records of the package. `package_events_occurred` is every
    // event record the package writes that occurs — A_control's `EXPECTED.json`
    // and B_poor's count exactly that (the latter over its own `events.csv`),
    // and the two components are also published on their own: `LOGS` (a log
    // form's group) and the unscheduled instances `assign_unscheduled` opens
    // (docs/10 §0.3.1, docs/21 §0.7). C_massive's `EXPECTED.json` states its
    // `events_occurred` as the scheduled events only and lists the other two
    // under `events_logs` and `events_unscheduled` (IMPLEMENTATION_NOTES.md
    // D-210).
    let is_logs = |instance: &crucible_pipeline::gate3::events::EventInstance| {
        matches!(instance.origin, events::EventOrigin::Derived)
    };
    let is_unscheduled = |instance: &crucible_pipeline::gate3::events::EventInstance| {
        instance.source == "assign_unscheduled"
    };
    artifacts.count(
        "package_events_occurred",
        written_events
            .iter()
            .filter(|instance| !instance.did_not_occur)
            .count() as u64
            + implicit.len() as u64,
    );
    artifacts.count(
        "package_events_logs",
        written_events
            .iter()
            .filter(|instance| !instance.did_not_occur && is_logs(instance))
            .count() as u64,
    );
    artifacts.count(
        "package_events_unscheduled",
        written_events
            .iter()
            .filter(|instance| !instance.did_not_occur && is_unscheduled(instance))
            .count() as u64,
    );
    artifacts.count(
        "package_events_dno",
        written_events
            .iter()
            .filter(|instance| instance.did_not_occur)
            .count() as u64,
    );
    // The event dates of B: one per **occurred instance the package writes that
    // carries a date** — scheduled events and the unscheduled instances
    // `assign_unscheduled` opened alike (docs/21 §0.7). A log form's group
    // carries no date (`has_date: false`), so it never contributes one.
    //
    // This is the figure docs/10 §0.3 states for XP-301 ("event dates sent:
    // 61,212 + 35 = 61,247") and the one C_massive's `EXPECTED.json` declares.
    // B_poor states its own as the number of its `SV` rows that load, which
    // leaves out an unscheduled instance whose only rows are local-lab rows
    // (it has two: 512 where this rule gives 514); IMPLEMENTATION_NOTES.md
    // D-210 records the disagreement and its evidence.
    let event_dates = written_events
        .iter()
        .filter(|instance| !instance.did_not_occur && instance.event_date.is_some())
        .count() as u64;
    artifacts.count("package_event_dates", event_dates);
    let mut package_files = 0u64;
    for (name, package) in &packages {
        if !package.manifest.lint.passes() {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate4: the package lint fails ({name}): {:?}",
                    package.manifest.lint
                )));
        }
        package_files += package.manifest.files.len() as u64;
        artifacts.file(
            format!("package/test/{name}/crucible_manifest.json"),
            write_json(
                &directory.join(name).join("crucible_manifest.json"),
                &crucible_core::jcs::to_value(&package.manifest)
                    .map_err(|_| invalid("gate4: the manifest does not serialise"))?,
            )?,
        );
    }
    artifacts.count("package_files", package_files);
    artifacts.digest("package_files_root", written.manifest.files_root.clone());
    artifacts.digest("package_keys", written.manifest.keys.clone());
    artifacts.count(
        "package_bytes",
        written
            .manifest
            .files
            .iter()
            .filter_map(|file| file.bytes.parse::<u64>().ok())
            .sum(),
    );

    // The B ↔ A closure of docs/04 §4.9 (H-251): 100 % of the cells of A and of
    // B, cell by cell, before anything is loaded. Its root is signed at sign-off
    // 2 and carried by the close act (D-234). The closure is streamed, so a pair
    // of millions of cells costs no more than the digests of its cells.
    let contract_hash_ab = state
        .design
        .contract_hash(&study.api_version("test"))
        .map_err(|error| error.with_address("gate4: the contract hash"))?
        .to_b3();
    let mut ab_roots: Vec<String> = Vec::new();
    let mut ab_a_cells = 0u64;
    let mut ab_b_cells = 0u64;
    for (index, pair_name) in state.compiled.order.iter().enumerate() {
        let pair = state
            .compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate4: a pair of the plan is not compiled"))?;
        let object = study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .ok_or_else(|| invalid("gate4: an object of the plan is not in the extract"))?;
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let letters: BTreeMap<String, String> = object
            .columns
            .iter()
            .map(|column| (column.name.clone(), column.letter.clone()))
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        let mut value_digests: BTreeMap<String, Vec<Option<Hash>>> = columns
            .iter()
            .map(|column| (column.clone(), vec![None; object.rows as usize]))
            .collect();
        let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&study.extract_dir, object);
        while let Some(row) = walk.next_row()? {
            for (ordinal, cell) in row.cells.iter().enumerate() {
                let Some(column) = object.columns.get(ordinal) else {
                    continue;
                };
                if let Some(digests) = value_digests.get_mut(&column.name) {
                    if let Some(slot) = digests.get_mut(row.row_ordinal as usize) {
                        *slot = Some(Hash::of(&crucible_core::canonical::raw_encode(cell)));
                    }
                }
            }
        }
        let mut sources_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for column in &pair.columns {
            for target in &column.targets {
                let name = target.strip_suffix(":unit").unwrap_or(target).to_string();
                let entry = sources_of.entry(name).or_default();
                for source in &column.sources {
                    let bare = source.rsplit('.').next().unwrap_or(source).to_string();
                    if !entry.contains(&bare) {
                        entry.push(bare);
                    }
                }
            }
        }
        let manifest = lineage::close_ab_streamed(
            &machine.project_id,
            &machine.run_id,
            &state.compiled.plan_hash.to_b3(),
            &contract_hash_ab,
            &object.name,
            object.rows,
            &columns,
            &letters,
            &consumed,
            &sources_of,
            &value_digests,
            &state.outcomes[index],
        )
        .map_err(|error| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate4: the B ↔ A closure of {pair_name}: {error:?}"
                ))
        })?;
        ab_a_cells += manifest.cells.a;
        ab_b_cells += manifest.cells.b;
        ab_roots.push(manifest.root.clone());
        artifacts.digest(
            format!("lineage_root_ab:{}", crate::machine::ascii_key(pair_name)),
            manifest.root,
        );
    }
    artifacts.count("lineage_ab_a_cells", ab_a_cells);
    artifacts.count("lineage_ab_b_cells", ab_b_cells);
    // The root of the closure: the Merkle root over the pairs' roots, in pair
    // order, so that the same B over the same A always gives the same hash.
    artifacts.digest(
        "lineage_root_ab",
        lineage::merkle_root(
            &ab_roots
                .iter()
                .map(|root| Hash::from_b3(root).unwrap_or_else(|_| Hash::of(root.as_bytes())))
                .collect::<Vec<_>>(),
        )
        .to_b3(),
    );

    machine.advance(
        Stage::Checked,
        "GATE 4",
        actor,
        artifacts.clone(),
        "the design checks pass and the package of identity_test is written",
    )?;
    Ok(artifacts)
}

/// Runs the target double and returns its standard output.
fn run_double(study: &Study, args: &[&str]) -> Result<String> {
    let (python, module, pythonpath) = study.double()?;
    let mut command = std::process::Command::new(&python);
    crate::platform::no_window(&mut command);
    command.arg("-m").arg(&module);
    for arg in args {
        command.arg(arg);
    }
    if let Some(path) = &pythonpath {
        command.env("PYTHONPATH", path);
    }
    let output = command
        .output()
        .map_err(|_| io("gate: the target double cannot be started"))?;
    if !output.status.success() {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate: the target double refused {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr)
            )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// One snapshot of the destination (docs/25 §2.9).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    /// The casebook version the destination holds.
    pub casebook_version: String,
    /// The number of casebooks.
    pub casebooks: usize,
    /// The root of the per-casebook hashes.
    pub root: String,
    /// The casebooks, as `<site>|<subject>`.
    pub keys: BTreeSet<String>,
    /// The per-casebook hashes.
    pub hashes: BTreeMap<String, String>,
}

fn snapshot_of(study: &Study, db: &Path, work: &Path, name: &str) -> Result<Snapshot> {
    let path = work.join(name);
    run_double(
        study,
        &[
            "snapshot",
            &db.to_string_lossy(),
            "--out",
            &path.to_string_lossy(),
        ],
    )?;
    let value: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&path).map_err(|_| io("gate: the snapshot cannot be read"))?,
    )
    .map_err(|_| invalid("gate: the snapshot is not JSON"))?;
    let hashes: BTreeMap<String, String> = value
        .get("hashes")
        .and_then(serde_json::Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, hash)| (key.clone(), hash.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default();
    Ok(Snapshot {
        casebook_version: value
            .get("casebook_version")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        casebooks: value
            .get("casebooks")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
        root: value
            .get("root")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        keys: hashes.keys().cloned().collect(),
        hashes,
    })
}

/// The casebooks the destination already holds, as `<site>|<subject>`.
fn existing_casebooks(study: &Study, db: &Path, work: &Path) -> Result<BTreeSet<String>> {
    Ok(snapshot_of(study, db, work, "snapshot_before.json")?.keys)
}

/// The casebooks whose rows a package **holds** because the destination already
/// has them (`DEST_COLLISION`, docs/04 GATE 4): they are the casebooks the run
/// writes nothing into, so they are neither counted as written nor compared.
///
/// Only a run made **entirely** of corrective loads writes into the casebooks
/// its parent created — that is what makes it corrective (docs/22 §6.2, H-250).
/// A run that carries a corrective load beside production ones still holds the
/// casebooks the destination already has, so the set stays for it. This is the
/// same predicate `write_packages` uses, which passes a corrective load an empty
/// `existing_casebooks`.
fn collision_casebooks(
    exec: &Option<LoadExecution>,
    existing: &BTreeSet<String>,
    outcomes: &[transform::PairOutcome],
) -> BTreeSet<String> {
    match exec {
        Some(exec) if exec.only_corrective() => BTreeSet::new(),
        // A casebook the site already holds stays a collision for the forms of
        // the casebook, but a supplemental form (H-266) is a top-up of the
        // existing subject: when every row it would receive is supplemental,
        // the casebook is written and compared by this run.
        _ => existing
            .iter()
            .filter(|key| {
                outcomes
                    .iter()
                    .flat_map(|outcome| &outcome.rows)
                    .any(|row| {
                        !row.key.form.ends_with("SUPP")
                            && format!("{}|{}", row.key.site, row.key.subject) == **key
                    })
            })
            .cloned()
            .collect(),
    }
}

/// Registers the sites of the study in the destination (docs/23 §2.1).
pub fn register_sites(study: &Study) -> Result<Value> {
    let Some(sites) = &study.decl.sites else {
        return Ok(json!({ "added": [], "already_present": [] }));
    };
    let db = study.target_db()?;
    let text = run_double(
        study,
        &[
            "add-sites",
            &db.to_string_lossy(),
            "--sites",
            &resolve(&study.config_path, sites).to_string_lossy(),
        ],
    )?;
    serde_json::from_str(&text).map_err(|_| invalid("sites: the double did not answer JSON"))
}

/// Names the migration the next loads count against (docs/23 §10, H-253).
pub fn set_migration(study: &Study, migration_id: &str) -> Result<Value> {
    let db = study.target_db()?;
    let text = run_double(
        study,
        &["set-migration", &db.to_string_lossy(), "--id", migration_id],
    )?;
    serde_json::from_str(&text).map_err(|_| invalid("migration: the double did not answer JSON"))
}

/// The snapshot of the destination, for the non-regression check of the
/// resident run (H-253).
pub fn snapshot(study: &Study, work: &Path) -> Result<Value> {
    let db = study.target_db()?;
    let snap = snapshot_of(study, &db, work, "snapshot.json")?;
    Ok(json!({
        "casebook_version": snap.casebook_version,
        "casebooks": snap.casebooks,
        "root": snap.root,
        "hashes": snap.hashes,
    }))
}

/// `true` when the change id can be used as a file name component: the
/// applied design is written as `<change_id>.json` under `design\`.
fn safe_change_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && !id.contains("..")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// The file and bytes of a design change of the study.
fn design_change_file(study: &Study, change_id: &str) -> Result<(PathBuf, Vec<u8>)> {
    if !safe_change_id(change_id) {
        return Err(invalid(&format!(
            "design change: {change_id:?} is not a valid change id"
        )));
    }
    let files = study.design_change_files()?;
    for path in files {
        let bytes =
            std::fs::read(&path).map_err(|_| io("design change: a change file cannot be read"))?;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| invalid("design change: it is not JSON"))?;
        if value
            .get("change_id")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|id| id == change_id)
        {
            return Ok((path, bytes));
        }
    }
    Err(invalid(&format!(
        "design change: {change_id} is not a change of the study"
    )))
}

/// The BLAKE3 hash of the document of a design change.
pub fn design_change_hash(study: &Study, change_id: &str) -> Result<String> {
    let (_, bytes) = design_change_file(study, change_id)?;
    Ok(Hash::of(&bytes).to_b3())
}

/// Checks that the file on disk is the document a Supervisor approved; the
/// mismatch reason is `HASH_MISMATCH` (W0, H-267).
pub fn verify_design_change_hash(change_id: &str, actual: &str, approved: &str) -> Result<()> {
    if actual == approved {
        return Ok(());
    }
    Err(CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(ReasonCode::HashMismatch)
        .with_address(format!(
            "design change {change_id}: the approved document is {approved} and the file on disk is {actual}; a change that differs from the approved one is never applied"
        )))
}

/// Applies one approved design change to the destination and verifies it
/// (docs/04 §2.17.5, docs/20 §11.7).
///
/// The change must carry a `DESIGN_CHANGE_APPROVED` event over the BLAKE3 of
/// this exact document (`approved_hash` is that hash; the caller refuses when
/// no event names it), its items the Supervisor's approval and the sponsor's
/// external sign-off. The destination applies it as a new casebook version and
/// the host checks that the new design contains exactly the approved additions
/// (`EXACT`).
pub fn apply_design_change(study: &Study, change_id: &str, approved_hash: &str) -> Result<Value> {
    let (file, raw) = design_change_file(study, change_id)?;
    let actual_hash = Hash::of(&raw).to_b3();
    verify_design_change_hash(change_id, &actual_hash, approved_hash)?;
    let request: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|_| invalid("design change: it is not JSON"))?;

    // A change written against an earlier version of the design is **re-based**
    // on the one the destination holds, its additions the design already has
    // being dropped first (H-249, H-253): a resident vault carries the
    // additions of the migrations before it (docs/25 §8.4).
    let current_design = crucible_load::cde::read_cde_file(&study.current_design_path()?)?;
    let declared_base = request
        .get("base_casebook_version")
        .map(|value| match value {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    let numeric = |text: &str| text.parse::<u32>().ok();
    let older = numeric(&declared_base)
        .zip(numeric(&current_design.casebook_version))
        .is_some_and(|(declared, current)| declared < current);
    let (request, mut rebased) = if older {
        design_sink::rebase_on_present(&current_design, &request)
    } else {
        (request, Vec::new())
    };
    // The re-based request is what the destination applies, so it is what the
    // double must read: it is written next to the change, in the project.
    let applied_file = if older {
        let path = study
            .project_dir()
            .join("design")
            .join(format!("{change_id}.rebased.json"));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| io("design change: the directory"))?;
        }
        let bytes = serde_json::to_vec(&request).map_err(|_| invalid("design change: not JSON"))?;
        write_durable(&path, &bytes).map_err(|_| io("design change: the re-based request"))?;
        path
    } else {
        file.clone()
    };
    rebased.sort();
    for name in &rebased {
        println!(
            "design change {change_id}: re-based on the resident, {name} is already in the design"
        );
    }

    // Every item must be approved by a Supervisor, with the sponsor's
    // external sign-off; nothing is applied otherwise (docs/04 §2.17.5).
    let items = request
        .get("items")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut approved: BTreeSet<String> = BTreeSet::new();
    for item in &items {
        let review = item.get("review");
        let decision = review
            .and_then(|review| review.get("decision"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let approver = review
            .and_then(|review| review.get("approver_role"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let external = review
            .and_then(|review| review.get("external_signoff_role"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if decision != "APPROVED" || approver != "Supervisor" || external.is_empty() {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "design change {change_id}: an item is not approved by a Supervisor with the sponsor's sign-off"
                )));
        }
        let proposal = item.get("proposal").cloned().unwrap_or(json!({}));
        if let (Some(form), Some(item_name)) = (
            proposal.get("form").and_then(serde_json::Value::as_str),
            proposal.get("item").and_then(serde_json::Value::as_str),
        ) {
            approved.insert(format!("{form}.{item_name}"));
        }
    }

    let db = study.target_db()?;
    let before = study.current_design_path()?;
    let out = study
        .project_dir()
        .join("design")
        .join(format!("{change_id}.json"));
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|_| io("design change: the directory"))?;
    }
    let text = run_double(
        study,
        &[
            "apply-design-change",
            &applied_file.to_string_lossy(),
            "--db",
            &db.to_string_lossy(),
            "--design",
            &before.to_string_lossy(),
            "--out-design",
            &out.to_string_lossy(),
        ],
    )?;
    let answer: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| invalid("design change: the double did not answer JSON"))?;
    // The double answers the new version as a JSON number (`1`, `2`, ...).
    let version = answer
        .get("casebook_version")
        .map(|value| match value {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();

    // EXACT: the new design holds the approved additions and nothing else.
    let old_design = crucible_load::cde::read_cde_file(&before)?;
    let new_design = crucible_load::cde::read_cde_file(&out)?;
    let items_of = |design: &crucible_core::contract::StudyDesign| -> BTreeSet<String> {
        design
            .forms
            .iter()
            .flat_map(|form| {
                form.item_groups.iter().flat_map(move |group| {
                    group
                        .items
                        .iter()
                        .map(move |item| format!("{}.{}", form.name, item.name))
                })
            })
            .collect()
    };
    let old_items = items_of(&old_design);
    let new_items = items_of(&new_design);
    let added: BTreeSet<String> = new_items.difference(&old_items).cloned().collect();
    let removed: BTreeSet<String> = old_items.difference(&new_items).cloned().collect();
    // A name that matches is not enough: the definition of every item, codelist
    // and rule must be the approved one, and nothing else may have moved. The
    // reference is the change applied by the engine to the design as it was.
    let mut reference = old_design.clone();
    design_sink::apply_request(&mut reference, &request, &study.applied_design_changes()).map_err(
        |refusal| {
            CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!("design change {change_id}: {}", refusal.detail))
        },
    )?;
    let different = design_differences(&reference, &new_design);
    if !different.is_empty() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "design change {change_id}: the new design is not EXACT; the destination defines \
                 differently: {}",
                different.join(", ")
            )));
    }
    let missing: Vec<String> = approved.difference(&added).cloned().collect();
    let unexpected: Vec<String> = added.difference(&approved).cloned().collect();
    let exact = missing.is_empty() && unexpected.is_empty() && removed.is_empty();
    if !exact {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "design change {change_id}: the new design is not EXACT (missing {missing:?}, unexpected {unexpected:?}, removed {removed:?})"
            )));
    }

    // The new design becomes the current one, and the change is recorded.
    let current = study.project_dir().join("design").join("current.json");
    let bytes = std::fs::read(&out).map_err(|_| io("design change: the new design"))?;
    write_durable(&current, &bytes).map_err(|_| io("design change: the current design"))?;
    let mut applied: Vec<String> = study.applied_design_changes().into_iter().collect();
    applied.push(change_id.to_string());
    write_durable(
        &study.project_dir().join("design").join("applied.json"),
        &serde_json::to_vec(&applied).unwrap_or_default(),
    )
    .map_err(|_| io("design change: the applied list"))?;

    Ok(json!({
        "change_id": change_id,
        "casebook_version": version,
        "verification": "EXACT",
        "added": added.into_iter().collect::<Vec<_>>(),
    }))
}

/// The parts of two designs whose definitions differ, by name: the event
/// groups, the forms, their item groups and items, the codelists and the rules.
/// The version and the hash of the file are not definitions.
fn design_differences(
    left: &crucible_core::contract::StudyDesign,
    right: &crucible_core::contract::StudyDesign,
) -> Vec<String> {
    fn parts(design: &crucible_core::contract::StudyDesign) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let mut add = |name: String, value: Option<Value>| {
            out.insert(name, value.unwrap_or(Value::Null).to_string());
        };
        for group in &design.event_groups {
            add(
                format!("event group {}", group.name),
                serde_json::to_value(group).ok(),
            );
        }
        for form in &design.forms {
            let mut own = serde_json::to_value(form).ok();
            if let Some(object) = own.as_mut().and_then(Value::as_object_mut) {
                object.remove("item_groups");
            }
            add(format!("form {}", form.name), own);
            for group in &form.item_groups {
                let mut own = serde_json::to_value(group).ok();
                if let Some(object) = own.as_mut().and_then(Value::as_object_mut) {
                    object.remove("items");
                }
                add(format!("item group {}.{}", form.name, group.name), own);
                for item in &group.items {
                    add(
                        format!("item {}.{}.{}", form.name, group.name, item.name),
                        serde_json::to_value(item).ok(),
                    );
                }
            }
        }
        for list in &design.codelists {
            add(
                format!("codelist {}", list.name),
                serde_json::to_value(list).ok(),
            );
        }
        for list in &design.unit_codelists {
            add(
                format!("unit codelist {}", list.name),
                serde_json::to_value(list).ok(),
            );
        }
        for (index, rule) in design.rules.iter().enumerate() {
            add(
                format!("rule #{}", index + 1),
                serde_json::to_value(rule).ok(),
            );
        }
        out
    }
    let (left, right) = (parts(left), parts(right));
    left.keys()
        .chain(right.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|name| left.get(*name) != right.get(*name))
        .cloned()
        .collect()
}

/// The files of the study data extract, in name order: `<form>` and its path.
fn extract_files(directory: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(|_| io("gate: the extract cannot be read"))? {
        let entry = entry.map_err(|_| io("gate: the extract cannot be read"))?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".csv")
            || name == "events.csv"
            || name == "queries.csv"
            || name == "attributes.csv"
            || name == "audit_export.csv"
        {
            continue;
        }
        let form = name.trim_end_matches(".csv").to_string();
        files.push((form, entry.path()));
    }
    files.sort();
    Ok(files)
}

/// The rows of the extract, one at a time; a file that cannot be read is
/// recorded in `errors` and contributes no row.
fn stream_extract<'a>(
    files: Vec<(String, PathBuf)>,
    errors: &'a std::cell::RefCell<Vec<String>>,
) -> impl Iterator<Item = (String, BTreeMap<String, String>)> + 'a {
    files.into_iter().flat_map(move |(form, path)| {
        let rows: Box<dyn Iterator<Item = (String, BTreeMap<String, String>)>> =
            match readback::CsvRows::open(&path) {
                Ok(rows) => Box::new(rows.filter_map(move |row| match row {
                    Ok(cells) => Some((form.clone(), cells)),
                    Err(error) => {
                        errors.borrow_mut().push(format!("{form}: {error}"));
                        None
                    }
                })),
                Err(error) => {
                    errors.borrow_mut().push(format!("{form}: {error}"));
                    Box::new(std::iter::empty())
                }
            };
        rows
    })
}

/// What the readback of the side streams (events, queries, attributes) found
/// (second audit item 4): every expected row of the package is looked up in
/// the extract of the destination, never taken from the loader's own counts.
#[derive(Debug, Clone, Default)]
struct SideReadback {
    events_read: u64,
    events_mismatch: u64,
    queries_read: u64,
    queries_mismatch: u64,
    queries_orphaned: u64,
    attributes_read: u64,
    attributes_mismatch: u64,
}

impl SideReadback {
    fn clean(&self) -> bool {
        self.events_mismatch == 0 && self.queries_mismatch == 0 && self.attributes_mismatch == 0
    }
}

fn side_cell(row: &BTreeMap<String, String>, name: &str) -> String {
    row.get(name).cloned().unwrap_or_default()
}

/// Reads one optional CSV of a package directory.
fn package_rows(directory: &Path, name: &str) -> Result<Vec<BTreeMap<String, String>>> {
    let path = directory.join("data").join(name);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes =
        std::fs::read(&path).map_err(|_| io("gate: the package side stream cannot be read"))?;
    readback::read_csv(&bytes).map_err(|_| invalid("gate: a package side stream is not CSV"))
}

/// Reads a side stream of the extract of the destination.
fn extract_side_rows(extract_dir: &Path, name: &str) -> Result<Vec<BTreeMap<String, String>>> {
    let path = extract_dir.join(name);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes =
        std::fs::read(&path).map_err(|_| io("gate: the extract side stream cannot be read"))?;
    readback::read_csv(&bytes).map_err(|_| invalid("gate: an extract side stream is not CSV"))
}

/// Reads back the events, queries and attributes the packages wrote against
/// what the destination's study data extract holds.
fn read_back_side_streams(
    identity_base: &Path,
    exec: &Option<LoadExecution>,
    extract_dir: &Path,
    existing_before: &BTreeSet<String>,
) -> Result<SideReadback> {
    let mut directories: Vec<PathBuf> = Vec::new();
    match exec {
        Some(exec) => {
            for load in &exec.loads {
                directories.push(identity_base.join(&load.name));
            }
        }
        None => directories.push(identity_base.to_path_buf()),
    }
    let mut out = SideReadback::default();
    // --- events ------------------------------------------------------------
    let v_events = extract_side_rows(extract_dir, "events.csv")?;
    let event_key = |row: &BTreeMap<String, String>| {
        (
            side_cell(row, "site"),
            side_cell(row, "subject"),
            side_cell(row, "event_group"),
            side_cell(row, "event_group_seq"),
            side_cell(row, "event"),
            side_cell(row, "event_date"),
            side_cell(row, "did_not_occur"),
            side_cell(row, "dno_reason"),
        )
    };
    let v_event_set: BTreeSet<_> = v_events.iter().map(event_key).collect();
    let v_event5: BTreeSet<(String, String, String, String, String)> = v_events
        .iter()
        .map(|row| {
            (
                side_cell(row, "site"),
                side_cell(row, "subject"),
                side_cell(row, "event_group"),
                side_cell(row, "event_group_seq"),
                side_cell(row, "event"),
            )
        })
        .collect();
    for directory in &directories {
        for row in package_rows(directory, "events.csv")? {
            // An event of a casebook the destination already had belongs to
            // the site, not to this load (the loader skips it).
            let casebook = format!("{}|{}", side_cell(&row, "site"), side_cell(&row, "subject"));
            if existing_before.contains(&casebook) {
                continue;
            }
            out.events_read += 1;
            if !v_event_set.contains(&event_key(&row)) {
                out.events_mismatch += 1;
            }
        }
    }
    // --- queries -----------------------------------------------------------
    let v_queries = extract_side_rows(extract_dir, "queries.csv")?;
    let query_key =
        |row: &BTreeMap<String, String>| (side_cell(row, "query_id"), side_cell(row, "msg_seq"));
    let v_query_by_key: BTreeMap<_, _> =
        v_queries.iter().map(|row| (query_key(row), row)).collect();
    let status_name = |code: &str| -> String {
        match code {
            "1" => "open".to_string(),
            "2" => "answered".to_string(),
            "3" => "closed".to_string(),
            other => other.to_string(),
        }
    };
    // Cache of the extract form files for the target-exists check of a query
    // the destination did not load: `form -> (columns, keys)`.
    let mut form_cache: BTreeMap<String, (BTreeSet<String>, BTreeSet<[String; 9]>)> =
        BTreeMap::new();
    for directory in &directories {
        for row in package_rows(directory, "queries.csv")? {
            let Some(found) = v_query_by_key.get(&query_key(&row)) else {
                // Not in V: if the target does not exist in V (an orphaned
                // query the destination refused), it is accounted as orphaned;
                // if the target exists and the query is missing, it is a
                // readback mismatch (second audit item 4).
                let level = side_cell(&row, "level");
                let site = side_cell(&row, "site");
                let subject = side_cell(&row, "subject");
                let event_group = side_cell(&row, "event_group");
                let event_group_seq = side_cell(&row, "event_group_seq");
                let event = side_cell(&row, "event");
                let form = side_cell(&row, "form");
                let form_seq = side_cell(&row, "form_seq");
                let item_group = side_cell(&row, "item_group");
                let item_group_seq = side_cell(&row, "item_group_seq");
                let item = side_cell(&row, "item");
                let target_exists = match level.as_str() {
                    "event" => v_event5.contains(&(
                        site.clone(),
                        subject.clone(),
                        event_group.clone(),
                        event_group_seq.clone(),
                        event.clone(),
                    )),
                    "item" => {
                        if !form_cache.contains_key(&form) {
                            let path = extract_dir.join(format!("{form}.csv"));
                            let parsed = std::fs::read(&path)
                                .ok()
                                .and_then(|bytes| readback::read_csv(&bytes).ok());
                            let (columns, keys) = match parsed {
                                Some(rows) => {
                                    let columns: BTreeSet<String> = rows
                                        .first()
                                        .map(|row| {
                                            row.keys().cloned().collect::<BTreeSet<String>>()
                                        })
                                        .unwrap_or_default();
                                    let keys: BTreeSet<[String; 9]> = rows
                                        .iter()
                                        .map(|row| {
                                            [
                                                side_cell(row, "site"),
                                                side_cell(row, "subject"),
                                                side_cell(row, "event_group"),
                                                side_cell(row, "event_group_seq"),
                                                side_cell(row, "event"),
                                                side_cell(row, "form"),
                                                side_cell(row, "form_seq"),
                                                side_cell(row, "item_group"),
                                                side_cell(row, "item_group_seq"),
                                            ]
                                        })
                                        .collect();
                                    (columns, keys)
                                }
                                None => (BTreeSet::new(), BTreeSet::new()),
                            };
                            form_cache.insert(form.clone(), (columns, keys));
                        }
                        let (columns, keys) = form_cache.get(&form).expect("cached");
                        columns.contains(&item)
                            && keys.contains(&[
                                site,
                                subject,
                                event_group,
                                event_group_seq,
                                event,
                                form,
                                form_seq,
                                item_group,
                                item_group_seq,
                            ])
                    }
                    _ => true,
                };
                if target_exists {
                    out.queries_mismatch += 1;
                } else {
                    out.queries_orphaned += 1;
                }
                continue;
            };
            out.queries_read += 1;
            let expected_status = status_name(&side_cell(&row, "status"));
            let same = [
                ("level", side_cell(&row, "level")),
                ("site", side_cell(&row, "site")),
                ("subject", side_cell(&row, "subject")),
                ("event_group", side_cell(&row, "event_group")),
                ("event_group_seq", side_cell(&row, "event_group_seq")),
                ("event", side_cell(&row, "event")),
                ("form", side_cell(&row, "form")),
                ("form_seq", side_cell(&row, "form_seq")),
                ("item_group", side_cell(&row, "item_group")),
                ("item_group_seq", side_cell(&row, "item_group_seq")),
                ("item", side_cell(&row, "item")),
                ("text", side_cell(&row, "text")),
                ("time_local", side_cell(&row, "time_local")),
            ]
            .iter()
            .all(|(name, want)| {
                let got = side_cell(found, name);
                // An event-level query has no form or item-group sequence:
                // the package writes "0" and the extract exports an empty
                // cell; they are the same absence.
                if matches!(*name, "form_seq" | "item_group_seq")
                    && (want.is_empty() || want == "0")
                    && (got.is_empty() || got == "0")
                {
                    return true;
                }
                got == *want
            });
            let status_ok = side_cell(found, "msg_status") == expected_status;
            if !same || !status_ok {
                out.queries_mismatch += 1;
            }
        }
    }
    // --- attributes --------------------------------------------------------
    let v_attributes = extract_side_rows(extract_dir, "attributes.csv")?;
    let attribute_key = |row: &BTreeMap<String, String>| {
        (
            side_cell(row, "level"),
            side_cell(row, "site"),
            side_cell(row, "subject"),
            side_cell(row, "event_group"),
            side_cell(row, "event_group_seq"),
            side_cell(row, "event"),
            side_cell(row, "form"),
            side_cell(row, "form_seq"),
            side_cell(row, "item_group"),
            side_cell(row, "item_group_seq"),
            side_cell(row, "item"),
            side_cell(row, "attribute"),
        )
    };
    let v_attribute_by_key: BTreeMap<_, _> = v_attributes
        .iter()
        .map(|row| (attribute_key(row), row))
        .collect();
    for directory in &directories {
        for row in package_rows(directory, "attributes.csv")? {
            out.attributes_read += 1;
            let Some(found) = v_attribute_by_key.get(&attribute_key(&row)) else {
                out.attributes_mismatch += 1;
                continue;
            };
            if side_cell(found, "value") != side_cell(&row, "value") {
                out.attributes_mismatch += 1;
            }
        }
    }
    Ok(out)
}

/// Loads a package into the destination and reads it back (GATE 4.5 and
/// GATE 5).
struct LoadOutcome {
    reconciliation: readback::Reconciliation,
    written_casebooks: BTreeSet<String>,
    total_after: usize,
    /// The rows of B left out of the comparison because the destination already
    /// had their casebook.
    collision_rows: u64,
    before: Snapshot,
    after: Snapshot,
    /// What the destination reported per task type and status
    /// (`Query` → `Success`, `Attribute` → `Orphaned`, …).
    load_counts: BTreeMap<String, BTreeMap<String, u64>>,
    /// The forms the destination rejected at load time (`DEST_REJECTED`, the
    /// `Form → Failed` count of the loads).
    dest_rejected: u64,
    /// The rows a load dependency held (`HELD`, `PARENT_NOT_LOADED`).
    held: u64,
    /// The run carries a corrective load and the destination failed none of
    /// the forms it sent: the rows an earlier load of the same run left
    /// rejected or held are loaded (H-250, B_poor's L3, docs/25 §4.4).
    resent_loaded: bool,
    /// The readback of events, queries and attributes.
    side: SideReadback,
}

impl LoadOutcome {
    /// The count of a task type and status in the destination's own report.
    fn loaded(&self, task: &str, status: &str) -> u64 {
        self.load_counts
            .get(task)
            .and_then(|statuses| statuses.get(status))
            .copied()
            .unwrap_or(0)
    }
}

/// Adds the task/status counts of one load answer into the run's totals.
fn add_load_counts(totals: &mut BTreeMap<String, BTreeMap<String, u64>>, answer: &Value) {
    if let Some(counts) = answer.get("counts").and_then(Value::as_object) {
        for (task, statuses) in counts {
            let entry = totals.entry(task.clone()).or_default();
            if let Some(statuses) = statuses.as_object() {
                for (status, value) in statuses {
                    *entry.entry(status.clone()).or_insert(0) += value.as_u64().unwrap_or(0);
                }
            }
        }
    }
}

/// The schema of the load journal.
const LOAD_JOURNAL_SCHEMA: &str = "crucible.load_journal.v1";

/// What a run already did to the destination, so that a verification that is
/// called again **resumes** (docs/04 §5.5).
///
/// The destination commits a load before the run can record it. Without the
/// journal a second call would take the state *after* the load for the state
/// before it: the run's own casebooks would look like casebooks the destination
/// already had, their rows would be held as collisions and nothing would be
/// compared. The journal keeps the snapshot taken before the first load and the
/// answer of every load that finished.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct LoadJournal {
    schema: String,
    /// The digest of the manifest of each package, by load name: a journal
    /// speaks of these packages and no others.
    packages: BTreeMap<String, String>,
    /// The destination before the first load of the run.
    before: Snapshot,
    /// The load that was started and has not answered.
    started: Option<String>,
    /// The answer of each load that finished, by load name.
    answers: BTreeMap<String, Value>,
}

/// The journal of a load and the file it lives in; the rehearsal loads into a
/// fresh copy each time and keeps none.
struct Journal {
    path: Option<PathBuf>,
    record: LoadJournal,
}

impl Journal {
    /// The journal of the rehearsal: it starts from the copy just made.
    fn of_rehearsal(study: &Study, db: &Path, work: &Path) -> Result<Journal> {
        Ok(Journal {
            path: None,
            record: LoadJournal {
                before: snapshot_of(study, db, work, "snapshot_before.json")?,
                ..LoadJournal::default()
            },
        })
    }

    /// The journal of the production load: the one on the disk when the run
    /// already started, or a new one over the destination as it is now.
    fn of_production(
        study: &Study,
        db: &Path,
        work: &Path,
        packages: BTreeMap<String, String>,
    ) -> Result<Journal> {
        let path = work.join("load_journal.json");
        if path.exists() {
            let record: LoadJournal = serde_json::from_slice(
                &std::fs::read(&path).map_err(|_| io("gate55: the load journal cannot be read"))?,
            )
            .map_err(|_| refused_load("the load journal is not readable"))?;
            if record.schema != LOAD_JOURNAL_SCHEMA {
                return Err(refused_load("the load journal has another schema"));
            }
            if record.packages != packages {
                return Err(refused_load(
                    "the load journal speaks of other packages than the ones of the run",
                ));
            }
            if let Some(name) = &record.started {
                return Err(refused_load(&format!(
                    "the load {name} was started and its answer was never recorded: the \
                     destination may hold it, and loading it again would report its rows as \
                     rejected. Read the load report of the destination before going on"
                )));
            }
            return Ok(Journal {
                path: Some(path),
                record,
            });
        }
        let journal = Journal {
            record: LoadJournal {
                schema: LOAD_JOURNAL_SCHEMA.to_string(),
                packages,
                before: snapshot_of(study, db, work, "snapshot_before.json")?,
                started: None,
                answers: BTreeMap::new(),
            },
            path: Some(path),
        };
        journal.save()?;
        Ok(journal)
    }

    fn save(&self) -> Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let value = serde_json::to_value(&self.record)
            .map_err(|_| invalid("gate55: the load journal does not serialise"))?;
        write_json(path, &value).map(|_| ())
    }

    /// Runs one load, or answers what it answered when it already ran. A load
    /// the double **refuses** rolled back, so it leaves no mark.
    fn load(&mut self, study: &Study, name: &str, args: &[&str]) -> Result<Value> {
        if let Some(answer) = self.record.answers.get(name) {
            return Ok(answer.clone());
        }
        self.record.started = Some(name.to_string());
        self.save()?;
        let text = match run_double(study, args) {
            Ok(text) => text,
            Err(error) => {
                self.record.started = None;
                self.save()?;
                return Err(error);
            }
        };
        let answer: Value = serde_json::from_str(&text)
            .map_err(|_| invalid("gate: the loader did not answer JSON"))?;
        self.record.started = None;
        self.record.answers.insert(name.to_string(), answer.clone());
        self.save()?;
        Ok(answer)
    }
}

fn refused_load(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(ReasonCode::PreconditionFailed)
        .with_address(format!("gate55: {what}"))
}

/// The digest of the manifest of each package of a load, by load name.
fn package_digests(
    identity_base: &Path,
    exec: &Option<LoadExecution>,
) -> Result<BTreeMap<String, String>> {
    let digest = |directory: &Path| -> Result<String> {
        let bytes = std::fs::read(directory.join("crucible_manifest.json"))
            .map_err(|_| io("gate55: the manifest of a package cannot be read"))?;
        Ok(Hash::of(&bytes).to_b3())
    };
    match exec {
        Some(exec) => exec
            .loads
            .iter()
            .map(|load| Ok((load.name.clone(), digest(&identity_base.join(&load.name))?)))
            .collect(),
        None => Ok(BTreeMap::from([(
            "single".to_string(),
            digest(identity_base)?,
        )])),
    }
}

/// Loads a package into the destination and reads it back (GATE 4.5 and
/// GATE 5). `keep_cells` keeps the cells of V, which only the closure of
/// GATE 5.5 reads.
#[allow(clippy::too_many_arguments)]
fn load_and_read_back(
    study: &Study,
    state: &Gate3State,
    db: &Path,
    identity_base: &Path,
    work: &Path,
    held_casebooks: &BTreeSet<String>,
    exec: &Option<LoadExecution>,
    journal: &mut Journal,
    keep_cells: bool,
) -> Result<LoadOutcome> {
    // The package is encrypted at rest; the target double reads a plaintext
    // copy that exists only until the side streams are read back.
    let staged = stage_package(study, identity_base)?;
    let identity_base = staged.path();
    let mut load_counts: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    // The forms the corrective loads of the run failed, if it has any.
    let mut corrective_failed: Option<u64> = None;
    match exec {
        Some(exec) => {
            // The loads of the plan, in order: L1 events + DM + VS (with the
            // inject), L2 LB + AE + CM, L3 queries + attributes; or the single
            // corrective load L4 of a child run.
            for load in &exec.loads {
                let directory = identity_base.join(&load.name);
                let mut args: Vec<String> = vec![
                    "load-package".to_string(),
                    directory.to_string_lossy().to_string(),
                    "--db".to_string(),
                    db.to_string_lossy().to_string(),
                    "--rules".to_string(),
                    "on".to_string(),
                ];
                // A corrective load carries the inject only to name the rows
                // it sends; it never passes it to the destination.
                if let (Some(inject), false) = (&load.inject, load.corrective) {
                    args.push("--inject".to_string());
                    args.push(inject.to_string_lossy().to_string());
                }
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let answer = journal.load(study, &load.name, &refs)?;
                if load.corrective {
                    let failed = answer
                        .pointer("/counts/Form/Failed")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    *corrective_failed.get_or_insert(0) += failed;
                }
                add_load_counts(&mut load_counts, &answer);
            }
        }
        None => {
            let answer = journal.load(
                study,
                "single",
                &[
                    "load-package",
                    &identity_base.to_string_lossy(),
                    "--db",
                    &db.to_string_lossy(),
                    "--rules",
                    "on",
                ],
            )?;
            add_load_counts(&mut load_counts, &answer);
        }
    }
    let extract_dir = work.join("extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    run_double(
        study,
        &[
            "extract",
            &db.to_string_lossy(),
            "--out",
            &extract_dir.to_string_lossy(),
        ],
    )?;
    // Whatever happens next, the extract does not stay in clear.
    let _extract_guard = SealOnDrop(extract_dir.clone());
    let files = extract_files(&extract_dir)?;
    let before_keys = journal.record.before.keys.clone();
    let side = read_back_side_streams(identity_base, exec, &extract_dir, &before_keys)?;
    drop(staged);
    let after = snapshot_of(study, db, work, "snapshot_after.json")?;
    // The casebooks the package **declares** it writes: the keys of B and of
    // the event table, less the casebooks whose rows the package held with
    // `DEST_COLLISION` (the destination's own casebook is the record and is
    // never overwritten). A resident run writes into casebooks that already
    // exist, so "the keys that appeared" is not the set (H-253).
    let casebook_of = |row: &transform::BRow| format!("{}|{}", row.key.site, row.key.subject);
    let declared: BTreeSet<String> = state
        .outcomes
        .iter()
        .flat_map(|outcome| outcome.rows.iter())
        .filter(|row| !held_casebooks.contains(&casebook_of(row)))
        .map(casebook_of)
        .chain(
            state
                .events
                .all()
                .iter()
                .map(|instance| format!("{}|{}", instance.site, instance.subject))
                .filter(|casebook| !held_casebooks.contains(casebook)),
        )
        .collect();
    let written: BTreeSet<String> = declared.intersection(&after.keys).cloned().collect();

    let design_bytes = std::fs::read(study.current_design_path()?)
        .map_err(|_| io("gate: the design file cannot be read"))?;
    let rule_catalog = readback::catalog_of_cde(&design_bytes)
        .map_err(|_| invalid("gate: the design rules cannot be read"))?;
    // The rows of B the package carried, by reference: a run of ten million
    // values must not hold two copies of B (C_massive). The rows the plan left
    // pending — the forms the destination rejected and the held item groups —
    // are not in the destination yet and are not compared: they are counted as
    // `DEST_REJECTED` and `HELD` (a corrective run compares every row).
    let pending: BTreeSet<String> = match exec {
        Some(exec) => exec.pending(),
        None => BTreeSet::new(),
    };
    let carried: Vec<&transform::BRow> = state
        .outcomes
        .iter()
        .flat_map(|outcome| outcome.rows.iter())
        .filter(|row| !held_casebooks.contains(&casebook_of(row)) && !pending.contains(&row.b_id))
        .collect();
    let contract = contract_view(study, &state.design)?;
    // The extract is streamed row by row. The cells of the closure A -> B -> V
    // are kept only where the closure is computed: the rehearsal compares the
    // values and counts, and a run of ten million cells must not hold them
    // twice (block 20b).
    let errors: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
    let topup_casebooks = topup_casebooks(&written, &journal.record.before.keys, &carried);
    let reconciliation = readback::reconcile_rows(
        &state.design,
        &contract,
        &carried,
        stream_extract(files, &errors),
        &written,
        &topup_casebooks,
        &rule_catalog,
        keep_cells,
    );
    // The extract the double wrote holds the values of V: it is encrypted in
    // place as soon as it is read back.
    seal_tree_of_extract(&extract_dir)?;
    if let Some(error) = errors.borrow().first() {
        return Err(invalid(&format!(
            "gate: the extract of the destination: {error}"
        )));
    }
    // A corrective load of the same run sends exactly the rows the earlier
    // loads left rejected or held (H-250): when the destination failed none of
    // them, nothing is rejected at the end.
    let resent_loaded = corrective_failed == Some(0);
    let dest_rejected = if resent_loaded {
        0
    } else {
        load_counts
            .get("Form")
            .and_then(|statuses| statuses.get("Failed"))
            .copied()
            .unwrap_or(0)
    };
    // A corrective run loads the rows its parent held: nothing is held after
    // it (docs/22 §6.2 criterion 5, H-250).
    let held = match exec {
        Some(exec) if !exec.corrective() => exec.held.len() as u64,
        _ => 0,
    };
    Ok(LoadOutcome {
        reconciliation,
        written_casebooks: written,
        total_after: after.keys.len(),
        collision_rows: state
            .outcomes
            .iter()
            .flat_map(|outcome| outcome.rows.iter())
            .filter(|row| {
                held_casebooks.contains(&casebook_of(row)) && !pending.contains(&row.b_id)
            })
            .count() as u64,
        before: journal.record.before.clone(),
        after,
        load_counts,
        dest_rejected,
        held,
        resent_loaded,
        side,
    })
}

/// Encrypts a readback extract when dropped, so an early error does not leave
/// it in clear.
struct SealOnDrop(PathBuf);

impl Drop for SealOnDrop {
    fn drop(&mut self) {
        let _ = seal_tree_of_extract(&self.0);
    }
}

/// Encrypts in place every file of the readback extract (docs/14 §4.1).
fn seal_tree_of_extract(extract_dir: &Path) -> Result<u64> {
    crucible_pipeline::atrest::seal_tree(extract_dir, &|_| false)
        .map_err(|error| error.with_address("gate: the readback extract cannot be encrypted"))
}

/// The casebooks the destination already had and this run only topped up with
/// supplemental forms (H-266): their site forms are not part of B, and the
/// reconciliation counts them as only in V.
///
/// Having been there before is not enough. Every casebook of a corrective child
/// was written by its parent, and B holds its site forms: those are compared.
fn topup_casebooks(
    written: &BTreeSet<String>,
    before: &BTreeSet<String>,
    carried: &[&transform::BRow],
) -> BTreeSet<String> {
    let with_site_forms: BTreeSet<String> = carried
        .iter()
        .filter(|row| !row.key.form.ends_with("SUPP"))
        .map(|row| format!("{}|{}", row.key.site, row.key.subject))
        .collect();
    written
        .intersection(before)
        .filter(|casebook| !with_site_forms.contains(*casebook))
        .cloned()
        .collect()
}

/// GATE 4.5: the rehearsal in `identity_test` (docs/04 GATE 4.5).
pub fn gate45(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Checked, "GATE 4.5")?;
    let state = gate3_sealed(study)?;
    let work = study.run_dir.join("rehearsal");
    std::fs::create_dir_all(&work).map_err(|_| io("gate45: the rehearsal directory"))?;
    // `identity_test` is a **second destination**: the rehearsal loads into a
    // copy of the production target, never into it (docs/04 GATE 4.5).
    let db = work.join("vault.db");
    let _ = std::fs::remove_file(&db);
    std::fs::copy(study.target_db()?, &db).map_err(|_| io("gate45: the rehearsal target"))?;
    let mut journal = Journal::of_rehearsal(study, &db, &work)?;
    let existing = journal.record.before.keys.clone();
    let package_dir = study.run_dir.join("package").join("test");
    let exec = load_execution(study, &state)?;
    let held_casebooks = collision_casebooks(&exec, &existing, &state.outcomes);
    let outcome = load_and_read_back(
        study,
        &state,
        &db,
        &package_dir,
        &work,
        &held_casebooks,
        &exec,
        &mut journal,
        // The rehearsal compares the values and counts; the closure A -> B -> V
        // is computed in GATE 5.5, so the cells are not kept here.
        false,
    )?;

    let mut artifacts = Artifacts::default();
    artifacts.count("casebooks_before", existing.len() as u64);
    artifacts.count("casebooks_written", outcome.written_casebooks.len() as u64);
    artifacts.count("casebooks_after", outcome.total_after as u64);
    artifacts.digest(
        "casebook_version_before",
        outcome.before.casebook_version.clone(),
    );
    artifacts.digest(
        "casebook_version_after",
        outcome.after.casebook_version.clone(),
    );
    artifacts.digest("snapshot_root_before", outcome.before.root.clone());
    artifacts.digest("snapshot_root_after", outcome.after.root.clone());
    // The non-regression check of the resident run (H-253): a casebook the run
    // did not write must keep its hash.
    let changed: Vec<&String> = outcome
        .before
        .hashes
        .iter()
        .filter(|(key, hash)| {
            !outcome.written_casebooks.contains(*key)
                && outcome.after.hashes.get(*key) != Some(*hash)
        })
        .map(|(key, _)| key)
        .collect();
    artifacts.count("preexisting_changed", changed.len() as u64);
    for key in &changed {
        artifacts.digest(format!("preexisting_changed:{key}"), "");
    }
    if !changed.is_empty() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate45: {} casebooks the run did not write changed their hash",
                changed.len()
            )));
    }
    artifacts.count("equal", outcome.reconciliation.equal);
    artifacts.count("units_equal", outcome.reconciliation.units_equal);
    artifacts.count("readback_mismatch", outcome.reconciliation.mismatches);
    artifacts.count("rule_effect", outcome.reconciliation.rule_effects);
    artifacts.count(
        "derived_only_in_v",
        outcome.reconciliation.derived_only_in_v,
    );
    artifacts.count("only_in_v_values", outcome.reconciliation.only_in_v_values);
    artifacts.count("dest_rejected", outcome.dest_rejected);
    artifacts.count("held", outcome.held);
    // The side streams are read back from the extract of the destination,
    // never taken from the loader's own counts (second audit item 4).
    artifacts.count("queries_carried", outcome.side.queries_read);
    artifacts.count("queries_read", outcome.side.queries_read);
    artifacts.count("queries_readback_mismatch", outcome.side.queries_mismatch);
    artifacts.count("queries_orphaned_readback", outcome.side.queries_orphaned);
    artifacts.count("queries_rejected", outcome.loaded("Query", "Failed"));
    artifacts.count("queries_orphaned_in_v", outcome.loaded("Query", "Orphaned"));
    artifacts.count("attribute_rows", outcome.side.attributes_read);
    artifacts.count("attributes_read", outcome.side.attributes_read);
    artifacts.count(
        "attributes_readback_mismatch",
        outcome.side.attributes_mismatch,
    );
    artifacts.count("events_read", outcome.side.events_read);
    artifacts.count("events_readback_mismatch", outcome.side.events_mismatch);
    artifacts.count("attributes_rejected", outcome.loaded("Attribute", "Failed"));
    artifacts.count(
        "attributes_orphaned_in_v",
        outcome.loaded("Attribute", "Orphaned"),
    );
    artifacts.count("missing_in_v", outcome.reconciliation.missing_in_v);
    artifacts.count("unexpected_in_v", outcome.reconciliation.unexpected_in_v);
    if !outcome.reconciliation.clean() || !outcome.side.clean() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate45: the rehearsal does not read back clean: {} mismatches, {} missing, {} unexpected, {} side mismatches",
                outcome.reconciliation.mismatches,
                outcome.reconciliation.missing_in_v,
                outcome.reconciliation.unexpected_in_v,
                outcome.side.events_mismatch
                    + outcome.side.queries_mismatch
                    + outcome.side.attributes_mismatch
            )));
    }
    machine.advance(
        Stage::Rehearsed,
        "GATE 4.5",
        actor,
        artifacts.clone(),
        "the rehearsal in identity_test read back clean",
    )?;
    Ok(artifacts)
}

/// The account an act names, in the document or in its sealed content.
fn signer_of(act: &Value) -> Option<&str> {
    act.get("actor")
        .or_else(|| act.get("content").and_then(|content| content.get("actor")))
        .and_then(Value::as_str)
}

/// Sign-off 2: Release signs the evidence (docs/04 §4.5, docs/22 §8.4).
///
/// What it approves is the **sealed tranche set** GATE 3 wrote: the root of
/// that set is the `signoff2_root` the production package carries (docs/20
/// §11.4, §3.5).
pub fn signoff2(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Rehearsed, "SIGNOFF_2")?;
    let mut artifacts = Artifacts::default();
    // Nothing of A may wait for a person when the set to load is signed
    // (docs/04 §4.5.1; H-100, H-249, H-250).
    let sealed = |name: &str| {
        machine
            .artifacts_of(Stage::Transformed)
            .and_then(|artifacts| artifacts.count_of(name))
            .ok_or_else(|| {
                invalid("signoff2: GATE 3 recorded no count of the rows it held; run it again")
            })
    };
    let decisions = crate::decisions::load(&study.run_dir)?;
    crate::open_items::collect(
        sealed("held_rows")? + sealed("event_rows_without_event")?,
        sealed("undecided_soft_rows")?,
        &undecided_columns(study, machine)?,
        &decisions,
    )
    .refuse()?;
    // A decision that changes B and came after GATE 3 is not in the set that
    // would be signed.
    let transformed = machine
        .artifacts_of(Stage::Transformed)
        .and_then(|artifacts| artifacts.digest_of("decisions_applied"));
    if transformed != Some(decisions.applied_digest()?.as_str()) {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(
                "signoff2: decisions were recorded after GATE 3 and B does not hold them; run \
                 GATE 3 again",
            ));
    }
    let decisions_hash = crate::decisions::digest(&study.run_dir)?;
    artifacts.digest("decisions_hash", decisions_hash.clone());
    artifacts.count("pending_decision", 0);
    let set: Value = serde_json::from_str(
        &std::fs::read_to_string(study.run_dir.join("b").join("tranches.json"))
            .map_err(|_| io("signoff2: the sealed tranche set cannot be read"))?,
    )
    .map_err(|_| invalid("signoff2: the sealed tranche set is not JSON"))?;
    let root = set
        .get("root")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("signoff2: the sealed tranche set has no root"))?
        .to_string();
    let tranches = set
        .get("tranches")
        .and_then(Value::as_array)
        .map(|entries| entries.len() as u64)
        .unwrap_or(0);
    artifacts.digest("tranche_set_root", root.clone());
    artifacts.count("tranches", tranches);
    // The B ↔ A closure of docs/04 §4.9 that GATE 4 computed: sign-off 2 signs
    // it (H-251), and the close act carries the hash that was signed (D-234).
    let lineage_root_ab = machine
        .artifacts
        .get("CHECKED")
        .and_then(|checked| checked.digest_of("lineage_root_ab"))
        .ok_or_else(|| {
            invalid("signoff2: GATE 4 did not compute the B ↔ A closure (docs/04 §4.9)")
        })?
        .to_string();
    artifacts.digest("lineage_root_ab", lineage_root_ab.clone());
    // One account may hold both roles; the signature then says so, in the
    // document that is signed, and nobody has to find it in the chain.
    let same_actor = std::fs::read(study.run_dir.join("signoff1.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|first| signer_of(&first) == Some(actor));
    artifacts.file(
        "signoff2.json",
        write_json(
            &study.run_dir.join("signoff2.json"),
            &json!({
                "gate": 4,
                "actor": actor,
                "tranche_set_root": root,
                "tranches": tranches,
                "decisions_hash": decisions_hash,
                "lineage_root_ab": lineage_root_ab,
                "same_actor_as_signoff1": same_actor,
            }),
        )?,
    );
    machine.advance(
        Stage::SignedOff2,
        "SIGNOFF_2",
        actor,
        artifacts.clone(),
        "sign-off 2 over the evidence of the rehearsal",
    )?;
    Ok(artifacts)
}

/// The cutover record and the go/no-go (docs/22 §9).
///
/// The complete `crucible.cutover.v1` record is assembled **here**, from the
/// run's own evidence and the declarations the host passes (docs/22 §9,
/// H-189): the freeze reference of A, the source fingerprint event, the load
/// window and its measured throughput, the calendar check, the access control
/// of the destination, the rollback criteria, the checklist and the
/// communications log. The document is validated against
/// `schemas/cutover.v1.json` **before** it is written and signed. A NO-GO
/// decision stops the run here.
pub fn cutover(
    study: &Study,
    machine: &mut RunMachine,
    actor: &str,
    declarations: &CutoverDeclarations,
) -> Result<Artifacts> {
    machine.require(Stage::SignedOff2, "CUTOVER")?;
    // The measured throughput of the rehearsal is what the estimate is built
    // from (docs/22 §9.5): it is read from the artifacts, never invented.
    let measured_records_per_hour = declarations.measured_records_per_hour;
    let load_window = LoadWindow {
        planned_hours: declarations.planned_hours(),
        measured_records_per_hour,
        measured_api_hours: declarations.measured_api_hours.clone(),
    };
    let record = CutoverRecord {
        schema: crucible_core::cutover::CUTOVER_SCHEMA.to_string(),
        project_id: machine.project_id.clone(),
        run_id: machine.run_id.clone(),
        approval_gate4: declarations.approval_gate4.clone(),
        source_freeze_ref: CutoverFreezeRef {
            declared_by: declarations.freeze_declared_by.clone(),
            reference: declarations.freeze_reference.clone(),
        },
        portfolio_wave: declarations.portfolio_wave.clone(),
        final_extract_hash: machine.extract_hash.clone(),
        source_fingerprint_event: declarations.source_fingerprint_event.clone(),
        load_window,
        calendar_check: CalendarCheck {
            general_release_conflict: declarations.general_release_conflict,
        },
        destination_access_control: declarations.access_control.clone(),
        rollback_criteria: declarations.rollback_criteria.clone(),
        checklist: declarations.checklist.clone(),
        communications_log: declarations.communications_log.clone(),
        decision: if declarations.go { "GO" } else { "NO_GO" }.to_string(),
        signature: None,
    };
    // Both the engine's own checks and the schema, before the first signature
    // (docs/20 preamble, docs/22 §9.4).
    record.check()?;
    record.validate_against_schema()?;
    let mut artifacts = Artifacts::default();
    artifacts.file(
        "cutover.json",
        write_json(&study.run_dir.join("cutover.json"), &record.to_value()?)?,
    );
    artifacts.digest("cutover_decision", record.decision.clone());
    artifacts.digest("cutover_approval_gate4", record.approval_gate4.clone());
    artifacts.digest(
        "cutover_source_fingerprint",
        record.source_fingerprint_event.clone(),
    );
    if !record.is_go() {
        // A NO_GO is recorded and signed, and the run does not advance.
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(
                "cutover: the go/no-go is NO-GO; the run does not advance and a new record is needed for a later window",
            ));
    }
    machine.advance(
        Stage::Cutover,
        "GO_NO_GO_RECORDED",
        actor,
        artifacts.clone(),
        "the cutover record and its go decision are recorded and signed",
    )?;
    Ok(artifacts)
}

/// The declarations a cutover record is built from (docs/22 §9.3–§9.10).
#[derive(Debug, Clone, Default)]
pub struct CutoverDeclarations {
    /// The event of the GATE 4 approval (sign-off 2).
    pub approval_gate4: String,
    /// The event of the source fingerprint check.
    pub source_fingerprint_event: String,
    /// Who declared the freeze of A.
    pub freeze_declared_by: String,
    /// The reference of the freeze declaration.
    pub freeze_reference: String,
    /// The start of the declared window.
    pub window_from: String,
    /// The end of the declared window.
    pub window_to: String,
    /// Records per hour measured in the rehearsal.
    pub measured_records_per_hour: u64,
    /// Hours of API time measured in the rehearsal.
    pub measured_api_hours: String,
    /// `true` when the window falls in Vault General Release week.
    pub general_release_conflict: bool,
    /// The access control the destination owner declared.
    pub access_control: Option<String>,
    /// The agreed rollback criteria.
    pub rollback_criteria: Option<String>,
    /// The checklist of docs/22 §9.3.
    pub checklist: Vec<ChecklistItem>,
    /// The communications log so far.
    pub communications_log: Vec<String>,
    /// The wave of the portfolio, when the study is in one.
    pub portfolio_wave: Option<String>,
    /// `true` for a GO.
    pub go: bool,
}

impl CutoverDeclarations {
    /// The hours of the declared window, from its two instants.
    ///
    /// A window that cannot be read as `YYYY-MM-DDTHH:MM:SSZ` has no hours and
    /// the record refuses it ([`CutoverRecord::check`]): a window is a
    /// declaration, never a guess.
    pub fn planned_hours(&self) -> u64 {
        match (
            instant_secs(&self.window_from),
            instant_secs(&self.window_to),
        ) {
            (Some(from), Some(to)) if to > from => ((to - from) / 3_600) as u64,
            _ => 0,
        }
    }
}

/// The seconds of a `YYYY-MM-DDTHH:MM:SSZ` instant, when the text is one.
fn instant_secs(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> { text.get(from..to)?.parse().ok() };
    let year = number(0, 4)?;
    let month = number(5, 7)?;
    let day = number(8, 10)?;
    let hour = number(11, 13)?;
    let minute = number(14, 16)?;
    let second = number(17, 19)?;
    let days = crucible_core::timefmt::days_from_civil(year, month as u32, day as u32);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// GATE 5: the production package and its load (docs/04 GATE 5).
pub fn gate5(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Cutover, "GATE 5")?;
    let state = gate3_sealed(study)?;
    let work = study.run_dir.join("load");
    std::fs::create_dir_all(&work).map_err(|_| io("gate5: the load directory"))?;
    let db = study.target_db()?;
    let existing = existing_casebooks(study, &db, &work)?;
    let directory = study.run_dir.join("package").join("prod");
    let _ = std::fs::remove_dir_all(&directory);
    let side = side_of(study, &state)?;
    let exec = load_execution(study, &state)?;
    let packages = write_packages(
        study, &state, machine, &side, "prod", &directory, &existing, &exec,
    )?;
    let written = packages
        .first()
        .map(|(_, written)| written.clone())
        .ok_or_else(|| invalid("gate5: the package is empty"))?;
    let mut package_files = 0u64;
    let mut collisions = 0u64;
    for (name, package) in &packages {
        if !package.manifest.lint.passes() {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "gate5: the load package {name} does not pass its lint"
                )));
        }
        package_files += package.manifest.files.len() as u64;
        collisions += package.collisions.len() as u64;
    }
    let mut artifacts = Artifacts::default();
    artifacts.count("package_queries", side.counts.queries_carried);
    artifacts.count("package_query_messages", side.counts.query_messages);
    artifacts.count(
        "queries_not_transferable",
        side.counts.queries_not_transferable,
    );
    artifacts.count("queries_orphaned", side.counts.queries_orphaned);
    artifacts.count("package_attributes", side.counts.attribute_rows);
    artifacts.count("signatures", side.counts.signatures);
    artifacts.count("attributes_orphaned", side.counts.attributes_orphaned);
    artifacts.digest("package_files_root", written.manifest.files_root.clone());
    artifacts.count("collisions", collisions);
    artifacts.count("package_files", package_files);
    // A run whose every load is corrective sends exactly what its parent could
    // not (docs/22 §6.2): the close act merges it by H-181.
    artifacts.count(
        "corrective_load",
        if exec.as_ref().is_some_and(|exec| exec.only_corrective()) {
            1
        } else {
            0
        },
    );
    machine.advance(
        Stage::Loaded,
        "GATE 5",
        actor,
        artifacts.clone(),
        "the load package is written",
    )?;
    Ok(artifacts)
}

/// Records the rows of one pair in the artifacts of GATE 5.5.
fn record_pair_rows(artifacts: &mut Artifacts, pair: &str, rows: &final_status::PairRows) {
    artifacts.count(format!("row_a:{pair}"), rows.a_rows);
    artifacts.count(format!("row_b:{pair}"), rows.b_rows);
    artifacts.count(format!("row_held:{pair}"), rows.held);
    artifacts.count(format!("row_rejected:{pair}"), rows.dest_rejected);
    artifacts.count(format!("row_held3:{pair}"), rows.held_in_gate3);
    artifacts.count(format!("row_noinfo:{pair}"), rows.no_information);
    artifacts.count(format!("row_declined:{pair}"), rows.sponsor_declined);
    artifacts.count(format!("row_created:{pair}"), rows.created);
    artifacts.count(format!("row_updated:{pair}"), rows.updated);
    artifacts.count(format!("row_unchanged:{pair}"), rows.unchanged);
    artifacts.count(format!("row_collision:{pair}"), rows.collision);
    artifacts.count(format!("row_supplemental:{pair}"), rows.supplemental);
}

/// GATE 5.5: the value-level readback and the closure A→B→V (docs/04
/// GATE 5.5, docs/22 §3.4).
pub fn gate55(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Loaded, "GATE 5.5")?;
    let state = gate3_sealed(study)?;
    let work = study.run_dir.join("readback");
    std::fs::create_dir_all(&work).map_err(|_| io("gate55: the readback directory"))?;
    let db = study.target_db()?;
    let package_dir = study.run_dir.join("package").join("prod");
    let exec = load_execution(study, &state)?;
    let mut journal =
        Journal::of_production(study, &db, &work, package_digests(&package_dir, &exec)?)?;
    let existing = journal.record.before.keys.clone();
    let held_casebooks = collision_casebooks(&exec, &existing, &state.outcomes);
    let load = load_and_read_back(
        study,
        &state,
        &db,
        &package_dir,
        &work,
        &held_casebooks,
        &exec,
        &mut journal,
        // GATE 5.5 closes the lineage A -> B -> V with the cells of V.
        true,
    )?;

    // A row is left out of the comparison only when the **package** held it: if
    // the verification leaves out more rows than GATE 5 did, it would close
    // without having compared them.
    let held_by_package = machine
        .artifacts
        .get("LOADED")
        .and_then(|loaded| loaded.count_of("collisions"))
        .unwrap_or(0);
    if load.collision_rows > held_by_package {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate55: {} rows would be left out of the comparison as collisions and the \
                 package held {held_by_package}",
                load.collision_rows
            )));
    }

    let mut artifacts = Artifacts::default();
    artifacts.count("casebooks_written", load.written_casebooks.len() as u64);
    artifacts.count("casebooks_before", existing.len() as u64);
    artifacts.count("casebooks_after", load.total_after as u64);
    artifacts.digest(
        "casebook_version_before",
        load.before.casebook_version.clone(),
    );
    artifacts.digest(
        "casebook_version_after",
        load.after.casebook_version.clone(),
    );
    artifacts.digest("snapshot_root_before", load.before.root.clone());
    artifacts.digest("snapshot_root_after", load.after.root.clone());
    let changed: Vec<&String> = load
        .before
        .hashes
        .iter()
        .filter(|(key, hash)| {
            !load.written_casebooks.contains(*key) && load.after.hashes.get(*key) != Some(*hash)
        })
        .map(|(key, _)| key)
        .collect();
    artifacts.count("preexisting_changed", changed.len() as u64);
    if !changed.is_empty() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate55: {} casebooks the run did not write changed their hash",
                changed.len()
            )));
    }
    artifacts.count("equal", load.reconciliation.equal);
    artifacts.count("units_equal", load.reconciliation.units_equal);
    artifacts.count("readback_mismatch", load.reconciliation.mismatches);
    artifacts.count("rule_effect", load.reconciliation.rule_effects);
    artifacts.count("derived_only_in_v", load.reconciliation.derived_only_in_v);
    artifacts.count("only_in_v_values", load.reconciliation.only_in_v_values);
    artifacts.count("dest_rejected", load.dest_rejected);
    artifacts.count("held", load.held);
    // The threads the migration **carries** (docs/23 §6.3): the figure is the
    // one GATE 4 counted when it wrote the package, not the destination's
    // `Success` count. A thread on an object the destination cannot place — a
    // form the plan does not write (C_massive's `SV`), an item group the load
    // held — is still carried by the migration, and the destination lists it as
    // its own `Orphaned` (IMPLEMENTATION_NOTES.md D-218).
    let carried_queries = machine
        .artifacts
        .get("CHECKED")
        .and_then(|checked| checked.count_of("package_queries"))
        .unwrap_or(load.side.queries_read);
    artifacts.count("queries_carried", carried_queries);
    artifacts.count("queries_read", load.side.queries_read);
    artifacts.count("queries_readback_mismatch", load.side.queries_mismatch);
    artifacts.count("queries_orphaned_readback", load.side.queries_orphaned);
    artifacts.count("queries_rejected", load.loaded("Query", "Failed"));
    artifacts.count("queries_orphaned_in_v", load.loaded("Query", "Orphaned"));
    artifacts.count("attribute_rows", load.side.attributes_read);
    artifacts.count("attributes_read", load.side.attributes_read);
    artifacts.count(
        "attributes_readback_mismatch",
        load.side.attributes_mismatch,
    );
    artifacts.count("events_read", load.side.events_read);
    artifacts.count("events_readback_mismatch", load.side.events_mismatch);
    artifacts.count("attributes_rejected", load.loaded("Attribute", "Failed"));
    artifacts.count(
        "attributes_orphaned_in_v",
        load.loaded("Attribute", "Orphaned"),
    );
    artifacts.count("missing_in_v", load.reconciliation.missing_in_v);
    artifacts.count("unexpected_in_v", load.reconciliation.unexpected_in_v);
    if !load.reconciliation.clean() || !load.side.clean() {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate55: the readback from the simulated vault (vaultsim) does not close ({} events, {} queries, {} attributes differ)",
                load.side.events_mismatch,
                load.side.queries_mismatch,
                load.side.attributes_mismatch
            )));
    }

    // The rows of each pair, settled by what the destination **confirmed**
    // (docs/22 §6.3, block 22b): the before/after snapshots say whether the
    // casebook is new, changed or untouched, and the rows of a casebook the run
    // did not write are `ARCHIVED_ONLY` and never `LOADED` (BP-31).
    let settled = settled_rows(
        &state,
        &load.before.hashes,
        &load.after.hashes,
        &load.written_casebooks,
        &exec,
        load.resent_loaded,
    )?;
    for (pair, rows) in &settled {
        record_pair_rows(&mut artifacts, pair, rows);
    }

    // The closure A -> B -> V, pair by pair: every cell of A has an outcome and
    // every value of B is read back (docs/04 §5.13).
    let contract_hash = state
        .design
        .contract_hash(&study.api_version("prod"))
        .map_err(|error| error.with_address("gate55: the contract hash"))?
        .to_b3();
    let mut total_a = 0u64;
    let mut total_b = 0u64;
    let mut roots: Vec<String> = Vec::new();
    for (index, pair_name) in state.compiled.order.iter().enumerate() {
        let pair = state
            .compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate55: a pair of the plan is not compiled"))?;
        let object = study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
            .ok_or_else(|| invalid("gate55: an object of the plan is not in the extract"))?;
        let columns: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let letters: BTreeMap<String, String> = object
            .columns
            .iter()
            .map(|column| (column.name.clone(), column.letter.clone()))
            .collect();
        let consumed: BTreeSet<String> = pair
            .columns
            .iter()
            .flat_map(|column| column.sources.iter().cloned())
            .collect();
        let outcome = &state.outcomes[index];
        // The coverage of the pair is what GATE 4 checked; the closure reads
        // the same `consumed` set.
        let origins = coverage::origins_of_pair(pair);
        coverage::coverage_of(outcome, object.rows, &columns, &consumed, &origins)
            .map_err(|error| invalid(&format!("gate55: coverage of {pair_name}: {error:?}")))?;
        // The digests of the cells of A, per column in `row_ordinal` order: the
        // closure reads them by address and never materializes a map of every
        // cell of the pair (block 20b).
        let mut value_digests: BTreeMap<String, Vec<Option<Hash>>> = columns
            .iter()
            .map(|column| (column.clone(), vec![None; object.rows as usize]))
            .collect();
        let mut walk = crucible_pipeline::gate2::read::RowWalk::new(&study.extract_dir, object);
        while let Some(row) = walk.next_row()? {
            for (ordinal, cell) in row.cells.iter().enumerate() {
                let Some(column) = object.columns.get(ordinal) else {
                    continue;
                };
                if let Some(digests) = value_digests.get_mut(&column.name) {
                    if let Some(slot) = digests.get_mut(row.row_ordinal as usize) {
                        *slot = Some(Hash::of(&crucible_core::canonical::raw_encode(cell)));
                    }
                }
            }
        }
        let mut sources_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for column in &pair.columns {
            for target in &column.targets {
                let name = target.strip_suffix(":unit").unwrap_or(target).to_string();
                let entry = sources_of.entry(name).or_default();
                for source in &column.sources {
                    let bare = source.rsplit('.').next().unwrap_or(source).to_string();
                    if !entry.contains(&bare) {
                        entry.push(bare);
                    }
                }
            }
        }
        let prefix = format!("{}#{}:", pair.target, pair.table);
        // The cells of V are iterated, never copied: C_massive compares 10.8 M
        // cells and the copy of one pair's worth is gigabytes (D-217).
        let v_cells = load.reconciliation.cells.iter_of(&prefix);
        // The closure is **streamed**: the leaves go into the Merkle tree one
        // at a time, so a pair of millions of cells costs no more memory than
        // the digests of its cells (block 20b).
        let manifest = lineage::close_abv_streamed(
            &machine.project_id,
            &machine.run_id,
            &state.compiled.plan_hash.to_b3(),
            &contract_hash,
            &object.name,
            object.rows,
            &columns,
            &letters,
            &consumed,
            &sources_of,
            &value_digests,
            outcome,
            v_cells,
            json!({
                "equal": load.reconciliation.equal,
                "mismatch": load.reconciliation.mismatches,
                "rule_effect": load.reconciliation.rule_effects,
                "derived_only_in_v": load.reconciliation.derived_only_in_v,
            }),
        )
        .map_err(|error| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!("gate55: the closure of {pair_name}: {error:?}"))
        })?;
        total_a += manifest.cells.a;
        total_b += manifest.cells.b;
        roots.push(manifest.root.clone());
        artifacts.digest(format!("lineage_root_abv:{pair_name}"), manifest.root);
    }
    artifacts.count("lineage_a_cells", total_a);
    artifacts.count("lineage_b_cells", total_b);
    artifacts.count("unexplained_abv", 0);
    artifacts.digest(
        "lineage_root_abv",
        lineage::merkle_root(
            &roots
                .iter()
                .map(|root| Hash::from_b3(root).unwrap_or_else(|_| Hash::of(root.as_bytes())))
                .collect::<Vec<_>>(),
        )
        .to_b3(),
    );

    machine.advance(
        Stage::Verified,
        "GATE 5.5",
        actor,
        artifacts.clone(),
        "the readback from the simulated vault (vaultsim) closes and the lineage A -> B -> V has no unexplained cell",
    )?;
    Ok(artifacts)
}

/// The final report and its signature (docs/22 §2.2).
pub fn report(study: &Study, machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Verified, "REPORT")?;
    let mut artifacts = Artifacts::default();
    let mut document = serde_json::Map::new();
    document.insert("run".to_string(), json!(machine.run_id));
    document.insert("project".to_string(), json!(machine.project_id));
    document.insert("extract".to_string(), json!(machine.extract_hash));
    let mut stages = serde_json::Map::new();
    for (stage, values) in &machine.artifacts {
        stages.insert(stage.clone(), json!(values));
    }
    document.insert("stages".to_string(), serde_json::Value::Object(stages));
    artifacts.file(
        "report.json",
        write_json(
            &study.run_dir.join("report.json"),
            &serde_json::Value::Object(document),
        )?,
    );
    machine.advance(
        Stage::Reported,
        "REPORT_SIGNED",
        actor,
        artifacts.clone(),
        "the final report is signed",
    )?;
    Ok(artifacts)
}

/// The file of the run directory with what the side streams left behind.
const CARRY_FILE: &str = "side_streams.json";

/// Reads it back, checked against the digest GATE 4 recorded.
fn carry_record(study: &Study, machine: &RunMachine) -> Result<crate::sidestreams::CarryRecord> {
    let recorded = machine
        .artifacts_of(Stage::Checked)
        .and_then(|artifacts| artifacts.files.get(CARRY_FILE))
        .ok_or_else(|| {
            invalid(
                "close: GATE 4 recorded nothing of the side streams; the run is of an older build",
            )
        })?;
    let bytes = std::fs::read(study.run_dir.join(CARRY_FILE))
        .map_err(|_| io("close: the record of the side streams cannot be read"))?;
    if Hash::of(&bytes).to_b3() != *recorded {
        return Err(invalid(
            "close: the record of the side streams is not the one GATE 4 wrote",
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("close: the record of the side streams is not readable"))
}

/// What the close reads from the run: the contract of the package, what the
/// side streams left behind and the join index of the archive.
#[derive(Debug)]
pub struct CloseEvidence {
    /// The contract hash of the production package (docs/23 §3.1), read from
    /// the design the run sealed in GATE 3.
    pub contract_hash: String,
    /// What the side streams left behind.
    pub carry: crate::sidestreams::CarryRecord,
    /// The columns a proof leaves out of the datasets that have no pair.
    pub proven_outside_plan: Vec<crucible_pipeline::gate2::build::DroppedOutsidePlan>,
    /// The join index: one line per row of B.
    pub join_index: String,
    /// The lines of the join index, without the header.
    pub joined_rows: u64,
    /// The rows of B whose source names no record id.
    pub unjoined: u64,
}

/// The columns of the join index: the legacy identity of a row of B, its row
/// in the extract and its key in the target (docs/20 §11.2).
pub const JOIN_INDEX_COLUMNS: [&str; 19] = [
    "RECORDID",
    "SUBJECT",
    "EVENTOID",
    "EVENTSEQ",
    "FORMOID",
    "FORMSEQ",
    "IGOID",
    "IGSEQ",
    "OBJECT",
    "ROW",
    "SITE",
    "TARGET_SUBJECT",
    "EVENT_GROUP",
    "EVENT_GROUP_SEQ",
    "EVENT",
    "FORM",
    "FORM_SEQ",
    "ITEM_GROUP",
    "ITEM_GROUP_SEQ",
];

/// A cell of a CSV file, quoted when it has to be (RFC 4180).
fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// Builds it. B is read once for the three of them.
pub fn close_evidence(
    study: &Study,
    machine: &RunMachine,
    identity: &str,
) -> Result<CloseEvidence> {
    let carry = carry_record(study, machine)?;
    let state = gate3_sealed(study)?;
    let contract_hash = state
        .design
        .contract_hash(&study.api_version(identity))
        .map_err(|error| error.with_address("close: the contract hash"))?
        .to_b3();
    let mut join_index = JOIN_INDEX_COLUMNS.join(",");
    join_index.push('\n');
    let mut joined_rows = 0u64;
    let mut unjoined = 0u64;
    for row in state.outcomes.iter().flat_map(|outcome| &outcome.rows) {
        let legacy = |name: &str| csv_cell(row.shadow.get(name).unwrap_or(""));
        let record_id = legacy("__legacy_record_id");
        unjoined += u64::from(record_id.is_empty());
        joined_rows += 1;
        let cells = [
            record_id,
            legacy("__legacy_subject"),
            legacy("__legacy_event_oid"),
            legacy("__legacy_event_seq"),
            legacy("__legacy_form_oid"),
            legacy("__legacy_form_seq"),
            legacy("__legacy_ig_oid"),
            legacy("__legacy_ig_seq"),
            legacy("__src_object"),
            legacy("__src_row"),
            csv_cell(&row.key.site),
            csv_cell(&row.key.subject),
            csv_cell(&row.key.event_group),
            row.key.event_group_seq.to_string(),
            csv_cell(&row.key.event),
            csv_cell(&row.key.form),
            row.key.form_seq.to_string(),
            csv_cell(&row.key.item_group),
            row.key.item_group_seq.to_string(),
        ];
        join_index.push_str(&cells.join(","));
        join_index.push('\n');
    }
    Ok(CloseEvidence {
        contract_hash,
        carry,
        proven_outside_plan: columns_outside_plan(study, machine)?.proven,
        join_index,
        joined_rows,
        unjoined,
    })
}

/// Reads every file of the source package again and compares it with what the
/// extract recorded (docs/22 §9.2, docs/04 §1.0.3): what is loaded must still
/// be what the source holds. Answers how many files were compared.
pub fn check_source_fingerprint(study: &Study) -> Result<u64> {
    let refuse = |what: String| {
        Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address(what))
    };
    let files = &study.manifest.source.package_files;
    let Some(source) = study
        .config
        .source
        .path
        .as_ref()
        .filter(|_| !files.is_empty())
    else {
        return refuse(
            "cutover: the extract names no file of its source, so the source cannot be compared"
                .to_string(),
        );
    };
    for file in files {
        match source_file_digest(&Path::new(source).join(&file.path)) {
            Ok(digest) if digest == file.plain_b3 => {}
            Ok(_) => {
                return refuse(format!(
                    "cutover: {} changed in the source after the extract; extract again",
                    file.path
                ))
            }
            Err(_) => {
                return refuse(format!(
                    "cutover: {} cannot be read from the source any more",
                    file.path
                ))
            }
        }
    }
    Ok(files.len() as u64)
}

/// The digest of a file of the source, read in pieces: an ODM file can be
/// larger than the memory.
fn source_file_digest(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = crucible_core::hash::PlainHasher::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hasher.finish().to_b3());
        }
        hasher.update(&buffer[..read]);
    }
}

/// The close act of the project (docs/22 §6, H-109, H-176).
///
/// The act is **project-level**: it names every run, carries the
/// `final_row_status` counts per pair `table→object` (docs/22 §6.3, H-193), the
/// digests of both ledgers and their root, the loss and exclusion register, the
/// legacy audit archive, the design changes, the two lineage roots and the
/// external sign-offs. The host assembles the evidence it alone can read (the
/// chain root, the runs of the project, the attached sign-offs) and passes the
/// machine of the project's final delivering run for what only that run's
/// artifacts hold.
///
/// The act is **refused while a required external sign-off is missing**
/// (docs/22 §6.1, H-247) and it is validated against
/// `schemas/close_act.v1.json` before the first signature (docs/20 preamble).
/// It closes the project, not a run: the host writes it and moves the project to
/// `CLOSED`.
pub fn close_act(
    _study: &Study,
    machine: &RunMachine,
    evidence: &CloseDeclarations,
) -> Result<CloseAct> {
    let status = if evidence.run_rows.is_empty() {
        // A caller that does not hand the rows of the project gets the final
        // run's own rows, and no merge: refused rather than guessed.
        let rows = recorded_rows(machine)?;
        project_final_row_status(&[rows], &[false])?
    } else {
        project_final_row_status(&evidence.run_rows, &evidence.run_corrective)?
    };
    let final_row_status = status.counts.clone();

    // The act of the project: every run, its state and the digest of its
    // manifest (its state machine, the record of what it did).
    let runs: Vec<CloseRun> = evidence.runs.clone();
    if runs.is_empty() {
        return Err(invalid("close: the act names the runs of the project"));
    }

    // The rows of the project, by the outcomes docs/03 §2.5 names.
    let mut row_outcomes = RowOutcomes {
        loaded: 0,
        no_information: 0,
        sponsor_declined: 0,
        // The rows GATE 3 held and nobody decided: the act is refused unless
        // this is zero (H-250).
        quarantined: status.rows.values().map(|rows| rows.held_in_gate3).sum(),
    };
    for (pair, counts) in &status.counts {
        row_outcomes.loaded += counts.get("LOADED_CREATED").copied().unwrap_or(0)
            + counts.get("LOADED_UPDATED").copied().unwrap_or(0)
            + counts.get("LOADED_UNCHANGED").copied().unwrap_or(0);
        // `NO_INFORMATION` is the rows whose absence a decision **proves**, not
        // every row that did not reach B: the act names what it can justify
        // (docs/03 §2.5, docs/22 §6.3).
        row_outcomes.no_information += status
            .rows
            .get(pair)
            .map(|rows| rows.no_information)
            .unwrap_or(0);
        row_outcomes.sponsor_declined += counts.get("ARCHIVED_ONLY").copied().unwrap_or(0);
    }

    // The A → B → V closure of docs/04 §5.13, from the artifacts of GATE 5.5.
    let lineage_root_abv = machine
        .artifacts
        .get("VERIFIED")
        .and_then(|artifacts| artifacts.digest_of("lineage_root_abv"))
        .ok_or_else(|| {
            invalid(
                "close: the A → B → V closure of the run is not in its artifacts (docs/22 §6.2 criterion 12)",
            )
        })?
        .to_string();
    // The A ↔ B closure of docs/04 §4.9, computed by GATE 4 and **signed at
    // sign-off 2** (D-234). The act carries the hash sign-off 2 signed; a run
    // whose sign-off 2 has no closure cannot close its project.
    let lineage_root_ab: Option<String> = Some(
        machine
            .artifacts
            .get("SIGNED_OFF_2")
            .and_then(|artifacts| artifacts.digest_of("lineage_root_ab"))
            .ok_or_else(|| {
                invalid("close: sign-off 2 did not sign the A ↔ B closure (docs/04 §4.9, H-251)")
            })?
            .to_string(),
    );

    let act = CloseAct {
        schema: crucible_core::close::CLOSE_ACT_SCHEMA.to_string(),
        project_id: machine.project_id.clone(),
        sequence: evidence.sequence,
        supersedes: evidence.supersedes.clone(),
        runs,
        final_row_status,
        ledger: evidence.ledger.clone(),
        // The two documents of docs/23 §7 and docs/20 §11.2 are written before
        // the act is assembled; a close without either is refused (D-236).
        loss_register: Some(evidence.loss_register.clone().ok_or_else(|| {
            invalid("close: the loss and exclusion register was not written (docs/23 §7)")
        })?),
        audit_archive: Some(evidence.audit_archive.clone().ok_or_else(|| {
            invalid("close: the legacy audit archive was not written (docs/20 §11.2)")
        })?),
        design_changes: evidence.design_changes.clone(),
        lineage_root_ab,
        lineage_root_abv,
        row_outcomes,
        purge_hold_days: evidence.purge_hold_days,
        retained: evidence.retained.clone(),
        purge_after: evidence.purge_after.clone(),
        external_signoffs: evidence.external_signoffs.clone(),
        chain_root: evidence.chain_root.clone(),
        signature: None,
    };
    // The act checks itself, the schema, and the external sign-offs the project
    // requires at this point: the close is refused while one is missing.
    act.check()?;
    for role in &evidence.required_roles {
        if !act
            .external_signoffs
            .iter()
            .any(|signoff| &signoff.role == role)
        {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(format!(
                    "close: the external sign-off of {role} is not attached (docs/22 §6.1, H-247)"
                )));
        }
    }
    act.validate_against_schema()?;
    Ok(act)
}

/// Closes the run itself (docs/22 §2): the run reaches `CLOSED` and the project
/// chain records it. The project-level act is [`close_act`], signed once over
/// every run of the project (docs/22 §6.1: the act closes the project, not a
/// run).
pub fn close(machine: &mut RunMachine, actor: &str) -> Result<Artifacts> {
    machine.require(Stage::Reported, "CLOSE")?;
    let artifacts = Artifacts::default();
    machine.advance(
        Stage::Closed,
        "RUN_CLOSED",
        actor,
        artifacts.clone(),
        "the run is closed; the project's close act names every run",
    )?;
    Ok(artifacts)
}

/// The evidence the host alone can read, for the close act.
#[derive(Debug, Clone, Default)]
pub struct CloseDeclarations {
    /// Every run of the project, with its state and the digest of its manifest.
    pub runs: Vec<CloseRun>,
    /// The rows of each run, in run order, as its GATE 5.5 settled them
    /// (docs/22 §6.3). The act merges them by H-181.
    pub run_rows: Vec<BTreeMap<String, final_status::PairRows>>,
    /// `true` for the runs whose loads are all corrective (a child that sends
    /// what its parent could not, docs/22 §6.2).
    pub run_corrective: Vec<bool>,
    /// The root of the project chain, to be written down off the machine.
    pub chain_root: String,
    /// The external sign-offs attached to the project.
    pub external_signoffs: Vec<ExternalSignoff>,
    /// The roles whose external sign-off the project requires at the close.
    pub required_roles: Vec<String>,
    /// The digest of each ledger, by identity, and its root under `root`.
    pub ledger: BTreeMap<String, String>,
    /// 1 for the first act, 2 for the act that supersedes it.
    pub sequence: u32,
    /// The digest of the act this one supersedes.
    pub supersedes: Option<String>,
    /// The purge hold the act declares, in days.
    pub purge_hold_days: u32,
    /// What is retained.
    pub retained: Vec<String>,
    /// What is purged, and when.
    pub purge_after: Vec<String>,
    /// The digests of the design changes of the project.
    pub design_changes: Vec<String>,
    /// The digest of the loss and exclusion register.
    pub loss_register: Option<String>,
    /// The digest of the legacy audit archive.
    pub audit_archive: Option<String>,
}

/// The `final_row_status` per pair of a run (docs/22 §6.3, H-193).
///
/// The rows a load dependency held and the rows the destination rejected are
/// attributed by `b_id`; the rows of a casebook the run did not write are
/// `ARCHIVED_ONLY` (`DEST_COLLISION`); the rows the destination confirmed it
/// holds are the only rows counted as loaded. Nothing is a residual of a
/// subtraction (block 22b).
#[derive(Debug, Clone, Default)]
pub struct FinalStatus {
    /// The counts of every pair, by the statuses of docs/03 §6.3. The key is
    /// the pair in its ASCII form (`VS->VS`), because the act is canonical
    /// JSON.
    pub counts: BTreeMap<String, BTreeMap<String, u64>>,
    /// What each pair read and delivered, by the same key.
    pub rows: BTreeMap<String, final_status::PairRows>,
}

/// The rows of each pair of a run, settled by what the destination confirmed
/// (docs/22 §6.3, block 22b).
///
/// For every row of B the function asks the destination — its before and after
/// snapshots and the set of casebooks this run wrote — what happened to its
/// casebook: the answer is `CREATED`, `UPDATED`, `UNCHANGED`, a collision with a
/// legacy record (`ARCHIVED_ONLY`) or nothing at all. `HELD` and
/// `DEST_REJECTED` are known by `b_id` and are attributed before that.
fn settled_rows(
    state: &Gate3State,
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    written: &BTreeSet<String>,
    exec: &Option<LoadExecution>,
    resent_loaded: bool,
) -> Result<BTreeMap<String, final_status::PairRows>> {
    // A run whose every load is corrective sends exactly the rows its parent
    // could not load, and nothing else: its pair counts are those rows. The
    // rows of B it does not send are the parent's and are already attributed
    // there, so counting them again here would make the child "load" the whole
    // study (docs/22 §6.2, H-181, H-250).
    let corrective = exec.as_ref().is_some_and(|exec| exec.only_corrective());
    let carried: BTreeSet<String> = match (corrective, exec) {
        (true, Some(exec)) => exec.rejected.union(&exec.held).cloned().collect(),
        _ => BTreeSet::new(),
    };
    let mut out: BTreeMap<String, final_status::PairRows> = BTreeMap::new();
    for (index, pair_name) in state.compiled.order.iter().enumerate() {
        let pair = state
            .compiled
            .pair(pair_name)
            .ok_or_else(|| invalid("gate55: a pair of the plan is not compiled"))?;
        let outcome = state
            .outcomes
            .get(index)
            .ok_or_else(|| invalid("gate55: an outcome of the plan is missing"))?;
        let prefix = format!("{}#{}:", pair.target, pair.table);
        let count_prefix = |set: Option<&BTreeSet<String>>| -> u64 {
            set.map(|set| set.iter().filter(|b_id| b_id.starts_with(&prefix)).count() as u64)
                .unwrap_or(0)
        };
        let rejected = count_prefix(exec.as_ref().map(|exec| &exec.rejected));
        let held = count_prefix(exec.as_ref().map(|exec| &exec.held));
        let rejected_ids: BTreeSet<&String> = exec
            .as_ref()
            .map(|exec| exec.rejected.iter().collect())
            .unwrap_or_default();
        let held_ids: BTreeSet<&String> = exec
            .as_ref()
            .map(|exec| exec.held.iter().collect())
            .unwrap_or_default();
        let mut rows = final_status::PairRows {
            a_rows: outcome.totals.a_rows,
            b_rows: 0,
            // The rows the child's parent left pending are the rows the child
            // sends: they are loaded or not by what the destination answers,
            // never rejected or held by the naming.
            // A corrective load of this same run that the destination took
            // whole loaded them too (`resent_loaded`).
            dest_rejected: if corrective || resent_loaded {
                0
            } else {
                rejected
            },
            held: if corrective || resent_loaded { 0 } else { held },
            held_in_gate3: outcome.totals.held_rows,
            no_information: outcome
                .skipped
                .iter()
                .filter(|row| row.outcome == "NO_INFORMATION")
                .count() as u64,
            sponsor_declined: outcome
                .skipped
                .iter()
                .filter(|row| row.outcome == "SPONSOR_DECLINED")
                .count() as u64,
            supplemental: outcome
                .skipped
                .iter()
                .filter(|row| row.outcome == "LOADED_SUPPLEMENTAL")
                .count() as u64,
            ..final_status::PairRows::default()
        };
        // Every row of B the pair wrote is a row of B, the ones it sent and the
        // ones a load left pending alike: `NOT_SENT` is the rows that never
        // reached B (docs/22 §6.3), so a held row must not be counted twice. A
        // corrective run counts only the rows it sends — its parent's rows are
        // already attributed there (H-181).
        for row in &outcome.rows {
            if corrective {
                if !carried.contains(&row.b_id) {
                    continue;
                }
                // The rows the parent could not load are rows of A no earlier
                // write reached the destination with: the casebook existed only
                // because the parent created it, so this run **creates** them
                // (docs/22 §6.2, H-181).
                rows.b_rows += 1;
                rows.created += 1;
                continue;
            }
            rows.b_rows += 1;
            // Rejected or held by an earlier load, unless the corrective load
            // of this run sent it again and the destination took it: then its
            // casebook says what it is, as for any other row.
            if !resent_loaded && (rejected_ids.contains(&row.b_id) || held_ids.contains(&row.b_id))
            {
                continue;
            }
            // A supplemental form instance is a new record beside the site's
            // casebook (a top-up of the supplemental forms only, H-266): it is
            // counted as created, never as a replacement of the casebook.
            if row.key.form.ends_with("SUPP") {
                rows.created += 1;
                continue;
            }
            let casebook = format!("{}|{}", row.key.site, row.key.subject);
            rows.attribute(final_status::casebook_state(
                &casebook, before, after, written,
            ));
        }
        out.insert(crate::machine::ascii_key(pair_name), rows);
    }
    // The pair of the **events** (docs/22 §6.3): a dataset that feeds events and
    // is the table of no pair of its own — C_massive's `SV` — is a pair
    // `<dataset>→events` of the account, so that the act covers every row of A.
    // Every row of it that produced an instance reached the destination as an
    // event of its casebook; a row no instance took is a defect of GATE 3 that
    // no decision covers, and the partition refuses it (H-250). A corrective run
    // sends no events at all, so it declares no such pair.
    if !corrective {
        // A dataset whose only pair is a `decided_supplemental` pair (its rows
        // are decided one by one) still accounts its visits as an event pair
        // (SV of B_poor, H-266).
        let tables: BTreeSet<&str> = state
            .compiled
            .order
            .iter()
            .filter_map(|name| state.compiled.pairs.get(name))
            .filter(|pair| pair.row_scope.as_deref() != Some("decided_supplemental"))
            .map(|pair| pair.table.as_str())
            .collect();
        let mut datasets: BTreeSet<&str> = BTreeSet::new();
        for instance in state.events.all() {
            if let Some(dataset) = instance.origin_dataset.as_deref() {
                if !tables.contains(dataset) {
                    datasets.insert(dataset);
                }
            }
        }
        let without_event = event_rows_without_event(state);
        for dataset in datasets {
            let mut rows = final_status::PairRows::default();
            for instance in state.events.all() {
                if instance.origin_dataset.as_deref() != Some(dataset) {
                    continue;
                }
                rows.a_rows += 1;
                rows.b_rows += 1;
                let casebook = format!("{}|{}", instance.site, instance.subject);
                let supplemental = state.outcomes.iter().flat_map(|o| &o.rows).any(|row| {
                    row.key.form.ends_with("SUPP")
                        && format!("{}|{}", row.key.site, row.key.subject) == casebook
                });
                if supplemental && before.contains_key(&casebook) && written.contains(&casebook) {
                    rows.created += 1;
                } else {
                    rows.attribute(final_status::casebook_state(
                        &casebook, before, after, written,
                    ));
                }
            }
            // The rows of the dataset that produced no instance at all: a row
            // of A the migration did not send, which only a decision can cover.
            let defects = without_event.get(dataset).copied().unwrap_or(0);
            rows.a_rows += defects;
            rows.held_in_gate3 += defects;
            out.insert(
                crate::machine::ascii_key(&format!("{dataset}→events")),
                rows,
            );
        }
    }
    Ok(out)
}

/// The rows of the datasets that only feed events and produced no event, by
/// dataset: rows of A the migration would not send.
fn event_rows_without_event(state: &Gate3State) -> BTreeMap<String, u64> {
    let mut out: BTreeMap<String, u64> = event_only_sources(state)
        .into_values()
        .map(|dataset| (dataset, 0))
        .collect();
    for row in event_rows_open(state) {
        *out.entry(row.dataset).or_insert(0) += 1;
    }
    out
}

/// Those rows, one by one.
fn event_rows_open(state: &Gate3State) -> Vec<crate::worklist::EventRow> {
    let sources = event_only_sources(state);
    state
        .events
        .defects
        .iter()
        .filter_map(|defect| {
            Some(crate::worklist::EventRow {
                dataset: sources.get(&defect.source)?.clone(),
                row_ordinal: defect.row_ordinal,
                reason: defect.reason,
            })
        })
        .collect()
}

/// The event sources over a dataset that no pair of the plan reads, with it.
fn event_only_sources(state: &Gate3State) -> BTreeMap<String, String> {
    let tables: BTreeSet<&str> = state
        .compiled
        .order
        .iter()
        .filter_map(|name| state.compiled.pairs.get(name))
        .filter(|pair| pair.row_scope.as_deref() != Some("decided_supplemental"))
        .map(|pair| pair.table.as_str())
        .collect();
    let mut out = BTreeMap::new();
    for source in &state.compiled.plan.event_sources {
        let Some(dataset) = source.dataset.as_deref() else {
            continue;
        };
        if tables.contains(dataset) {
            continue;
        }
        out.insert(source.pair.clone(), dataset.to_string());
    }
    out
}

/// Reads the per-pair rows a run's GATE 5.5 recorded.
pub(crate) fn recorded_rows(
    machine: &RunMachine,
) -> Result<BTreeMap<String, final_status::PairRows>> {
    // A run that ended before it loaded anything delivered no row: it never
    // stands in the way of the run that did.
    if machine.stage.is_terminal() && !machine.artifacts.contains_key("LOADED") {
        return Ok(BTreeMap::new());
    }
    let artifacts = machine
        .artifacts
        .get("VERIFIED")
        .ok_or_else(|| invalid("close: the run has no GATE 5.5 artifacts"))?;
    let count = |name: String| artifacts.count_of(&name).unwrap_or(0);
    let mut out: BTreeMap<String, final_status::PairRows> = BTreeMap::new();
    for name in artifacts.counts.keys() {
        let Some(pair) = name.strip_prefix("row_a:") else {
            continue;
        };
        out.insert(
            pair.to_string(),
            final_status::PairRows {
                a_rows: count(format!("row_a:{pair}")),
                b_rows: count(format!("row_b:{pair}")),
                dest_rejected: count(format!("row_rejected:{pair}")),
                held: count(format!("row_held:{pair}")),
                held_in_gate3: count(format!("row_held3:{pair}")),
                no_information: count(format!("row_noinfo:{pair}")),
                sponsor_declined: count(format!("row_declined:{pair}")),
                created: count(format!("row_created:{pair}")),
                updated: count(format!("row_updated:{pair}")),
                unchanged: count(format!("row_unchanged:{pair}")),
                collision: count(format!("row_collision:{pair}")),
                supplemental: count(format!("row_supplemental:{pair}")),
            },
        );
    }
    if out.is_empty() {
        return Err(invalid(
            "close: the run recorded no per-pair final_row_status in GATE 5.5",
        ));
    }
    Ok(out)
}

/// The `final_row_status` of a project (docs/22 §6.3, H-181).
///
/// `runs` are the runs of the project in order. A single run answers for
/// itself. A project with a corrective child (a run whose loads are all
/// corrective: it sends exactly what its parent could not, docs/22 §6.2, H-250)
/// takes the parent's rows and moves the rows the child loaded out of `HELD` and
/// `DEST_REJECTED`, because the state of a key is that of its last write
/// (H-181). Any other shape of a multi-run project is refused instead of
/// guessed.
fn project_final_row_status(
    runs: &[BTreeMap<String, final_status::PairRows>],
    corrective: &[bool],
) -> Result<FinalStatus> {
    if runs.is_empty() {
        return Err(invalid("close: the act names the runs of the project"));
    }
    // A run that delivered no row (it ended before it loaded anything) does
    // not take part in the merge: the first delivering run is the parent.
    let delivering: Vec<(&BTreeMap<String, final_status::PairRows>, bool)> = runs
        .iter()
        .enumerate()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(index, rows)| (rows, corrective.get(index).copied().unwrap_or(false)))
        .collect();
    let mut settled = delivering
        .first()
        .map(|(rows, _)| (*rows).clone())
        .unwrap_or_default();
    for (child, is_corrective) in delivering.iter().skip(1) {
        if !*is_corrective {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address(
                    "close: a second delivering run needs the corrections layer of docs/22 §2.2 \
                     (H-180); only a corrective child is merged (H-181)",
                ));
        }
        for (pair, child_rows) in *child {
            let parent = settled.get(pair).cloned().unwrap_or_default();
            settled.insert(
                pair.clone(),
                final_status::merge_corrective_child(pair, &parent, child_rows)?,
            );
        }
    }
    let mut out = FinalStatus::default();
    for (pair, rows) in &settled {
        let counts = final_status::counts_of(rows);
        final_status::check_partition(pair, rows, &counts)?;
        out.counts.insert(pair.clone(), counts);
        out.rows.insert(pair.clone(), rows.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_of(form: &str, subject: &str) -> transform::BRow {
        transform::BRow {
            b_id: format!("{form}#{subject}"),
            key: transform::StructuralKey {
                site: "001".to_string(),
                subject: subject.to_string(),
                form: form.to_string(),
                ..transform::StructuralKey::default()
            },
            items: Default::default(),
            profile: transform::Profile::T1,
            multiplexed: false,
            shadow: Default::default(),
            defects: Vec::new(),
        }
    }

    /// A corrective child finds every casebook in the destination because its
    /// parent wrote it: its site forms are in B and are compared. Only a
    /// casebook that receives nothing but supplemental forms is a top-up.
    #[test]
    fn a_casebook_whose_site_forms_are_in_b_is_never_a_topup() {
        let set = |keys: &[&str]| -> BTreeSet<String> {
            keys.iter().map(|key| (*key).to_string()).collect()
        };
        let rows = [
            row_of("DM", "parent"),
            row_of("DMSUPP", "parent"),
            row_of("DMSUPP", "site"),
            row_of("DM", "new"),
        ];
        let carried: Vec<&transform::BRow> = rows.iter().collect();
        let written = set(&["001|parent", "001|site", "001|new"]);
        let before = set(&["001|parent", "001|site", "001|untouched"]);
        assert_eq!(
            topup_casebooks(&written, &before, &carried),
            set(&["001|site"])
        );
    }

    fn signed() -> Signed {
        Signed {
            contract_hash: "b3:contract".to_string(),
            plan_hash: "b3:plan".to_string(),
            policy_hash: "b3:policy".to_string(),
            exec_hash: "b3:exec".to_string(),
            signoff2_root: Some("b3:signoff2".to_string()),
        }
    }

    fn manifest_of(signed: &Signed) -> Value {
        json!({
            "schema": "crucible.migrator_package.v1",
            "contract_hash": signed.contract_hash,
            "plan_hash": signed.plan_hash,
            "policy_hash": signed.policy_hash,
            "exec_hash": signed.exec_hash,
            "signoff2_root": signed.signoff2_root,
        })
    }

    /// The manifest the package wrote carries the signed plan, the signed
    /// policy set, the exec hash of its tranches, the root sign-off 2 approved
    /// and the contract of its identity (docs/20 §11.4).
    #[test]
    fn a_design_change_whose_document_hash_differs_from_the_approval_is_refused() {
        let error = verify_design_change_hash("DC-1", "b3:file", "b3:approved")
            .expect_err("a changed document is refused");
        assert_eq!(error.reason_code, Some(ReasonCode::HashMismatch));
        assert!(error.address.unwrap_or_default().contains("never applied"));
        assert!(verify_design_change_hash("DC-1", "b3:same", "b3:same").is_ok());
    }

    #[test]
    fn a_manifest_that_matches_the_signed_artifacts_passes() {
        let directory = std::env::temp_dir().join("crucible-manifest-signed-ok");
        std::fs::create_dir_all(&directory).expect("the directory");
        let path = directory.join("crucible_manifest.json");
        let signed = signed();
        std::fs::write(&path, manifest_of(&signed).to_string()).expect("the manifest");
        verify_manifest_against_signed(&path, &signed).expect("the manifest matches");
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A manifest that names another plan, another policy set, another exec
    /// hash, another contract or another sign-off 2 is refused.
    #[test]
    fn a_manifest_that_does_not_match_the_signed_artifacts_is_refused() {
        let directory = std::env::temp_dir().join("crucible-manifest-signed-bad");
        std::fs::create_dir_all(&directory).expect("the directory");
        let path = directory.join("crucible_manifest.json");
        for field in [
            "contract_hash",
            "plan_hash",
            "policy_hash",
            "exec_hash",
            "signoff2_root",
        ] {
            let signed = signed();
            let mut manifest = manifest_of(&signed);
            manifest[field] = json!("b3:other");
            std::fs::write(&path, manifest.to_string()).expect("the manifest");
            let error = verify_manifest_against_signed(&path, &signed)
                .expect_err("a manifest that names another artifact is refused");
            assert!(
                error.to_string().contains(field),
                "the refusal names {field}: {error}"
            );
        }
        // A manifest that declares a root sign-off 2 never approved is refused.
        let approved = signed();
        let mut manifest = manifest_of(&approved);
        manifest["signoff2_root"] = Value::Null;
        std::fs::write(&path, manifest.to_string()).expect("the manifest");
        verify_manifest_against_signed(&path, &approved)
            .expect_err("an absent root is not the signed one");
        // And the package of the rehearsal, which has no sign-off 2 yet, is
        // accepted with the root absent.
        let mut rehearsal = signed();
        rehearsal.signoff2_root = None;
        let mut manifest = manifest_of(&rehearsal);
        manifest["signoff2_root"] = Value::Null;
        std::fs::write(&path, manifest.to_string()).expect("the manifest");
        verify_manifest_against_signed(&path, &rehearsal).expect("an absent root is declared");
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The policy root is the Merkle root of the pairs' policy hashes in pair
    /// byte order: changing the policy of one pair changes it, and the order of
    /// the pairs does not (docs/20 §11.4).
    #[test]
    fn the_policy_root_follows_the_policies_of_the_pairs() {
        let dm = Hash::of(b"dm-policies");
        let vs = Hash::of(b"vs-policies");
        let base = policy_root(&[("DM→DM", &dm), ("VS→VS", &vs)]).expect("the root");
        assert_eq!(
            base,
            policy_root(&[("VS→VS", &vs), ("DM→DM", &dm)]).expect("the root"),
            "the leaves are ordered by the bytes of the pair"
        );
        let other = Hash::of(b"vs-policies-changed");
        assert_ne!(
            base,
            policy_root(&[("DM→DM", &dm), ("VS→VS", &other)]).expect("the root"),
            "a changed policy of one pair changes the root"
        );
        assert_ne!(
            base,
            policy_root(&[("DM→DM", &dm)]).expect("the root"),
            "a pair fewer changes the root"
        );
    }
}
