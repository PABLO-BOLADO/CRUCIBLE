//! Read-only answers for the board (docs/10): which projects exist, the
//! evidence documents of a project or of a run, and the events of the project
//! chain.
//!
//! **Only [`export_run`] writes**: it copies the documents of a run into its
//! evidence package. The other functions read files the gates already
//! wrote and return them as they are, with their content hash, so a reviewer
//! can compare what the interface shows with the digests of `run.state` and
//! of the close act.
//!
//! **No value of a cell leaves through here (U10).** The names are a closed
//! list of evidence documents: counts, identifiers, digests and decisions.
//! The one document that holds values a person typed — the row decisions —
//! is returned with those values withheld. Data files (B, the packages, the
//! readback extracts, the archive) are not in the list and cannot be asked
//! for.

use std::path::{Path, PathBuf};

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_ledger::manifest;
use crucible_ledger::sign::SigningKey;
use serde_json::{json, Value};

/// What is shown in place of a withheld value.
pub const WITHHELD: &str = "<withheld>";

/// The evidence documents of a project: name and path under the project.
const PROJECT_DOCUMENTS: &[(&str, &str)] = &[
    ("close_act", "close_act.json"),
    ("loss_register", "archive/loss_register.json"),
    ("audit_archive", "archive/audit_archive.json"),
    ("signoffs", "signoffs.json"),
];

/// The evidence documents of a run: name and path under the run.
const RUN_DOCUMENTS: &[(&str, &str)] = &[
    ("plan", "plan.json"),
    ("decisions", "decisions.json"),
    ("signoff1", "signoff1.json"),
    ("signoff2", "signoff2.json"),
    ("cutover", "cutover.json"),
    ("report", "report.json"),
    ("tranches", "b/tranches.json"),
    ("worklist", crate::worklist::FILE),
];

/// The names `document` answers, for the error of an unknown one.
pub fn names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = vec!["preflight"];
    names.extend(PROJECT_DOCUMENTS.iter().map(|(name, _)| *name));
    names.extend(RUN_DOCUMENTS.iter().map(|(name, _)| *name));
    names
}

fn project_dir(data_root: &Path, project_id: &str) -> PathBuf {
    data_root.join("projects").join(project_id)
}

/// The projects of the installation, in the order of their ids.
///
/// A directory with no readable `project.json` is not a project and is left
/// out: the listing never fails because of one of them.
pub fn projects(data_root: &Path) -> Result<Vec<Value>> {
    let mut ids: Vec<String> = Vec::new();
    let entries = match std::fs::read_dir(data_root.join("projects")) {
        Ok(entries) => entries,
        Err(_) => return Ok(Vec::new()),
    };
    for entry in entries.flatten() {
        if let Some(name) = entry.file_name().to_str() {
            if crucible_core::ids::validate_project_id(name).is_ok() {
                ids.push(name.to_string());
            }
        }
    }
    ids.sort();
    let mut list = Vec::new();
    for id in ids {
        let Ok(Some(file)) = crate::project::read(data_root, &id) else {
            continue;
        };
        let value = file.to_value()?;
        let field = |name: &str| value.get(name).cloned().unwrap_or(Value::Null);
        list.push(json!({
            "project_id": field("project_id"),
            "state": field("state"),
            "target_application": field("target_application"),
            "sink": field("sink"),
            "source_profile": field("source_profile"),
            "mapping_template": field("mapping_template"),
        }));
    }
    Ok(list)
}

/// The latest preflight manifest of a project: the highest `preflight\<n>.json`.
fn latest_preflight(directory: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in std::fs::read_dir(directory.join("preflight"))
        .ok()?
        .flatten()
    {
        let path = entry.path();
        let number = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse::<u64>().ok());
        if let (Some(number), Some("json")) = (number, path.extension().and_then(|e| e.to_str())) {
            if best.as_ref().is_none_or(|(top, _)| number > *top) {
                best = Some((number, path));
            }
        }
    }
    best.map(|(_, path)| path)
}

/// Withholds the values a person typed in the row decisions.
fn withhold_decision_values(document: &mut Value) {
    let Some(rows) = document
        .get_mut("row_decisions")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for row in rows {
        if let Some(values) = row.get_mut("value").and_then(Value::as_object_mut) {
            for value in values.values_mut() {
                *value = Value::String(WITHHELD.to_string());
            }
        }
    }
}

/// One evidence document, with the hash of the file it was read from.
///
/// `run_id` is required for the documents of a run and ignored for those of
/// the project. A document that was not written yet is `NOT_FOUND`: the gate
/// that writes it has not run.
pub fn document(
    data_root: &Path,
    project_id: &str,
    run_id: Option<&str>,
    name: &str,
) -> Result<Value> {
    let directory = project_dir(data_root, project_id);
    let path = if name == "preflight" {
        latest_preflight(&directory)
    } else if let Some((_, relative)) = PROJECT_DOCUMENTS.iter().find(|(known, _)| *known == name) {
        Some(directory.join(relative))
    } else if let Some((_, relative)) = RUN_DOCUMENTS.iter().find(|(known, _)| *known == name) {
        let run_id = run_id.ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address(format!("run_id: {name} is a document of a run"))
        })?;
        crucible_core::ids::validate_run_id(run_id)?;
        Some(crate::run::run_dir(data_root, project_id, run_id).join(relative))
    } else {
        return Err(
            CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!(
                "name: {name} is not an evidence document; the names are {}",
                names().join(", ")
            )),
        );
    };
    let not_found = || {
        CrucibleError::new(ErrorCode::NotFound)
            .with_address(format!("evidence: {name} is not written yet"))
    };
    let path = path.ok_or_else(not_found)?;
    if !path.exists() {
        return Err(not_found());
    }
    // The decisions file may be encrypted at rest (W6); read_plain decrypts it
    // to memory and leaves plaintext documents as they are.
    let bytes = crucible_pipeline::atrest::read_plain(&path).map_err(|_| {
        CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address(format!("evidence: {name} is not readable"))
    })?;
    let mut document: Value = serde_json::from_slice(&bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address(format!("evidence: {name} is not readable"))
    })?;
    let mut withheld = false;
    if name == "decisions" {
        withhold_decision_values(&mut document);
        withheld = true;
    }
    Ok(json!({
        "name": name,
        "file_hash": Hash::of(&bytes).to_b3(),
        "values_withheld": withheld,
        "document": document,
    }))
}

/// Schema tag of the manifest of an evidence package.
pub const PACKAGE_SCHEMA: &str = "crucible.evidence_package.v1";

/// Writes the evidence package of a run under `runs/<run>/evidence/` and
/// returns the hash of its manifest (docs/22 §6.2 criterion 8).
///
/// The package holds the documents [`document`] answers for the run, with the
/// same values withheld, and a signed manifest: the digest of every document
/// as the gates wrote it and as it was copied, the digest of the state machine
/// and the head of the project chain. It carries no data file and no value.
pub fn export_run(
    data_root: &Path,
    project_id: &str,
    run_id: &str,
    chain_head: &str,
    key: &SigningKey,
) -> Result<(String, usize)> {
    let io =
        |what: &str| CrucibleError::new(ErrorCode::Io).with_address(format!("evidence: {what}"));
    let run_dir = crate::run::run_dir(data_root, project_id, run_id);
    let machine = std::fs::read(run_dir.join("machine.json"))
        .map_err(|_| io("the state machine of the run cannot be read"))?;
    let directory = run_dir.join("evidence");
    std::fs::create_dir_all(&directory).map_err(|_| io("the directory of the package"))?;
    let mut documents = Vec::new();
    for (name, _) in RUN_DOCUMENTS {
        let found = match document(data_root, project_id, Some(run_id), name) {
            Ok(found) => found,
            // A document the run did not need is not in its package.
            Err(error) if error.code == ErrorCode::NotFound => continue,
            Err(error) => return Err(error),
        };
        let bytes = serde_json::to_vec_pretty(&found["document"])
            .map_err(|_| io("a document does not serialise"))?;
        let file = format!("{name}.json");
        crate::gates::write_durable(&directory.join(&file), &bytes)
            .map_err(|_| io("a document of the package"))?;
        documents.push(json!({
            "name": name,
            "file": file,
            "source_hash": found["file_hash"],
            "file_hash": Hash::of(&bytes).to_b3(),
            "values_withheld": found["values_withheld"],
        }));
    }
    let count = documents.len();
    let sealed = manifest::seal(
        json!({
            "schema": PACKAGE_SCHEMA,
            "project_id": project_id,
            "run_id": run_id,
            "run_manifest": Hash::of(&machine).to_b3(),
            "chain_head": chain_head,
            "documents": documents,
        }),
        key,
    )?;
    let bytes = sealed.to_bytes()?;
    crate::gates::write_durable(&directory.join("evidence_manifest.json"), &bytes)
        .map_err(|_| io("the manifest of the package"))?;
    Ok((Hash::of(&bytes).to_b3(), count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("crucible-evidence-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(
            dir.join("projects")
                .join("prj_x")
                .join("runs")
                .join("run_1"),
        )
        .expect("the directories");
        dir
    }

    #[test]
    fn an_unknown_name_is_refused_and_a_data_file_cannot_be_named() {
        let dir = root("names");
        for name in ["b/outcomes.json", "../project.json", "outcomes", "package"] {
            let err = document(&dir, "prj_x", Some("run_1"), name).expect_err("refused");
            assert_eq!(err.code, ErrorCode::InvalidArgument, "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_document_not_written_yet_is_not_found() {
        let dir = root("absent");
        let err = document(&dir, "prj_x", Some("run_1"), "plan").expect_err("absent");
        assert_eq!(err.code, ErrorCode::NotFound);
        let err = document(&dir, "prj_x", None, "close_act").expect_err("absent");
        assert_eq!(err.code, ErrorCode::NotFound);
        let err = document(&dir, "prj_x", None, "preflight").expect_err("absent");
        assert_eq!(err.code, ErrorCode::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_document_needs_its_run() {
        let dir = root("run");
        let err = document(&dir, "prj_x", None, "plan").expect_err("no run");
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_values_of_the_row_decisions_are_withheld_and_the_hash_is_of_the_file() {
        let dir = root("withheld");
        let path = dir
            .join("projects")
            .join("prj_x")
            .join("runs")
            .join("run_1")
            .join("decisions.json");
        let bytes = br#"{"row_decisions":[{"action":"CORRECT","record_id":"R1","value":{"SEX":"F"}},{"action":"EXCLUDE","value":null}],"policies":[]}"#;
        std::fs::write(&path, bytes).expect("the file");
        let answer = document(&dir, "prj_x", Some("run_1"), "decisions").expect("read");
        assert_eq!(answer["file_hash"], json!(Hash::of(bytes).to_b3()));
        assert_eq!(answer["values_withheld"], json!(true));
        assert_eq!(
            answer["document"]["row_decisions"][0]["value"]["SEX"],
            json!(WITHHELD)
        );
        assert_eq!(
            answer["document"]["row_decisions"][0]["record_id"],
            json!("R1")
        );
        assert!(!answer.to_string().contains("\"F\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_latest_preflight_is_the_highest_number() {
        let dir = root("preflight");
        let preflight = dir.join("projects").join("prj_x").join("preflight");
        std::fs::create_dir_all(&preflight).expect("the directory");
        std::fs::write(preflight.join("2.json"), br#"{"n":2}"#).expect("2");
        std::fs::write(preflight.join("10.json"), br#"{"n":10}"#).expect("10");
        std::fs::write(preflight.join("notes.txt"), b"x").expect("other");
        let answer = document(&dir, "prj_x", None, "preflight").expect("read");
        assert_eq!(answer["document"]["n"], json!(10));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_directory_that_is_not_a_project_is_left_out_of_the_listing() {
        let dir = root("list");
        assert!(projects(&dir).expect("the listing").is_empty());
        assert!(projects(&dir.join("nowhere"))
            .expect("the listing")
            .is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
