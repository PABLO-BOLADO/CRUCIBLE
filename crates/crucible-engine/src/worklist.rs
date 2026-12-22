//! What waits for a person after GATE 3, by the address a decision uses.
//!
//! GATE 3 knows a row by its `row_ordinal`, the order of the extract. A signed
//! decision names the row of the **source file** (`xpt_row`, 1-based). This
//! document joins the two, so that whoever decides never has to find the row by
//! hand. It names columns and reason codes and never carries a value of A.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::error::Result;
use crucible_core::taxonomy::ReasonCode;
use crucible_pipeline::extract::ExtractManifest;
use crucible_pipeline::gate2::read::RowWalk;
use crucible_pipeline::gate3::transform::{Defect, PairOutcome};
use serde_json::{json, Value};

/// The file of a run.
pub const FILE: &str = "worklist.json";

/// The rows the document lists. Past it the totals still count all of them:
/// nobody decides so many rows one by one, they are decided by pattern.
pub const LIMIT: usize = 5_000;

/// One open row before its address is known.
struct Open {
    dataset: String,
    form: String,
    row_ordinal: u64,
    state: &'static str,
    defects: Vec<Value>,
}

fn defects_of(defects: &[Defect]) -> Vec<Value> {
    defects
        .iter()
        .map(|defect| {
            json!({
                "column": defect.column,
                "target": defect.target,
                "reason_code": defect.reason,
            })
        })
        .collect()
}

/// A row of a dataset that only feeds events and produced no event.
#[derive(Debug)]
pub struct EventRow {
    /// Its dataset.
    pub dataset: String,
    /// Its `row_ordinal`.
    pub row_ordinal: u64,
    /// Why.
    pub reason: ReasonCode,
}

/// Builds the document from the sealed outcomes.
pub fn build(
    extract_dir: &Path,
    manifest: &ExtractManifest,
    outcomes: &[PairOutcome],
    events: &[EventRow],
) -> Result<Value> {
    let mut open: Vec<Open> = Vec::new();
    for outcome in outcomes {
        let (dataset, form) = split(&outcome.pair);
        for row in &outcome.held {
            open.push(Open {
                dataset: dataset.clone(),
                form: form.clone(),
                row_ordinal: row.row_ordinal,
                state: "HELD",
                defects: defects_of(&row.defects),
            });
        }
        for row in outcome.rows.iter().filter(|row| !row.defects.is_empty()) {
            // `<form>#<dataset>:<row_ordinal>.<index>`
            let Some(row_ordinal) = row
                .b_id
                .rsplit_once(':')
                .and_then(|(_, tail)| tail.split('.').next())
                .and_then(|text| text.parse::<u64>().ok())
            else {
                continue;
            };
            open.push(Open {
                dataset: dataset.clone(),
                form: form.clone(),
                row_ordinal,
                state: "IN_B_UNDECIDED",
                defects: defects_of(&row.defects),
            });
        }
    }
    for defect in events {
        open.push(Open {
            dataset: defect.dataset.clone(),
            form: String::new(),
            row_ordinal: defect.row_ordinal,
            state: "EVENT_ROW",
            defects: vec![json!({
                "column": "",
                "target": "event",
                "reason_code": defect.reason,
            })],
        });
    }
    let mut totals: BTreeMap<String, u64> = BTreeMap::new();
    let mut reasons: BTreeMap<String, u64> = BTreeMap::new();
    for row in &open {
        *totals.entry(row.state.to_string()).or_insert(0) += 1;
        for defect in &row.defects {
            let code = defect["reason_code"].as_str().unwrap_or_default();
            *reasons.entry(code.to_string()).or_insert(0) += 1;
        }
    }
    let all = open.len();
    open.truncate(LIMIT);

    // The row of the source file, read from the extract only for the datasets
    // that have something open.
    let mut wanted: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for row in &open {
        wanted
            .entry(row.dataset.clone())
            .or_default()
            .insert(row.row_ordinal);
    }
    let mut address: BTreeMap<(String, u64), u64> = BTreeMap::new();
    for (dataset, mut ordinals) in wanted {
        let Some(object) = manifest
            .objects
            .iter()
            .find(|object| object.name == dataset)
        else {
            continue;
        };
        let mut walk = RowWalk::new(extract_dir, object);
        while !ordinals.is_empty() {
            let Some(row) = walk.next_row()? else {
                break;
            };
            if ordinals.remove(&row.row_ordinal) {
                address.insert((dataset.clone(), row.row_ordinal), row.read_seq + 1);
            }
        }
    }
    let rows: Vec<Value> = open
        .into_iter()
        .map(|row| {
            json!({
                "dataset": row.dataset,
                "form": row.form,
                "xpt_row": address.get(&(row.dataset.clone(), row.row_ordinal)),
                "state": row.state,
                "defects": row.defects,
            })
        })
        .collect();
    Ok(json!({
        "totals": totals,
        "by_reason": reasons,
        "open_rows": all,
        "listed_rows": rows.len(),
        "rows": rows,
    }))
}

/// `<dataset>→<form>`.
fn split(pair: &str) -> (String, String) {
    match pair.split_once('\u{2192}') {
        Some((dataset, form)) => (dataset.to_string(), form.to_string()),
        None => (pair.to_string(), String::new()),
    }
}
