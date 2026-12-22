//! Reconciling B against the study design before anything is sent (docs/04
//! §4.8, H-225, H-226).
//!
//! Every check is **total** over B, never sampled. Each one that fails is a
//! defect of ours (code 3) except the coverage invariant, which is a hard
//! failure, and the loss register, which blocks sign-off 2.
//!
//! | Check | What it verifies |
//! | --- | --- |
//! | hierarchy completeness | every row of B carries its whole structural key |
//! | structural key uniqueness | no two rows of B share a structural key |
//! | design membership | every form, item group and item of B exists in the CDE |
//! | codelist codes | every codelist value is a code; every unit is a code of the unit codelist |
//! | formats | the wire format of every item, hyphen-minus only |
//! | coverage per pair | the invariants of docs/04 §7.1 |
//! | loss register | every dropped column has a `NO_INFORMATION` or `SPONSOR_DECLINED` entry |

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::contract::StudyDesign;
use crucible_core::taxonomy::ReasonCode;

use crate::gate3::coverage::{self, Coverage};
use crate::gate3::transform::{BRow, PairOutcome};
use crate::plan::contract::{ContractView, FieldType};

/// One defect found by a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckDefect {
    /// The check that found it.
    pub check: &'static str,
    /// The identity of the row of B, or the pair.
    pub subject: String,
    /// The item, when the defect belongs to one.
    pub item: String,
    /// The reason code.
    pub reason: ReasonCode,
}

/// The result of the design checks of one run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesignChecks {
    /// The defects, in `(check, subject, item)` order.
    pub defects: Vec<CheckDefect>,
    /// Rows of B checked.
    pub rows: u64,
    /// Cells of B checked.
    pub cells: u64,
    /// The coverage of every pair, by pair name.
    pub coverage: BTreeMap<String, Coverage>,
    /// The pairs whose coverage does not balance.
    pub coverage_failures: Vec<String>,
    /// The columns of the plan that are dropped with no D16 outcome.
    pub loss_register_gaps: Vec<String>,
}

impl DesignChecks {
    /// `true` when no check found a defect.
    pub fn clean(&self) -> bool {
        self.defects.is_empty()
            && self.coverage_failures.is_empty()
            && self.loss_register_gaps.is_empty()
    }

    /// The counts per check, for the report.
    pub fn by_check(&self) -> BTreeMap<String, u64> {
        let mut out: BTreeMap<String, u64> = BTreeMap::new();
        for defect in &self.defects {
            *out.entry(defect.check.to_string()).or_insert(0) += 1;
        }
        out
    }
}

/// Runs every check of docs/04 §4.8 over the rows of B.
///
/// `dropped` maps a pair name to the columns the plan drops with the outcome
/// the plan records for them; a column with no D16 outcome is a gap of the loss
/// register.
pub fn check(
    design: &StudyDesign,
    contract: &ContractView,
    outcomes: &[PairOutcome],
    coverage_inputs: &BTreeMap<String, (u64, Vec<String>, BTreeSet<String>)>,
    origins: &BTreeMap<String, BTreeMap<String, coverage::BCellOrigin>>,
    dropped: &BTreeMap<String, Vec<(String, Option<String>)>>,
) -> DesignChecks {
    let mut out = DesignChecks::default();
    let mut keys: BTreeMap<String, String> = BTreeMap::new();

    // The items of the design, by `<form>.<item group>.<item>`: an item sent in
    // a group that does not carry it has no place in the destination.
    let mut design_items: BTreeSet<String> = BTreeSet::new();
    for form in &design.forms {
        for group in &form.item_groups {
            for item in &group.items {
                design_items.insert(format!("{}.{}.{}", form.name, group.name, item.name));
            }
        }
    }
    // The codelists of the design reach the check through the contract view's
    // `allowed_values`; only the unit codelists need their own lookup.
    let unit_codes: BTreeMap<&str, BTreeSet<&str>> = design
        .unit_codelists
        .iter()
        .map(|codelist| {
            (
                codelist.name.as_str(),
                codelist
                    .units
                    .iter()
                    .map(|code| code.code.as_str())
                    .collect::<BTreeSet<_>>(),
            )
        })
        .collect();

    for outcome in outcomes {
        for row in &outcome.rows {
            out.rows += 1;
            let identity = row.key.identity();

            // 1. Hierarchy completeness: the ten components are all present.
            let complete = !row.key.site.is_empty()
                && !row.key.subject.is_empty()
                && !row.key.event_group.is_empty()
                && row.key.event_group_seq >= 1
                && !row.key.event.is_empty()
                && !row.key.form.is_empty()
                && row.key.form_seq >= 1
                && !row.key.item_group.is_empty()
                && row.key.item_group_seq >= 1;
            if !complete {
                out.defects.push(CheckDefect {
                    check: "hierarchy_completeness",
                    subject: identity.clone(),
                    item: String::new(),
                    reason: ReasonCode::HierarchyIncomplete,
                });
            }

            // 2. Structural key uniqueness.
            if let Some(first) = keys.insert(identity.clone(), row.b_id.clone()) {
                out.defects.push(CheckDefect {
                    check: "structural_key_uniqueness",
                    subject: identity.clone(),
                    item: String::new(),
                    reason: ReasonCode::DuplicateRow,
                });
                let _ = first;
            }

            // 3. Design membership, 4. codelist codes, 5. formats.
            let object = contract.object(&row.key.form);
            for (item, text) in &row.items {
                out.cells += 1;
                let unit = item.ends_with(":unit");
                let name = item.strip_suffix(":unit").unwrap_or(item);
                let field_name = if unit {
                    object
                        .and_then(|object| object.fields.get(name))
                        .and_then(|field| field.unit_field.clone())
                        .unwrap_or_else(|| name.to_string())
                } else {
                    name.to_string()
                };
                // The item must exist in the CDE of the signed version, in the
                // item group the row names.
                if !design_items.contains(&format!(
                    "{}.{}.{}",
                    row.key.form, row.key.item_group, field_name
                )) {
                    out.defects.push(CheckDefect {
                        check: "design_membership",
                        subject: identity.clone(),
                        item: field_name.clone(),
                        reason: ReasonCode::PlanInadequate,
                    });
                    continue;
                }
                let field = object.and_then(|object| object.fields.get(&field_name));
                // The codelist code must be a code of the item's codelist. Only
                // the **unit component** of a unit item is a code: its value
                // component is a number at the item's scale.
                if let Some(field) = field {
                    let allowed: Option<&BTreeSet<&str>> = if unit {
                        field
                            .unit_codelist
                            .as_deref()
                            .and_then(|name| unit_codes.get(name))
                    } else {
                        None
                    };
                    if let Some(allowed) = allowed {
                        if !allowed.contains(text.as_str()) {
                            out.defects.push(CheckDefect {
                                check: "codelist_codes",
                                subject: identity.clone(),
                                item: field_name.clone(),
                                reason: ReasonCode::CodelistCodeUnknown,
                            });
                        }
                    } else if !unit && matches!(field.data_type, FieldType::Codelist) {
                        let allowed = field
                            .allowed_values
                            .as_ref()
                            .map(|values| {
                                values
                                    .iter()
                                    .map(|value| value.name.as_str())
                                    .collect::<BTreeSet<_>>()
                            })
                            .unwrap_or_default();
                        // A codelist with no codes accepts no code.
                        if !allowed.contains(text.as_str()) {
                            out.defects.push(CheckDefect {
                                check: "codelist_codes",
                                subject: identity.clone(),
                                item: field_name.clone(),
                                reason: ReasonCode::CodelistCodeUnknown,
                            });
                        }
                    }
                }
                // The wire format of the item (docs/23 §4).
                if let Some(reason) = format_defect(text, field, unit) {
                    out.defects.push(CheckDefect {
                        check: "formats",
                        subject: identity.clone(),
                        item: field_name.clone(),
                        reason,
                    });
                }
            }
        }

        // 6. Coverage per (source dataset, form) pair.
        if let Some((a_rows, columns, consumed)) = coverage_inputs.get(&outcome.pair) {
            let empty = BTreeMap::new();
            let pair_origins = origins.get(&outcome.pair).unwrap_or(&empty);
            match coverage::coverage_of(outcome, *a_rows, columns, consumed, pair_origins) {
                Ok(value) => {
                    out.coverage.insert(outcome.pair.clone(), value);
                }
                Err(error) => {
                    out.coverage_failures.push(outcome.pair.clone());
                    out.defects.push(CheckDefect {
                        check: "coverage",
                        subject: outcome.pair.clone(),
                        item: String::new(),
                        reason: coverage_reason(&error),
                    });
                }
            }
        }
    }

    // 7. The loss register: every dropped column has a D16 outcome.
    for (pair, columns) in dropped {
        for (column, outcome) in columns {
            let closed = matches!(
                outcome.as_deref(),
                Some("NO_INFORMATION") | Some("SPONSOR_DECLINED")
            );
            if !closed {
                out.loss_register_gaps.push(format!("{pair}:{column}"));
            }
        }
    }
    out.defects.sort_by(|left, right| {
        left.check
            .cmp(right.check)
            .then_with(|| left.subject.cmp(&right.subject))
            .then_with(|| left.item.cmp(&right.item))
    });
    out
}

/// The reason code of a coverage failure.
fn coverage_reason(error: &coverage::CoverageError) -> ReasonCode {
    match error {
        coverage::CoverageError::ACellWithoutOutcome { .. } => ReasonCode::CoverageBroken,
        coverage::CoverageError::BCellWithoutOrigin { .. } => ReasonCode::LineageBroken,
        coverage::CoverageError::TotalsDoNotBalance { .. } => ReasonCode::CoverageBroken,
    }
}

/// The reason a wire text is not the format of its item (docs/23 §4.1), or
/// `None` when it is.
fn format_defect(
    text: &str,
    field: Option<&crate::plan::contract::ContractField>,
    unit: bool,
) -> Option<ReasonCode> {
    // Hyphen-minus only, always.
    if text.chars().any(|ch| {
        matches!(
            ch,
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
        )
    }) {
        return Some(ReasonCode::ConformanceBelowExpected);
    }
    let field = field?;
    if unit {
        return None;
    }
    match field.data_type {
        FieldType::Date => {
            if field.unknown_parts {
                // `yyyy-MM-dd`, `yyyy-MM-UN` or `yyyy-UN-UN`. The known part is a
                // real one: the unknown parts are filled and the date must exist.
                let shape = if let Some(year) = text.strip_suffix("-UN-UN") {
                    is_iso_date(&format!("{year}-01-01"))
                } else if let Some(month) = text.strip_suffix("-UN") {
                    is_iso_date(&format!("{month}-01"))
                } else {
                    is_iso_date(text)
                };
                if !shape {
                    return Some(ReasonCode::ConformanceBelowExpected);
                }
                return None;
            }
            if !is_iso_date(text) {
                return Some(ReasonCode::ConformanceBelowExpected);
            }
            None
        }
        FieldType::DateTime => {
            if !crucible_core::timefmt::is_utc_instant(text) {
                return Some(ReasonCode::ConformanceBelowExpected);
            }
            None
        }
        FieldType::Time => {
            let parts: Vec<&str> = text.split(':').collect();
            let below = |part: &str, limit: u8| {
                part.len() == 2
                    && part.bytes().all(|b| b.is_ascii_digit())
                    && part.parse::<u8>().is_ok_and(|number| number < limit)
            };
            if parts.len() != 2 || !below(parts[0], 24) || !below(parts[1], 60) {
                return Some(ReasonCode::ConformanceBelowExpected);
            }
            None
        }
        FieldType::Boolean => {
            if text != "true" && text != "false" {
                return Some(ReasonCode::ConformanceBelowExpected);
            }
            None
        }
        FieldType::Integer | FieldType::Decimal | FieldType::UnitCodelist => {
            // The value component of a unit item is a number at the item's
            // scale, exactly like a `Decimal` (docs/23 section 4).
            let scale = field.precision.unwrap_or(0) as usize;
            let body = text.strip_prefix('-').unwrap_or(text);
            let (integer, fraction) = match body.split_once('.') {
                Some((integer, fraction)) => (integer, fraction),
                None => (body, ""),
            };
            // docs/23 §4.1: "Digits and decimals **within** the item's
            // precision". A text with more decimals than the precision is a
            // defect; a text with fewer (`1` into a precision-3 item) is the
            // number at the item's scale (IMPLEMENTATION_NOTES.md D-184). A
            // decimal point with no digit after it (`36.`) is not a number.
            let digits = integer.bytes().all(|b| b.is_ascii_digit())
                && fraction.bytes().all(|b| b.is_ascii_digit())
                && !integer.is_empty()
                && (!body.contains('.') || !fraction.is_empty());
            if !digits || fraction.len() > scale {
                return Some(ReasonCode::ConformanceBelowExpected);
            }
            None
        }
        FieldType::Text => {
            if let Some(length) = field.length {
                if text.chars().count() as u32 > length {
                    return Some(ReasonCode::LengthExceeded);
                }
            }
            None
        }
        FieldType::Codelist | FieldType::Binary | FieldType::Reference | FieldType::Json => None,
    }
}

/// `yyyy-MM-dd` with a day that exists.
fn is_iso_date(text: &str) -> bool {
    crucible_core::timefmt::is_calendar_date(text)
}

/// The rows of B of a set of outcomes, in pair order.
pub fn rows_of(outcomes: &[PairOutcome]) -> Vec<&BRow> {
    outcomes
        .iter()
        .flat_map(|outcome| outcome.rows.iter())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(
        data_type: FieldType,
        precision: Option<u8>,
        length: Option<u32>,
    ) -> crate::plan::contract::ContractField {
        crate::plan::contract::ContractField {
            name: "X".to_string(),
            data_type,
            length,
            precision,
            required: false,
            required_in_initial_state: false,
            read_only: false,
            derived: false,
            allowed_values: None,
            unit_codelist: None,
            unit_field: None,
            reference: None,
            unique: false,
            tz_semantics: None,
            unknown_parts: false,
            case_sensitive: true,
            distinguishes_empty: false,
            depends_on: Vec::new(),
        }
    }

    #[test]
    fn a_unicode_hyphen_is_a_format_defect() {
        assert_eq!(
            format_defect(
                "a\u{2013}b",
                Some(&field(FieldType::Text, None, None)),
                false
            ),
            Some(ReasonCode::ConformanceBelowExpected)
        );
    }

    #[test]
    fn a_date_must_be_iso_and_exist() {
        let field = field(FieldType::Date, None, None);
        assert_eq!(format_defect("2025-02-28", Some(&field), false), None);
        assert_eq!(
            format_defect("2025-02-31", Some(&field), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
        assert_eq!(
            format_defect("28/02/2025", Some(&field), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
    }

    #[test]
    fn a_partial_date_is_a_shape() {
        let mut field = field(FieldType::Date, None, None);
        field.unknown_parts = true;
        assert_eq!(format_defect("2025-01-UN", Some(&field), false), None);
        assert_eq!(format_defect("2025-UN-UN", Some(&field), false), None);
        for wrong in ["2025-13-UN", "2025-UN-04", "2025-02-30"] {
            assert_eq!(
                format_defect(wrong, Some(&field), false),
                Some(ReasonCode::ConformanceBelowExpected),
                "{wrong}"
            );
        }
        assert_eq!(
            format_defect("2025-1-UN", Some(&field), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
    }

    #[test]
    fn a_number_carries_at_most_the_precision_of_its_item() {
        // docs/23 section 4.1: "Digits and decimals **within** the item's
        // precision". A text with more decimals than the precision is a
        // defect; a text with fewer is the number at the item's scale
        // (IMPLEMENTATION_NOTES.md D-184).
        let tenth = field(FieldType::Decimal, Some(1), None);
        assert_eq!(format_defect("36.6", Some(&tenth), false), None);
        assert_eq!(format_defect("36", Some(&tenth), false), None);
        assert_eq!(
            format_defect("36.66", Some(&tenth), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
        assert_eq!(
            format_defect("36.60", Some(&tenth), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
        assert_eq!(
            format_defect("36.", Some(&tenth), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
        assert_eq!(
            format_defect("3a", Some(&tenth), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
        let whole = field(FieldType::Decimal, Some(0), None);
        assert_eq!(format_defect("36", Some(&whole), false), None);
        assert_eq!(
            format_defect("36.6", Some(&whole), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
    }

    #[test]
    fn a_time_is_hh_mm() {
        let field = field(FieldType::Time, None, None);
        assert_eq!(format_defect("09:45", Some(&field), false), None);
        assert_eq!(format_defect("23:59", Some(&field), false), None);
        for wrong in ["24:00", "09:60", "99:99"] {
            assert_eq!(
                format_defect(wrong, Some(&field), false),
                Some(ReasonCode::ConformanceBelowExpected),
                "{wrong}"
            );
        }
        assert_eq!(
            format_defect("09:45:00", Some(&field), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
    }

    #[test]
    fn the_value_of_a_unit_item_is_a_number_at_its_scale() {
        let field = field(FieldType::UnitCodelist, Some(1), None);
        assert_eq!(format_defect("36.6", Some(&field), false), None);
        assert_eq!(
            format_defect("36.66", Some(&field), false),
            Some(ReasonCode::ConformanceBelowExpected)
        );
        // The unit component is a code and is not format-checked here.
        assert_eq!(format_defect("C", Some(&field), true), None);
    }

    #[test]
    fn a_text_longer_than_the_item_is_a_defect() {
        let field = field(FieldType::Text, None, Some(3));
        assert_eq!(format_defect("abc", Some(&field), false), None);
        assert_eq!(
            format_defect("abcd", Some(&field), false),
            Some(ReasonCode::LengthExceeded)
        );
    }
}
