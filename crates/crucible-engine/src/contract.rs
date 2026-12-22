//! `contract.snapshot`: the contract of each identity, frozen by a run
//! (docs/20 §7.2.3, docs/20 §8, docs/04 GATE 0 #6, docs/05 §1.6).
//!
//! With the EDC sinks the contract **is** the casebook design (H-226): the
//! vendor's CDE file is kept as received, the normalised `cde.json` is written
//! next to it, and `contract_hash` covers the canonical design plus the pinned
//! API version (docs/05 §1.0, H-203). The V sample stays in GATE 2 (H-178).
//!
//! docs/20 gives the path `runs\<run_id>\contract\<identity>\contract.json`
//! but no schema; `schemas/contract_snapshot.v1.json` is the answer of
//! IMPLEMENTATION_NOTES.md Q-49.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::jcs;
use crucible_core::schema::Schema;
use crucible_core::taxonomy::SinkKind;
use crucible_ledger::manifest;
use crucible_ledger::sign::{SigningKey, VerifyingKey};
use crucible_load::{cde, sds, EdcContract};
use crucible_pipeline::extract::FileRef;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::project::ProjectFile;

/// Schema tag of a contract snapshot.
pub const CONTRACT_SNAPSHOT_SCHEMA: &str = "crucible.contract_snapshot.v1";

/// The JSON Schema of a contract snapshot, embedded.
const SCHEMA_TEXT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../schemas/contract_snapshot.v1.json"
));

/// The compiled schema of a contract snapshot.
pub fn schema() -> Result<Schema> {
    Schema::from_json(SCHEMA_TEXT)
}

/// What the design holds, by count; never a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignCounts {
    /// Event groups.
    pub event_groups: u64,
    /// Events, over every group.
    pub events: u64,
    /// Forms.
    pub forms: u64,
    /// Item groups, over every form.
    pub item_groups: u64,
    /// Items, over every item group.
    pub items: u64,
    /// Codelists.
    pub codelists: u64,
    /// Rules.
    pub rules: u64,
}

/// The contract of one identity, as frozen by a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractSnapshot {
    /// Schema tag.
    pub schema: String,
    /// Project the run belongs to.
    pub project_id: String,
    /// The run that froze the contract.
    pub run_id: String,
    /// `test` or `prod`.
    pub identity: String,
    /// `hash(Identity)` (docs/05 §1.1).
    pub identity_hash: Hash,
    /// `contract_hash` over the canonical design and the pinned API version.
    pub contract_hash: Hash,
    /// The pinned API version (H-203).
    pub api_version: String,
    /// The casebook version of the design.
    pub casebook_version: String,
    /// The sink of the project.
    pub sink: SinkKind,
    /// The CDE file as received.
    pub cde_vendor: FileRef,
    /// The normalised `cde.json`.
    pub cde_normalised: FileRef,
    /// The SDS, when the identity declares one.
    pub sds: Option<FileRef>,
    /// What the design holds.
    pub counts: DesignCounts,
    /// Signature of the installation over the snapshot (docs/20 §0.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// The directory of an identity's contract inside a run.
pub fn directory(data_root: &Path, project_id: &str, run_id: &str, identity: &str) -> PathBuf {
    crate::run::run_dir(data_root, project_id, run_id)
        .join("contract")
        .join(identity)
}

/// Takes the contract snapshot of one identity of a run.
///
/// The CDE file and the SDS directory are **declared by the identity**
/// (`extra["cde_file"]`, `extra["sds_dir"]`): the declaration is part of
/// `hash(Identity)`, so the contract of a run is pinned to a declared design.
pub fn snapshot(
    data_root: &Path,
    project: &ProjectFile,
    run_id: &str,
    which: &str,
    signing_key: &SigningKey,
) -> Result<(ContractSnapshot, Hash)> {
    let identity = project.identity(which)?;
    if !matches!(
        project.sink,
        SinkKind::SinkEdcMigratorPackage | SinkKind::SinkEdcApi | SinkKind::SinkEdcInternal
    ) {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address(
            "contract.snapshot: Phase 2 reads the EDC design contract only (docs/05 §1.6)",
        ));
    }
    let api_version = identity
        .api_version
        .clone()
        .filter(|version| !version.is_empty())
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                .with_address("contract.snapshot: the identity pins no api_version (H-203)")
        })?;
    let cde_path = identity
        .extra
        .get("cde_file")
        .map(PathBuf::from)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address("contract.snapshot: the identity declares no cde_file")
        })?;
    let vendor_bytes = std::fs::read(&cde_path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("contract.snapshot: the CDE file")
    })?;

    let sds_ref = match identity.extra.get("sds_dir") {
        Some(directory) => {
            let directory = PathBuf::from(directory);
            let rules = sds::read_sds_dir(&directory)?;
            let mut bytes = 0u64;
            if let Ok(entries) = std::fs::read_dir(&directory) {
                for entry in entries.flatten() {
                    if entry.path().extension().and_then(|e| e.to_str()) == Some("csv") {
                        bytes += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
                    }
                }
            }
            Some((
                rules,
                FileRef {
                    path: directory.to_string_lossy().to_string(),
                    bytes,
                    plain_b3: String::new(),
                },
            ))
        }
        None => None,
    };

    let design = match &sds_ref {
        Some((rules, _)) => cde::read_cde_with_sds(&vendor_bytes, Some(rules))?,
        None => cde::read_cde(&vendor_bytes)?,
    };
    let contract = EdcContract::new(
        design,
        project.identity_prod.clone(),
        project.identity_test.clone(),
        project.sink,
    )?;
    let contract_hash = contract.contract_hash_of(identity)?;
    let design = contract.design();
    let counts = DesignCounts {
        event_groups: design.event_groups.len() as u64,
        events: design
            .event_groups
            .iter()
            .map(|group| group.events.len() as u64)
            .sum(),
        forms: design.forms.len() as u64,
        item_groups: design
            .forms
            .iter()
            .map(|form| form.item_groups.len() as u64)
            .sum(),
        items: design.item_count() as u64,
        codelists: design.codelists.len() as u64,
        rules: design.rules.len() as u64,
    };
    let normalised = design.canonical_cde()?;

    let directory = directory(data_root, &project.project_id, run_id, which);
    std::fs::create_dir_all(&directory).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("contract.snapshot: directory")
    })?;
    let vendor_name = "cde.vendor.json".to_string();
    let normalised_name = "cde.json".to_string();
    crucible_ledger::fsutil::atomic_write(&directory.join(&vendor_name), &vendor_bytes)?;
    crucible_ledger::fsutil::atomic_write(&directory.join(&normalised_name), &normalised)?;

    let snapshot = ContractSnapshot {
        schema: CONTRACT_SNAPSHOT_SCHEMA.to_string(),
        project_id: project.project_id.clone(),
        run_id: run_id.to_string(),
        identity: which.to_string(),
        identity_hash: identity.identity_hash()?,
        contract_hash,
        api_version,
        casebook_version: design.casebook_version.clone(),
        sink: project.sink,
        cde_vendor: FileRef {
            path: vendor_name,
            bytes: vendor_bytes.len() as u64,
            plain_b3: Hash::of(&vendor_bytes).to_b3(),
        },
        cde_normalised: FileRef {
            path: normalised_name,
            bytes: normalised.len() as u64,
            plain_b3: Hash::of(&normalised).to_b3(),
        },
        sds: sds_ref.map(|(rules, mut file)| {
            file.plain_b3 = rules.sds_hash.to_b3();
            file
        }),
        counts,
        signature: None,
    };

    let value = jcs::to_value(&snapshot)
        .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("contract.json"))?;
    schema()?.validate(&value)?;
    let sealed = manifest::seal(value, signing_key)?;
    crucible_ledger::fsutil::atomic_write(&directory.join("contract.json"), &sealed.to_bytes()?)?;
    Ok((snapshot, sealed.artifact_hash))
}

/// Reads the contract snapshot of one identity of a run, verifying its seal;
/// `Ok(None)` when the run has none.
pub fn read_verified(
    data_root: &Path,
    project_id: &str,
    run_id: &str,
    which: &str,
    public: &VerifyingKey,
) -> Result<Option<ContractSnapshot>> {
    let path = directory(data_root, project_id, run_id, which).join("contract.json");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(None),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("contract.json")
    })?;
    let sealed = manifest::from_value(&value)?;
    manifest::verify(&sealed, public)?;
    schema()?.validate(&sealed.document)?;
    let snapshot: ContractSnapshot = serde_json::from_value(sealed.document).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("contract.json")
    })?;
    Ok(Some(snapshot))
}
