//! GATE 1: the immutable extract (docs/04 §1.0-§1.7, docs/20 §8 and §10).
//!
//! **A is read once, read-only** (docs/04 §1.0.1). The extract is materialized
//! in two phases (H-126):
//!
//! * **phase a** reads every object once and spills **sorted runs** into
//!   `tmp\<job_id>\runs\<object>\`;
//! * **phase b** k-way merges the runs, assigns the `row_ordinal` — stable
//!   forever, because the extract is the keystone — cuts the blocks by rows
//!   only (docs/04 §1.1) and writes, in the same pass, the snapshot, the cell
//!   index, the pre-classification, the coverage matrix, the column × block
//!   digests and the profile.
//!
//! GATE 1 is **not resumable** (H-115): any failure discards the partial
//! extract and its `tmp\`, and the caller records `EXTRACT_ABORTED`.
//!
//! The extract is published atomically: everything is written under
//! `tmp\<job_id>\extract\` and moved to `extracts\<extract_hash>\` once the
//! manifest is sealed (docs/01 §6.2).
//!
//! **What is written** (docs/20 §8, paths relative to the extract):
//!
//! ```text
//! manifest.json
//! snapshot/<object>/<block>.parquet
//! cellindex/<object>/<block>.parquet
//! cellindex/keymap/<object>/<key>.parquet
//! profile/<object>.parquet
//! profile/<object>.{distinct,shapes,tokens,forms}-<n>.parquet
//! preclass/<object>/<block>.parquet
//! coverage/<object>/<block>.cov
//! ```
//!
//! The artifacts that carry cell values (`snapshot`, `profile`) are written
//! **unencrypted** behind the cipher abstraction of IMPLEMENTATION_NOTES.md
//! Q-29; the manifest declares it (`unencrypted = true`).

pub mod blocks;
pub mod diff;
pub mod profile;
pub mod run;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crucible_core::age::Identity;
use crucible_core::canonical::{composite_key, raw_encode, RawValue};
use crucible_core::config::SourceDecl;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{DigestKeys, Hash};
use crucible_core::ids::col_to_letters;
use crucible_core::merkle;
use crucible_core::parquet::{write as parquet_write, Column, ColumnType, Values, WriteOptions};
use crucible_core::source::{CellFinding, SourceAdapter, SourceObject};
use crucible_core::taxonomy::{ReasonCode, SourceProfile};
use serde::{Deserialize, Serialize};

use crate::consistency::{check_declared_rows, RecordCheck, RecordSets};
use crate::source::odm::OdmCounts;
use crate::source::profile::{GenericOdmSource, PackageFile, SideStreams};

pub use blocks::{BlockManifest, FileRef};
pub use profile::ColumnStats;
pub use run::RunRow;

/// The schema tag of the extract manifest (IMPLEMENTATION_NOTES.md Q-30).
pub const EXTRACT_MANIFEST_SCHEMA: &str = "crucible.extract_manifest.v1";
/// The Parquet layout of every artifact of the extract (docs/20 §10).
pub const LAYOUT: &str = "crucible.parquet_layout.v1";
/// Cap on the duplicate groups listed in the manifest; beyond it only the
/// counts are recorded (IMPLEMENTATION_NOTES.md D-40).
pub const MAX_DUPLICATE_GROUPS_IN_MANIFEST: usize = 1000;
/// Rows of an exact table per Parquet file (IMPLEMENTATION_NOTES.md D-44).
pub const TABLE_ROWS_PER_FILE: usize = 1_000_000;

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(ReasonCode::ExtractAborted)
        .with_address(format!("extract: {what}"))
}

/// Reborrows an optional consistency check, so that one caller can feed
/// several objects and then close the check.
fn reborrow<'a>(option: &'a mut Option<&mut ConsistencyCheck>) -> Option<&'a mut ConsistencyCheck> {
    match option {
        Some(check) => Some(&mut **check),
        None => None,
    }
}

/// What the caller declares and provides for one extraction.
#[derive(Debug, Clone)]
pub struct ExtractRequest {
    /// Project the extract belongs to (extraction is project-scoped, H-177).
    pub project_id: String,
    /// The source profile of the project (docs/03 §14.2).
    pub profile: SourceProfile,
    /// The `[source]` declaration; it is part of the extract (docs/14 §2).
    pub declaration: SourceDecl,
    /// Rows per block, fixed in the extract (docs/04 §1.1).
    pub rows_per_block: u64,
    /// The project key `K` (docs/02 §A.7.1).
    pub key: [u8; 32],
    /// The project data key (age X25519): encrypts the files with PHI
    /// (docs/14 §4.2, §4.3, W6).
    pub data_key: Identity,
    /// Engine version, recorded in the manifest (docs/14 §11).
    pub engine_version: String,
    /// Unicode version of the engine (docs/02 §A.5b).
    pub unicode_version: String,
    /// `projects\<project_id>\extracts\`.
    pub extracts_dir: PathBuf,
    /// `tmp\<job_id>\`; deleted when GATE 1 ends, successfully or not.
    pub tmp_dir: PathBuf,
    /// Memory budget of one sorted run of phase a.
    pub run_bytes: u64,
    /// Memory before the exact counts spill to disk (docs/04 §1.5.1).
    pub profile_mem_bytes: u64,
    /// Warning threshold per block (docs/04 §1.1).
    pub max_bytes_per_block: u64,
}

/// The facts of the source that are not rows.
#[derive(Debug, Clone, Default)]
pub struct SourceFacts {
    /// Counts of the ODM pass, when the source has an ODM file.
    pub odm: Option<OdmCounts>,
    /// `ItemGroupData` per dataset, when the source has an ODM file.
    pub odm_item_groups: BTreeMap<String, u64>,
    /// The namespace of the record-id extension, as it appeared.
    pub record_id_namespace: Option<String>,
    /// Counts of the side streams (docs/04 §1.9).
    pub side_streams: Option<SideStreams>,
    /// The rows of the side streams, when the source declares them.
    pub side_stream_rows: Option<crate::source::profile::SideStreamRows>,
    /// The subjects that carry a signature in the ODM.
    pub signed_subjects: Vec<String>,
    /// The study the source package declares (`package.json` → `study`).
    pub legacy_study: Option<String>,
    /// Every file of the package, with its digest (docs/04 §1.8).
    pub package_files: Vec<PackageFile>,
    /// The file that supplies each object, when the source declares one.
    pub files_by_object: BTreeMap<String, String>,
    /// The label the package declares for each object, when it declares one.
    pub labels_by_object: BTreeMap<String, String>,
    /// The connector that read the data.
    pub connector: String,
    /// The version of its type-mapping table (docs/02 §A.3.1 rule 4c).
    pub connector_version: u32,
}

/// The XPT ↔ ODM check, fed while the rows are read.
#[derive(Debug)]
pub struct ConsistencyCheck {
    sets: RecordSets,
    record_id_columns: BTreeMap<String, u16>,
}

impl ConsistencyCheck {
    /// Builds the check from an ODM scan and the `RECORDID` column of every
    /// dataset that also exists in the ODM.
    pub fn new(
        scan: crate::source::odm::OdmScan,
        record_id_columns: BTreeMap<String, u16>,
    ) -> ConsistencyCheck {
        let (sets, _counts) = RecordSets::from_scan(scan);
        ConsistencyCheck {
            sets,
            record_id_columns,
        }
    }

    /// Feeds one row of a dataset that also exists in the ODM.
    pub fn observe(&mut self, dataset: &str, cells: &[RawValue]) {
        let Some(ordinal) = self.record_id_columns.get(dataset).copied() else {
            return;
        };
        let id = match cells.get(ordinal as usize) {
            Some(RawValue::Text(text)) => Some(text.as_bytes().to_vec()),
            Some(RawValue::Bytes(bytes)) => Some(bytes.clone()),
            _ => None,
        };
        self.sets.observe_xpt_row(dataset, id.as_deref());
    }

    /// Closes the check: what is left in the ODM sets has no XPT row.
    pub fn finish(&mut self) -> RecordCheck {
        self.sets.finish()
    }
}

/// One column of an object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnManifest {
    /// 0-based `col_ordinal`.
    pub ordinal: u16,
    /// The letter of the column in the snapshot (`A`, `B`, … `AA`).
    pub letter: String,
    /// The name the source declares; the annotation, never the identity.
    pub name: String,
}

/// One group of rows that are identical byte for byte (docs/04 §1.0.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateGroup {
    /// `row_ordinal` of the first row of the group.
    pub first_row: u64,
    /// Rows in the group, including the first.
    pub rows: u64,
    /// `read_seq` of the first row, so that the group can be found in A.
    pub first_read_seq: u64,
}

/// One object of the extract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectManifest {
    /// Name of the source object.
    pub name: String,
    /// The file that supplied it, when the source declares one.
    pub file: Option<String>,
    /// The label the package declares for the dataset, when it declares one;
    /// an annotation, never the identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its columns, in `col_ordinal` order.
    pub columns: Vec<ColumnManifest>,
    /// Rows.
    pub rows: u64,
    /// Cells (`rows × columns`).
    pub cells: u64,
    /// The order the extract is sorted by: `declared_key` or
    /// `canonical_raw_bytes` (docs/04 §1.0.2).
    pub order: String,
    /// The declared sort key, when there is one.
    pub declared_key: Option<Vec<String>>,
    /// Whether the declared key is unique; absent when there is none.
    pub declared_key_unique: Option<bool>,
    /// The row count the source declares, when it declares one.
    pub declared_rows: Option<u64>,
    /// Groups of exact duplicates.
    pub duplicate_groups: u64,
    /// Rows that are duplicates of an earlier row.
    pub duplicate_rows: u64,
    /// The groups, up to the cap of the manifest.
    pub duplicates: Vec<DuplicateGroup>,
    /// Cells that did not decode with the declared encoding.
    pub encoding_invalid: u64,
    /// Blocks, in block order.
    pub blocks: Vec<BlockManifest>,
    /// Blocks whose snapshot exceeded `max_bytes_per_block` (a warning,
    /// docs/04 §1.1).
    pub blocks_over_max_bytes: u64,
    /// The per-column summary of the profile.
    pub profile: FileRef,
    /// The exact table of distinct values (docs/04 §1.5.1).
    pub distinct: Vec<FileRef>,
    /// The exact distribution of shapes.
    pub shapes: Vec<FileRef>,
    /// The exact distribution of tokens.
    pub tokens: Vec<FileRef>,
    /// The exact distribution of comparison forms (the quantiles are computed
    /// from it).
    pub forms: Vec<FileRef>,
    /// The keymaps, per key (`A`, `A+B`).
    pub keymaps: BTreeMap<String, FileRef>,
}

/// The declared source, as the manifest records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceManifest {
    /// The profile.
    pub profile: String,
    /// The declared encoding.
    pub encoding: String,
    /// The declared time zone.
    pub timezone: String,
    /// The connector that read the data.
    pub connector: String,
    /// The version of its type-mapping table (docs/02 §A.3.1 rule 4c).
    pub connector_version: u32,
    /// The declared CSV dialect, when the source is a CSV.
    pub csv_dialect: Option<crucible_core::csv::CsvDialect>,
    /// The declared isolation, when the source is a SQL database.
    pub isolation: Option<String>,
    /// The declared sort key per object.
    pub sort_key: Option<BTreeMap<String, Vec<String>>>,
    /// The declared freeze of A (docs/04 §1.0.3).
    pub source_freeze_ref: Option<crucible_core::config::SourceFreezeRef>,
    /// The source fingerprint: rows per object (docs/04 §1.0.3).
    pub fingerprint_rows: BTreeMap<String, u64>,
    /// Every file of the package, when the source is a package.
    pub package_files: Vec<FileRef>,
    /// The study the source package declares (`package.json` → `study`); it
    /// names the legacy study in the archive. The provenance **Source System**
    /// of a record is the `source_system` of the same `package.json`, verbatim
    /// (docs/23 §6.4, H-263).
    pub legacy_study: Option<String>,
}

/// The counts of the side streams of docs/04 §1.9.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideStreamManifest {
    /// Query messages.
    pub query_messages: u64,
    /// Query threads.
    pub query_threads: u64,
    /// Query messages by status.
    pub query_by_status: BTreeMap<String, u64>,
    /// Query messages by level.
    pub query_by_level: BTreeMap<String, u64>,
    /// Attribute rows.
    pub attribute_rows: u64,
    /// Attribute rows by attribute.
    pub attribute_by_kind: BTreeMap<String, u64>,
    /// The files of the extract that hold the rows of the side streams.
    pub files: Vec<FileRef>,
}

/// The counts of the ODM pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OdmManifest {
    /// `ODM/@ODMVersion`.
    pub odm_version: String,
    /// `ODM/@FileType`.
    pub file_type: String,
    /// `ODM/@FileOID`.
    pub file_oid: String,
    /// `ClinicalData/@StudyOID`.
    pub study_oid: String,
    /// `SubjectData`.
    pub subjects: u64,
    /// `StudyEventData`.
    pub study_events: u64,
    /// `FormData`.
    pub forms: u64,
    /// `ItemGroupData`.
    pub item_groups: u64,
    /// `ItemData`.
    pub item_data: u64,
    /// `AuditRecord`.
    pub audit_records: u64,
    /// `Signature`.
    pub signatures: u64,
    /// `ItemData` with no `AuditRecord`.
    pub item_data_without_audit_record: u64,
    /// `ItemData` by `TransactionType`.
    pub by_transaction: BTreeMap<String, u64>,
    /// `ItemGroupData` per dataset.
    pub item_groups_by_dataset: BTreeMap<String, u64>,
    /// The namespace of the record-id extension.
    pub record_id_namespace: String,
}

/// What the record check found, as the manifest records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordCheckManifest {
    /// ODM records with no XPT row: a stop.
    pub odm_records_without_xpt_row: u64,
    /// XPT rows with no ODM record: reported, not a stop.
    pub xpt_rows_without_odm_record: u64,
    /// Per dataset.
    pub per_dataset: BTreeMap<String, DatasetRecordCheckManifest>,
}

/// Per dataset, what the record check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetRecordCheckManifest {
    /// `ItemGroupData` elements of the dataset.
    pub odm_records: u64,
    /// XPT rows of the dataset.
    pub xpt_rows: u64,
    /// ODM records with no XPT row.
    pub odm_without_xpt: u64,
    /// XPT rows with no ODM record.
    pub xpt_without_odm: u64,
}

/// The totals and the totality invariants of the extract.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    /// Objects.
    pub objects: u64,
    /// Rows.
    pub rows: u64,
    /// Cells: the sum over objects of `rows × columns`.
    pub cells: u64,
    /// Blocks.
    pub blocks: u64,
    /// Groups of exact duplicates.
    pub duplicate_groups: u64,
    /// Rows that are duplicates of an earlier row.
    pub duplicate_rows: u64,
    /// Cells that did not decode with the declared encoding.
    pub encoding_invalid: u64,
    /// The coverage code GATE 1 writes for every cell, and its count.
    pub coverage_codes: BTreeMap<String, u64>,
    /// `true` when `cells` equals the sum of the per-object cells, every cell
    /// of A appears exactly once, and every block has exactly
    /// `rows_per_block` rows except the last of its object (docs/04 §1.7).
    pub totality_verified: bool,
}

/// The sealed extract manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractManifest {
    /// `crucible.extract_manifest.v1`.
    pub schema: String,
    /// The project.
    pub project_id: String,
    /// The engine version that wrote the extract.
    pub engine_version: String,
    /// The Unicode version of the engine (docs/02 §A.5b).
    pub unicode_version: String,
    /// The Parquet layout of the artifacts.
    pub layout: String,
    /// `true` when the artifacts are written unencrypted (Q-29).
    pub unencrypted: bool,
    /// Rows per block.
    pub rows_per_block: u64,
    /// The declared source.
    pub source: SourceManifest,
    /// The objects, in byte order of their names.
    pub objects: Vec<ObjectManifest>,
    /// The ODM counts, when the source has an ODM file.
    pub odm: Option<OdmManifest>,
    /// The side-stream counts.
    pub side_streams: Option<SideStreamManifest>,
    /// The XPT ↔ ODM check, when the source has an ODM file.
    pub record_check: Option<RecordCheckManifest>,
    /// The totals and the totality invariants.
    pub totals: Totals,
    /// The Merkle root over the block digests, in block order
    /// (docs/20 §1.2.1).
    pub merkle_root: String,
    /// The digest of this manifest without this field.
    pub extract_hash: String,
    /// Signature of the installation over the manifest (docs/20 §0.1). The
    /// pipeline never signs: the engine host adds it once GATE 1 has published
    /// the extract, and `extract_hash` ignores it like `signature` in every
    /// artifact of docs/20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// The outcome of a successful extraction.
#[derive(Debug, Clone)]
pub struct ExtractOutcome {
    /// The digest of the manifest without `extract_hash`.
    pub extract_hash: Hash,
    /// The sealed manifest.
    pub manifest: ExtractManifest,
    /// `extracts\<extract_hash>\`.
    ///
    /// The directory is named by the **hexadecimal** form of the digest:
    /// `b3:<base64url>` contains a colon, which is not a legal Windows path
    /// component (IMPLEMENTATION_NOTES.md D-46).
    pub directory: PathBuf,
}

/// The digest of a manifest without its `extract_hash` and without its
/// `signature` (docs/20 §0.1 applies the same rule to `signature`).
pub fn manifest_hash(manifest: &ExtractManifest) -> Result<Hash> {
    let mut value = crucible_core::jcs::to_value(manifest)
        .map_err(|_| broken("the manifest cannot be serialised"))?;
    if let Some(object) = value.as_object_mut() {
        object.remove("extract_hash");
        object.remove("signature");
    }
    let bytes = crucible_core::jcs::jcs(&value)
        .map_err(|_| broken("the manifest cannot be canonicalised"))?;
    Ok(Hash::of(&bytes))
}

/// Reads the manifest of an extract.
pub fn read_manifest(directory: &Path) -> Result<ExtractManifest> {
    let bytes = std::fs::read(directory.join("manifest.json"))
        .map_err(|_| broken("the manifest cannot be read"))?;
    serde_json::from_slice(&bytes).map_err(|_| broken("the manifest is not JSON"))
}

/// Resolves a path a manifest records under the extract directory. A path
/// that leaves the directory (absolute, a drive or UNC prefix, `..` or `.`
/// components) is refused: the manifest hash covers the path, so a manifest
/// that names another file must not be able to read outside it.
fn manifest_file_path(directory: &Path, relative: &str) -> Result<PathBuf> {
    let candidate = Path::new(relative);
    let inside = !relative.is_empty()
        && candidate
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)));
    if !inside {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address(format!(
                "extract: the manifest path {relative} leaves the extract directory"
            )));
    }
    Ok(directory.join(candidate))
}

/// Verifies an extract: every file's digest, the manifest's own hash, the
/// Merkle root over the blocks and the totality invariants.
pub fn verify_extract(directory: &Path) -> Result<ExtractManifest> {
    let manifest = read_manifest(directory)?;
    let hash = manifest_hash(&manifest)?;
    if hash.to_b3() != manifest.extract_hash {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address("extract: the manifest does not hash to its extract_hash"));
    }
    let mut leaves = Vec::new();
    for object in &manifest.objects {
        let mut files: Vec<&FileRef> = vec![&object.profile];
        files.extend(object.distinct.iter());
        files.extend(object.shapes.iter());
        files.extend(object.tokens.iter());
        files.extend(object.forms.iter());
        files.extend(object.keymaps.values());
        for block in &object.blocks {
            files.push(&block.snapshot);
            files.push(&block.cellindex);
            files.push(&block.preclass);
            files.push(&block.coverage);
            leaves.push(
                Hash::from_b3(&block.block_digest)
                    .map_err(|_| broken("a block digest is not a digest"))?,
            );
        }
        for file in files {
            let path = manifest_file_path(directory, &file.path)?;
            let bytes = crate::atrest::read_plain(&path)
                .map_err(|_| broken(&format!("{} cannot be read", file.path)))?;
            if bytes.len() as u64 != file.bytes || Hash::of(&bytes).to_b3() != file.plain_b3 {
                return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_reason(ReasonCode::ExtractMismatch)
                    .with_address(format!(
                        "extract: {} does not match the manifest",
                        file.path
                    )));
            }
        }
    }
    for file in manifest.side_streams.iter().flat_map(|side| &side.files) {
        let path = manifest_file_path(directory, &file.path)?;
        let bytes = crate::atrest::read_plain(&path)
            .map_err(|_| broken(&format!("{} cannot be read", file.path)))?;
        if Hash::of(&bytes).to_b3() != file.plain_b3 {
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::ExtractMismatch)
                .with_address(format!(
                    "extract: {} does not match the manifest",
                    file.path
                )));
        }
    }
    if merkle::root_of_hashes(&leaves).to_b3() != manifest.merkle_root {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address("extract: the Merkle root does not match the blocks"));
    }
    if !manifest.totals.totality_verified {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ExtractMismatch)
            .with_address("extract: the totality is not verified"));
    }
    Ok(manifest)
}

/// Runs the GATE 1 extraction over an open source.
pub fn extract(
    source: &dyn SourceAdapter,
    facts: SourceFacts,
    mut consistency: Option<&mut ConsistencyCheck>,
    request: &ExtractRequest,
) -> Result<ExtractOutcome> {
    if request.rows_per_block == 0 {
        return Err(broken("rows_per_block must not be zero"));
    }
    let keys = DigestKeys::from_project_key(&request.key);
    // Transparent encryption at rest: the data key is registered for the
    // directories this extraction writes to (docs/14 §4.2, W6).
    crate::atrest::register_key(&request.extracts_dir, &request.data_key);
    crate::atrest::register_key(&request.tmp_dir, &request.data_key);
    let staging = request.tmp_dir.join("extract");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .map_err(|_| broken("the staging directory cannot be created"))?;
    let outcome = extract_into(
        source,
        facts,
        reborrow(&mut consistency),
        request,
        &keys,
        &staging,
    );
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(err) => {
            // GATE 1 is not resumable: a failure discards the partial extract
            // and its `tmp\`.
            let _ = std::fs::remove_dir_all(&request.tmp_dir);
            return Err(err);
        }
    };
    let directory = request.extracts_dir.join(outcome.extract_hash.to_hex());
    if directory.exists() {
        // The same content extracted twice is the same extract (test 2).
        let _ = std::fs::remove_dir_all(&staging);
    } else {
        std::fs::create_dir_all(&request.extracts_dir)
            .map_err(|_| broken("the extracts directory cannot be created"))?;
        std::fs::rename(&staging, &directory)
            .map_err(|_| broken("the extract cannot be published"))?;
    }
    // `tmp\` goes away when GATE 1 ends, successfully or not (docs/14 §4.1).
    let _ = std::fs::remove_dir_all(&request.tmp_dir);
    Ok(ExtractOutcome {
        extract_hash: outcome.extract_hash,
        manifest: outcome.manifest,
        directory,
    })
}

/// Extracts a `generic_odm` package: opens it, streams the ODM once, counts
/// the side streams, hashes every file and runs GATE 1.
pub fn extract_generic_odm_package(
    directory: &Path,
    declaration: &SourceDecl,
    request: &ExtractRequest,
) -> Result<ExtractOutcome> {
    let source = GenericOdmSource::open(directory, declaration)?;
    let scan = source.scan_odm()?;
    let side_streams = source.side_streams()?;
    let side_stream_rows = source.side_stream_rows()?;
    let package_files = source.package_files()?;
    let mut record_id_columns = BTreeMap::new();
    let mut files_by_object = BTreeMap::new();
    let mut labels_by_object = BTreeMap::new();
    for dataset in &source.package().datasets {
        files_by_object.insert(dataset.name.clone(), dataset.file.clone());
        if let Some(label) = &dataset.label {
            labels_by_object.insert(dataset.name.clone(), label.clone());
        }
        if dataset.in_odm {
            if let Some(ordinal) = source.package().record_id_column(&dataset.name) {
                record_id_columns.insert(dataset.name.clone(), ordinal);
            }
        }
    }
    let facts = SourceFacts {
        odm: Some(scan.counts.clone()),
        odm_item_groups: scan.item_groups_by_dataset.clone(),
        record_id_namespace: Some(scan.record_id_namespace.clone()),
        side_streams: Some(side_streams),
        side_stream_rows: Some(side_stream_rows),
        signed_subjects: scan.signed_subjects.iter().cloned().collect(),
        legacy_study: Some(source.package().study.clone()),
        package_files,
        files_by_object,
        labels_by_object,
        connector: crate::source::Connector::XptV5.as_str().to_string(),
        connector_version: crate::source::Connector::XptV5.version(),
    };
    let mut check = ConsistencyCheck::new(scan, record_id_columns);
    extract(&source, facts, Some(&mut check), request)
}

/// Extracts a `rave` package: the ODM file is the data supplier (docs/04
/// §1.8, `source::rave`). It is read once for the survey (counts, columns,
/// side streams) and once per item group for its rows; every file of the
/// package is hashed. There is no XPT, so there is no XPT ↔ ODM check.
pub fn extract_rave_package(
    directory: &Path,
    declaration: &SourceDecl,
    request: &ExtractRequest,
) -> Result<ExtractOutcome> {
    let source = crate::source::rave::RaveSource::open(directory, declaration)?;
    let survey = source.survey();
    let package_files = source.package_files()?;
    let mut files_by_object = BTreeMap::new();
    for object in source.objects()? {
        files_by_object.insert(object.name, source.package().odm.clone());
    }
    let mut odm_item_groups = BTreeMap::new();
    for object in source.objects()? {
        odm_item_groups.insert(object.name.clone(), object.declared_rows.unwrap_or(0));
    }
    let facts = SourceFacts {
        odm: Some(survey.counts.clone()),
        odm_item_groups,
        record_id_namespace: Some(crate::source::rave::MDSOL_NAMESPACE.to_string()),
        side_streams: Some(source.side_streams()),
        side_stream_rows: Some(survey.side_stream_rows.clone()),
        signed_subjects: survey.signed_subjects.iter().cloned().collect(),
        legacy_study: Some(source.package().study.clone()),
        package_files,
        files_by_object,
        labels_by_object: BTreeMap::new(),
        connector: crate::source::Connector::Odm132.as_str().to_string(),
        connector_version: crate::source::Connector::Odm132.version(),
    };
    extract(&source, facts, None, request)
}

/// Extracts an InForm-style export (docs/25 §5C, `source::csv_package`): the
/// form files supply the rows, each checked against the data dictionary and
/// against the `ItemGroupData` count of its form in the ODM file.
pub fn extract_inform_package(
    directory: &Path,
    declaration: &SourceDecl,
    request: &ExtractRequest,
) -> Result<ExtractOutcome> {
    let source = crate::source::csv_package::InformSource::open(directory, declaration)?;
    let scan = source.scan().clone();
    let files_by_object = source.package().tables.clone();
    let facts = SourceFacts {
        odm: Some(scan.counts.clone()),
        odm_item_groups: scan.item_groups_by_dataset.clone(),
        record_id_namespace: None,
        side_streams: None,
        side_stream_rows: None,
        signed_subjects: scan.signed_subjects.iter().cloned().collect(),
        legacy_study: Some(source.package().study.clone()),
        package_files: source.package_files()?,
        files_by_object,
        labels_by_object: BTreeMap::new(),
        connector: crate::source::Connector::CsvRfc4180.as_str().to_string(),
        connector_version: crate::source::Connector::CsvRfc4180.version(),
    };
    extract(&source, facts, None, request)
}

/// Extracts a `generic_csv` source: a CSV file, a directory of CSV files or
/// the declared range of a workbook (`source::csv_package`).
pub fn extract_generic_csv(
    path: &Path,
    declaration: &SourceDecl,
    request: &ExtractRequest,
) -> Result<ExtractOutcome> {
    let source = crate::source::csv_package::CsvPackageSource::open(path, declaration)?;
    let connector = if source.is_excel() {
        crate::source::Connector::Excel
    } else {
        crate::source::Connector::CsvRfc4180
    };
    let facts = SourceFacts {
        odm: None,
        odm_item_groups: BTreeMap::new(),
        record_id_namespace: None,
        side_streams: None,
        side_stream_rows: None,
        signed_subjects: Vec::new(),
        legacy_study: None,
        package_files: source.package_files()?,
        files_by_object: source.files_by_object(),
        labels_by_object: BTreeMap::new(),
        connector: connector.as_str().to_string(),
        connector_version: connector.version(),
    };
    extract(&source, facts, None, request)
}

fn extract_into(
    source: &dyn SourceAdapter,
    facts: SourceFacts,
    consistency: Option<&mut ConsistencyCheck>,
    request: &ExtractRequest,
    keys: &DigestKeys,
    staging: &Path,
) -> Result<ExtractOutcome> {
    let objects = source.objects()?;
    let mut object_manifests = Vec::with_capacity(objects.len());
    let mut totals = Totals::default();
    let mut consistency = consistency;

    for object in &objects {
        let manifest = extract_object(
            source,
            object,
            reborrow(&mut consistency),
            facts.files_by_object.get(&object.name).cloned(),
            facts.labels_by_object.get(&object.name).cloned(),
            request,
            keys,
            staging,
        )?;
        totals.objects += 1;
        totals.rows += manifest.rows;
        totals.cells += manifest.cells;
        totals.blocks += manifest.blocks.len() as u64;
        totals.duplicate_groups += manifest.duplicate_groups;
        totals.duplicate_rows += manifest.duplicate_rows;
        totals.encoding_invalid += manifest.encoding_invalid;
        object_manifests.push(manifest);
    }
    object_manifests.sort_by(|left, right| left.name.cmp(&right.name));

    // The leaves of the extract's Merkle tree, in the order of docs/20 §1.2.1:
    // by block number, and the objects in byte order of their names
    // (IMPLEMENTATION_NOTES.md D-47).
    let mut leaves: Vec<Hash> = Vec::new();
    for object in &object_manifests {
        for block in &object.blocks {
            leaves.push(Hash::from_b3(&block.block_digest).map_err(|_| broken("a block digest"))?);
        }
    }

    for object in &objects {
        if let (Some(declared), Some(manifest)) = (
            object.declared_rows,
            object_manifests
                .iter()
                .find(|manifest| manifest.name == object.name),
        ) {
            check_declared_rows(&object.name, declared, manifest.rows)?;
        }
    }

    let record_check = consistency.map(|check| check.finish());
    if let Some(check) = &record_check {
        check.ensure_consistent()?;
    }

    totals
        .coverage_codes
        .insert(blocks::CODE_NOT_CLASSIFIED.to_string(), totals.cells);
    totals.totality_verified = verify_totality(&object_manifests, request.rows_per_block);
    if !totals.totality_verified {
        return Err(broken("the totality of A is not verified"));
    }

    // The rows of the side streams: `sidestreams/queries.csv`,
    // `sidestreams/attributes.csv` and `sidestreams/signatures.csv`, in the
    // order of the source, with the header of the package format. The manifest
    // records their digests, so `extract_hash` covers them (docs/04 §1.9).
    let mut side_files: Vec<FileRef> = Vec::new();
    if let Some(rows) = &facts.side_stream_rows {
        let dir = staging.join("sidestreams");
        std::fs::create_dir_all(&dir).map_err(|_| broken("the side streams directory"))?;
        let mut put = |name: &str, header: &[&str], records: &[Vec<String>]| -> Result<()> {
            let mut text = header.join(",");
            text.push('\n');
            for record in records {
                let cells: Vec<String> = record
                    .iter()
                    .map(|cell| {
                        if cell.contains([',', '"', '\n', '\r']) {
                            format!("\"{}\"", cell.replace('"', "\"\""))
                        } else {
                            cell.clone()
                        }
                    })
                    .collect();
                text.push_str(&cells.join(","));
                text.push('\n');
            }
            let bytes = text.into_bytes();
            // Side streams carry query text, attribute values and signed
            // subject keys: they are PHI and are sealed like every other file
            // of the extract when the project data key is registered.
            let stored = crate::atrest::write_atrest(&dir.join(name), &bytes)
                .map_err(|_| broken("a side stream cannot be written"))?;
            let relative = stored
                .strip_prefix(staging)
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| format!("sidestreams/{name}"));
            side_files.push(FileRef {
                path: relative,
                bytes: bytes.len() as u64,
                plain_b3: Hash::of(&bytes).to_b3(),
            });
            Ok(())
        };
        put(
            "queries.csv",
            &crate::source::profile::QUERIES_HEADER,
            &rows.queries,
        )?;
        put(
            "attributes.csv",
            &crate::source::profile::ATTRIBUTES_HEADER,
            &rows.attributes,
        )?;
        let signatures: Vec<Vec<String>> = facts
            .signed_subjects
            .iter()
            .map(|subject| vec![subject.clone()])
            .collect();
        put("signatures.csv", &["subject"], &signatures)?;
    }

    let merkle_root = merkle::root_of_hashes(&leaves);
    let mut manifest = ExtractManifest {
        schema: EXTRACT_MANIFEST_SCHEMA.to_string(),
        project_id: request.project_id.clone(),
        engine_version: request.engine_version.clone(),
        unicode_version: request.unicode_version.clone(),
        layout: LAYOUT.to_string(),
        unencrypted: false,
        rows_per_block: request.rows_per_block,
        signature: None,
        source: SourceManifest {
            profile: request.profile.as_str().to_string(),
            encoding: request.declaration.encoding.clone(),
            timezone: request.declaration.timezone.clone(),
            connector: facts.connector.clone(),
            connector_version: facts.connector_version,
            csv_dialect: request.declaration.csv_dialect.clone(),
            isolation: request.declaration.isolation.map(|isolation| {
                serde_json::to_value(isolation)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default()
            }),
            sort_key: request.declaration.sort_key.clone(),
            source_freeze_ref: request.declaration.source_freeze_ref.clone(),
            fingerprint_rows: object_manifests
                .iter()
                .map(|manifest| (manifest.name.clone(), manifest.rows))
                .collect(),
            package_files: facts
                .package_files
                .iter()
                .map(|file| FileRef {
                    path: file.name.clone(),
                    bytes: file.bytes,
                    plain_b3: file.digest.to_b3(),
                })
                .collect(),
            legacy_study: facts.legacy_study.clone(),
        },
        objects: object_manifests,
        odm: facts.odm.as_ref().map(|counts| OdmManifest {
            odm_version: counts.odm_version.clone(),
            file_type: counts.file_type.clone(),
            file_oid: counts.file_oid.clone(),
            study_oid: counts.study_oid.clone(),
            subjects: counts.subjects,
            study_events: counts.study_events,
            forms: counts.forms,
            item_groups: counts.item_groups,
            item_data: counts.item_data,
            audit_records: counts.audit_records,
            signatures: counts.signatures(),
            item_data_without_audit_record: counts.item_data_without_audit_record,
            by_transaction: counts.by_transaction.clone(),
            item_groups_by_dataset: facts.odm_item_groups.clone(),
            record_id_namespace: facts.record_id_namespace.clone().unwrap_or_default(),
        }),
        side_streams: facts.side_streams.as_ref().map(|side| SideStreamManifest {
            query_messages: side.queries.messages,
            query_threads: side.queries.threads,
            query_by_status: side.queries.by_status.clone(),
            query_by_level: side.queries.by_level.clone(),
            attribute_rows: side.attributes.rows,
            attribute_by_kind: side.attributes.by_attribute.clone(),
            files: side_files,
        }),
        record_check: record_check.map(|check| RecordCheckManifest {
            odm_records_without_xpt_row: check.odm_records_without_xpt_row,
            xpt_rows_without_odm_record: check.xpt_rows_without_odm_record,
            per_dataset: check
                .per_dataset
                .into_iter()
                .map(|(name, dataset)| {
                    (
                        name,
                        DatasetRecordCheckManifest {
                            odm_records: dataset.odm_records,
                            xpt_rows: dataset.xpt_rows,
                            odm_without_xpt: dataset.odm_without_xpt,
                            xpt_without_odm: dataset.xpt_without_odm,
                        },
                    )
                })
                .collect(),
        }),
        totals,
        merkle_root: merkle_root.to_b3(),
        extract_hash: String::new(),
    };
    let extract_hash = manifest_hash(&manifest)?;
    manifest.extract_hash = extract_hash.to_b3();

    let manifest_bytes = crucible_core::jcs::jcs(
        &crucible_core::jcs::to_value(&manifest)
            .map_err(|_| broken("the manifest cannot be serialised"))?,
    )
    .map_err(|_| broken("the manifest cannot be canonicalised"))?;
    crate::atomic::write_atomic(&staging.join("manifest.json"), &manifest_bytes)
        .map_err(|_| broken("the manifest cannot be written"))?;

    Ok(ExtractOutcome {
        extract_hash,
        manifest,
        directory: staging.to_path_buf(),
    })
}

/// The totality invariants of docs/04 §1.7 and §1.1:
///
/// * every cell of A appears exactly once: `cells = rows × columns` per
///   object, and the blocks of an object cover its rows without overlap;
/// * every block has exactly `rows_per_block` rows except the last one of its
///   object.
fn verify_totality(objects: &[ObjectManifest], rows_per_block: u64) -> bool {
    for object in objects {
        if object.cells != object.rows * object.columns.len() as u64 {
            return false;
        }
        let mut next_row = 0u64;
        for (index, block) in object.blocks.iter().enumerate() {
            if block.first_row != next_row {
                return false;
            }
            let last = index + 1 == object.blocks.len();
            if !last && block.rows != rows_per_block {
                return false;
            }
            if last && block.rows > rows_per_block {
                return false;
            }
            if block.cells != block.rows * object.columns.len() as u64 {
                return false;
            }
            next_row += block.rows;
        }
        if next_row != object.rows {
            return false;
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn extract_object(
    source: &dyn SourceAdapter,
    object: &SourceObject,
    mut consistency: Option<&mut ConsistencyCheck>,
    file: Option<String>,
    object_label: Option<String>,
    request: &ExtractRequest,
    keys: &DigestKeys,
    staging: &Path,
) -> Result<ObjectManifest> {
    let declared_key: Option<Vec<String>> = request
        .declaration
        .sort_key
        .as_ref()
        .and_then(|keys| keys.get(&object.name).cloned());
    let key_ordinals: Vec<usize> = declared_key
        .as_ref()
        .map(|names| {
            names
                .iter()
                .map(|name| {
                    object
                        .columns
                        .iter()
                        .position(|column| column.name == *name)
                        .ok_or_else(|| broken("a declared key names a column that does not exist"))
                })
                .collect::<Result<Vec<usize>>>()
        })
        .transpose()?
        .unwrap_or_default();

    let runs_dir = request.tmp_dir.join("runs").join(&object.name);
    let profile_dir = request.tmp_dir.join("profile").join(&object.name);
    let mut runs_by_key: Vec<PathBuf> = Vec::new();
    let mut runs_by_bytes: Vec<PathBuf> = Vec::new();
    let mut buffer: Vec<RunRow> = Vec::new();
    let mut buffered = 0u64;
    let mut keys_seen: profile::SpillMap<String, u64> =
        profile::SpillMap::new(&profile_dir, "declared-keys", request.run_bytes, 64);
    let mut findings: Vec<CellFinding> = Vec::new();

    // ---- phase a ----------------------------------------------------------
    let mut stream = source.open(&object.name)?;
    while let Some(row) = stream.next_row(&mut findings)? {
        if let Some(check) = reborrow(&mut consistency) {
            check.observe(&object.name, &row.cells);
        }
        let declared_key_bytes = if key_ordinals.is_empty() {
            Vec::new()
        } else {
            let components: Vec<RawValue> = key_ordinals
                .iter()
                .map(|ordinal| row.cells[*ordinal].clone())
                .collect();
            let key = composite_key(&components)
                .map_err(|_| broken("a declared key has no comparison form"))?;
            let hex = crucible_core::b64::hex_lower(&key);
            *keys_seen.entry_or_default(hex, 0) += 1;
            key
        };
        let run_row = RunRow::new(declared_key_bytes, row.read_seq, row.phys, row.cells);
        buffered += run_row.estimated_bytes();
        buffer.push(run_row);
        keys_seen.spill_if_needed()?;
        if buffered >= request.run_bytes {
            spill_both_orders(
                &runs_dir,
                &buffer,
                &key_ordinals,
                &mut runs_by_key,
                &mut runs_by_bytes,
            )?;
            buffer.clear();
            buffered = 0;
        }
    }
    if !buffer.is_empty() || runs_by_bytes.is_empty() {
        spill_both_orders(
            &runs_dir,
            &buffer,
            &key_ordinals,
            &mut runs_by_key,
            &mut runs_by_bytes,
        )?;
        buffer.clear();
    }
    let encoding_invalid = findings
        .iter()
        .filter(|finding| finding.reason == ReasonCode::EncodingInvalid)
        .count() as u64;

    // ---- the order --------------------------------------------------------
    let mut declared_key_unique: Option<bool> = None;
    let mut order = "canonical_raw_bytes".to_string();
    let runs = if key_ordinals.is_empty() {
        runs_by_bytes.clone()
    } else {
        let mut unique = true;
        let mut iter = keys_seen.finish()?;
        while let Some((_, count)) = iter.next_entry()? {
            if count > 1 {
                unique = false;
                break;
            }
        }
        iter.cleanup();
        declared_key_unique = Some(unique);
        if unique {
            order = "declared_key".to_string();
            runs_by_key.clone()
        } else {
            runs_by_bytes.clone()
        }
    };
    let use_declared_key = order == "declared_key";

    // ---- phase b ----------------------------------------------------------
    let columns: Vec<ColumnManifest> = object
        .columns
        .iter()
        .map(|column| ColumnManifest {
            ordinal: column.ordinal,
            letter: col_to_letters(column.ordinal),
            name: column.name.clone(),
        })
        .collect();
    let width = columns.len();
    let mut stats = profile::ObjectProfile::new(width, &profile_dir, request.profile_mem_bytes);
    let mut merge = run::Merge::open(&runs, use_declared_key)?;
    let mut blocks: Vec<BlockManifest> = Vec::new();
    let mut duplicates: Vec<DuplicateGroup> = Vec::new();
    let mut duplicate_groups = 0u64;
    let mut duplicate_rows = 0u64;
    let mut blocks_over_max_bytes = 0u64;
    let mut row_ordinal = 0u64;
    let mut block_index = 0u64;
    let mut block_start = 0u64;
    let mut block_rows: Vec<RunRow> = Vec::new();
    let mut previous: Option<(Vec<u8>, u64, u64)> = None;
    let mut current_duplicate: Option<DuplicateGroup> = None;

    while let Some(row) = merge.next_row()? {
        match &previous {
            Some((bytes, first_row, first_read_seq)) if *bytes == row.row_bytes => {
                duplicate_rows += 1;
                match current_duplicate.as_mut() {
                    Some(group) => group.rows += 1,
                    None => {
                        duplicate_groups += 1;
                        current_duplicate = Some(DuplicateGroup {
                            first_row: *first_row,
                            rows: 2,
                            first_read_seq: *first_read_seq,
                        });
                    }
                }
            }
            _ => {
                if let Some(group) = current_duplicate.take() {
                    if duplicates.len() < MAX_DUPLICATE_GROUPS_IN_MANIFEST {
                        duplicates.push(group);
                    }
                }
                previous = Some((row.row_bytes.clone(), row_ordinal, row.read_seq));
            }
        }
        for (column, cell) in row.cells.iter().enumerate() {
            stats.observe(column, cell, row_ordinal, keys);
        }
        block_rows.push(row);
        row_ordinal += 1;
        if block_rows.len() as u64 == request.rows_per_block {
            let manifest = blocks::write_block(
                staging,
                &object.name,
                block_index,
                block_start,
                &block_rows,
                keys,
                None,
            )?;
            if manifest.snapshot.bytes > request.max_bytes_per_block {
                blocks_over_max_bytes += 1;
            }
            blocks.push(manifest);
            block_rows.clear();
            block_index += 1;
            block_start = row_ordinal;
            stats.spill_if_needed()?;
        }
    }
    if let Some(group) = current_duplicate.take() {
        if duplicates.len() < MAX_DUPLICATE_GROUPS_IN_MANIFEST {
            duplicates.push(group);
        }
    }
    if !block_rows.is_empty() {
        let manifest = blocks::write_block(
            staging,
            &object.name,
            block_index,
            block_start,
            &block_rows,
            keys,
            None,
        )?;
        if manifest.snapshot.bytes > request.max_bytes_per_block {
            blocks_over_max_bytes += 1;
        }
        blocks.push(manifest);
        block_rows.clear();
    }
    stats.spill_if_needed()?;

    // ---- the profile ------------------------------------------------------
    let ObjectProfileParts {
        mut column_stats,
        distinct,
        shapes,
        tokens,
        forms,
        token_counts,
    } = split_profile(stats);
    let forms_files = write_forms(staging, &object.name, forms, &mut column_stats)?;
    let (shapes_files, shape_top) = write_shapes(staging, &object.name, shapes, width)?;
    let (tokens_files, tokens_distinct) = write_tokens(staging, &object.name, tokens, width)?;
    let (distinct_files, distinct_counts) = write_distinct(staging, &object.name, distinct, width)?;
    let summary = write_summary(
        staging,
        &object.name,
        &columns,
        &column_stats,
        &shape_top,
        &tokens_distinct,
        &distinct_counts,
        &token_counts,
    )?;

    // ---- the keymaps ------------------------------------------------------
    let mut keymaps = BTreeMap::new();
    let mut key_columns: Vec<(String, Vec<usize>)> = Vec::new();
    if let Some(names) = &declared_key {
        key_columns.push((
            names
                .iter()
                .map(|name| {
                    object
                        .columns
                        .iter()
                        .position(|column| column.name == *name)
                        .unwrap_or(0)
                })
                .map(|ordinal| col_to_letters(ordinal as u16))
                .collect::<Vec<String>>()
                .join("+"),
            key_ordinals.clone(),
        ));
    }
    for (index, column) in object.columns.iter().enumerate() {
        // A column whose values are all distinct is a candidate key
        // (docs/02 §B.8; IMPLEMENTATION_NOTES.md Q-43), and a key column must
        // have a comparison form for every value (docs/02 §A.9).
        if column_stats[index].quantiles_possible
            && distinct_counts[index] == column_stats[index].n
            && column_stats[index].n > 0
        {
            let name = col_to_letters(column.ordinal);
            if !key_columns.iter().any(|(existing, _)| *existing == name) {
                key_columns.push((name, vec![index]));
            }
        }
    }
    for (name, ordinals) in key_columns {
        let file = write_keymap(staging, &object.name, &name, &ordinals, &blocks, keys)?;
        keymaps.insert(name, file);
    }

    Ok(ObjectManifest {
        name: object.name.clone(),
        file,
        label: object_label,
        columns,
        rows: row_ordinal,
        cells: row_ordinal * width as u64,
        order,
        declared_key,
        declared_key_unique,
        declared_rows: object.declared_rows,
        duplicate_groups,
        duplicate_rows,
        duplicates,
        encoding_invalid,
        blocks,
        blocks_over_max_bytes,
        profile: summary,
        distinct: distinct_files,
        shapes: shapes_files,
        tokens: tokens_files,
        forms: forms_files,
        keymaps,
    })
}

struct ObjectProfileParts {
    column_stats: Vec<ColumnStats>,
    distinct: profile::SpillMap<(u32, String), (u64, u64)>,
    shapes: profile::SpillMap<(u32, String), u64>,
    tokens: profile::SpillMap<(u32, String), u64>,
    forms: profile::SpillMap<(u32, String), u64>,
    token_counts: BTreeMap<(u32, u64), u64>,
}

fn split_profile(profile: profile::ObjectProfile) -> ObjectProfileParts {
    ObjectProfileParts {
        column_stats: profile.stats,
        distinct: profile.distinct,
        shapes: profile.shapes,
        tokens: profile.tokens,
        forms: profile.forms,
        token_counts: profile.token_counts,
    }
}

/// Spills the buffer as a run in **both** orders.
///
/// The order of the extract is known only after phase a has seen every row
/// (the declared key may turn out not to be unique), so each run is written
/// twice and phase b picks the one it needs (IMPLEMENTATION_NOTES.md D-45).
fn spill_both_orders(
    directory: &Path,
    buffer: &[RunRow],
    key_ordinals: &[usize],
    runs_by_key: &mut Vec<PathBuf>,
    runs_by_bytes: &mut Vec<PathBuf>,
) -> Result<()> {
    std::fs::create_dir_all(directory).map_err(|_| broken("a run directory cannot be created"))?;
    let index = runs_by_bytes.len();
    let mut by_bytes = buffer.to_vec();
    by_bytes.sort_by(|left, right| run::compare_rows(left, right, false));
    let bytes_path = directory.join(format!("run-{index:06}.bytes.run"));
    run::write_run(&bytes_path, &by_bytes)?;
    runs_by_bytes.push(bytes_path);
    if !key_ordinals.is_empty() {
        let mut by_key = buffer.to_vec();
        by_key.sort_by(|left, right| run::compare_rows(left, right, true));
        let key_path = directory.join(format!("run-{index:06}.key.run"));
        run::write_run(&key_path, &by_key)?;
        runs_by_key.push(key_path);
    }
    Ok(())
}

fn write_parquet_file(staging: &Path, relative: &str, columns: &[Column]) -> Result<FileRef> {
    let path = staging.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| broken("a directory cannot be created"))?;
    }
    let bytes = parquet_write(columns, &WriteOptions::default())
        .map_err(|_| broken("a Parquet file cannot be written"))?;
    let stored = crate::atrest::write_atrest(&path, &bytes)
        .map_err(|_| broken("a file cannot be written"))?;
    let relative_stored = stored
        .strip_prefix(staging)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| relative.to_string());
    Ok(FileRef {
        path: relative_stored,
        bytes: bytes.len() as u64,
        plain_b3: Hash::of(&bytes).to_b3(),
    })
}

/// Writes a Parquet file that carries no PHI (a keymap of keyed digests): it is
/// not encrypted and keeps its `.parquet` name (docs/14 §4.1, docs/20 §8).
fn write_parquet_file_plain(staging: &Path, relative: &str, columns: &[Column]) -> Result<FileRef> {
    let path = staging.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| broken("a directory cannot be created"))?;
    }
    let bytes = parquet_write(columns, &WriteOptions::default())
        .map_err(|_| broken("a Parquet file cannot be written"))?;
    crate::atomic::write_atomic(&path, &bytes).map_err(|_| broken("a file cannot be written"))?;
    Ok(FileRef {
        path: relative.to_string(),
        bytes: bytes.len() as u64,
        plain_b3: Hash::of(&bytes).to_b3(),
    })
}

/// Writes the exact distribution of comparison forms and computes the
/// quantiles of every column from it, in one pass over the merged table.
fn write_forms(
    staging: &Path,
    object: &str,
    map: profile::SpillMap<(u32, String), u64>,
    stats: &mut [ColumnStats],
) -> Result<Vec<FileRef>> {
    let mut iter = map.finish()?;
    let mut accumulators: Vec<profile::QuantileAccumulator> = stats
        .iter()
        .map(|column| profile::QuantileAccumulator::new(column.n, column.quantiles_possible))
        .collect();
    let mut files = Vec::new();
    let mut columns = new_table_columns();
    let mut index = 0usize;
    let mut count = 0usize;
    while let Some(((col, key), value)) = iter.next_entry()? {
        if (col as usize) < accumulators.len() {
            accumulators[col as usize].observe(&key, value);
        }
        columns.push_i32(col as i32);
        columns.push_bytes(key.into_bytes());
        columns.push_i64(value as i64);
        count += 1;
        if count == TABLE_ROWS_PER_FILE {
            files.push(write_parquet_file(
                staging,
                &format!("profile/{object}.forms-{index}.parquet"),
                &finish_table_columns(columns),
            )?);
            columns = new_table_columns();
            count = 0;
            index += 1;
        }
    }
    if count > 0 || files.is_empty() {
        files.push(write_parquet_file(
            staging,
            &format!("profile/{object}.forms-{index}.parquet"),
            &finish_table_columns(columns),
        )?);
    }
    iter.cleanup();
    for (column, accumulator) in accumulators.into_iter().enumerate() {
        stats[column].quantiles = accumulator.finish();
    }
    Ok(files)
}

struct TableColumns {
    cols: Vec<Column>,
}

impl TableColumns {
    fn push_i32(&mut self, value: i32) {
        if let Values::Int32(values) = &mut self.cols[0].values {
            values.push(value);
        }
    }

    fn push_bytes(&mut self, value: Vec<u8>) {
        if let Values::ByteArray(values) = &mut self.cols[1].values {
            values.push(value);
        }
    }

    fn push_i64(&mut self, value: i64) {
        if let Values::Int64(values) = &mut self.cols[2].values {
            values.push(value);
        }
    }
}

fn new_table_columns() -> TableColumns {
    TableColumns {
        cols: vec![
            Column {
                name: "col_ordinal".to_string(),
                ty: ColumnType::Int32,
                values: Values::Int32(Vec::new()),
            },
            Column {
                name: "key".to_string(),
                ty: ColumnType::ByteArray,
                values: Values::ByteArray(Vec::new()),
            },
            Column {
                name: "count".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(Vec::new()),
            },
        ],
    }
}

fn finish_table_columns(columns: TableColumns) -> Vec<Column> {
    columns.cols
}

/// The most frequent shape of every column, with its count.
type ShapeTop = Vec<(String, u64)>;

fn write_shapes(
    staging: &Path,
    object: &str,
    map: profile::SpillMap<(u32, String), u64>,
    width: usize,
) -> Result<(Vec<FileRef>, ShapeTop)> {
    let mut iter = map.finish()?;
    let mut files = Vec::new();
    let mut columns = new_table_columns();
    let mut index = 0usize;
    let mut count = 0usize;
    let mut top: Vec<(String, u64)> = vec![(String::new(), 0); width];
    while let Some(((col, key), value)) = iter.next_entry()? {
        let column = col as usize;
        if column < width && value > top[column].1 {
            top[column] = (key.clone(), value);
        }
        columns.push_i32(col as i32);
        columns.push_bytes(key.into_bytes());
        columns.push_i64(value as i64);
        count += 1;
        if count == TABLE_ROWS_PER_FILE {
            files.push(write_parquet_file(
                staging,
                &format!("profile/{object}.shapes-{index}.parquet"),
                &finish_table_columns(columns),
            )?);
            columns = new_table_columns();
            count = 0;
            index += 1;
        }
    }
    if count > 0 || files.is_empty() {
        files.push(write_parquet_file(
            staging,
            &format!("profile/{object}.shapes-{index}.parquet"),
            &finish_table_columns(columns),
        )?);
    }
    iter.cleanup();
    Ok((files, top))
}

fn write_tokens(
    staging: &Path,
    object: &str,
    map: profile::SpillMap<(u32, String), u64>,
    width: usize,
) -> Result<(Vec<FileRef>, Vec<u64>)> {
    let mut iter = map.finish()?;
    let mut files = Vec::new();
    let mut columns = new_table_columns();
    let mut index = 0usize;
    let mut count = 0usize;
    let mut distinct = vec![0u64; width];
    while let Some(((col, key), value)) = iter.next_entry()? {
        if (col as usize) < width {
            distinct[col as usize] += 1;
        }
        columns.push_i32(col as i32);
        columns.push_bytes(key.into_bytes());
        columns.push_i64(value as i64);
        count += 1;
        if count == TABLE_ROWS_PER_FILE {
            files.push(write_parquet_file(
                staging,
                &format!("profile/{object}.tokens-{index}.parquet"),
                &finish_table_columns(columns),
            )?);
            columns = new_table_columns();
            count = 0;
            index += 1;
        }
    }
    if count > 0 || files.is_empty() {
        files.push(write_parquet_file(
            staging,
            &format!("profile/{object}.tokens-{index}.parquet"),
            &finish_table_columns(columns),
        )?);
    }
    iter.cleanup();
    Ok((files, distinct))
}

fn write_distinct(
    staging: &Path,
    object: &str,
    map: profile::SpillMap<(u32, String), (u64, u64)>,
    width: usize,
) -> Result<(Vec<FileRef>, Vec<u64>)> {
    let mut iter = map.finish()?;
    let mut files = Vec::new();
    let mut columns = vec![
        Column {
            name: "col_ordinal".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(Vec::new()),
        },
        Column {
            name: "raw_digest".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(Vec::new()),
        },
        Column {
            name: "count".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(Vec::new()),
        },
        Column {
            name: "first_row_ordinal".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(Vec::new()),
        },
    ];
    let mut index = 0usize;
    let mut count = 0usize;
    let mut per_column = vec![0u64; width];
    while let Some(((col, digest), (value, first_row))) = iter.next_entry()? {
        if (col as usize) < width {
            per_column[col as usize] += 1;
        }
        if let Values::Int32(values) = &mut columns[0].values {
            values.push(col as i32);
        }
        if let Values::ByteArray(values) = &mut columns[1].values {
            values.push(digest.into_bytes());
        }
        if let Values::Int64(values) = &mut columns[2].values {
            values.push(value as i64);
        }
        if let Values::Int64(values) = &mut columns[3].values {
            values.push(first_row as i64);
        }
        count += 1;
        if count == TABLE_ROWS_PER_FILE {
            files.push(write_parquet_file(
                staging,
                &format!("profile/{object}.distinct-{index}.parquet"),
                &columns,
            )?);
            columns = vec![
                Column {
                    name: "col_ordinal".to_string(),
                    ty: ColumnType::Int32,
                    values: Values::Int32(Vec::new()),
                },
                Column {
                    name: "raw_digest".to_string(),
                    ty: ColumnType::ByteArray,
                    values: Values::ByteArray(Vec::new()),
                },
                Column {
                    name: "count".to_string(),
                    ty: ColumnType::Int64,
                    values: Values::Int64(Vec::new()),
                },
                Column {
                    name: "first_row_ordinal".to_string(),
                    ty: ColumnType::Int64,
                    values: Values::Int64(Vec::new()),
                },
            ];
            count = 0;
            index += 1;
        }
    }
    if count > 0 || files.is_empty() {
        files.push(write_parquet_file(
            staging,
            &format!("profile/{object}.distinct-{index}.parquet"),
            &columns,
        )?);
    }
    iter.cleanup();
    Ok((files, per_column))
}

#[allow(clippy::too_many_arguments)]
fn write_summary(
    staging: &Path,
    object: &str,
    columns: &[ColumnManifest],
    stats: &[ColumnStats],
    shape_top: &[(String, u64)],
    tokens_distinct: &[u64],
    distinct_counts: &[u64],
    token_counts: &BTreeMap<(u32, u64), u64>,
) -> Result<FileRef> {
    let jcs = |value: &serde_json::Value| -> Vec<u8> {
        crucible_core::jcs::jcs(value).unwrap_or_default()
    };
    let mut token_hist: BTreeMap<u32, BTreeMap<u64, u64>> = BTreeMap::new();
    for ((col, tokens), count) in token_counts {
        token_hist.entry(*col).or_default().insert(*tokens, *count);
    }
    let summary = vec![
        Column {
            name: "col_ordinal".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(columns.iter().map(|column| column.ordinal as i32).collect()),
        },
        Column {
            name: "column".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                columns
                    .iter()
                    .map(|column| column.name.as_bytes().to_vec())
                    .collect(),
            ),
        },
        Column {
            name: "n".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(stats.iter().map(|column| column.n as i64).collect()),
        },
        Column {
            name: "n_null".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(stats.iter().map(|column| column.n_null as i64).collect()),
        },
        Column {
            name: "null_rate_bp".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(
                stats
                    .iter()
                    .map(|column| {
                        if column.n == 0 {
                            0
                        } else {
                            column.n_null.saturating_mul(10_000).div_ceil(column.n) as i32
                        }
                    })
                    .collect(),
            ),
        },
        Column {
            name: "raw_types".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                stats
                    .iter()
                    .map(|column| {
                        jcs(&crucible_core::jcs::to_value(&column.raw_types).unwrap_or_default())
                    })
                    .collect(),
            ),
        },
        Column {
            name: "min".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                stats
                    .iter()
                    .map(|column| column.min.as_ref().map(raw_encode).unwrap_or_default())
                    .collect(),
            ),
        },
        Column {
            name: "max".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                stats
                    .iter()
                    .map(|column| column.max.as_ref().map(raw_encode).unwrap_or_default())
                    .collect(),
            ),
        },
        Column {
            name: "len_min".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(stats.iter().map(|column| column.len_min as i64).collect()),
        },
        Column {
            name: "len_max".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(stats.iter().map(|column| column.len_max as i64).collect()),
        },
        Column {
            name: "len_hist".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                stats
                    .iter()
                    .map(|column| {
                        jcs(&crucible_core::jcs::to_value(&column.len_hist).unwrap_or_default())
                    })
                    .collect(),
            ),
        },
        Column {
            name: "char_classes".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                stats
                    .iter()
                    .map(|column| {
                        jcs(&crucible_core::jcs::to_value(&column.char_classes).unwrap_or_default())
                    })
                    .collect(),
            ),
        },
        Column {
            name: "shape_signature".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                shape_top
                    .iter()
                    .map(|(shape, _)| shape.as_bytes().to_vec())
                    .collect(),
            ),
        },
        Column {
            name: "shape_signature_count".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(shape_top.iter().map(|(_, count)| *count as i64).collect()),
        },
        Column {
            name: "tokens_total".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(
                stats
                    .iter()
                    .map(|column| column.tokens_total as i64)
                    .collect(),
            ),
        },
        Column {
            name: "tokens_distinct".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(tokens_distinct.iter().map(|count| *count as i64).collect()),
        },
        Column {
            name: "token_count_hist".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                (0..columns.len())
                    .map(|column| {
                        let histogram = token_hist
                            .get(&(column as u32))
                            .cloned()
                            .unwrap_or_default();
                        jcs(&crucible_core::jcs::to_value(&histogram).unwrap_or_default())
                    })
                    .collect(),
            ),
        },
        Column {
            name: "distinct_count".to_string(),
            ty: ColumnType::Int64,
            values: Values::Int64(distinct_counts.iter().map(|count| *count as i64).collect()),
        },
        Column {
            name: "quantiles_exact".to_string(),
            ty: ColumnType::Int32,
            values: Values::Int32(
                stats
                    .iter()
                    .map(|column| i32::from(column.quantiles_possible))
                    .collect(),
            ),
        },
        Column {
            name: "quantiles".to_string(),
            ty: ColumnType::ByteArray,
            values: Values::ByteArray(
                stats
                    .iter()
                    .map(|column| {
                        jcs(&crucible_core::jcs::to_value(&column.quantiles).unwrap_or_default())
                    })
                    .collect(),
            ),
        },
    ];
    write_parquet_file(staging, &format!("profile/{object}.parquet"), &summary)
}

/// Writes the keymap of a key: `(key_hash, row)` sorted by `key_hash`, with no
/// key text (docs/02 §B.8).
fn write_keymap(
    staging: &Path,
    object: &str,
    name: &str,
    ordinals: &[usize],
    blocks: &[BlockManifest],
    keys: &DigestKeys,
) -> Result<FileRef> {
    let mut entries: Vec<(Hash, u64)> = Vec::new();
    for block in blocks {
        let bytes = crate::atrest::read_plain(&staging.join(&block.snapshot.path))
            .map_err(|_| broken("a snapshot cannot be read for the keymap"))?;
        let file = crucible_core::parquet::read(&bytes)
            .map_err(|_| broken("a snapshot is not readable Parquet"))?;
        let mut columns = Vec::with_capacity(ordinals.len());
        for ordinal in ordinals {
            let letter = col_to_letters(*ordinal as u16);
            match file.column(&letter) {
                Some(column) => columns.push(column),
                None => return Err(broken("a key column is not in the snapshot")),
            }
        }
        for position in 0..block.rows as usize {
            let mut components = Vec::with_capacity(ordinals.len());
            for column in &columns {
                let cell = match &column.values {
                    Values::ByteArray(values) => run::decode_cell(&values[position])?,
                    _ => return Err(broken("a snapshot column is not BINARY")),
                };
                components.push(cell);
            }
            let key = composite_key(&components)
                .map_err(|_| broken("a key column has no comparison form"))?;
            entries.push((keys.key_hash(&key), block.first_row + position as u64));
        }
    }
    entries.sort_by_key(|(hash, _)| *hash);
    write_parquet_file_plain(
        staging,
        &format!("cellindex/keymap/{object}/{name}.parquet"),
        &[
            Column {
                name: "key_hash".to_string(),
                ty: ColumnType::ByteArray,
                values: Values::ByteArray(
                    entries
                        .iter()
                        .map(|(hash, _)| hash.as_bytes().to_vec())
                        .collect(),
                ),
            },
            Column {
                name: "row".to_string(),
                ty: ColumnType::Int64,
                values: Values::Int64(entries.iter().map(|(_, row)| *row as i64).collect()),
            },
        ],
    )
}

/// The set of key columns a keymap was written for, for tests.
pub fn keymap_names(object: &ObjectManifest) -> BTreeSet<String> {
    object.keymaps.keys().cloned().collect()
}
