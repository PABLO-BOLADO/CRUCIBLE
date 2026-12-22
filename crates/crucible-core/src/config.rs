//! Versioned configuration and its canonical hash (docs/14 §2).
//!
//! `config/crucible.toml` has two sections with different effects, plus the
//! source declaration, which belongs to the extract:
//!
//! | Section | Holds | Enters the plan? |
//! | --- | --- | --- |
//! | `[semantics]` | Everything that can change a result | **Yes** (`config_hash`) |
//! | `[runtime]` | How it runs: memory, workers, paths, security, UI | **No** |
//! | `[source]` | The source declaration: encoding, time zone, dialect | **No**: it is part of the extract |
//!
//! `config_hash` is the BLAKE3 of the JCS of the `[semantics]` section only
//! (docs/14 §2, H-107).

use crate::contract::Identity;
use crate::error::{CrucibleError, ErrorCode, Result};
use crate::hash::Hash;
use crate::jcs;
use crate::taxonomy::{SinkKind, SourceProfile};
use serde::{Deserialize, Serialize};

/// The `[semantics]` section: everything that can change a result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Semantics {
    /// Rows per block; fixed in the extract.
    pub rows_per_block: u64,
    /// Maximum number of records for manual review.
    pub max_manual_review_records: u64,
    /// Maximum number of decisions per run.
    pub max_decisions_per_run: u64,
    /// Minimum auto-approval margin, in basis points.
    pub tau_auto_bp: u32,
    /// Below this score, in basis points, "no destination" beats a wrong assignment.
    pub s_min_assign_bp: u32,
    /// Maximum null rate of a required field, in basis points.
    pub max_null_rate_required_bp: u32,
    /// Rows of the read-only sample of V.
    pub v_sample_rows: u64,
    /// Expected Unicode version; only **checked** against the engine's
    /// (docs/02 §A.5b).
    pub unicode_version: String,
    /// Expected time-zone database version; likewise (docs/21 §0.4).
    pub tzdb_version: String,
    /// Minimum coverage of a proposed operation chain over the cells of its
    /// column, in basis points; below it GATE 2 refuses the proposal
    /// (docs/15 §4 test 11; IMPLEMENTATION_NOTES.md G-24).
    #[serde(default = "default_rule_coverage_min_bp")]
    pub rule_coverage_min_bp: u32,
    /// Maximum number of `NEW_ITEM` items proposed for one study; above it the
    /// study is `BLOCKED` with `DESIGN_GAP_TOO_LARGE` (docs/23 §3.4).
    #[serde(default = "default_max_new_items_per_study")]
    pub max_new_items_per_study: u32,
}

/// The default of `rule_coverage_min_bp` (IMPLEMENTATION_NOTES.md G-24).
fn default_rule_coverage_min_bp() -> u32 {
    9500
}

/// The default of `max_new_items_per_study` (docs/23 §3.4).
fn default_max_new_items_per_study() -> u32 {
    10
}

impl Default for Semantics {
    /// The defaults of docs/14 §2.
    fn default() -> Self {
        Semantics {
            rows_per_block: 1_000_000,
            max_manual_review_records: 50,
            max_decisions_per_run: 120,
            tau_auto_bp: 3500,
            s_min_assign_bp: 4000,
            max_null_rate_required_bp: 500,
            v_sample_rows: 100_000,
            unicode_version: crate::canonical::UNICODE_VERSION.to_string(),
            tzdb_version: "2025b".to_string(),
            rule_coverage_min_bp: 9500,
            max_new_items_per_study: 10,
        }
    }
}

/// Isolation of a SQL source, declared and never guessed (docs/04 §1.0.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SqlIsolation {
    /// `SNAPSHOT`.
    #[serde(rename = "SNAPSHOT")]
    Snapshot,
    /// `REPEATABLE READ`.
    #[serde(rename = "REPEATABLE_READ")]
    RepeatableRead,
}

/// The declared freeze of A: who declared it, when, and the reference
/// (docs/04 §1.0.3, H-187).
///
/// `when` is what the person declared, as text; it is never read from the
/// clock (D2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceFreezeRef {
    /// Who declared the freeze.
    pub who: String,
    /// When it was declared, as written by the person.
    pub when: String,
    /// Change ticket, e-mail or other reference.
    pub reference: String,
}

/// The `[source]` section: the source declaration, part of the **extract**.
///
/// Every field of docs/04 §1.0.1 that CRUCIBLE can honour is here. The
/// declarations that only make sense for a source kind that Phase 2 does not
/// read (Excel sheets and date system, Phase 6) are recorded as
/// IMPLEMENTATION_NOTES.md G-06.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDecl {
    /// Declared encoding; never `"auto"` (D12).
    pub encoding: String,
    /// Declared time zone; never `"auto"` (D12).
    pub timezone: String,
    /// Connector that reads the source (`xpt-v5`, `csv-rfc4180`, `sqlite`,
    /// `parquet`, `odm-1.3.2`); the profile supplies it when it is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<String>,
    /// Isolation of a SQL source; required for a SQL source, absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<SqlIsolation>,
    /// Where A is: the package directory of a source profile, or the file of a
    /// single-file connector. It is a declaration of the operator and never
    /// guessed (IMPLEMENTATION_NOTES.md Q-46).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// CSV dialect; required for a CSV source, absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csv_dialect: Option<crate::csv::CsvDialect>,
    /// Declared sort key per object, columns in order (`DM: [USUBJID]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_key: Option<std::collections::BTreeMap<String, Vec<String>>>,
    /// Declared freeze of A (docs/04 §1.0.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_freeze_ref: Option<SourceFreezeRef>,
    /// Declaration of an Excel source; required for an Excel source, absent
    /// otherwise (docs/04 §1.0.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excel: Option<ExcelDecl>,
    /// Declaration of an ODBC source; required for an ODBC source, absent
    /// otherwise (docs/04 §1.0.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub odbc: Option<OdbcSourceDecl>,
}

/// The declaration of an Excel source (docs/04 §1.0.1).
///
/// The strings are declarations: `crucible-pipeline` parses them, because
/// `crucible-core` depends on no source adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExcelDecl {
    /// The declared range, `<sheet>!<cell>:<column><row | *>`, for example
    /// `Hoja1!A1:AZ*`; one sheet is one object.
    pub range: String,
    /// The declared date system, `1900` or `1904`. It is recorded and never
    /// applied: the RAW layer keeps the serial (docs/02 §A.3.1 rule 4).
    pub date_system: String,
}

/// The declaration of a SQL source read through ODBC (docs/04 §1.0.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OdbcSourceDecl {
    /// Name of the source object, for the manifest.
    pub object_name: String,
    /// The connection string, as declared by the operator.
    pub connection_string: String,
    /// The `SELECT` that reads the object.
    pub statement: String,
    /// The dialect of the server: `sqlserver`, `oracle`, `postgresql` or
    /// `mysql`. It decides which statement sets the declared isolation.
    pub dialect: String,
}

impl Default for SourceDecl {
    fn default() -> Self {
        SourceDecl {
            encoding: "utf-8".to_string(),
            timezone: "Europe/Madrid".to_string(),
            connector: None,
            isolation: None,
            csv_dialect: None,
            sort_key: None,
            source_freeze_ref: None,
            path: None,
            excel: None,
            odbc: None,
        }
    }
}

impl SourceDecl {
    /// Checks what can be checked without reading A: the encoding is one of
    /// the closed set of `core::encoding`, and neither the encoding nor the
    /// time zone is `"auto"` (D12).
    pub fn validate(&self) -> Result<()> {
        crate::encoding::Encoding::parse(&self.encoding)?;
        let zone = self.timezone.trim();
        if zone.is_empty() || zone.eq_ignore_ascii_case("auto") {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("source.timezone: it is declared, never auto"));
        }
        // The transformation interprets in this zone every timestamp of A that
        // carries none (D12): a name the pinned table does not hold is refused
        // here and not row by row.
        if !crate::tz::is_known(zone) {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("source.timezone: the pinned zone table does not hold it"));
        }
        if let Some(excel) = &self.excel {
            if excel.range.trim().is_empty() {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("source.excel.range: it is declared, never empty"));
            }
            if !matches!(excel.date_system.as_str(), "1900" | "1904") {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("source.excel.date_system: it is 1900 or 1904"));
            }
        }
        if let Some(odbc) = &self.odbc {
            for (name, value) in [
                ("source.odbc.object_name", &odbc.object_name),
                ("source.odbc.connection_string", &odbc.connection_string),
                ("source.odbc.statement", &odbc.statement),
            ] {
                if value.trim().is_empty() {
                    return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                        .with_address(format!("{name}: it is declared, never empty")));
                }
            }
            if !matches!(
                odbc.dialect.as_str(),
                "sqlserver" | "oracle" | "postgresql" | "mysql"
            ) {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                    "source.odbc.dialect: it is sqlserver, oracle, postgresql or mysql",
                ));
            }
            if self.isolation.is_none() {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("source.isolation: a SQL source declares its isolation"));
            }
        }
        Ok(())
    }
}

/// The `[project]` section: what `project create` records in `project.json`
/// (docs/22 §1.1).
///
/// docs/14 §2 lists only `[semantics]`, `[runtime]` and `[source]`, and the
/// CLI table of docs/14 §1 gives `project create` no other input than
/// `--config <cfg>`; the declarations of docs/22 §1.1 are therefore read from
/// this section of the same file (IMPLEMENTATION_NOTES.md Q-45).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDecl {
    /// Study × target vault: the pair `K_idem` belongs to (docs/02 §A.7,
    /// H-175).
    pub idempotency_domain: String,
    /// What the project loads into (docs/22 §1.1, H-222).
    pub target_application: String,
    /// The sink every run of the project loads through (docs/05 §2).
    pub sink: SinkKind,
    /// Source-system profile of the study (docs/24 §4.2, H-224).
    pub source_profile: SourceProfile,
    /// Version of the source profile.
    pub source_profile_version: u32,
    /// Pinned mapping template `<profile>/<name>@<version>` (docs/24 §4.3,
    /// H-227).
    pub mapping_template: String,
    /// Identity of the production destination (docs/05 §1.1).
    pub identity_prod: Identity,
    /// Identity of the test destination, when the project has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_test: Option<Identity>,
    /// The external sign-offs the project requires before a point can be
    /// signed (docs/22 §6.1, H-247).
    ///
    /// Default: the close act requires the sponsor's QA. A project can add
    /// more; removing the default is a change of the project's configuration
    /// and is recorded by the configuration event of the project.
    #[serde(default = "default_required_signoffs")]
    pub required_external_signoffs: Vec<RequiredSignoff>,
}

/// One point that requires an external sign-off (docs/22 §6.1, H-247).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredSignoff {
    /// The point: `signoff_2` or `close_act`.
    pub point: String,
    /// The role of the external signer (`sponsor_qa`, `sponsor_data_owner`).
    pub role: String,
}

/// The points a project can require an external sign-off at.
pub const SIGNOFF_POINTS: [&str; 2] = ["signoff_2", "close_act"];

/// The external sign-off a project requires by default: the sponsor's QA
/// signs the close act (docs/22 §6.1, H-247).
pub fn default_required_signoffs() -> Vec<RequiredSignoff> {
    vec![RequiredSignoff {
        point: "close_act".to_string(),
        role: "sponsor_qa".to_string(),
    }]
}

impl ProjectDecl {
    /// Checks what can be checked without the destination: the strings are not
    /// empty, the template has the documented shape and its profile is the
    /// source profile of the project.
    pub fn validate(&self) -> Result<()> {
        for (name, value) in [
            ("project.idempotency_domain", &self.idempotency_domain),
            ("project.target_application", &self.target_application),
        ] {
            if value.trim().is_empty() {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address(format!("{name}: it is declared, never empty")));
            }
        }
        if self.source_profile_version == 0 {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("project.source_profile_version: it starts at 1"));
        }
        let (profile, _name, _version) = parse_mapping_template(&self.mapping_template)?;
        if profile != self.source_profile.as_str() {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                "project.mapping_template: its profile is not the source profile of the project",
            ));
        }
        // An external sign-off is required at a point of the closed set, by a
        // role that names someone (docs/22 §6.1, H-247).
        for required in &self.required_external_signoffs {
            if !SIGNOFF_POINTS.contains(&required.point.as_str()) {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                    "project.required_external_signoffs: the point is signoff_2 or close_act",
                ));
            }
            if required.role.trim().is_empty() {
                return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                    "project.required_external_signoffs: a required sign-off names its role",
                ));
            }
        }
        Ok(())
    }
}

/// Splits `<profile>/<name>@<version>` (docs/24 §4.3).
pub fn parse_mapping_template(text: &str) -> Result<(String, String, u32)> {
    let invalid = || {
        CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("project.mapping_template: expected <profile>/<name>@<version>")
    };
    let (profile, rest) = text.split_once('/').ok_or_else(invalid)?;
    let (name, version) = rest.split_once('@').ok_or_else(invalid)?;
    if profile.is_empty() || name.is_empty() {
        return Err(invalid());
    }
    if SourceProfile::parse(profile).is_none() {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("project.mapping_template: unknown source profile"));
    }
    let version: u32 = version.parse().map_err(|_| invalid())?;
    if version == 0 {
        return Err(invalid());
    }
    Ok((profile.to_string(), name.to_string(), version))
}

/// The `[runtime.security]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Security {
    /// Require BitLocker on the data volume (GATE 0 #2).
    pub require_bitlocker: bool,
    /// Require the per-executable firewall block (GATE 0 #3, Phase 7).
    pub require_firewall_block: bool,
    /// Refuse a data root inside a synced folder (GATE 0 #1).
    pub disallow_synced_data_root: bool,
    /// Development only: accept unsigned executables and mark the report
    /// (GATE 0 #4, docs/15 §2.1).
    pub allow_dev_unsigned: bool,
    /// Test harness only: lets one identity sign both approvals of the close
    /// act. Off by default; the close event declares when it is used (W0).
    #[serde(default)]
    pub allow_single_identity_close_for_tests: bool,
    /// Test harness only: serves the acts of the reauth list (docs/03 §12.3)
    /// without a verified Windows re-authentication. Off by default; every
    /// event of such an act records `reauth.method = "bypassed-for-tests"`.
    #[serde(default)]
    pub reauth_bypass_for_tests: bool,
    /// Every sign-off act needs the personal signature of an enrolled key
    /// (`signers.toml`, docs/14 §1.3). Off by default: then only the acts of
    /// an enrolled person need it, and an act of a person with no key is
    /// recorded without one.
    #[serde(default)]
    pub require_personal_signature: bool,
}

impl Security {
    /// The three requirements of GATE 0 always hold: a file that turns one of
    /// them off is refused, never read and ignored.
    pub fn validate(&self) -> Result<()> {
        for (name, required) in [
            ("require_bitlocker", self.require_bitlocker),
            ("require_firewall_block", self.require_firewall_block),
            ("disallow_synced_data_root", self.disallow_synced_data_root),
        ] {
            if !required {
                return Err(
                    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                        "runtime.security.{name}: GATE 0 always checks it and it cannot be turned off"
                    )),
                );
            }
        }
        Ok(())
    }
}

impl Default for Security {
    fn default() -> Self {
        Security {
            require_bitlocker: true,
            require_firewall_block: true,
            disallow_synced_data_root: true,
            allow_dev_unsigned: false,
            allow_single_identity_close_for_tests: false,
            reauth_bypass_for_tests: false,
            require_personal_signature: false,
        }
    }
}

/// The `[runtime]` section: how it runs. It never enters the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    /// Project identifier this configuration is for.
    pub project: String,
    /// Data root, outside OneDrive, on a BitLocker volume.
    pub data_root: String,
    /// Worker threads; 0 = automatic.
    pub n_workers: u32,
    /// Batch ceiling; admission control lowers it.
    pub batch_rows: u64,
    /// Memory budget per worker thread.
    pub worker_mem_bytes: u64,
    /// Memory budget per coordinator job.
    pub coordinator_mem_bytes: u64,
    /// Memory before the exact count spills to disk.
    pub profile_mem_bytes: u64,
    /// Halvings after `WORKER_OOM` before the card is `BLOCKED`.
    pub oom_max_halvings: u32,
    /// Warning threshold per block.
    pub max_bytes_per_block: u64,
    /// Margin over each step's estimate.
    pub min_free_disk_bytes: u64,
    /// `hold` or `proceed_flagged`.
    pub availability_mode: String,
    /// Minutes without activity before the UI hides cell values.
    pub inactivity_lock_minutes: u32,
    /// Portable first start: when the data root holds no project, the host
    /// registers the project this configuration declares (the demo study of
    /// the portable package). Off unless declared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first_start_project: bool,
    /// Security switches.
    pub security: Security,
}

impl Default for Runtime {
    fn default() -> Self {
        Runtime {
            project: "prj_xp-301".to_string(),
            data_root: r"C:\CRUCIBLE-data".to_string(),
            n_workers: 0,
            batch_rows: 65_536,
            worker_mem_bytes: 2_147_483_648,
            coordinator_mem_bytes: 1_073_741_824,
            profile_mem_bytes: 1_073_741_824,
            oom_max_halvings: 4,
            max_bytes_per_block: 268_435_456,
            min_free_disk_bytes: 21_474_836_480,
            availability_mode: "hold".to_string(),
            inactivity_lock_minutes: 10,
            first_start_project: false,
            security: Security::default(),
        }
    }
}

/// The whole configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Schema tag of the configuration file.
    #[serde(default = "default_schema")]
    pub schema: String,
    /// `[semantics]`.
    pub semantics: Semantics,
    /// `[source]`.
    pub source: SourceDecl,
    /// `[runtime]`.
    pub runtime: Runtime,
    /// `[project]`: the declarations `project create` records (docs/22 §1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDecl>,
    /// `[study]`: what the gates of a run read besides the extract (docs/22
    /// §8). It never enters the plan: the plan names what it used by hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study: Option<StudyDecl>,
}

/// `[study]`: the inputs of the gates of a run.
///
/// Paths are absolute or relative to the configuration file. Nothing here
/// carries a value of A or of V.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyDecl {
    /// The mapping template (`crucible.mapping_template.v1`).
    pub template: String,
    /// The rulepack directory; when absent, the template's seed is expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rulepack: Option<String>,
    /// The rulepack seed, when the rulepack is not a directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rulepack_seed: Option<String>,
    /// The study bindings (`study_bindings.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bindings: Option<String>,
    /// The design (`cde.json`) of the target.
    pub design: String,
    /// The site table of the study (`sites.csv`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sites: Option<String>,
    /// The directory of the approved design changes of the study.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_changes: Option<String>,
    /// The value written in `source_system` of the package.
    #[serde(default = "default_source_system")]
    pub source_system: String,
    /// The value written in `source_type` of the package (docs/23 §6.4):
    /// `migration` for a study migrated from another system.
    #[serde(default = "default_source_type")]
    pub source_type: String,
    /// The interpreter of the target double (`vaultsim`), when the sink is a
    /// test double. A real destination is named by `target_kind = vault` and
    /// is **not** exercised here (docs/15 §1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_python: Option<String>,
    /// The module of the target double.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_module: Option<String>,
    /// The directory the double's package is read from (`PYTHONPATH`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_pythonpath: Option<String>,
    /// The database of the destination the double loads into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_db: Option<String>,
    /// `simulated` (the double) or `vault` (the real API, unverified).
    #[serde(default = "default_target_kind")]
    pub target_kind: String,
}

fn default_source_system() -> String {
    "CRUCIBLE".to_string()
}

fn default_source_type() -> String {
    "migration".to_string()
}

fn default_target_kind() -> String {
    "simulated".to_string()
}

fn default_schema() -> String {
    "crucible.config.v1".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Config {
            schema: default_schema(),
            semantics: Semantics::default(),
            source: SourceDecl::default(),
            runtime: Runtime::default(),
            study: None,
            project: None,
        }
    }
}

impl Config {
    /// Parses a configuration file.
    pub fn from_toml(text: &str) -> Result<Config> {
        toml::from_str(text).map_err(|_| {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("config/crucible.toml")
        })
    }

    /// Serializes the configuration back to TOML.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("config/crucible.toml")
        })
    }

    /// `config_hash`: BLAKE3 of the JCS of the `[semantics]` section only
    /// (docs/14 §2, H-107).
    pub fn config_hash(&self) -> Result<Hash> {
        let value = jcs::to_value(&self.semantics)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("config_hash"))?;
        let bytes = jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("config_hash"))?;
        Ok(Hash::of(&bytes))
    }

    /// Hash of the `[runtime]` section, recorded in `CONFIG_CHANGED` events.
    pub fn runtime_hash(&self) -> Result<Hash> {
        let value = jcs::to_value(&self.runtime)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("runtime_hash"))?;
        let bytes = jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("runtime_hash"))?;
        Ok(Hash::of(&bytes))
    }

    /// Hash of the `[source]` section: it is part of the **extract**, not of
    /// the plan (docs/14 §2, docs/22 §5.1), so it enters `extract_hash`.
    ///
    /// The `path` of A is **not** part of it: the same source at another
    /// location is the same extract (IMPLEMENTATION_NOTES.md Q-46).
    pub fn source_hash(&self) -> Result<Hash> {
        let mut declaration = self.source.clone();
        declaration.path = None;
        let value = jcs::to_value(&declaration)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("source_hash"))?;
        let bytes = jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("source_hash"))?;
        Ok(Hash::of(&bytes))
    }

    /// Checks everything that can be checked without reading A and without the
    /// destination: the source declaration, the versions the config only
    /// checks, and the project declarations when the file has them.
    pub fn validate(&self) -> Result<()> {
        self.source.validate()?;
        self.check_versions()?;
        self.runtime.security.validate()?;
        if let Some(project) = &self.project {
            project.validate()?;
        }
        Ok(())
    }

    /// Checks the versions the config only **checks** (docs/02 §A.5b): the
    /// Unicode version is set by the crate, never by the configuration.
    pub fn check_versions(&self) -> Result<()> {
        if self.semantics.unicode_version != crate::canonical::UNICODE_VERSION {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(crate::taxonomy::ReasonCode::PreconditionFailed)
                .with_address("semantics.unicode_version"));
        }
        Ok(())
    }

    /// `true` when the data root lies inside a synced folder. The check is
    /// textual and case-insensitive: it must not resolve symlinks or touch the
    /// network.
    pub fn data_root_is_synced(&self) -> bool {
        let lower = self.runtime.data_root.to_lowercase();
        ["onedrive", "dropbox", "google drive", "icloud", "sync"]
            .iter()
            .any(|needle| lower.contains(needle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_documented_ones() {
        let config = Config::default();
        assert_eq!(config.semantics.rows_per_block, 1_000_000);
        assert_eq!(config.semantics.max_manual_review_records, 50);
        assert_eq!(config.semantics.max_decisions_per_run, 120);
        assert_eq!(config.semantics.tau_auto_bp, 3500);
        assert_eq!(config.semantics.s_min_assign_bp, 4000);
        assert_eq!(config.semantics.max_null_rate_required_bp, 500);
        assert_eq!(config.semantics.v_sample_rows, 100_000);
        assert_eq!(config.runtime.batch_rows, 65_536);
        assert_eq!(config.runtime.worker_mem_bytes, 2_147_483_648);
        assert_eq!(config.runtime.oom_max_halvings, 4);
        assert_eq!(config.runtime.min_free_disk_bytes, 21_474_836_480);
        assert_eq!(config.runtime.availability_mode, "hold");
        assert_eq!(config.runtime.inactivity_lock_minutes, 10);
        assert!(config.runtime.security.require_bitlocker);
        assert!(!config.runtime.security.allow_dev_unsigned);
    }

    #[test]
    fn a_gate0_requirement_cannot_be_turned_off() {
        assert!(Security::default().validate().is_ok());
        let turn_off: [fn(&mut Security); 3] = [
            |security| security.require_bitlocker = false,
            |security| security.require_firewall_block = false,
            |security| security.disallow_synced_data_root = false,
        ];
        for change in turn_off {
            let mut security = Security::default();
            change(&mut security);
            assert!(security.validate().is_err());
        }
    }

    #[test]
    fn config_hash_covers_only_semantics() {
        let base = Config::default();
        let mut runtime_changed = base.clone();
        runtime_changed.runtime.n_workers = 6;
        assert_eq!(
            base.config_hash().unwrap(),
            runtime_changed.config_hash().unwrap()
        );

        let mut semantics_changed = base.clone();
        semantics_changed.semantics.tau_auto_bp = 3600;
        assert_ne!(
            base.config_hash().unwrap(),
            semantics_changed.config_hash().unwrap()
        );
    }

    #[test]
    fn source_declaration_does_not_enter_the_plan_hash() {
        let base = Config::default();
        let mut other = base.clone();
        other.source.encoding = "windows-1252".to_string();
        assert_eq!(base.config_hash().unwrap(), other.config_hash().unwrap());
        // It does enter the hash of the extract.
        assert_ne!(base.source_hash().unwrap(), other.source_hash().unwrap());
    }

    #[test]
    fn the_declaration_is_validated_and_never_guessed() {
        let mut decl = SourceDecl::default();
        assert!(decl.validate().is_ok());
        decl.encoding = "auto".to_string();
        assert!(decl.validate().is_err());
        decl.encoding = "utf-8".to_string();
        decl.timezone = "auto".to_string();
        assert!(decl.validate().is_err());
        // A zone the engine does not hold cannot convert anything.
        decl.timezone = "Europe/Madird".to_string();
        assert!(decl.validate().is_err());
        decl.timezone = "Europe/Madrid".to_string();
        decl.encoding = "shift_jis".to_string();
        assert!(decl.validate().is_err());
    }

    #[test]
    fn an_excel_or_odbc_declaration_is_validated_and_never_guessed() {
        let excel = ExcelDecl {
            range: "Hoja1!A1:AZ*".to_string(),
            date_system: "1900".to_string(),
        };
        let decl = SourceDecl {
            excel: Some(excel),
            ..SourceDecl::default()
        };
        assert!(decl.validate().is_ok());

        let mut bad = decl.clone();
        bad.excel.as_mut().unwrap().date_system = "1902".to_string();
        assert!(bad.validate().is_err());
        let mut bad = decl.clone();
        bad.excel.as_mut().unwrap().date_system = "1904".to_string();
        bad.excel.as_mut().unwrap().range = "  ".to_string();
        assert!(bad.validate().is_err());

        let odbc = OdbcSourceDecl {
            object_name: "LB".to_string(),
            connection_string: "Driver={ODBC Driver 18 for SQL Server};Server=db;".to_string(),
            statement: "SELECT * FROM LB".to_string(),
            dialect: "sqlserver".to_string(),
        };
        let mut decl = SourceDecl {
            odbc: Some(odbc),
            ..SourceDecl::default()
        };
        // A SQL source declares its isolation (docs/04 §1.0.1).
        assert!(decl.validate().is_err());
        decl.isolation = Some(SqlIsolation::Snapshot);
        assert!(decl.validate().is_ok());

        let mut bad = decl.clone();
        bad.odbc.as_mut().unwrap().dialect = "db2".to_string();
        assert!(bad.validate().is_err());
        let mut bad = decl.clone();
        bad.odbc.as_mut().unwrap().dialect = "oracle".to_string();
        bad.odbc.as_mut().unwrap().statement = String::new();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn the_optional_declarations_round_trip_and_keep_their_hash() {
        let mut config = Config::default();
        config.source.connector = Some("csv-rfc4180".to_string());
        config.source.isolation = Some(SqlIsolation::Snapshot);
        config.source.csv_dialect = Some(crate::csv::CsvDialect::semicolon_crlf());
        let mut key = std::collections::BTreeMap::new();
        key.insert("DM".to_string(), vec!["USUBJID".to_string()]);
        config.source.sort_key = Some(key);
        config.source.source_freeze_ref = Some(SourceFreezeRef {
            who: "DOM\\jbolado".to_string(),
            when: "2026-01-01T00:00:00Z".to_string(),
            reference: "CHG-0001".to_string(),
        });
        config.source.excel = Some(ExcelDecl {
            range: "Hoja1!A1:AZ*".to_string(),
            date_system: "1900".to_string(),
        });
        config.source.odbc = Some(OdbcSourceDecl {
            object_name: "LB".to_string(),
            connection_string: "Driver={ODBC Driver 18 for SQL Server};Server=db;".to_string(),
            statement: "SELECT * FROM LB".to_string(),
            dialect: "sqlserver".to_string(),
        });
        let text = config.to_toml().unwrap();
        let back = Config::from_toml(&text).unwrap();
        assert_eq!(config, back);
        assert_eq!(config.source_hash().unwrap(), back.source_hash().unwrap());
        // An undeclared field is refused.
        let bad = text.replace("[source]", "[source]\nunknown = 1");
        assert!(Config::from_toml(&bad).is_err());
    }

    #[test]
    fn toml_round_trips() {
        let config = Config::default();
        let text = config.to_toml().unwrap();
        let back = Config::from_toml(&text).unwrap();
        assert_eq!(config, back);
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let text = "[semantics]\nrows_per_block = 10\nunknown = 1\n";
        assert!(Config::from_toml(text).is_err());
    }

    #[test]
    fn version_check_refuses_a_different_unicode_version() {
        let mut config = Config::default();
        assert!(config.check_versions().is_ok());
        config.semantics.unicode_version = "15.0.0".to_string();
        assert!(config.check_versions().is_err());
    }

    #[test]
    fn synced_data_roots_are_detected() {
        let mut config = Config::default();
        assert!(!config.data_root_is_synced());
        config.runtime.data_root =
            r"C:\Users\analyst\OneDrive\Escritorio\CRUCIBLE-data".to_string();
        assert!(config.data_root_is_synced());
    }

    fn identity(extra: &[(&str, &str)]) -> Identity {
        Identity {
            kind: crate::contract::IdentityKind::File,
            dsn: Some(r"C:\vault\XP-301".to_string()),
            schema: None,
            api_version: Some("26.1".to_string()),
            remote_id: None,
            hosts: Vec::new(),
            extra: extra
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        }
    }

    fn project() -> ProjectDecl {
        ProjectDecl {
            idempotency_domain: "XP-301 x vault-xyz".to_string(),
            target_application: "vault-edc".to_string(),
            sink: SinkKind::SinkEdcMigratorPackage,
            source_profile: SourceProfile::GenericOdm,
            source_profile_version: 1,
            mapping_template: "generic_odm/cdash-core@3".to_string(),
            identity_prod: identity(&[("study", "XP-301")]),
            identity_test: Some(identity(&[("study", "XP-301"), ("environment", "test")])),
            required_external_signoffs: default_required_signoffs(),
        }
    }

    #[test]
    fn the_close_act_requires_the_sponsors_qa_by_default() {
        let defaults = default_required_signoffs();
        assert_eq!(defaults.len(), 1);
        assert_eq!(defaults[0].point, "close_act");
        assert_eq!(defaults[0].role, "sponsor_qa");

        // A project may add a point; an unknown point or an empty role is
        // refused (docs/22 §6.1, H-247).
        let mut decl = project();
        decl.required_external_signoffs.push(RequiredSignoff {
            point: "signoff_2".to_string(),
            role: "sponsor_data_owner".to_string(),
        });
        decl.validate().unwrap();

        let mut decl = project();
        decl.required_external_signoffs[0].point = "purge".to_string();
        assert!(decl.validate().is_err());

        let mut decl = project();
        decl.required_external_signoffs[0].role = "  ".to_string();
        assert!(decl.validate().is_err());
    }

    #[test]
    fn the_project_section_is_parsed_and_validated() {
        let config = Config {
            project: Some(project()),
            ..Config::default()
        };
        config.validate().unwrap();
        let text = config.to_toml().unwrap();
        let parsed = Config::from_toml(&text).unwrap();
        assert_eq!(parsed, config);
        assert_eq!(
            parsed.project.as_ref().unwrap().sink,
            SinkKind::SinkEdcMigratorPackage
        );
    }

    #[test]
    fn a_configuration_with_every_declaration_round_trips_through_toml() {
        let source = SourceDecl {
            path: Some(r"C:\a\package".to_string()),
            csv_dialect: Some(crate::csv::CsvDialect::default()),
            sort_key: Some(
                [("DM".to_string(), vec!["USUBJID".to_string()])]
                    .into_iter()
                    .collect(),
            ),
            source_freeze_ref: Some(SourceFreezeRef {
                who: "data manager".to_string(),
                when: "2026-01-15".to_string(),
                reference: "CHG-4471".to_string(),
            }),
            ..SourceDecl::default()
        };
        let config = Config {
            project: Some(project()),
            source,
            ..Config::default()
        };
        let text = config.to_toml().unwrap();
        let parsed = Config::from_toml(&text).unwrap();
        assert_eq!(parsed, config);
        parsed.validate().unwrap();
    }

    #[test]
    fn an_unknown_key_in_the_project_section_is_refused() {
        let config = Config {
            project: Some(project()),
            ..Config::default()
        };
        let text = config.to_toml().unwrap() + "\n[project]\nunknown = 1\n";
        assert!(Config::from_toml(&text).is_err());
    }

    #[test]
    fn a_mapping_template_must_have_the_documented_shape_and_profile() {
        assert_eq!(
            parse_mapping_template("generic_odm/cdash-core@3").unwrap(),
            ("generic_odm".to_string(), "cdash-core".to_string(), 3)
        );
        assert!(parse_mapping_template("generic_odm/cdash-core").is_err());
        assert!(parse_mapping_template("generic_odm/cdash-core@0").is_err());
        assert!(parse_mapping_template("generic_odm/cdash-core@x").is_err());
        assert!(parse_mapping_template("unknown/cdash-core@3").is_err());
        let mut declared = project();
        declared.mapping_template = "rave/cdash-core@3".to_string();
        assert!(declared.validate().is_err());
    }

    #[test]
    fn the_source_path_is_not_part_of_the_source_hash() {
        let first = Config {
            source: SourceDecl {
                path: Some(r"C:\a\package".to_string()),
                ..SourceDecl::default()
            },
            ..Config::default()
        };
        let mut second = first.clone();
        second.source.path = Some(r"D:\b\package".to_string());
        assert_eq!(first.source_hash().unwrap(), second.source_hash().unwrap());
        second.source.encoding = "windows-1252".to_string();
        assert_ne!(first.source_hash().unwrap(), second.source_hash().unwrap());
    }

    #[test]
    fn an_empty_project_declaration_is_refused() {
        let mut declared = project();
        declared.idempotency_domain = "  ".to_string();
        assert!(declared.validate().is_err());
        let mut declared = project();
        declared.source_profile_version = 0;
        assert!(declared.validate().is_err());
    }
}
