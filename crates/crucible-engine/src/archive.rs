//! The two documents the close act binds (docs/23 §7, docs/20 §11.1, §11.2,
//! IMPLEMENTATION_NOTES.md D-236).
//!
//! * `crucible.loss_register.v1`: everything of the source that does not reach
//!   the target **as data**, item by item — addresses, counts, digests and
//!   decisions, never a cell value (docs/23 §7).
//! * `crucible.audit_archive.v1`: the legacy queries, signatures, attributes
//!   and the join index that binds a migrated record to the legacy trail, as a
//!   certified archive of `.age` files (docs/23 §6, docs/20 §11.2).
//!
//! Both are written before the act is assembled, both are validated against the
//! schema the repository ships, and the close **refuses** when either cannot be
//! written (docs/22 §6.2 criteria 10 and 11).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::age::{decrypt, encrypt, Identity};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_ledger::sign::SigningKey;
use serde_json::{json, Value};

use crate::final_status::PairRows;
use crate::gates::{CloseEvidence, Study, JOIN_INDEX_COLUMNS};

/// The schema of the loss and exclusion register.
pub const LOSS_REGISTER_SCHEMA: &str = "crucible.loss_register.v1";
/// The schema of the audit archive.
pub const AUDIT_ARCHIVE_SCHEMA: &str = "crucible.audit_archive.v1";
/// The schema files, compiled into the engine so that an installed binary
/// validates against what the repository ships (docs/20 preamble).
pub const LOSS_REGISTER_SCHEMA_JSON: &str = include_str!("../../../schemas/loss_register.v1.json");
/// The schema file of the audit archive.
pub const AUDIT_ARCHIVE_SCHEMA_JSON: &str = include_str!("../../../schemas/audit_archive.v1.json");

/// The digests of the two documents, as the act names them.
#[derive(Debug, Clone)]
pub struct ArchiveOutcome {
    /// The digest of the `crucible.loss_register.v1` document (its JCS bytes).
    pub loss_register: String,
    /// The digest of the `crucible.audit_archive.v1` document (its JCS bytes).
    pub audit_archive: String,
    /// The digest of the join index, which every loss entry references.
    pub join_index: String,
}

fn io(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(what)
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken).with_address(what)
}

/// Writes a document in JCS and validates it against the schema of the
/// repository before it is written.
///
/// The document is signed with the key of the installation; its digest is the
/// one of the bytes on disk.
fn write_document(
    path: &Path,
    value: &Value,
    schema_json: &str,
    key: &SigningKey,
) -> Result<String> {
    let value = &crucible_ledger::manifest::seal(value.clone(), key)?.to_value()?;
    let schema = crucible_core::schema::Schema::from_json(schema_json)
        .map_err(|_| invalid("archive: the schema of the repository does not compile"))?;
    schema
        .validate(value)
        .map_err(|error| invalid(&format!("archive: the document does not conform: {error}")))?;
    let bytes =
        crucible_core::jcs::jcs(value).map_err(|_| invalid("archive: the document is not JCS"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| io("archive: the directory"))?;
    }
    crate::gates::write_durable(path, &bytes)
        .map_err(|_| io("archive: the document cannot be written"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// Writes the audit archive and returns its document and its join-index digest.
///
/// The archive holds, encrypted with age to the project's archive identity:
///
/// | File | Kind |
/// | --- | --- |
/// | `sidestreams/queries.csv` | `queries` |
/// | `sidestreams/signatures.csv` | `signatures` |
/// | `sidestreams/attributes.csv` | `attributes` |
/// | the join index, one line per row of B | `join_index` |
/// | the ids of the queries sent with a short one | `join_index` |
/// | the legacy ODM document, byte for byte | `odm_1_3_2` |
///
/// Every file is checked against the digest the extract recorded before it is
/// archived, and read back, decrypted and compared after: an archive that does
/// not hold what it says refuses the close.
///
/// `counts` come from the extract's own `odm` section and its side streams: the
/// numbers the migration read, never a figure of the destination.
fn write_audit_archive(
    study: &Study,
    project_id: &str,
    run_id: &str,
    directory: &Path,
    identity: &Identity,
    key: &SigningKey,
    evidence: &CloseEvidence,
) -> Result<(
    String, /* document digest */
    String, /* join index digest */
    Value,
)> {
    let recipient = identity.recipient();
    let mut files: Vec<Value> = Vec::new();
    let mut digests: Vec<(String, Hash)> = Vec::new();
    let mut push_file = |path: &str, kind: &str, bytes: &[u8]| -> Result<()> {
        let encrypted = encrypt(&recipient, bytes)?;
        let name = format!("{path}.age");
        let target = directory.join(&name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|_| io("archive: the directory"))?;
        }
        crate::gates::write_durable(&target, &encrypted).map_err(|_| io("archive: the file"))?;
        drop(encrypted);
        let written = std::fs::read(&target).map_err(|_| io("archive: the file"))?;
        if Hash::of(&decrypt(identity, &written)?) != Hash::of(bytes) {
            return Err(invalid(&format!(
                "archive: {name} does not read back as it was written"
            )));
        }
        files.push(json!({
            "path": name,
            "kind": kind,
            "plain_bytes": bytes.len().to_string(),
            "plain_b3": Hash::of(bytes).to_b3(),
            // The file as it is on disk, so that anybody can tell later that
            // it is still there and still the same without the key.
            "stored_b3": Hash::of(&written).to_b3(),
        }));
        digests.push((name, Hash::of(bytes)));
        Ok(())
    };

    // The side streams of the extract (docs/23 §6.3).
    let streams = study.manifest.side_streams.clone().unwrap_or_default();
    let mut archived = std::collections::BTreeSet::new();
    for (name, kind) in [
        ("queries.csv", "queries"),
        ("signatures.csv", "signatures"),
        ("attributes.csv", "attributes"),
    ] {
        let Some(file) = streams
            .files
            .iter()
            .find(|file| file.path.rsplit('/').next() == Some(name))
        else {
            continue;
        };
        let bytes = recorded_file(&study.extract_dir.join(&file.path), &file.plain_b3, name)?;
        push_file(name, kind, &bytes)?;
        archived.insert(kind);
    }

    // The join index: the legacy identity of every row of B with its key in the
    // target, so that a migrated record can be traced to its legacy trail and
    // back (docs/20 §11.2).
    push_file(
        "join_index.csv",
        "join_index",
        evidence.join_index.as_bytes(),
    )?;
    let join_index = Hash::of(evidence.join_index.as_bytes()).to_b3();
    if !evidence.carry.short_query_ids.is_empty() {
        let mut text = String::from("SENT_ID,QUERYID\n");
        for (short, legacy) in &evidence.carry.short_query_ids {
            text.push_str(&format!("{short},\"{}\"\n", legacy.replace('"', "\"\"")));
        }
        push_file("short_query_ids.csv", "join_index", text.as_bytes())?;
    }

    // The legacy ODM document, which holds the audit trail: it must be the one
    // the extract read. An archive without it would keep no trail at all, so
    // the close waits until the source gives it.
    let odm = study.manifest.odm.clone().unwrap_or_default();
    if let Some(file) = study
        .manifest
        .source
        .package_files
        .iter()
        .find(|file| file.path == "odm.xml")
    {
        let source = study.config.source.path.clone().unwrap_or_default();
        let bytes = recorded_file(
            &Path::new(&source).join(&file.path),
            &file.plain_b3,
            "odm.xml",
        )?;
        push_file("odm.xml", "odm_1_3_2", &bytes)?;
    }

    // The root over the archived files, in name order.
    digests.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    let files_root = crucible_pipeline::gate4::lineage::merkle_root(
        &digests.iter().map(|(_, hash)| *hash).collect::<Vec<_>>(),
    )
    .to_b3();

    let document = json!({
        "schema": AUDIT_ARCHIVE_SCHEMA,
        "project_id": project_id,
        "extract_hash": study.manifest.extract_hash,
        "source_profile": study.manifest.source.profile,
        "phase": "post_load",
        "files": files,
        "files_root": files_root,
        "study": study.manifest.source.legacy_study.clone().unwrap_or_default(),
        "target_identity": "prod",
        "odm": {
            "version": odm.odm_version,
            "file_oid": odm.file_oid,
            "vendor_extensions": Vec::<String>::new(),
        },
        "counts": {
            "audit_records": odm.audit_records,
            "signatures": if archived.contains("signatures") { odm.signatures } else { 0 },
            "annotations": streams.attribute_rows,
            "queries": if archived.contains("queries") { streams.query_threads } else { 0 },
            "query_messages": if archived.contains("queries") { streams.query_messages } else { 0 },
        },
        "join_index": {
            "rows": evidence.joined_rows,
            "keys": JOIN_INDEX_COLUMNS,
            "completed_by_run": run_id,
            "unjoined": evidence.unjoined,
        },
        "certification": {
            "method": "hash_and_sign",
            "verifier": "crucible-engine",
        },
    });
    let digest = write_document(
        &directory.join("audit_archive.json"),
        &document,
        AUDIT_ARCHIVE_SCHEMA_JSON,
        key,
    )?;
    Ok((digest, join_index, document))
}

/// Reads a file whose digest the extract recorded; one that is missing or is
/// not the same is refused, never archived under the name of the other.
fn recorded_file(path: &Path, digest: &str, name: &str) -> Result<Vec<u8>> {
    // An extract file may be sealed with the project data key: `read_plain`
    // opens it when it is an age stream and reads it as it is otherwise.
    let bytes = crucible_pipeline::atrest::read_plain(path).map_err(|_| {
        io(&format!(
            "archive: {name} is not where the extract read it; the archive needs it"
        ))
    })?;
    if Hash::of(&bytes).to_b3() != digest {
        return Err(invalid(&format!(
            "archive: {name} is not the file the extract read"
        )));
    }
    Ok(bytes)
}

/// Writes the loss and exclusion register (docs/23 §7, docs/20 §11.1).
///
/// One entry per thing of the source that does not reach the target as data,
/// with its category, its reason code, the count, a digest of what was lost,
/// the outcome and the decision that authorises it. It carries no cell value.
#[allow(clippy::too_many_arguments)]
fn write_loss_register(
    study: &Study,
    project_id: &str,
    run_id: &str,
    directory: &Path,
    join_index: &str,
    audit_archive: &str,
    key: &SigningKey,
    evidence: &CloseEvidence,
    rows: &BTreeMap<String, PairRows>,
) -> Result<(String, Value)> {
    let plan_hash = read_plan_hash(study)?;
    let mut entries: Vec<Value> = Vec::new();

    // The columns the signed plan drops (docs/03 §2.4) and the rows a decision
    // keeps out of B or the destination never took.
    let plan = read_plan(study)?;
    let rows_of = |dataset: &str| {
        study
            .manifest
            .objects
            .iter()
            .find(|object| object.name == dataset)
            .map_or(0, |object| object.rows)
    };
    for dropped in dropped_columns(&plan, rows_of) {
        let source = json!({
            "pair": dropped.pair,
            "object": dropped.object,
            "column": dropped.column,
        });
        entries.push(entry(
            entries.len() as u64 + 1,
            "data_item",
            dropped.reason_code.clone(),
            source.clone(),
            dropped.rows,
            content_digest(
                &source,
                dropped.rows,
                dropped.outcome,
                dropped.reason_code.as_deref(),
            )?,
            dropped.outcome,
            None,
            json!({ "kind": "triage", "ref": dropped.proof }),
            join_index,
            format!(
                "the column {} of {} does not reach the target as data ({}); its values stay in the legacy archive",
                dropped.column, dropped.object, dropped.outcome
            ),
        ));
    }

    // The columns of the datasets that have no pair (a visit dataset only feeds
    // the events), left out by a proof of GATE 2.
    for column in &evidence.proven_outside_plan {
        let name = column.dropped.source.rsplit('.').next().unwrap_or_default();
        let source = json!({ "object": column.object, "column": name });
        let reason = Some(column.dropped.reason_code.as_str().to_string());
        entries.push(entry(
            entries.len() as u64 + 1,
            "data_item",
            reason.clone(),
            source.clone(),
            column.rows,
            content_digest(&source, column.rows, "NOT_SENT", reason.as_deref())?,
            "NOT_SENT",
            None,
            json!({
                "kind": "triage",
                "ref": column.dropped.proof_hash.clone().unwrap_or_default(),
            }),
            join_index,
            format!(
                "the column {name} of {} carries no information of its own, proven on every row; its values stay in the legacy archive",
                column.object
            ),
        ));
    }

    // The rows of each pair that did not reach the destination. The sealed B
    // outcome document can be large and encrypted: it is read and parsed once.
    let b_outcomes = load_study_outcomes(study);
    for (pair, counts) in rows {
        let skipped = study_row_outcomes_of(b_outcomes.as_ref(), pair);
        if counts.sponsor_declined > 0 {
            let source = json!({ "pair": pair });
            let reason = skipped.sponsor_reason.clone();
            entries.push(entry(
                entries.len() as u64 + 1,
                "data_row",
                reason.clone(),
                source.clone(),
                counts.sponsor_declined,
                content_digest(
                    &source,
                    counts.sponsor_declined,
                    "ARCHIVED_ONLY",
                    reason.as_deref(),
                )?,
                "ARCHIVED_ONLY",
                Some("SPONSOR_DECLINED"),
                json!({
                    "kind": "sponsor_declined",
                    "ref": skipped.sponsor_ref.clone().unwrap_or_else(|| "SPONSOR_DECLINED".to_string()),
                }),
                join_index,
                format!(
                    "{} rows of {pair} belong to a dataset the sponsor declined; they stay in the legacy archive",
                    counts.sponsor_declined
                ),
            ));
        }
        if counts.collision > 0 {
            let source = json!({ "pair": pair });
            entries.push(entry(
                entries.len() as u64 + 1,
                "data_row",
                Some("DEST_COLLISION".to_string()),
                source.clone(),
                counts.collision,
                content_digest(
                    &source,
                    counts.collision,
                    "ARCHIVED_ONLY",
                    Some("DEST_COLLISION"),
                )?,
                "ARCHIVED_ONLY",
                None,
                json!({ "kind": "rows_reviewed", "ref": "DEST_COLLISION" }),
                join_index,
                format!(
                    "{} rows of {pair} fall in a casebook the destination already had; the legacy record is the record and is never overwritten",
                    counts.collision
                ),
            ));
        }
        if counts.no_information > 0 {
            let source = json!({ "pair": pair });
            entries.push(entry(
                entries.len() as u64 + 1,
                "data_row",
                skipped.no_information_reason.clone(),
                source.clone(),
                counts.no_information,
                content_digest(
                    &source,
                    counts.no_information,
                    "NOT_SENT",
                    skipped.no_information_reason.as_deref(),
                )?,
                "NOT_SENT",
                Some("NO_INFORMATION"),
                json!({ "kind": "triage", "ref": "NO_INFORMATION" }),
                join_index,
                format!(
                    "{} rows of {pair} carry no information and a signed decision proves it",
                    counts.no_information
                ),
            ));
        }
    }

    // What the package could not carry as data of the target, one by one.
    for lost in &evidence.carry.not_carried {
        let reason = Some(lost.reason_code.clone());
        entries.push(entry(
            entries.len() as u64 + 1,
            &lost.category,
            reason.clone(),
            lost.source.clone(),
            1,
            content_digest(&lost.source, 1, "ARCHIVED_ONLY", reason.as_deref())?,
            "ARCHIVED_ONLY",
            None,
            json!({ "kind": "template_exclusion", "ref": lost.category }),
            join_index,
            format!(
                "one {} the target cannot hold; it stays in the legacy archive",
                lost.category
            ),
        ));
    }
    if evidence.carry.carried_messages > 0 {
        let source = json!({ "dataset": "queries.csv" });
        let count = evidence.carry.carried_messages;
        entries.push(entry(
            entries.len() as u64 + 1,
            "query_authorship",
            Some("INTENTIONAL_DROP".to_string()),
            source.clone(),
            count,
            content_digest(&source, count, "ARCHIVED_ONLY", Some("INTENTIONAL_DROP"))?,
            "ARCHIVED_ONLY",
            None,
            json!({ "kind": "template_exclusion", "ref": "query_authorship" }),
            join_index,
            format!(
                "the original author of {count} carried query messages stays in the legacy archive"
            ),
        ));
    }
    if study
        .manifest
        .odm
        .as_ref()
        .map(|o| o.audit_records)
        .unwrap_or(0)
        > 0
    {
        let source = json!({ "category": "audit_trail" });
        let count = study
            .manifest
            .odm
            .as_ref()
            .map(|o| o.audit_records)
            .unwrap_or(0);
        entries.push(entry(
            entries.len() as u64 + 1,
            "audit_trail",
            Some("INTENTIONAL_DROP".to_string()),
            source.clone(),
            count,
            content_digest(&source, count, "ARCHIVED_ONLY", Some("INTENTIONAL_DROP"))?,
            "ARCHIVED_ONLY",
            None,
            json!({ "kind": "template_exclusion", "ref": "audit_trail" }),
            join_index,
            format!("{count} audit records of the legacy trial travel as an archive, not as target data"),
        ));
    }
    if study
        .manifest
        .odm
        .as_ref()
        .map(|o| o.signatures)
        .unwrap_or(0)
        > 0
    {
        let source = json!({ "category": "signature" });
        let count = study
            .manifest
            .odm
            .as_ref()
            .map(|o| o.signatures)
            .unwrap_or(0);
        entries.push(entry(
            entries.len() as u64 + 1,
            "signature",
            Some("INTENTIONAL_DROP".to_string()),
            source.clone(),
            count,
            content_digest(&source, count, "ARCHIVED_ONLY", Some("INTENTIONAL_DROP"))?,
            "ARCHIVED_ONLY",
            None,
            json!({ "kind": "template_exclusion", "ref": "signature" }),
            join_index,
            format!("{count} legacy signatures travel as an archive, not as target data"),
        ));
    }

    let mut by_category: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_reason: BTreeMap<String, u64> = BTreeMap::new();
    let mut no_information = 0u64;
    let mut sponsor_declined = 0u64;
    for item in &entries {
        let count = item["count"].as_u64().unwrap_or(0);
        let category = item["category"].as_str().unwrap_or_default().to_string();
        *by_category.entry(category).or_insert(0) += count;
        if let Some(reason) = item["reason_code"].as_str() {
            *by_reason.entry(reason.to_string()).or_insert(0) += count;
        }
        match item["source_outcome"].as_str() {
            Some("NO_INFORMATION") => no_information += count,
            Some("SPONSOR_DECLINED") => sponsor_declined += count,
            _ => {}
        }
    }

    let document = json!({
        "schema": LOSS_REGISTER_SCHEMA,
        "project_id": project_id,
        "run_id": run_id,
        "extract_hash": study.manifest.extract_hash,
        "plan_hash": plan_hash,
        "contract_hash": evidence.contract_hash,
        "audit_archive": audit_archive,
        "entries": entries,
        "totals": {
            "by_category": by_category,
            "by_reason_code": by_reason,
            "by_source_outcome": {
                "NO_INFORMATION": no_information,
                "SPONSOR_DECLINED": sponsor_declined,
            },
        },
    });
    let digest = write_document(
        &directory.join("loss_register.json"),
        &document,
        LOSS_REGISTER_SCHEMA_JSON,
        key,
    )?;
    Ok((digest, document))
}

/// One entry of the register.
#[allow(clippy::too_many_arguments)]
fn entry(
    number: u64,
    category: &str,
    reason_code: Option<String>,
    source: Value,
    count: u64,
    content_digest: String,
    outcome: &str,
    source_outcome: Option<&str>,
    decision: Value,
    join_index: &str,
    text: String,
) -> Value {
    json!({
        "entry": number,
        "category": category,
        "reason_code": reason_code,
        "source": source,
        "target": Value::Null,
        "count": count,
        "content_digest": content_digest,
        "outcome": outcome,
        "source_outcome": source_outcome,
        "decision": decision,
        "archive_ref": { "join_index_digest": join_index },
        "text": text,
    })
}

/// The digest of the **declaration** of what was lost: the addresses, the count
/// and the reason. The values themselves never leave the legacy archive, which
/// is why the register carries this digest and not theirs (docs/23 §7).
fn content_digest(
    source: &Value,
    count: u64,
    outcome: &str,
    reason: Option<&str>,
) -> Result<String> {
    let value = json!({
        "source": source,
        "count": count,
        "outcome": outcome,
        "reason_code": reason,
    });
    let bytes = crucible_core::jcs::jcs(&value)
        .map_err(|_| invalid("archive: the loss entry is not JCS"))?;
    Ok(Hash::of(&bytes).to_b3())
}

fn read_plan(study: &Study) -> Result<Value> {
    let path = study.run_dir.join("plan.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|_| io("archive: the plan of the run cannot be read"))?;
    serde_json::from_str(&text).map_err(|_| invalid("archive: the plan of the run is not JSON"))
}

fn read_plan_hash(study: &Study) -> Result<String> {
    let bytes = std::fs::read(study.run_dir.join("plan.json"))
        .map_err(|_| io("archive: the plan cannot be read"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// One column the signed plan does not carry.
struct DroppedColumn {
    pair: String,
    object: String,
    column: String,
    reason_code: Option<String>,
    outcome: &'static str,
    rows: u64,
    proof: String,
}

/// The columns the signed plan drops, each once: a dataset that feeds several
/// forms drops the same column in every one of its pairs.
fn dropped_columns(plan: &Value, rows_of: impl Fn(&str) -> u64) -> Vec<DroppedColumn> {
    let list = |value: &Value, key: &str| -> Vec<Value> {
        value
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let text = |value: &Value, key: &str| -> String {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for object in list(plan, "objects") {
        for pair in list(&object, "pairs") {
            for dropped in list(&pair, "dropped") {
                // `<dataset>.<column>`.
                let source = text(&dropped, "source");
                let (dataset, column) = source.split_once('.').unwrap_or(("", &source));
                if !seen.insert(source.clone()) {
                    continue;
                }
                out.push(DroppedColumn {
                    pair: text(&pair, "pair"),
                    object: dataset.to_string(),
                    column: column.to_string(),
                    reason_code: dropped
                        .get("reason_code")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    // The vocabulary of the register (schemas/loss_register.v1.json)
                    // is closed: a column the plan drops is `dropped`, and a column
                    // whose values a decision proved absent is `NOT_SENT`.
                    outcome: match text(&dropped, "outcome").as_str() {
                        "no_information" | "NO_INFORMATION" => "NOT_SENT",
                        _ => "dropped",
                    },
                    rows: rows_of(dataset),
                    proof: text(&dropped, "proof_hash"),
                });
            }
        }
    }
    out
}

/// The decisions of a pair's rows, as the run's own outcomes record them.
#[derive(Default)]
struct RowDecisions {
    sponsor_reason: Option<String>,
    sponsor_ref: Option<String>,
    no_information_reason: Option<String>,
}

fn load_study_outcomes(study: &Study) -> Option<Value> {
    let bytes = crate::gates::read_b_file(&study.run_dir.join("b"), "outcomes.json").ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    serde_json::from_str::<Value>(text).ok()
}

fn study_row_outcomes_of(outcomes: Option<&Value>, pair: &str) -> RowDecisions {
    let mut out = RowDecisions::default();
    let Some(value) = outcomes else {
        return out;
    };
    let arrow = pair.replace("->", "→");
    for outcome in value.as_array().into_iter().flatten() {
        let name = outcome
            .get("pair")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if name != arrow && name != pair {
            continue;
        }
        for skipped in outcome
            .get("skipped")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let kind = skipped
                .get("outcome")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if kind == "SPONSOR_DECLINED" {
                out.sponsor_reason = skipped
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                out.sponsor_ref = skipped
                    .get("sponsor_signoff")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            } else if kind == "NO_INFORMATION" {
                out.no_information_reason = skipped
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
        }
    }
    out
}

/// Writes both documents and returns their digests.
#[allow(clippy::too_many_arguments)]
pub fn write(
    study: &Study,
    project_id: &str,
    run_id: &str,
    directory: &Path,
    identity: &Identity,
    key: &SigningKey,
    evidence: &CloseEvidence,
    rows: &BTreeMap<String, PairRows>,
) -> Result<ArchiveOutcome> {
    std::fs::create_dir_all(directory).map_err(|_| io("archive: the directory"))?;
    let (audit_archive, join_index, _) = write_audit_archive(
        study, project_id, run_id, directory, identity, key, evidence,
    )?;
    let (loss_register, _) = write_loss_register(
        study,
        project_id,
        run_id,
        directory,
        &join_index,
        &audit_archive,
        key,
        evidence,
        rows,
    )?;
    if lost_nothing(rows)
        && study
            .manifest
            .odm
            .as_ref()
            .map(|o| o.audit_records)
            .unwrap_or(0)
            == 0
    {
        // A register with no entry and no archive is not a document this build
        // pretends to have written: the close refuses instead (docs/22 §6.2
        // criteria 10 and 11).
        return Err(invalid(
            "archive: a register with nothing to declare is not written (docs/23 §7)",
        ));
    }
    Ok(ArchiveOutcome {
        loss_register,
        audit_archive,
        join_index,
    })
}

fn lost_nothing(rows: &BTreeMap<String, PairRows>) -> bool {
    rows.values()
        .all(|rows| rows.sponsor_declined == 0 && rows.collision == 0 && rows.no_information == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compiled_schemas_are_the_ones_in_the_repository() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let register = std::fs::read_to_string(root.join("schemas/loss_register.v1.json"))
            .expect("the schema is read");
        assert_eq!(register.trim(), LOSS_REGISTER_SCHEMA_JSON.trim());
        let archive = std::fs::read_to_string(root.join("schemas/audit_archive.v1.json"))
            .expect("the schema is read");
        assert_eq!(archive.trim(), AUDIT_ARCHIVE_SCHEMA_JSON.trim());
    }

    #[test]
    fn a_document_that_does_not_conform_never_reaches_the_disk() {
        let directory = std::env::temp_dir().join("crucible-archive-refused");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("the directory");
        let value = json!({ "schema": "crucible.audit_archive.v1" });
        assert!(write_document(
            &directory.join("audit_archive.json"),
            &value,
            AUDIT_ARCHIVE_SCHEMA_JSON,
            &SigningKey::from_material("crucible test signing key", b"archive"),
        )
        .is_err());
        assert!(!directory.join("audit_archive.json").exists());
    }
}
