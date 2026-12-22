//! Auditor 2 of GATE 3.2: the independent implementation (`verifier-py`).
//!
//! **Both auditors always run, in parallel** (docs/04 §3.2.1): the process
//! starts before Auditor 1's transformation and its document is read only after
//! it, so the engine never sees Auditor 2's verdict before Auditor 1 has
//! committed its own. The auditor reads the extract of A, the plan, the
//! rulepack, the template, the design and the signed decisions of the run,
//! applies the operations with its own `ops.py` — it calls no Rust and reads no
//! B — and writes the digests of B per pair and per block.
//!
//! A run whose Auditor 2 does not speak is **refused**: there is no fallback to
//! a second execution of the engine, which would not be an independent
//! implementation (IMPLEMENTATION_NOTES.md D-169).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::ReasonCode;
use serde::Deserialize;

/// The schema of the document Auditor 2 writes.
pub const AUDITOR2_SCHEMA: &str = "crucible.auditor2.v1";

/// The control totals of a pair, as Auditor 2 computed them.
#[derive(Debug, Clone, Deserialize)]
pub struct Auditor2Totals {
    /// Rows of A read.
    pub a_rows: u64,
    /// Cells of A read.
    pub a_cells: u64,
    /// Rows of B written.
    pub b_rows: u64,
    /// Cells of B written.
    pub b_cells: u64,
    /// Rows held.
    pub held_rows: u64,
    /// Rows a signed decision keeps out of B.
    #[serde(default)]
    pub skipped_rows: u64,
    /// Rows that need a decision.
    pub manual_review_count: u64,
}

/// One tranche of a pair, as Auditor 2 computed it.
#[derive(Debug, Clone, Deserialize)]
pub struct Auditor2Tranche {
    /// `<form>/<source>/<block>/<profile>`.
    pub tranche_id: String,
    /// The pair.
    pub pair: String,
    /// The block.
    pub block: u32,
    /// The profile.
    pub profile: String,
    /// The digest of the rows of the tranche, in order.
    pub rows_digest: String,
    /// Rows of B.
    pub b_rows: u64,
    /// Cells of B.
    pub b_cells: u64,
}

/// One pair, as Auditor 2 computed it.
#[derive(Debug, Clone, Deserialize)]
pub struct Auditor2Pair {
    /// `<table>→<target>`.
    pub pair: String,
    /// The digest of every row of B, in order.
    pub rows_digest: String,
    /// The digest of the RAW digests of the held rows, in order.
    pub held_digest: String,
    /// The control totals.
    pub totals: Auditor2Totals,
    /// Rows per profile.
    pub by_profile: BTreeMap<String, u64>,
    /// The tranches of the pair.
    pub tranches: Vec<Auditor2Tranche>,
}

/// The document Auditor 2 writes.
#[derive(Debug, Clone, Deserialize)]
pub struct Auditor2Document {
    /// `crucible.auditor2.v1`.
    pub schema: String,
    /// The implementation that produced it.
    pub implementation: String,
    /// The extract it read.
    pub extract_hash: String,
    /// The plan it read.
    pub plan_hash: String,
    /// The pairs, in the load order of the plan.
    pub pairs: Vec<Auditor2Pair>,
    /// `PASS` or `FAIL`.
    pub verdict: String,
}

/// What Auditor 2 reads: the same inputs Auditor 1 reads.
#[derive(Debug, Clone)]
pub struct AuditorInputs {
    /// The configuration of the study.
    pub config_path: PathBuf,
    /// The directory of the run.
    pub run_dir: PathBuf,
    /// The directory of the extract.
    pub extract_dir: PathBuf,
    /// The design in force.
    pub design_path: PathBuf,
    /// The directory of the design changes, when the study declares one.
    pub design_changes: Option<PathBuf>,
    /// The design changes already applied.
    pub applied_path: PathBuf,
    /// The interpreter; `CRUCIBLE_VERIFIER_PYTHON` or `python` when absent.
    pub python: Option<String>,
    /// The directory that holds `crucible_verifier`; `CRUCIBLE_VERIFIER_PY` or
    /// the `verifier-py` directory of the workspace when absent.
    pub module_path: Option<PathBuf>,
}

impl AuditorInputs {
    /// The inputs of a study, as the engine resolves them.
    ///
    /// The interpreter and the verifier package come, in order, from the
    /// environment variables, from the installation layout next to the
    /// executable (`<exe dir>\..\runtime\python\python.exe` and
    /// `<exe dir>\..\share\verifier-py`), or from the development fallback.
    pub fn of(
        config_path: &Path,
        run_dir: &Path,
        extract_dir: &Path,
        design_path: &Path,
        design_changes: Option<&Path>,
        applied_path: &Path,
    ) -> AuditorInputs {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        let (python, module_path) = crate::install::resolve_verifier(
            std::env::var("CRUCIBLE_VERIFIER_PYTHON").ok(),
            std::env::var("CRUCIBLE_VERIFIER_PY")
                .ok()
                .map(PathBuf::from),
            exe_dir.as_deref(),
            &|path| path.exists(),
        );
        AuditorInputs {
            config_path: config_path.to_path_buf(),
            run_dir: run_dir.to_path_buf(),
            extract_dir: extract_dir.to_path_buf(),
            design_path: design_path.to_path_buf(),
            design_changes: design_changes.map(Path::to_path_buf),
            applied_path: applied_path.to_path_buf(),
            python,
            module_path,
        }
    }

    /// The interpreter named by the inputs, or `python` on `PATH`.
    pub(crate) fn interpreter(&self) -> String {
        self.python.clone().unwrap_or_else(|| "python".to_string())
    }

    /// The package directory named by the inputs, or the repository's
    /// `verifier-py` in a development checkout.
    pub(crate) fn module_path(&self) -> PathBuf {
        if let Some(path) = &self.module_path {
            return path.clone();
        }
        // The workspace layout: `<root>/crates/crucible-engine` next to
        // `<root>/verifier-py`.
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("verifier-py")
    }
}

/// Auditor 2 while it runs.
#[derive(Debug)]
pub struct Running {
    child: Child,
    document: PathBuf,
    log: PathBuf,
    cleanup: Option<PathBuf>,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(directory) = self.cleanup.take() {
            let _ = std::fs::remove_dir_all(directory);
        }
    }
}

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(ReasonCode::PreconditionFailed)
        .with_address(format!("gate3.2: {what}"))
}

/// The data root of an extract directory (`<root>\projects\<p>\extracts\<hash>`).
fn data_root_of(extract_dir: &Path) -> Option<PathBuf> {
    extract_dir
        .ancestors()
        .find(|path| path.file_name().and_then(|name| name.to_str()) == Some("projects"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

/// Builds a temporary plaintext view of the encrypted extract for Auditor 2
/// (docs/14 §4.2, §10, W6).
///
/// The verifier has its own pure-Python age decryptor, but on a large study
/// (A_control: 157 MB of snapshots) it is too slow; the host therefore
/// decrypts the snapshot files into a process-temporary folder under
/// `<data_root>\tmp\` and the folder is deleted when Auditor 2 ends. Only the
/// manifest and the snapshots the verifier reads are written. The decisions
/// file stays encrypted and is decrypted by the verifier with the key in its
/// environment.
fn prepare_extract_view(
    inputs: &AuditorInputs,
    identity: &crucible_core::age::Identity,
) -> Result<Option<PathBuf>> {
    let manifest_path = inputs.extract_dir.join("manifest.json");
    let bytes = std::fs::read(&manifest_path)
        .map_err(|_| refused("the manifest of the extract cannot be read"))?;
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| refused("the extract manifest is not JSON"))?;
    let encrypted = manifest
        .get("objects")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|objects| {
            objects.iter().any(|object| {
                object
                    .get("blocks")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|blocks| {
                        blocks.iter().any(|block| {
                            block
                                .get("snapshot")
                                .and_then(|snapshot| snapshot.get("path"))
                                .and_then(serde_json::Value::as_str)
                                .is_some_and(|path| path.ends_with(".age"))
                        })
                    })
            })
        });
    if !encrypted {
        return Ok(None);
    }
    let root = data_root_of(&inputs.extract_dir).unwrap_or_else(|| inputs.run_dir.clone());
    let tmp_root = root.join("tmp");
    std::fs::create_dir_all(&tmp_root)
        .map_err(|_| refused("the temporary directory for Auditor 2"))?;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let directory = tmp_root.join(format!(
        "auditor2-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory)
        .map_err(|_| refused("the temporary directory for Auditor 2"))?;
    let result = (|| -> Result<()> {
        let objects = manifest
            .get_mut("objects")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| refused("the extract manifest has no objects"))?;
        for object in objects.iter_mut() {
            let Some(blocks) = object
                .get_mut("blocks")
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            for block in blocks.iter_mut() {
                let Some(snapshot) = block
                    .get_mut("snapshot")
                    .and_then(serde_json::Value::as_object_mut)
                else {
                    continue;
                };
                let Some(path) = snapshot
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
                else {
                    continue;
                };
                if !path.ends_with(".age") {
                    continue;
                }
                let source = inputs
                    .extract_dir
                    .join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                let plaintext = crucible_pipeline::atrest::read_plain_with(&source, identity)
                    .map_err(|_| refused("a snapshot of the extract cannot be decrypted"))?;
                let relative = path.strip_suffix(".age").unwrap_or(&path).to_string();
                let target = directory.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|_| refused("the temporary extract directory"))?;
                }
                std::fs::write(&target, &plaintext)
                    .map_err(|_| refused("the temporary snapshot"))?;
                snapshot.insert("path".to_string(), serde_json::Value::String(relative));
            }
        }
        let manifest_bytes =
            serde_json::to_vec(&manifest).map_err(|_| refused("the temporary extract manifest"))?;
        std::fs::write(directory.join("manifest.json"), &manifest_bytes)
            .map_err(|_| refused("the temporary extract manifest"))?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(Some(directory)),
        Err(error) => {
            let _ = std::fs::remove_dir_all(&directory);
            Err(error)
        }
    }
}

/// Starts Auditor 2. The process runs while Auditor 1 transforms.
pub fn start(inputs: &AuditorInputs) -> Result<Running> {
    let directory = inputs.run_dir.join("auditor2");
    std::fs::create_dir_all(&directory).map_err(|_| refused("the auditor2 directory"))?;
    let document = directory.join("document.json");
    let log = directory.join("auditor2.log");
    if document.exists() {
        std::fs::remove_file(&document).map_err(|_| refused("the previous document"))?;
    }
    let out = std::fs::File::create(&log).map_err(|_| refused("the log of Auditor 2"))?;
    let errors = out
        .try_clone()
        .map_err(|_| refused("the log of Auditor 2"))?;
    let identity = crucible_pipeline::atrest::key_for(&inputs.extract_dir);
    let view = match &identity {
        Some(identity) => prepare_extract_view(inputs, identity)?,
        None => None,
    };
    let extract_dir = view.clone().unwrap_or_else(|| inputs.extract_dir.clone());
    let mut command = Command::new(inputs.interpreter());
    crate::platform::no_window(&mut command);
    command
        .arg("-m")
        .arg("crucible_verifier")
        .arg("transform")
        .arg("--config")
        .arg(&inputs.config_path)
        .arg("--run")
        .arg(&inputs.run_dir)
        .arg("--extract")
        .arg(&extract_dir)
        .arg("--design")
        .arg(&inputs.design_path)
        .arg("--applied")
        .arg(&inputs.applied_path)
        .arg("--out")
        .arg(&document)
        .env("PYTHONPATH", inputs.module_path())
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(errors));
    if let Some(changes) = &inputs.design_changes {
        command.arg("--design-changes").arg(changes);
    }
    // The project data key is handed to Auditor 2 in the child's environment
    // only (never argv, never a log): the verifier decrypts the signed
    // decisions with it (docs/14 §4.2, §10, W6).
    if let Some(identity) = identity {
        command.env("CRUCIBLE_DATA_KEY", identity.to_text());
    }
    let child = command.spawn().map_err(|error| {
        if let Some(directory) = &view {
            let _ = std::fs::remove_dir_all(directory);
        }
        refused(&format!("Auditor 2 (verifier-py) did not start: {error}"))
    })?;
    Ok(Running {
        child,
        document,
        log,
        cleanup: view,
    })
}

impl Running {
    /// Waits for Auditor 2 and reads its document.
    pub fn finish(mut self) -> Result<(Auditor2Document, PathBuf)> {
        let status = self
            .child
            .wait()
            .map_err(|error| refused(&format!("Auditor 2 did not finish: {error}")))?;
        if !status.success() {
            let text = std::fs::read_to_string(&self.log).unwrap_or_default();
            let tail: String = text
                .lines()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" | ");
            let exit = status
                .code()
                .map(|code| format!("exit code {code}"))
                .unwrap_or_else(|| "no exit code".to_string());
            return Err(refused(&format!(
                "Auditor 2 (verifier-py) refused the run ({exit}): {tail}"
            )));
        }
        let bytes =
            std::fs::read(&self.document).map_err(|_| refused("Auditor 2 wrote no document"))?;
        let document: Auditor2Document = serde_json::from_slice(&bytes)
            .map_err(|_| refused("the document of Auditor 2 is not readable"))?;
        if document.schema != AUDITOR2_SCHEMA {
            return Err(refused("the document of Auditor 2 has another schema"));
        }
        Ok((document, self.document.clone()))
    }
}

/// Runs Auditor 2 and reads its document.
pub fn run(inputs: &AuditorInputs) -> Result<(Auditor2Document, PathBuf)> {
    start(inputs)?.finish()
}
