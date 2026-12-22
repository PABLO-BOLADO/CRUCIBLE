//! Shared fixtures for the Phase 2 engine tests (project, run, extract,
//! contract and `goto`).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crucible_core::canonical::RawValue;
use crucible_core::config::{Config, SourceDecl};
use crucible_core::error::Result;
use crucible_core::hash::Hash;
use crucible_core::log::MemorySink;
use crucible_core::source::{
    CellFinding, RowStream, SourceAdapter, SourceColumn, SourceObject, SourceRow,
};
use crucible_core::taxonomy::{ReasonCode, SourceProfile};
use crucible_engine::auth::Actor;
use crucible_engine::host::Host;
use crucible_engine::platform::{BitLocker, Probes, SignatureProfile, Wer};
use crucible_pipeline::extract::{extract, ExtractRequest, SourceFacts};

/// The account the tests act as.
pub const SID: &str = "S-1-5-21-1-1001";

/// Every role, so that no capability check hides a functional failure.
pub const ROLES: &str = r#"
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-1-1001"
roles = ["Operator", "Supervisor", "Auditor", "Release"]
"#;

/// The answers GATE 0 gets from the machine, configurable per test.
pub struct TestProbes {
    pub synced: bool,
    pub bitlocker: BitLocker,
    pub signature: SignatureProfile,
    pub wer: Wer,
    pub free: Option<u64>,
}

impl Default for TestProbes {
    fn default() -> Self {
        TestProbes {
            synced: false,
            bitlocker: BitLocker::Encrypted,
            signature: SignatureProfile::Unsigned,
            wer: Wer::Disabled,
            free: Some(1 << 40),
        }
    }
}

impl Probes for TestProbes {
    fn data_root_is_synced(&self, _data_root: &str) -> bool {
        self.synced
    }
    fn bitlocker(&self, _data_root: &str) -> BitLocker {
        self.bitlocker.clone()
    }
    fn signature_profile(&self, _publisher: Option<&str>) -> SignatureProfile {
        self.signature.clone()
    }
    fn wer(&self, _executables: &[String]) -> Wer {
        self.wer.clone()
    }
    fn free_bytes(&self, _path: &str) -> Option<u64> {
        self.free
    }
}

/// A fresh data root outside the repository.
pub fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("crucible-engine-{name}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("the scratch root is created");
    path
}

/// The actor of the tests.
pub fn actor() -> Actor {
    Actor {
        sid: SID.to_string(),
        name: format!("DOM\\{SID}"),
    }
}

/// A host over an explicit data root.
pub fn host(root: &Path, probes: TestProbes) -> Host {
    let directory = root.join("config");
    std::fs::create_dir_all(&directory).expect("the config directory is created");
    std::fs::write(directory.join("roles.toml"), ROLES).expect("roles.toml is written");
    let mut config = Config::default();
    config.runtime.security.allow_dev_unsigned = true;
    // The test harness signs the close act with one identity explicitly.
    config
        .runtime
        .security
        .allow_single_identity_close_for_tests = true;
    // The harness serves the acts of the reauth list without a Windows
    // prompt; `test_reauth_from_host` runs the real SSPI exchange.
    config.runtime.security.reauth_bypass_for_tests = true;
    config.runtime.data_root = root.to_string_lossy().to_string();
    Host::new(
        config,
        root.to_path_buf(),
        Arc::new(probes),
        Arc::new(MemorySink::new()),
    )
    .expect("the host is built")
}

/// The repository root, for the committed V_vault design.
pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// A path as a TOML basic string: backslashes are escaped.
fn toml_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

/// Writes a project configuration file and returns its path.
pub fn write_config(
    root: &Path,
    project_id: &str,
    source: &Path,
    cde: &Path,
    allow_dev_unsigned: bool,
    rows_per_block: u64,
) -> PathBuf {
    let path = root.join(format!("{project_id}.toml"));
    let text = format!(
        r#"schema = "crucible.config.v1"

[semantics]
rows_per_block = {rows_per_block}
max_manual_review_records = 50
max_decisions_per_run = 120
tau_auto_bp = 3500
s_min_assign_bp = 4000
max_null_rate_required_bp = 500
v_sample_rows = 100000
unicode_version = "{unicode}"
tzdb_version = "2025b"

[source]
encoding = "utf-8"
timezone = "Europe/Madrid"
path = "{source}"

[runtime]
project = "{project_id}"
data_root = "{root}"
n_workers = 0
batch_rows = 65536
worker_mem_bytes = 2147483648
coordinator_mem_bytes = 1073741824
profile_mem_bytes = 1073741824
oom_max_halvings = 4
max_bytes_per_block = 268435456
min_free_disk_bytes = 21474836480
availability_mode = "hold"
inactivity_lock_minutes = 10

[runtime.security]
require_bitlocker = true
require_firewall_block = true
disallow_synced_data_root = true
allow_dev_unsigned = {allow_dev_unsigned}

[project]
idempotency_domain = "{project_id} x vault-test"
target_application = "vault-edc"
sink = "sink_edc_migrator_package"
source_profile = "generic_odm"
source_profile_version = 1
mapping_template = "generic_odm/cdash-core@3"

[project.identity_prod]
kind = "File"
dsn = "C:\\vault\\{project_id}"
api_version = "26.1"
hosts = []

[project.identity_prod.extra]
study = "{project_id}"
cde_file = "{cde}"

[project.identity_test]
kind = "File"
dsn = "C:\\vault\\{project_id}-test"
api_version = "26.1"
hosts = []

[project.identity_test.extra]
study = "{project_id}"
environment = "test"
cde_file = "{cde}"
"#,
        unicode = crucible_core::UNICODE_VERSION,
        source = toml_path(source),
        root = toml_path(root),
        cde = toml_path(cde),
    );
    std::fs::write(&path, text).expect("the configuration is written");
    path
}

// ---------------------------------------------------------------------------
// A source held in memory, so that the tests need no test set
// ---------------------------------------------------------------------------

/// One source object.
pub struct Object {
    pub name: &'static str,
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<RawValue>>,
}

/// A whole source in memory.
pub struct MemorySource {
    pub objects: Vec<Object>,
}

struct MemoryStream<'a> {
    object: &'a Object,
    index: usize,
}

impl RowStream for MemoryStream<'_> {
    fn next_row(&mut self, _findings: &mut Vec<CellFinding>) -> Result<Option<SourceRow>> {
        let Some(cells) = self.object.rows.get(self.index) else {
            return Ok(None);
        };
        let row = SourceRow {
            read_seq: self.index as u64,
            phys: format!("observation {} of {}.xpt", self.index + 1, self.object.name),
            cells: cells.clone(),
        };
        self.index += 1;
        Ok(Some(row))
    }
}

impl SourceAdapter for MemorySource {
    fn profile(&self) -> SourceProfile {
        SourceProfile::GenericOdm
    }

    fn objects(&self) -> Result<Vec<SourceObject>> {
        Ok(self
            .objects
            .iter()
            .map(|object| SourceObject {
                name: object.name.to_string(),
                columns: object
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(ordinal, name)| SourceColumn {
                        ordinal: ordinal as u16,
                        name: name.to_string(),
                    })
                    .collect(),
                declared_rows: Some(object.rows.len() as u64),
            })
            .collect())
    }

    fn open(&self, object: &str) -> Result<Box<dyn RowStream + '_>> {
        let found = self
            .objects
            .iter()
            .find(|candidate| candidate.name == object)
            .expect("the object exists");
        Ok(Box::new(MemoryStream {
            object: found,
            index: 0,
        }))
    }
}

fn text(value: &str) -> RawValue {
    RawValue::Text(value.to_string())
}

/// The three rows of `DM` and the two of `VS` every test uses.
pub fn dm_rows() -> Vec<Vec<RawValue>> {
    vec![
        vec![text("S-0002"), text("03 OCT 2024"), text("19")],
        vec![text("S-0001"), text("10 MAY 2005"), RawValue::Null],
        vec![text("S-0003"), text("01 JAN 2000"), text("24")],
    ]
}

/// The source of the tests.
pub fn memory_source() -> MemorySource {
    MemorySource {
        objects: vec![
            Object {
                name: "DM",
                columns: vec!["SUBJID", "BRTHDAT", "AGE"],
                rows: dm_rows(),
            },
            Object {
                name: "VS",
                columns: vec!["SUBJID", "SYSBP", "WEIGHT"],
                rows: vec![
                    vec![text("S-0001"), text("120"), text("70")],
                    vec![text("S-0001"), text("118"), text("71")],
                ],
            },
        ],
    }
}

/// The `row_ordinal` a row of `DM` gets in the extract: the rows are sorted by
/// the canonical bytes of the whole row (docs/04 §1.0.2).
pub fn expected_ordinal(rows: &[Vec<RawValue>], subjid: &str) -> u64 {
    let mut keyed: Vec<(Vec<u8>, u64)> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut bytes = Vec::new();
            for cell in row {
                bytes.extend_from_slice(&crucible_core::canonical::raw_encode(cell));
            }
            (bytes, index as u64)
        })
        .collect();
    keyed.sort();
    let position = keyed
        .iter()
        .position(|(_, index)| rows[*index as usize][0] == text(subjid))
        .expect("the subject is in the source");
    position as u64
}

/// Writes a real extract under `projects\<project_id>\extracts\` with the
/// pipeline, and returns its `extract_hash`.
pub fn build_extract(root: &Path, project_id: &str, key: [u8; 32], rows_per_block: u64) -> Hash {
    let request = ExtractRequest {
        project_id: project_id.to_string(),
        profile: SourceProfile::GenericOdm,
        declaration: SourceDecl::default(),
        rows_per_block,
        key,
        data_key: crucible_core::age::Identity::parse(
            "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33",
        )
        .expect("the test data key parses"),
        engine_version: crucible_core::ENGINE_VERSION.to_string(),
        unicode_version: crucible_core::UNICODE_VERSION.to_string(),
        extracts_dir: root.join("projects").join(project_id).join("extracts"),
        tmp_dir: root
            .join("tmp")
            .join(format!("job-test-{project_id}-{rows_per_block}")),
        run_bytes: 1 << 20,
        profile_mem_bytes: 1 << 20,
        max_bytes_per_block: 1 << 20,
    };
    let facts = SourceFacts {
        connector: "xpt-v5".to_string(),
        connector_version: 1,
        ..SourceFacts::default()
    };
    extract(&memory_source(), facts, None, &request)
        .expect("the extract is written")
        .extract_hash
}

/// The project key of a project, as the host wrapped it.
pub fn project_key(root: &Path, project_id: &str) -> [u8; 32] {
    crucible_engine::keys::load_project_key(root, project_id)
        .expect("the key is read")
        .expect("the project has a key")
}

/// The events of a project's chain.
pub fn events(root: &Path, project_id: &str) -> Vec<crucible_ledger::Event> {
    crucible_engine::run::events(root, project_id).expect("the chain is read")
}

/// Why a request failed, in the words of the CLI.
pub fn refusal(response: &crucible_engine::rpc::Response) -> (u8, String, Option<String>) {
    let error = response.error.as_ref().expect("the request failed");
    (
        error.data.exit_code,
        error
            .data
            .reason_code
            .clone()
            .unwrap_or_else(|| "-".to_string()),
        error.data.address.clone(),
    )
}

/// A reason code, for the assertions.
pub fn reason(response: &crucible_engine::rpc::Response) -> Option<ReasonCode> {
    response
        .error
        .as_ref()
        .and_then(|error| error.data.reason_code.as_deref())
        .and_then(ReasonCode::parse)
}
