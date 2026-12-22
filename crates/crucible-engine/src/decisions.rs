//! The signed decisions of a run, as the host records them (docs/07 §3,
//! docs/11, H-249, H-250).
//!
//! Every decision is a method of the host with its actor; the file
//! `decisions.json` of the run directory is the evidence of what was decided.
//! GATE 3 reads it; a later gate reads the same file, so a decision can never
//! be applied by one gate and forgotten by the next.
//!
//! A file that is there and cannot be read is an error, never an empty set:
//! a run that forgot its decisions would load something else. From sign-off 2
//! on, the file is the one that was signed, byte for byte.

use std::path::{Path, PathBuf};

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::decisions::Decisions;

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(what)
}

fn io(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(what)
}

/// The file of the decisions of a run.
pub fn path(run_dir: &Path) -> PathBuf {
    run_dir.join("decisions.json")
}

/// The bytes of the file; `None` when the run has recorded no decision.
fn read(run_dir: &Path) -> Result<Option<Vec<u8>>> {
    let file = path(run_dir);
    if !file.exists() {
        return Ok(None);
    }
    // The decisions may carry a corrected value: they are encrypted at rest
    // when the project data key is registered (docs/14 §4.1, W6).
    crucible_pipeline::atrest::read_plain(&file)
        .map(Some)
        .map_err(|_| io("decisions: the file of the run cannot be read"))
}

/// The digest of the file; the digest of no bytes when there is none.
pub fn digest(run_dir: &Path) -> Result<String> {
    Ok(Hash::of(&read(run_dir)?.unwrap_or_default()).to_b3())
}

/// The digest sign-off 2 signed, when the run is past it.
fn signed(run_dir: &Path) -> Result<Option<String>> {
    let bytes = match std::fs::read(run_dir.join("signoff2.json")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(io("decisions: sign-off 2 of the run cannot be read")),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| invalid("decisions: sign-off 2 of the run is not readable"))?;
    value
        .get("decisions_hash")
        .and_then(serde_json::Value::as_str)
        .map(|text| Some(text.to_string()))
        .ok_or_else(|| invalid("decisions: sign-off 2 of the run names no decisions"))
}

/// The decisions of a run; an empty set when the run has recorded none.
pub fn load(run_dir: &Path) -> Result<Decisions> {
    if signed(run_dir)?.is_some_and(|signed| digest(run_dir).ok() != Some(signed)) {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::ApprovalInvalidated)
            .with_address("decisions: the file of the run is not the one sign-off 2 signed"));
    }
    match read(run_dir)? {
        None => Ok(Decisions::default()),
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_reason(ReasonCode::PreconditionFailed)
                .with_address("decisions: the file of the run is damaged; nothing was changed")
        }),
    }
}

/// Records a decision and returns the digest of the file.
pub fn record(run_dir: &Path, change: impl FnOnce(&mut Decisions)) -> Result<String> {
    let mut decisions = load(run_dir)?;
    change(&mut decisions);
    let value = serde_json::to_value(&decisions)
        .map_err(|_| invalid("decisions: the decisions do not serialise"))?;
    let bytes = crucible_core::jcs::jcs(&value)
        .map_err(|_| invalid("decisions: the decisions are not JCS"))?;
    crucible_pipeline::atrest::write_atrest_in_place(&path(run_dir), &bytes)
        .map_err(|_| io("decisions: the file cannot be written"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// Reads a parameter of a method into a typed decision; an absent or `null`
/// parameter is the empty value (a set may declare no decision of that kind).
pub fn param_or_default<T: serde::de::DeserializeOwned + Default>(
    params: &serde_json::Value,
    name: &str,
) -> Result<T> {
    match params.get(name) {
        None | Some(serde_json::Value::Null) => Ok(T::default()),
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| {
            invalid(&format!(
                "decisions: the parameter {name} is not a decision"
            ))
        }),
    }
}

/// Reads a parameter of a method into a typed decision.
pub fn param<T: serde::de::DeserializeOwned>(params: &serde_json::Value, name: &str) -> Result<T> {
    let value = params
        .get(name)
        .cloned()
        .ok_or_else(|| invalid(&format!("decisions: the parameter {name} is missing")))?;
    serde_json::from_value(value).map_err(|_| {
        invalid(&format!(
            "decisions: the parameter {name} is not a decision"
        ))
    })
}

/// The open decisions of a run (`decisions.list`, docs/20 §7.2.3, docs/24 §5):
/// the rows the last GATE 3 held for a person, grouped by pattern (pair,
/// source column, target, reason code, hold), with the number of rows and up
/// to ten row ordinals. A decided row is no longer held after the next
/// transform, so what is listed is what is still open. It carries addresses
/// and codes, never a cell value.
pub fn open_patterns(
    outcomes: &[crucible_pipeline::gate3::transform::PairOutcome],
) -> Vec<serde_json::Value> {
    use std::collections::BTreeMap;
    let mut groups: BTreeMap<(String, String, String, String, String), Vec<u64>> = BTreeMap::new();
    for outcome in outcomes {
        for held in &outcome.held {
            let hold = serde_json::to_value(held.held)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            for defect in &held.defects {
                let reason = serde_json::to_value(defect.reason)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let rows = groups
                    .entry((
                        outcome.pair.clone(),
                        defect.column.clone(),
                        defect.target.clone(),
                        reason,
                        hold.clone(),
                    ))
                    .or_default();
                if rows.last() != Some(&held.row_ordinal) {
                    rows.push(held.row_ordinal);
                }
            }
        }
    }
    groups
        .into_iter()
        .map(|((pair, column, target, reason, hold), rows)| {
            serde_json::json!({
                "pair": pair,
                "column": column,
                "target": target,
                "reason_code": reason,
                "held": hold,
                "rows": rows.len(),
                "sample_rows": rows.iter().take(10).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// How many decisions of each kind a run has recorded, from `decisions.json`.
pub fn recorded_counts(decisions: &Decisions) -> serde_json::Value {
    let value = serde_json::to_value(decisions).unwrap_or_default();
    let mut counts = serde_json::Map::new();
    if let Some(object) = value.as_object() {
        for (name, field) in object {
            if let Some(items) = field.as_array() {
                counts.insert(name.clone(), serde_json::json!(items.len()));
            }
        }
    }
    serde_json::Value::Object(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("crucible-decisions-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("the run directory");
        path
    }

    #[test]
    fn a_damaged_file_is_an_error_and_is_never_overwritten() {
        let run = run_dir("damaged");
        assert_eq!(load(&run).unwrap(), Decisions::default());
        record(&run, |decisions| {
            decisions.schema = "crucible.decisions.v1".to_string()
        })
        .unwrap();
        let whole = std::fs::read(path(&run)).unwrap();
        let half = &whole[..whole.len() / 2];
        std::fs::write(path(&run), half).unwrap();
        assert!(load(&run).is_err(), "half a file is not an empty set");
        assert!(record(&run, |_| ()).is_err());
        assert_eq!(std::fs::read(path(&run)).unwrap(), half);
        let _ = std::fs::remove_dir_all(&run);
    }

    #[test]
    fn after_sign_off_2_only_the_signed_decisions_are_read() {
        let run = run_dir("signed");
        record(&run, |_| ()).unwrap();
        let signed = serde_json::json!({ "decisions_hash": digest(&run).unwrap() });
        std::fs::write(run.join("signoff2.json"), signed.to_string()).unwrap();
        load(&run).unwrap();
        let mut bytes = std::fs::read(path(&run)).unwrap();
        bytes.push(b' ');
        std::fs::write(path(&run), bytes).unwrap();
        let error = load(&run).unwrap_err();
        assert_eq!(error.reason_code, Some(ReasonCode::ApprovalInvalidated));
        let _ = std::fs::remove_dir_all(&run);
    }
}
