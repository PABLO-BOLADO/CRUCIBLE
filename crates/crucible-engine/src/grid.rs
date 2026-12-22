//! `grid.page`: the read-only data grid of a run (docs/20 §7.2.3, docs/10).
//!
//! One entry per legacy row of a pair, in `row_ordinal` order: its outcome
//! (`LOADED`, `PENDING`, `NO_INFORMATION`, `SPONSOR_DECLINED`, computed by
//! `row_outcome::outcomes_of` as the close act does), the reason codes that
//! hold it, the RAW source values the transform consumed (the `__src_<letter>`
//! shadow columns of B) and the values written to B for the target.
//!
//! A held row has no B row, so its RAW values are not in B: the entry carries
//! its defects (column, target, reason) and the digest of its RAW cells, never
//! a value read back from the extract. The page is computed from the sealed
//! `b/outcomes.json` of the run; the function here is pure and is tested
//! without a filesystem.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_pipeline::gate3::row_outcome::outcomes_of;
use crucible_pipeline::gate3::transform::{BRow, PairOutcome};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Rows per page when the caller does not say.
pub const DEFAULT_LIMIT: usize = 25;
/// The most rows one call returns (the UI asks only for what is visible, H-160).
pub const MAX_LIMIT: usize = 100;

/// What the caller asked for.
#[derive(Debug, Clone, Default)]
pub struct PageRequest {
    /// The pair, `<table>→<target>` (`->` is accepted); the first pair when absent.
    pub pair: Option<String>,
    /// Only rows with this outcome.
    pub outcome: Option<String>,
    /// Only rows held or kept out with this reason code.
    pub reason: Option<String>,
    /// The index of the first entry after filtering (the opaque cursor).
    pub offset: usize,
    /// Rows per page, at most [`MAX_LIMIT`].
    pub limit: usize,
}

fn invalid(text: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(text.to_string())
}

fn raw_of(row: &BRow) -> Map<String, Value> {
    row.shadow
        .iter()
        .filter_map(|(name, value)| {
            let letter = name.strip_prefix("__src_")?;
            if matches!(letter, "object" | "row" | "idx") {
                return None;
            }
            Some((letter.to_string(), Value::String(raw_display(value))))
        })
        .collect()
}

/// The text of a RAW cell the shadow keeps as the hex of its canonical
/// encoding (docs/02 §A); a value that is not such an encoding is shown as it
/// is. `NULL` shows as the empty text, as in B.
fn raw_display(stored: &str) -> String {
    crucible_core::b64::hex_decode(stored)
        .ok()
        .and_then(|bytes| crucible_core::canonical::raw_decode(&bytes))
        .map(|cell| crucible_pipeline::gate3::events::raw_text(&cell))
        .unwrap_or_else(|| stored.to_string())
}

/// One page of the grid of a pair. `pairs` names every pair of the run, for
/// the pair selector; `outcome` is the one shown.
pub fn page(pairs: &[String], outcome: &PairOutcome, request: &PageRequest) -> Result<Value> {
    let limit = match request.limit {
        0 => DEFAULT_LIMIT,
        n if n > MAX_LIMIT => return Err(invalid("grid.page: limit is at most 100")),
        n => n,
    };
    let source_object = outcome
        .pair
        .split('→')
        .next()
        .unwrap_or_default()
        .to_string();

    let mut b_rows: BTreeMap<u64, Vec<&BRow>> = BTreeMap::new();
    for row in &outcome.rows {
        let ordinal = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        b_rows.entry(ordinal).or_default().push(row);
    }
    let held: BTreeMap<u64, _> = outcome.held.iter().map(|h| (h.row_ordinal, h)).collect();
    let skipped: BTreeMap<u64, _> = outcome.skipped.iter().map(|s| (s.row_ordinal, s)).collect();
    let computed = outcomes_of(outcome, outcome.totals.a_rows);

    let mut entries: Vec<Value> = Vec::new();
    for (ordinal, value) in &computed.by_row {
        let state = value.as_str();
        let mut reasons: Vec<String> = Vec::new();
        let mut defects: Vec<Value> = Vec::new();
        let mut raw_digest: Option<String> = None;
        if let Some(row) = held.get(ordinal) {
            raw_digest = Some(row.raw_digest.clone());
            for defect in &row.defects {
                let reason = serde_json::to_value(defect.reason)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                if !reasons.contains(&reason) {
                    reasons.push(reason.clone());
                }
                defects.push(json!({
                    "column": defect.column,
                    "target": defect.target,
                    "reason": reason,
                }));
            }
        }
        if let Some(row) = skipped.get(ordinal) {
            if let Some(reason) = &row.reason {
                if !reasons.contains(reason) {
                    reasons.push(reason.clone());
                }
            }
        }
        if request.outcome.as_deref().is_some_and(|want| want != state) {
            continue;
        }
        if request
            .reason
            .as_deref()
            .is_some_and(|want| !reasons.iter().any(|r| r == want))
        {
            continue;
        }
        let rows = b_rows.get(ordinal).map(Vec::as_slice).unwrap_or(&[]);
        let raw = rows.first().map(|row| raw_of(row)).unwrap_or_default();
        let loaded: Vec<Value> = rows
            .iter()
            .map(|row| json!({ "b_id": row.b_id, "items": row.items }))
            .collect();
        let mut entry = json!({
            "row_ordinal": ordinal,
            "address": format!("{source_object}!{ordinal}"),
            "outcome": state,
            "reason_codes": reasons,
            "raw": raw,
            "loaded": loaded,
        });
        if !defects.is_empty() {
            entry["defects"] = Value::Array(defects);
        }
        if let Some(digest) = raw_digest {
            entry["raw_digest"] = Value::String(digest);
        }
        entries.push(entry);
    }

    let total = entries.len();
    if request.offset > total {
        return Err(invalid("grid.page: the cursor is past the last row"));
    }
    let end = (request.offset + limit).min(total);
    let rows: Vec<Value> = entries[request.offset..end].to_vec();
    let first = rows.first().and_then(|r| r["row_ordinal"].as_u64());
    let last = rows.last().and_then(|r| r["row_ordinal"].as_u64());
    Ok(json!({
        "pair": outcome.pair,
        "pairs": pairs,
        "total": total,
        "offset": request.offset,
        "limit": limit,
        "rows": rows,
        "first_row": first,
        "last_row": last,
        "next_cursor": if end < total { Value::String(end.to_string()) } else { Value::Null },
        "prev_cursor": if request.offset > 0 {
            Value::String(request.offset.saturating_sub(limit).to_string())
        } else {
            Value::Null
        },
        "counts": computed.counts,
    }))
}

/// Coalesces a viewed row range with the range already recorded under `key`
/// (H-211). It returns the range to record in a `CELL_VALUE_VIEWED` event, or
/// `None` when the rows were already covered: paging back over rows already
/// seen adds no event, and a page that touches the recorded range extends it.
pub fn coalesce(
    views: &mut BTreeMap<String, (u64, u64)>,
    key: String,
    first: u64,
    last: u64,
) -> Option<(u64, u64)> {
    let merged = match views.get(&key) {
        Some(&(lo, hi)) if first >= lo && last <= hi => return None,
        Some(&(lo, hi)) if first <= hi.saturating_add(1) && last.saturating_add(1) >= lo => {
            (lo.min(first), hi.max(last))
        }
        _ => (first, last),
    };
    views.insert(key, merged);
    Some(merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::taxonomy::ReasonCode;
    use crucible_pipeline::gate3::transform::{
        ControlTotals, Defect, Held, HeldRow, Profile, StructuralKey,
    };

    fn b_row(ordinal: u64, value: &str) -> BRow {
        BRow {
            b_id: format!("DM#DM:{ordinal}.0"),
            key: StructuralKey::default(),
            items: [("ITEM1".to_string(), value.to_string())]
                .into_iter()
                .collect(),
            profile: Profile::T1,
            multiplexed: false,
            shadow: [
                ("__src_object".to_string(), "DM".to_string()),
                ("__src_row".to_string(), ordinal.to_string()),
                ("__src_idx".to_string(), "0".to_string()),
                ("__src_C".to_string(), "raw-value".to_string()),
            ]
            .into_iter()
            .collect(),
            defects: Vec::new(),
        }
    }

    fn names() -> Vec<String> {
        vec!["DM→DM".to_string()]
    }

    fn pair() -> PairOutcome {
        PairOutcome {
            pair: "DM→DM".to_string(),
            rows: (0..30).map(|n| b_row(n, "loaded-value")).collect(),
            held: vec![HeldRow {
                row_ordinal: 30,
                held: Held::PendingDecision,
                defects: vec![Defect {
                    column: "DM.ITEM1".to_string(),
                    target: "ITEM1".to_string(),
                    reason: ReasonCode::AmbiguousFormat,
                }],
                raw_digest: "b3:00".to_string(),
            }],
            skipped: Vec::new(),
            by_profile: BTreeMap::new(),
            totals: ControlTotals {
                a_rows: 31,
                ..ControlTotals::default()
            },
            rows_digest: String::new(),
        }
    }

    #[test]
    fn pages_follow_the_row_order_with_a_cursor() {
        let outcomes = [pair()];
        let first = page(&names(), &outcomes[0], &PageRequest::default()).unwrap();
        assert_eq!(first["total"], 31);
        assert_eq!(first["rows"].as_array().unwrap().len(), DEFAULT_LIMIT);
        assert_eq!(first["rows"][0]["raw"]["C"], "raw-value");
        assert_eq!(
            first["rows"][0]["loaded"][0]["items"]["ITEM1"],
            "loaded-value"
        );
        assert_eq!(first["next_cursor"], "25");
        let second = page(
            &names(),
            &outcomes[0],
            &PageRequest {
                offset: 25,
                ..PageRequest::default()
            },
        )
        .unwrap();
        assert_eq!(second["rows"].as_array().unwrap().len(), 6);
        assert_eq!(second["next_cursor"], Value::Null);
    }

    #[test]
    fn filters_by_outcome_and_reason_keep_only_the_held_row() {
        let outcomes = [pair()];
        let held = page(
            &names(),
            &outcomes[0],
            &PageRequest {
                outcome: Some("PENDING".to_string()),
                ..PageRequest::default()
            },
        )
        .unwrap();
        assert_eq!(held["total"], 1);
        let row = &held["rows"][0];
        assert_eq!(row["row_ordinal"], 30);
        assert_eq!(row["loaded"].as_array().unwrap().len(), 0);
        assert_eq!(row["defects"][0]["target"], "ITEM1");
        let reason = row["reason_codes"][0].as_str().unwrap().to_string();
        let by_reason = page(
            &names(),
            &outcomes[0],
            &PageRequest {
                reason: Some(reason),
                ..PageRequest::default()
            },
        )
        .unwrap();
        assert_eq!(by_reason["total"], 1);
    }

    #[test]
    fn open_decision_patterns_group_the_held_rows() {
        let patterns = crate::decisions::open_patterns(&[pair()]);
        assert_eq!(patterns.len(), 1);
        assert_eq!(patterns[0]["rows"], 1);
        assert_eq!(patterns[0]["held"], "pending_decision");
        assert_eq!(patterns[0]["sample_rows"][0], 30);
        assert!(patterns[0].get("raw").is_none());
    }

    #[test]
    fn a_shadow_cell_is_shown_as_its_raw_text() {
        let text = crucible_core::canonical::RawValue::Text("raw-value".to_string());
        let hex: String = crucible_core::canonical::raw_encode(&text)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(raw_display(&hex), "raw-value");
        assert_eq!(raw_display("not hex"), "not hex");
    }

    #[test]
    fn viewed_ranges_are_coalesced() {
        let mut views = BTreeMap::new();
        assert_eq!(coalesce(&mut views, "k".into(), 1, 25), Some((1, 25)));
        assert_eq!(coalesce(&mut views, "k".into(), 26, 50), Some((1, 50)));
        assert_eq!(coalesce(&mut views, "k".into(), 10, 30), None);
        assert_eq!(coalesce(&mut views, "k".into(), 90, 99), Some((90, 99)));
    }

    #[test]
    fn a_large_limit_is_refused() {
        let outcomes = [pair()];
        assert!(page(
            &names(),
            &outcomes[0],
            &PageRequest {
                limit: 101,
                ..PageRequest::default()
            }
        )
        .is_err());
    }
}
