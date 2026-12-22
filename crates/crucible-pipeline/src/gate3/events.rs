//! The events of B (docs/04 §2.17.3 "Events", docs/21 §0.6, §0.7).
//!
//! A casebook's events are declared by an **event source**: a dataset whose
//! rows are visits (`SV`), or a declared entry that derives an event from
//! other rows (`DS→EOT event`, `LOGS event`). The table built here is what a
//! form row is placed into; a form row never invents an event of a group an
//! event source feeds.
//!
//! | What | Rule |
//! | --- | --- |
//! | Instance | `(site, subject, event_group, event_group_seq, event)` with its date, its did-not-occur flag and its reason |
//! | Sequence | `assign_sequence` of the event group: `1` when the group does not repeat, otherwise the declared order (docs/21 §0.6) |
//! | Legacy identity | the `EVENTOID`/`EVENTSEQ` of the visit, so that a form row finds the instance of **its own** visit |
//! | Placement | a form row whose instance is missing, or ambiguous, is `HIERARCHY_INCOMPLETE`; `assign_unscheduled` places it when a policy declares it |

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::canonical::{RawValue, Value};
use crucible_core::taxonomy::ReasonCode;
use serde::{Deserialize, Serialize};

use crate::extract::ObjectManifest;
use crate::gate2::read::RowWalk;
use crate::plan::model::{EventSource, EventWhen};

/// Where an event instance comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventOrigin {
    /// A row of an event source.
    Source,
    /// An entry that derives the event from other rows.
    Derived,
    /// A declaration of the plan (`did_not_occur`).
    Declared,
    /// A form row of a group no event source feeds.
    Implicit,
}

/// One event instance of B.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventInstance {
    /// Site.
    pub site: String,
    /// Subject.
    pub subject: String,
    /// Event group.
    pub event_group: String,
    /// Sequence of the event group.
    pub event_group_seq: u32,
    /// Event.
    pub event: String,
    /// The date, in the wire format `yyyy-MM-dd`; absent when the event has
    /// none.
    pub event_date: Option<String>,
    /// Did the event not occur?
    pub did_not_occur: bool,
    /// The reason of a did-not-occur, from codelist `DNOREASON`.
    pub dno_reason: Option<String>,
    /// Where the instance comes from.
    pub origin: EventOrigin,
    /// The pair or entry that declared it.
    pub source: String,
    /// The dataset the instance was read from, when the entry names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_dataset: Option<String>,
    /// The legacy identity of the visit: `(EVENTOID, EVENTSEQ)`.
    pub legacy: Option<(String, Option<String>)>,
    /// The `row_ordinal` of the row it came from.
    pub row_ordinal: Option<u64>,
    /// The `read_seq` of the row it came from, within its dataset: the key of
    /// its legacy record id in the table (docs/23 §6.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_seq: Option<u64>,
    /// The rows `assign_unscheduled` placed in this instance, as
    /// `(dataset, read_seq)` (docs/21 §0.7 rule 2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<(String, u64)>,
}

/// The legacy record id of a row (`RECORDID`), when its dataset carries one.
fn legacy_record_id(names: &[String], cells: &[RawValue]) -> Option<String> {
    names
        .iter()
        .position(|name| name == LEGACY_RECORD_COLUMN)
        .and_then(|ordinal| cells.get(ordinal))
        .map(raw_text)
        .filter(|text| !text.is_empty())
}

/// The column that carries the legacy record id of an item group (docs/23
/// §6.4): the join key of the archive and the Source ID of the record.
pub const LEGACY_RECORD_COLUMN: &str = "RECORDID";

/// A row of an event source that produced no instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventDefect {
    /// The pair or entry.
    pub source: String,
    /// The `row_ordinal` of the row.
    pub row_ordinal: u64,
    /// The reason.
    pub reason: ReasonCode,
    /// A sentence, never a value of A.
    pub detail: String,
}

/// Every event instance of a run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventTable {
    /// The instances, by `(site, subject)`, in key order.
    pub by_subject: BTreeMap<(String, String), Vec<EventInstance>>,
    /// The legacy record id of each row an instance was built from, by
    /// `(dataset, read_seq)`. It is a value of A, never of B: the provenance of
    /// an event is written from it at GATE 4 (docs/23 §6.4), and it is never
    /// serialized with the table.
    #[serde(skip)]
    pub records: BTreeMap<(String, u64), String>,
    /// The event groups an event source or a derived entry feeds. A form row
    /// of one of these groups that finds no instance is
    /// `HIERARCHY_INCOMPLETE`; a group no source feeds is created by its rows.
    pub fed_groups: BTreeSet<String>,
    /// The event groups an event source **with a dataset** feeds: the
    /// scheduled events of the design (docs/04 §2.17.3). A group only a
    /// derived entry feeds (`LOGS`) is not scheduled.
    #[serde(default)]
    pub fed_by_source: BTreeSet<String>,
    /// The rows that produced no instance.
    pub defects: Vec<EventDefect>,
    /// The highest sequence already taken, by `(site, subject, event_group)`.
    pub highest: BTreeMap<(String, String, String), u32>,
}

impl EventTable {
    /// The instances of a subject.
    pub fn instances_of(&self, site: &str, subject: &str) -> &[EventInstance] {
        self.by_subject
            .get(&(site.to_string(), subject.to_string()))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Every instance, in `(site, subject, event group, sequence, event)`
    /// order.
    pub fn all(&self) -> Vec<&EventInstance> {
        let mut out: Vec<&EventInstance> = self.by_subject.values().flatten().collect();
        out.sort_by(|left, right| {
            (
                &left.site,
                &left.subject,
                &left.event_group,
                left.event_group_seq,
                &left.event,
            )
                .cmp(&(
                    &right.site,
                    &right.subject,
                    &right.event_group,
                    right.event_group_seq,
                    &right.event,
                ))
        });
        out
    }

    /// Adds an instance.
    pub fn insert(&mut self, instance: EventInstance) {
        let key = (instance.site.clone(), instance.subject.clone());
        let highest = self
            .highest
            .entry((
                instance.site.clone(),
                instance.subject.clone(),
                instance.event_group.clone(),
            ))
            .or_insert(0);
        *highest = (*highest).max(instance.event_group_seq);
        self.by_subject.entry(key).or_default().push(instance);
    }

    /// Remembers the legacy record id of a row an instance is built from
    /// (docs/23 §6.4): the dating record of an event, never a value of B.
    pub fn remember_record(
        &mut self,
        dataset: Option<&str>,
        row_ordinal: u64,
        record: &Option<String>,
    ) {
        if let (Some(dataset), Some(record)) = (dataset, record) {
            self.records
                .insert((dataset.to_string(), row_ordinal), record.clone());
        }
    }

    /// The legacy record id of a row of the source, when the dataset declares
    /// one (docs/23 §6.4).
    pub fn record_of(&self, dataset: &str, row_ordinal: u64) -> Option<&str> {
        self.records
            .get(&(dataset.to_string(), row_ordinal))
            .map(String::as_str)
    }

    /// The next free sequence of an event group of a subject.
    pub fn next_sequence(&self, site: &str, subject: &str, group: &str) -> u32 {
        self.highest
            .get(&(site.to_string(), subject.to_string(), group.to_string()))
            .map(|value| value + 1)
            .unwrap_or(1)
    }
}

/// Builds the event table of a run from the plan's event sources.
///
/// The sources are read in a fixed order: an event source that reads every
/// row of its dataset first, then the entries whose condition depends on the
/// instances already declared (`the subject has no SV row mapped to EOT`),
/// then the entries that only need the rows of other datasets (`LOGS event`).
pub fn build_event_table(
    request: &crate::gate3::transform::TransformRequest<'_>,
) -> crucible_core::error::Result<EventTable> {
    let mut table = EventTable::default();
    let sources = ordered_sources(&request.plan.plan.event_sources);
    for source in sources {
        let rows = rows_of(request, &source)?;
        // One candidate per row, with the values the instance needs.
        /// One declared `order_by` input of a candidate.
        struct OrderInput {
            column: String,
            text: String,
            numeric: bool,
            exact: Option<f64>,
            is_date: bool,
        }
        struct Candidate {
            site: String,
            subject: String,
            group: String,
            event: String,
            date: Option<String>,
            legacy: Option<(String, Option<String>)>,
            row_ordinal: u64,
            /// The `read_seq` of the row, the key of its legacy record id.
            read_seq: u64,
            order: Vec<OrderInput>,
            sort: Vec<crate::gate3::transform::SortValue>,
            natural: Vec<u8>,
            record: Option<String>,
        }
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut seen_content: BTreeSet<String> = BTreeSet::new();
        for (object, row) in rows {
            let row_ordinal = row.row_ordinal;
            let decision = request
                .decisions
                .and_then(|decisions| decisions.row_at(&object.name, row.read_seq));
            if !seen_content.insert(crate::gate3::transform::content_digest_of(&row)) {
                // The copy adds nothing, and that is the proof a `SKIP` needs.
                if decision
                    .is_some_and(|decision| decision.action == crate::decisions::RowAction::Skip)
                {
                    continue;
                }
                table.defects.push(EventDefect {
                    source: source.pair.clone(),
                    row_ordinal,
                    reason: ReasonCode::DuplicateRow,
                    detail: "the event row is an exact duplicate of an earlier row".to_string(),
                });
                continue;
            }
            let cells = row.cells.clone();
            let names: Vec<String> = object
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect();
            let site = match component_text(&source.site, &row, &names, &request.context) {
                Some(text) => text,
                None => {
                    table.defects.push(EventDefect {
                        source: source.pair.clone(),
                        row_ordinal,
                        reason: ReasonCode::HierarchyIncomplete,
                        detail: "the row of the event source has no site".to_string(),
                    });
                    continue;
                }
            };
            let subject = match component_text(&source.subject, &row, &names, &request.context) {
                Some(text) => text,
                None => {
                    table.defects.push(EventDefect {
                        source: source.pair.clone(),
                        row_ordinal,
                        reason: ReasonCode::HierarchyIncomplete,
                        detail: "the row of the event source has no subject".to_string(),
                    });
                    continue;
                }
            };
            let group = component_text(&source.event_group, &row, &names, &request.context);
            let event = component_text(&source.event, &row, &names, &request.context);
            let (Some(group), Some(event)) = (group, event) else {
                // A row the filter does not select declares no event; any other
                // row that names no visit is reported, never dropped.
                let selected = source
                    .event_date
                    .as_ref()
                    .and_then(|declaration| declaration.filter.as_ref())
                    .is_none_or(|filter| filter_holds(filter, object, &cells));
                if selected {
                    table.defects.push(EventDefect {
                        source: source.pair.clone(),
                        row_ordinal,
                        reason: ReasonCode::HierarchyIncomplete,
                        detail: "the row of the event source names no event".to_string(),
                    });
                }
                continue;
            };
            // The condition of a derived entry.
            if let Some(EventWhen::EventAbsentFrom { dataset, event }) = &source.when {
                let present = table.instances_of(&site, &subject).iter().any(|instance| {
                    &instance.event == event
                        && instance.origin_dataset.as_deref() == Some(dataset.as_str())
                });
                if present {
                    continue;
                }
            }
            // The date, from the rows the filter selects. A row the filter
            // does not select declares no event at all.
            let mut date = None;
            if let Some(declaration) = &source.event_date {
                if let Some(filter) = &declaration.filter {
                    if !filter_holds(filter, object, &cells) {
                        continue;
                    }
                }
                // The date policy of the row's site is in force for the date
                // of the event as well (docs/07 §9), and a signed CORRECT of
                // `event_date` replaces the derived date by the wire value of
                // the decision (docs/23 §4.1).
                let rule = request.decisions.and_then(|decisions| {
                    let bare = declaration
                        .source
                        .first()
                        .map(|source| source.rsplit('.').next().unwrap_or(source).to_string())?;
                    let dataset = source.dataset.clone().unwrap_or_else(|| {
                        declaration
                            .source
                            .first()
                            .and_then(|qualified| qualified.split('.').next())
                            .unwrap_or_default()
                            .to_string()
                    });
                    decisions.date_rule(&dataset, &bare, &site)
                });
                let ops = crate::gate3::transform::ops_with_date_rule(&declaration.ops, rule);
                if !ops.is_empty() {
                    let inputs: Vec<RawValue> = declaration
                        .source
                        .iter()
                        .filter_map(|source| {
                            let bare = source.rsplit('.').next().unwrap_or(source);
                            names
                                .iter()
                                .position(|name| name == bare)
                                .and_then(|ordinal| row.cells.get(ordinal).cloned())
                        })
                        .collect();
                    let (values, reasons) = crate::gate3::transform::run_mapping(
                        &ops,
                        &inputs,
                        &row_context(request, &site),
                    );
                    let had_reasons = !reasons.is_empty();
                    if let Some(reason) = reasons.first().copied() {
                        table.defects.push(EventDefect {
                            source: source.pair.clone(),
                            row_ordinal,
                            reason,
                            detail: "the event date cannot be read".to_string(),
                        });
                    }
                    let value = values
                        .into_iter()
                        .next()
                        .filter(|value| *value != Value::Error);
                    if let Some(value) = &value {
                        let qualified = declaration
                            .source
                            .first()
                            .map(String::as_str)
                            .unwrap_or_default();
                        let bare = qualified.rsplit('.').next().unwrap_or(qualified);
                        if let Some(reason) = crate::gate3::transform::range_violation(
                            &request.context.rulepack.ranges,
                            qualified,
                            bare,
                            value,
                            None,
                            Some((&names, &row.cells)),
                        ) {
                            table.defects.push(EventDefect {
                                source: source.pair.clone(),
                                row_ordinal,
                                reason,
                                detail: "the event date is outside the declared range".to_string(),
                            });
                        }
                        date = date_wire(value);
                    }
                    // A visit that took place has a date (docs/25 BP-12); an
                    // entry derived from other datasets has one only when the
                    // rulepack says so.
                    if !had_reasons
                        && date.is_none()
                        && (source.dataset.is_some()
                            || declaration.source.first().is_some_and(|qualified| {
                                request
                                    .context
                                    .rulepack
                                    .required
                                    .iter()
                                    .any(|required| required == qualified)
                            }))
                    {
                        table.defects.push(EventDefect {
                            source: source.pair.clone(),
                            row_ordinal,
                            reason: ReasonCode::RequiredMissing,
                            detail: "the required event date is empty".to_string(),
                        });
                    }
                }
                if let Some(decisions) = request.decisions {
                    if let Some(decision) = decisions.row_at(&object.name, row.read_seq) {
                        if let Some(value) = decision.value.get("event_date") {
                            date = Some(value.clone());
                            // The signed date resolves what its source broke.
                            table.defects.retain(|defect| {
                                defect.source != source.pair || defect.row_ordinal != row_ordinal
                            });
                        }
                    }
                }
            }
            let legacy = legacy_identity_of(&source, object, &cells, Some(request.context.tables));
            // The natural key of A: the `composite_key` of the legacy identity
            // cells (docs/21 §0.6 rule 3), the last tie-break of the order.
            let natural = {
                let key_cells: Vec<RawValue> = source
                    .legacy_identity
                    .iter()
                    .filter_map(|column| {
                        let bare = column.rsplit('.').next().unwrap_or(column);
                        names
                            .iter()
                            .position(|name| name == bare)
                            .and_then(|ordinal| cells.get(ordinal).cloned())
                    })
                    .collect();
                crucible_core::canonical::composite_key(&key_cells).unwrap_or_default()
            };
            // `order_by` names an INTERP input (docs/21 §0.6 rule 3): the
            // column that feeds the event date sorts by its mapped value,
            // chronologically; any other column by the type of its initial
            // value. The numeric decision is taken per column below.
            let mut order: Vec<OrderInput> = Vec::new();
            for rule in &source.sequences {
                for column in &rule.order_by {
                    let bare = column.rsplit('.').next().unwrap_or(column).to_string();
                    let feeds_date = source.event_date.as_ref().is_some_and(|declaration| {
                        declaration
                            .source
                            .iter()
                            .any(|source| source.rsplit('.').next().unwrap_or(source) == bare)
                    });
                    if feeds_date {
                        order.push(OrderInput {
                            column: bare,
                            text: date.clone().unwrap_or_default(),
                            numeric: false,
                            exact: None,
                            is_date: true,
                        });
                        continue;
                    }
                    let ordinal = names.iter().position(|name| name == &bare);
                    let cell = ordinal.and_then(|ordinal| cells.get(ordinal));
                    order.push(OrderInput {
                        column: bare,
                        text: cell.map(raw_text).unwrap_or_default(),
                        numeric: matches!(
                            cell,
                            Some(RawValue::Int(_))
                                | Some(RawValue::Decimal { .. })
                                | Some(RawValue::BigDec(_))
                        ),
                        exact: match cell {
                            Some(RawValue::Float(value)) => Some(*value),
                            _ => None,
                        },
                        is_date: false,
                    });
                }
            }
            candidates.push(Candidate {
                site,
                subject,
                group,
                event,
                date,
                legacy,
                row_ordinal,
                read_seq: row.read_seq,
                order,
                sort: Vec::new(),
                natural,
                record: legacy_record_id(&names, &cells),
            });
        }
        // Subject-key format: a key whose shape differs from the dominant shape
        // of the event source is malformed (subject_id_format), flagged. When
        // the rulepack declares the accepted shapes (`subject_shapes.toml`),
        // the declaration decides instead, as in `transform.rs`.
        {
            let declared_shapes = &request.context.rulepack.subject_shapes;
            let shape_of = |subject: &str| crate::gate3::transform::subject_shape(subject);
            if !declared_shapes.is_empty() {
                for candidate in &candidates {
                    if !declared_shapes.contains(&shape_of(&candidate.subject)) {
                        table.defects.push(EventDefect {
                            source: source.pair.clone(),
                            row_ordinal: candidate.row_ordinal,
                            reason: ReasonCode::TypeMismatch,
                            detail:
                                "the subject key has a format different from the other subjects"
                                    .to_string(),
                        });
                    }
                }
            } else {
                let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                for candidate in &candidates {
                    *counts.entry(shape_of(&candidate.subject)).or_insert(0) += 1;
                }
                if let Some((dominant, dominant_count)) =
                    counts.iter().max_by_key(|(_, count)| **count)
                {
                    let total: usize = counts.values().sum();
                    if *dominant_count >= 3
                        && *dominant_count * 2 >= total
                        && dominant.chars().any(|ch| !ch.is_ascii_digit() && ch != '#')
                    {
                        for candidate in &candidates {
                            if shape_of(&candidate.subject) != *dominant {
                                table.defects.push(EventDefect {
                                    source: source.pair.clone(),
                                    row_ordinal: candidate.row_ordinal,
                                    reason: ReasonCode::TypeMismatch,
                                    detail:
                                        "the subject key has a format different from the other subjects"
                                            .to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }
        // A TEXT input whose **every** value is the canonical text of a number
        // is compared as that number (IMPLEMENTATION_NOTES.md D-185); the
        // decision is per column.
        let mut numeric_column: BTreeMap<String, (bool, bool)> = BTreeMap::new();
        for candidate in &candidates {
            for input in &candidate.order {
                if input.is_date {
                    continue;
                }
                let entry = numeric_column
                    .entry(input.column.clone())
                    .or_insert((false, true));
                if input.text.is_empty() {
                    continue;
                }
                entry.0 = true;
                if !input.numeric && !crate::gate3::transform::is_canonical_number(&input.text) {
                    entry.1 = false;
                }
            }
        }
        for candidate in &mut candidates {
            candidate.sort = candidate
                .order
                .iter()
                .map(|input| match input.exact {
                    Some(value) => crate::gate3::transform::SortValue::of_float(value),
                    None => {
                        let numeric = input.numeric
                            || numeric_column
                                .get(&input.column)
                                .is_some_and(|(any, all)| *any && *all);
                        crate::gate3::transform::SortValue::of(&input.text, numeric)
                    }
                })
                .collect();
        }
        // The instances: one per (site, subject, group, event), numbered by
        // `assign_sequence` of the event group (docs/21 §0.6).
        let mut groups: BTreeMap<(String, String, String, String), Vec<Candidate>> =
            BTreeMap::new();
        for candidate in candidates {
            groups
                .entry((
                    candidate.site.clone(),
                    candidate.subject.clone(),
                    candidate.group.clone(),
                    candidate.event.clone(),
                ))
                .or_default()
                .push(candidate);
        }
        for ((site, subject, group, event), mut rows) in groups {
            table.fed_groups.insert(group.clone());
            if source.dataset.is_some() {
                table.fed_by_source.insert(group.clone());
            }
            let (repeating, _max) = group_repeats(request, &group);
            // An entry whose condition is "the subject has a row in ..." reads
            // every row of those datasets and declares **one** instance per
            // subject: the other rows are the same instance, not a duplicate.
            if matches!(source.when, Some(EventWhen::SubjectHasRowIn { .. })) {
                rows.sort_by_key(|row| row.row_ordinal);
                rows.dedup_by(|left, right| {
                    left.site == right.site
                        && left.subject == right.subject
                        && left.group == right.group
                        && left.event == right.event
                });
            }
            let origin = if source.dataset.is_some() {
                EventOrigin::Source
            } else {
                EventOrigin::Derived
            };
            if !repeating {
                for (position, row) in rows.iter().enumerate() {
                    if position > 0 {
                        table.defects.push(EventDefect {
                            source: source.pair.clone(),
                            row_ordinal: row.row_ordinal,
                            reason: ReasonCode::DuplicateRow,
                            detail: format!("the event {event} of the subject is declared twice"),
                        });
                        continue;
                    }
                    table.fed_groups.insert(group.clone());
                    table.remember_record(source.dataset.as_deref(), row.read_seq, &row.record);
                    table.insert(EventInstance {
                        site: site.clone(),
                        subject: subject.clone(),
                        event_group: group.clone(),
                        event_group_seq: 1,
                        event: event.clone(),
                        event_date: row.date.clone(),
                        did_not_occur: false,
                        dno_reason: None,
                        origin: origin.clone(),
                        origin_dataset: source.dataset.clone(),
                        source: source.pair.clone(),
                        legacy: row.legacy.clone(),
                        row_ordinal: Some(row.row_ordinal),
                        source_seq: Some(row.read_seq),
                        members: Vec::new(),
                    });
                }
                continue;
            }
            rows.sort_by(|left, right| {
                left.sort
                    .cmp(&right.sort)
                    .then_with(|| left.natural.cmp(&right.natural))
                    .then_with(|| left.row_ordinal.cmp(&right.row_ordinal))
            });
            for (position, row) in rows.iter().enumerate() {
                table.remember_record(source.dataset.as_deref(), row.read_seq, &row.record);
                table.insert(EventInstance {
                    site: site.clone(),
                    subject: subject.clone(),
                    event_group: group.clone(),
                    event_group_seq: position as u32 + 1,
                    event: event.clone(),
                    event_date: row.date.clone(),
                    did_not_occur: false,
                    dno_reason: None,
                    origin: origin.clone(),
                    origin_dataset: source.dataset.clone(),
                    source: source.pair.clone(),
                    legacy: row.legacy.clone(),
                    row_ordinal: Some(row.row_ordinal),
                    source_seq: Some(row.read_seq),
                    members: Vec::new(),
                });
            }
        }
    }
    Ok(table)
}

/// The event sources in the order they must be read.
fn ordered_sources(sources: &[EventSource]) -> Vec<EventSource> {
    let rank = |source: &EventSource| -> u8 {
        match &source.when {
            None => 0,
            Some(EventWhen::EventAbsentFrom { .. }) => 1,
            Some(EventWhen::SubjectHasRowIn { .. }) => 2,
        }
    };
    let mut out: Vec<EventSource> = sources.to_vec();
    out.sort_by_key(rank);
    out
}

/// The text of a component of the structural key.
fn component_text(
    component: &crate::plan::model::StructureComponent,
    row: &crate::extract::blocks::SnapshotRow,
    names: &[String],
    ctx: &crate::transform::ops::Context<'_>,
) -> Option<String> {
    match crate::gate3::transform::component_value(component, row, names, ctx)? {
        Value::Text(text) if !text.is_empty() => Some(text),
        Value::Integer(v) => Some(v.to_string()),
        _ => None,
    }
}

/// Does the event group repeat in the design, and how many times at most?
fn group_repeats(
    request: &crate::gate3::transform::TransformRequest<'_>,
    group: &str,
) -> (bool, Option<u32>) {
    request
        .design
        .event_groups
        .iter()
        .find(|candidate| candidate.name == group)
        .map(|group| (group.repeating, group.max_repeats))
        .unwrap_or((false, None))
}

/// Why a form row found no instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// The instance exists.
    Found,
    /// No instance of that event for the subject.
    Missing,
    /// Several instances and nothing to tell them apart.
    Ambiguous,
}

/// The instance a form row is placed into.
pub fn resolve(
    table: &EventTable,
    site: &str,
    subject: &str,
    event_group: &str,
    event: &str,
    group_repeats: bool,
    legacy: Option<&(String, Option<String>)>,
) -> (Placement, Option<EventInstance>) {
    // A **did-not-occur** declaration is not an instance a record can be
    // placed in: the visit did not happen, so a record that exists for it was
    // collected outside the schedule (docs/21 §0.7, `event_missing`).
    let candidates: Vec<&EventInstance> = table
        .instances_of(site, subject)
        .iter()
        .filter(|instance| {
            instance.event_group == event_group
                && instance.event == event
                && !instance.did_not_occur
        })
        .collect();
    if candidates.is_empty() {
        return (Placement::Missing, None);
    }
    if !group_repeats {
        // A group that does not repeat has one instance.
        return (Placement::Found, Some(candidates[0].clone()));
    }
    let filtered: Vec<&&EventInstance> = match legacy {
        Some((oid, seq)) => candidates
            .iter()
            .filter(|instance| match &instance.legacy {
                Some((instance_oid, instance_seq)) => {
                    instance_oid == oid
                        && match (seq, instance_seq) {
                            (Some(seq), Some(instance_seq)) => seq == instance_seq,
                            _ => true,
                        }
                }
                None => false,
            })
            .collect(),
        None => candidates.iter().collect(),
    };
    match filtered.len() {
        1 => (Placement::Found, Some((*filtered[0]).clone())),
        0 => (Placement::Missing, None),
        _ => (Placement::Ambiguous, None),
    }
}

/// The text of a RAW cell, for a legacy identity and for a filter.
pub fn raw_text(cell: &RawValue) -> String {
    match cell {
        RawValue::Null => String::new(),
        RawValue::Text(text) => text.clone(),
        RawValue::Int(v) => v.to_string(),
        RawValue::Float(v) => {
            if v.is_finite() && v.fract() == 0.0 && v.abs() < 9_223_372_036_854_775_808.0 {
                (*v as i64).to_string()
            } else {
                v.to_string()
            }
        }
        RawValue::Bool(v) => v.to_string(),
        other => {
            // A date, a decimal or a timestamp: its canonical text.
            crucible_core::canonical::cmp_form(other).unwrap_or_default()
        }
    }
}

/// The wire text of an event date produced by a chain.
pub fn date_wire(value: &Value) -> Option<String> {
    match value {
        Value::Date(days) => {
            let (year, month, day) = crucible_core::timefmt::civil_from_days(i64::from(*days));
            Some(format!("{year:04}-{month:02}-{day:02}"))
        }
        Value::Text(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// The rows an event source reads, in `row_ordinal` order, with the object
/// they come from.
pub fn rows_of<'a>(
    request: &'a crate::gate3::transform::TransformRequest<'a>,
    source: &EventSource,
) -> crucible_core::error::Result<Vec<(&'a ObjectManifest, crate::extract::blocks::SnapshotRow)>> {
    let mut out = Vec::new();
    let mut datasets: Vec<String> = Vec::new();
    match (&source.dataset, &source.when) {
        (Some(dataset), _) => datasets.push(dataset.clone()),
        (None, Some(EventWhen::SubjectHasRowIn { datasets: named })) => {
            datasets.extend(named.iter().cloned())
        }
        (None, _) => {}
    }
    for dataset in datasets {
        let Some(object) = request
            .manifest
            .objects
            .iter()
            .find(|object| object.name == dataset)
        else {
            continue;
        };
        let mut walk = RowWalk::new(request.directory, object);
        // A row that cannot be read stops the gate: a visit is never missing
        // because its block was not readable.
        while let Some(row) = walk.next_row()? {
            out.push((object, row.clone()));
        }
    }
    Ok(out)
}

/// The `(EVENTOID, EVENTSEQ)` of a row, when the dataset has them.
pub fn legacy_identity_of(
    source: &EventSource,
    object: &ObjectManifest,
    cells: &[RawValue],
    tables: Option<&crate::transform::ops::Tables>,
) -> Option<(String, Option<String>)> {
    if source.legacy_identity.is_empty() {
        return None;
    }
    let value_of = |column: &str| -> Option<String> {
        let bare = column.rsplit('.').next().unwrap_or(column);
        object
            .columns
            .iter()
            .position(|candidate| candidate.name == bare)
            .and_then(|ordinal| cells.get(ordinal))
            .map(raw_text)
    };
    let oid = value_of(source.legacy_identity.first()?).unwrap_or_default();
    if !oid.is_empty() {
        let seq = source
            .legacy_identity
            .get(1)
            .and_then(|column| value_of(column))
            .filter(|value| !value.is_empty());
        return Some((oid, seq));
    }
    // A dataset that names its visit instead of carrying the legacy oid
    // (`LB.VISIT`): the study binding maps the name to the oid.
    let visit = value_of("VISIT").filter(|value| !value.is_empty())?;
    let oid = tables?
        .enums
        .get("visit_name_to_legacy_oid")?
        .get(&visit)?
        .clone();
    Some((oid, None))
}

/// Is the row selected by the filter of an event date?
pub fn filter_holds(
    filter: &crate::plan::model::ColumnFilter,
    object: &ObjectManifest,
    cells: &[RawValue],
) -> bool {
    let bare = filter.column.rsplit('.').next().unwrap_or(&filter.column);
    object
        .columns
        .iter()
        .position(|candidate| candidate.name == bare)
        .and_then(|ordinal| cells.get(ordinal))
        .map(|cell| raw_text(cell) == filter.equals)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// The declared decisions of the plan (docs/04 §2.17.3, docs/21 §0.7, H-250)
// ---------------------------------------------------------------------------

/// The declared events that did not occur (`plan_declarations.did_not_occur`).
///
/// A declaration is a signed act of the plan, not a row of A: the instance
/// carries no date, no legacy identity and no `row_ordinal`.
pub fn apply_declarations(
    request: &crate::gate3::transform::TransformRequest<'_>,
    table: &mut EventTable,
) {
    let Some(decisions) = request.decisions else {
        return;
    };
    // The rule: every scheduled event of the design that has no instance for
    // the subject did not occur. The reason is the one the plan declares for
    // an event that comes after the subject's last visit.
    if let Some(rule) = &decisions.did_not_occur_rule {
        let unscheduled_group = decisions
            .unscheduled()
            .map(|policy| policy.event_group.clone())
            .unwrap_or_default();
        let mut scheduled: Vec<(String, String)> = Vec::new();
        for group in &request.design.event_groups {
            if !table.fed_by_source.contains(&group.name) || group.name == unscheduled_group {
                continue;
            }
            let mut events: Vec<&crucible_core::contract::EventDef> = group.events.iter().collect();
            events.sort_by_key(|event| event.order);
            for event in events {
                scheduled.push((group.name.clone(), event.name.clone()));
            }
        }
        // The instances to declare, computed before the table is written.
        let mut declared: Vec<EventInstance> = Vec::new();
        for (site, subject) in table.by_subject.keys() {
            let instances = table.instances_of(site, subject);
            let mut last_occurred: Option<usize> = None;
            for (index, (_, event)) in scheduled.iter().enumerate() {
                if instances
                    .iter()
                    .any(|instance| &instance.event == event && !instance.did_not_occur)
                {
                    last_occurred = Some(index);
                }
            }
            for (index, (group, event)) in scheduled.iter().enumerate() {
                if instances.iter().any(|instance| &instance.event == event) {
                    continue;
                }
                let after = last_occurred.is_some_and(|last| index > last);
                declared.push(EventInstance {
                    site: site.clone(),
                    subject: subject.clone(),
                    event_group: group.clone(),
                    event_group_seq: 1,
                    event: event.clone(),
                    event_date: None,
                    did_not_occur: true,
                    dno_reason: Some(
                        if after {
                            rule.after_dropout()
                        } else {
                            rule.otherwise()
                        }
                        .to_string(),
                    ),
                    origin: EventOrigin::Declared,
                    origin_dataset: None,
                    source: "plan_declarations".to_string(),
                    legacy: None,
                    row_ordinal: None,
                    source_seq: None,
                    members: Vec::new(),
                });
            }
        }
        for instance in declared {
            table.insert(instance);
        }
    }
    for declaration in &decisions.did_not_occur {
        table.insert(EventInstance {
            site: declaration.site.clone(),
            subject: declaration.subject.clone(),
            event_group: request
                .design
                .event_groups
                .iter()
                .find(|group| {
                    group
                        .events
                        .iter()
                        .any(|event| event.name == declaration.event)
                })
                .map_or_else(|| declaration.event.clone(), |group| group.name.clone()),
            event_group_seq: 1,
            event: declaration.event.clone(),
            event_date: None,
            did_not_occur: true,
            dno_reason: Some(declaration.dno_reason.clone()),
            origin: EventOrigin::Declared,
            origin_dataset: None,
            source: "plan_declarations".to_string(),
            legacy: None,
            row_ordinal: None,
            source_seq: None,
            members: Vec::new(),
        });
    }
}

/// One row that `assign_unscheduled` may place.
struct UnscheduledCandidate {
    site: String,
    subject: String,
    dataset: String,
    read_seq: u64,
    /// The row comes from an event source: it declares the event.
    from_event_source: bool,
    /// The `group_by` values; `partial` when the dataset does not have one of
    /// the declared columns.
    key: Vec<String>,
    partial: bool,
    date: Option<String>,
    legacy: Option<(String, Option<String>)>,
    /// The legacy record id of the row (`RECORDID`), when it carries one.
    record: Option<String>,
}

/// `assign_unscheduled` (docs/21 §0.7, H-250): a record whose event does not
/// exist for its subject becomes an instance of the design's unscheduled event
/// group.
///
/// It applies **only** to rows that would otherwise be `HIERARCHY_INCOMPLETE`
/// because the event is missing: the event cannot be derived, or no instance
/// of it exists for the subject (a did-not-occur declaration is not an
/// instance a record can be placed in). Rows with another hierarchy defect
/// (unknown subject, unknown site) are not touched.
///
/// Rows are grouped by subject and `group_by`; each group is one instance,
/// numbered per subject by the event date and then by `group_by`. A row whose
/// dataset does not declare one of the `group_by` columns **follows the
/// instance its subject and date identify** (the children of a placed visit),
/// and opens its own instance when there is none. The original visit stays in
/// the shadow columns of the row and in the archive: nothing of the source is
/// overwritten.
pub fn apply_unscheduled(
    request: &crate::gate3::transform::TransformRequest<'_>,
    table: &mut EventTable,
) -> crucible_core::error::Result<()> {
    use crucible_core::error::{CrucibleError, ErrorCode};
    let Some(decisions) = request.decisions else {
        return Ok(());
    };
    let Some(policy) = decisions.unscheduled() else {
        return Ok(());
    };
    if policy.applies_to != "event_missing" {
        return Ok(());
    }
    let (repeating, _) = group_repeats(request, &policy.event_group);
    if !repeating {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate3: assign_unscheduled needs the event group {} to repeat in the design; \
                 the study takes the design change path (docs/21 §0.7 rule 5)",
                policy.event_group
            )));
    }

    let mut candidates: Vec<UnscheduledCandidate> = Vec::new();
    // `(dataset, read_seq)` -> the entry and the `row_ordinal` of a row of an
    // event source the policy may place.
    let mut source_rows: BTreeMap<(String, u64), (String, u64)> = BTreeMap::new();

    // The rows of the event sources: a visit that is not in the design, or an
    // instance that cannot be placed, is missing.
    for source in ordered_sources(&request.plan.plan.event_sources) {
        let Some(object) = request
            .manifest
            .objects
            .iter()
            .find(|object| Some(object.name.as_str()) == source.dataset.as_deref())
        else {
            continue;
        };
        let names: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let mut walk = RowWalk::new(request.directory, object);
        while let Some(row) = walk.next_row()? {
            if decisions.not_sent_at(&object.name, row.read_seq).is_some() {
                continue;
            }
            let (Some(site), Some(subject)) = (
                component_text(&source.site, row, &names, &request.context),
                component_text(&source.subject, row, &names, &request.context),
            ) else {
                continue;
            };
            let group = component_text(&source.event_group, row, &names, &request.context);
            let event = component_text(&source.event, row, &names, &request.context);
            let legacy =
                legacy_identity_of(&source, object, &row.cells, Some(request.context.tables));
            let missing = match (&group, &event) {
                (Some(group), Some(event)) => {
                    let (repeats, _) = group_repeats(request, group);
                    resolve(
                        table,
                        &site,
                        &subject,
                        group,
                        event,
                        repeats,
                        legacy.as_ref(),
                    )
                    .0 != Placement::Found
                }
                _ => true,
            };
            if !missing {
                continue;
            }
            let date = source
                .event_date
                .as_ref()
                .and_then(|declaration| declared_date(request, declaration, row, &names, &site));
            let (key, partial) = group_key(&policy.group_by, row, &names);
            source_rows.insert(
                (object.name.clone(), row.read_seq),
                (source.pair.clone(), row.row_ordinal),
            );
            candidates.push(UnscheduledCandidate {
                site,
                subject,
                dataset: object.name.clone(),
                read_seq: row.read_seq,
                from_event_source: true,
                key,
                partial,
                date,
                legacy,
                record: legacy_record_id(&names, &row.cells),
            });
        }
    }

    // The rows of the pairs: a form row that finds no instance of its event.
    for name in &request.plan.order {
        let Some(pair) = request.plan.pair(name) else {
            continue;
        };
        let Some(object) = request
            .manifest
            .objects
            .iter()
            .find(|object| object.name == pair.table)
        else {
            continue;
        };
        let names: Vec<String> = object
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let mut walk = RowWalk::new(request.directory, object);
        while let Some(row) = walk.next_row()? {
            let decision = decisions.row_in_form(&pair.table, &pair.target, row.read_seq);
            if decision.is_some_and(crate::decisions::RowDecision::is_not_sent) {
                continue;
            }
            let (mut key, missing) =
                crate::gate3::transform::structural_components(pair, row, object, &request.context);
            // A signed CORRECT of the event places the row in the event it
            // names (docs/21 §0.7 rule 6): it is not an unscheduled record.
            if let Some(decision) = decision {
                if let Some(event) = decision.value.get("event") {
                    key.event = event.clone();
                    key.event_group =
                        crate::gate3::transform::group_of_event(request.design, event)
                            .unwrap_or_else(|| event.clone());
                }
                if let Some(group) = decision.value.get("event_group") {
                    key.event_group = group.clone();
                }
            }
            // A row with another hierarchy defect is not touched (rule 1).
            if key.site.is_empty()
                || key.subject.is_empty()
                || missing.iter().any(|(name, _, _)| *name == "item_group")
            {
                continue;
            }
            let legacy = legacy_identity_of(
                &crate::gate3::transform::legacy_identity_of_pair(pair),
                object,
                &row.cells,
                Some(request.context.tables),
            );
            // The design's own groups, as the destination knows them: a row
            // cannot make the destination create a group the design does not
            // have (`EVENT_NOT_IN_DESIGN`), so its event is missing whatever the
            // sources say (docs/21 §0.7 rule 1).
            let in_design = request
                .design
                .event_groups
                .iter()
                .any(|group| group.name == key.event_group);
            let event_missing = if key.event.is_empty() || key.event_group.is_empty() {
                // The event cannot be derived at all: it does not exist for
                // this subject (a visit that is not in the design).
                true
            } else if !in_design {
                // A legacy visit code the design has no group for: no row of
                // the run can create that event, so the record is placed.
                true
            } else if !table.fed_groups.contains(&key.event_group)
                && key.event_group != policy.event_group
            {
                // A group no event source feeds is created by its own rows. A
                // record that already names the unscheduled group is not: it
                // has no instance to join until this function opens one
                // (docs/21 §0.7 rule 2).
                false
            } else {
                let (repeats, _) = group_repeats(request, &key.event_group);
                resolve(
                    table,
                    &key.site,
                    &key.subject,
                    &key.event_group,
                    &key.event,
                    repeats,
                    legacy.as_ref(),
                )
                .0 != Placement::Found
            };
            if !event_missing {
                continue;
            }
            let date = policy_date(request, policy, pair, row, &names, &key.site);
            let (group_values, partial) = group_key(&policy.group_by, row, &names);
            candidates.push(UnscheduledCandidate {
                site: key.site.clone(),
                subject: key.subject.clone(),
                dataset: pair.table.clone(),
                read_seq: row.read_seq,
                from_event_source: false,
                key: group_values,
                partial,
                date,
                legacy,
                record: legacy_record_id(&names, &row.cells),
            });
        }
    }

    // The instances: one per (site, subject, group_by) (docs/21 §0.7 rule 2).
    // The event date is **not** part of the key: it orders the instances of a
    // subject and it is the date of the instance, but the rows of one visit
    // share one instance even when only the row that declares the event
    // carries a date.
    #[allow(clippy::type_complexity)]
    let mut instances: Vec<((String, String, Vec<String>), Vec<UnscheduledCandidate>)> = Vec::new();
    let mut partials: Vec<UnscheduledCandidate> = Vec::new();
    for candidate in candidates {
        if candidate.partial {
            partials.push(candidate);
            continue;
        }
        let key = (
            candidate.site.clone(),
            candidate.subject.clone(),
            candidate.key.clone(),
        );
        match instances
            .iter_mut()
            .find(|(candidate_key, _)| *candidate_key == key)
        {
            Some((_, rows)) => rows.push(candidate),
            None => instances.push((key, vec![candidate])),
        }
    }

    // A row whose dataset does not declare a `group_by` column follows the
    // instance its subject and date identify; when its date names none and the
    // subject has exactly one instance it follows that one; otherwise it opens
    // its own instance.
    for row in partials {
        let same_subject: Vec<usize> = instances
            .iter()
            .enumerate()
            .filter(|(_, (key, _))| key.0 == row.site && key.1 == row.subject)
            .map(|(index, _)| index)
            .collect();
        let by_date: Vec<usize> = same_subject
            .iter()
            .copied()
            .filter(|index| row.date.is_some() && instance_date(&instances[*index].1) == row.date)
            .collect();
        let chosen = if by_date.len() == 1 {
            Some(by_date[0])
        } else if by_date.is_empty() && same_subject.len() == 1 {
            Some(same_subject[0])
        } else {
            None
        };
        match chosen {
            Some(index) => instances[index].1.push(row),
            None => {
                let key = (row.site.clone(), row.subject.clone(), row.key.clone());
                instances.push((key, vec![row]));
            }
        }
    }

    // Numbered per subject by the event date, then by `group_by` (rule 2).
    let mut sequence: std::collections::BTreeMap<(String, String, Vec<String>), u32> =
        std::collections::BTreeMap::new();
    let mut by_subject: std::collections::BTreeMap<(String, String), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, (key, _)) in instances.iter().enumerate() {
        by_subject
            .entry((key.0.clone(), key.1.clone()))
            .or_default()
            .push(index);
    }
    for ((site, subject), mut indexes) in by_subject {
        indexes.sort_by(|left, right| {
            let left_date = instance_date(&instances[*left].1);
            let right_date = instance_date(&instances[*right].1);
            (
                left_date.is_none(),
                left_date.clone(),
                instances[*left].0 .2.clone(),
            )
                .cmp(&(
                    right_date.is_none(),
                    right_date.clone(),
                    instances[*right].0 .2.clone(),
                ))
        });
        for (position, index) in indexes.into_iter().enumerate() {
            let key = &instances[index].0;
            sequence.insert(
                (site.clone(), subject.clone(), key.2.clone()),
                position as u32 + 1,
            );
        }
    }

    for (key, rows) in instances {
        let Some(&event_group_seq) = sequence.get(&key) else {
            continue;
        };
        let date = instance_date(&rows);
        for row in &rows {
            table.remember_record(Some(&row.dataset), row.read_seq, &row.record);
        }
        let first = rows
            .iter()
            .find(|row| row.from_event_source)
            .unwrap_or(&rows[0]);
        let members: Vec<(String, u64)> = rows
            .iter()
            .map(|row| (row.dataset.clone(), row.read_seq))
            .collect();
        // The policy gave the visit its place: that it named none of the
        // design is settled. Any other defect of the row stays.
        for row in rows.iter().filter(|row| row.from_event_source) {
            if let Some((entry, ordinal)) = source_rows.get(&(row.dataset.clone(), row.read_seq)) {
                table.defects.retain(|defect| {
                    defect.reason != ReasonCode::HierarchyIncomplete
                        || &defect.source != entry
                        || defect.row_ordinal != *ordinal
                });
            }
        }
        table.insert(EventInstance {
            site: key.0,
            subject: key.1,
            event_group: policy.event_group.clone(),
            event_group_seq,
            event: policy.event.clone(),
            event_date: date,
            did_not_occur: false,
            dno_reason: None,
            origin: EventOrigin::Declared,
            origin_dataset: Some(first.dataset.clone()),
            source: "assign_unscheduled".to_string(),
            legacy: first.legacy.clone(),
            row_ordinal: None,
            source_seq: None,
            members,
        });
    }
    Ok(())
}

/// The event date of an instance: the date of the row that declares the event,
/// else the first date its rows carry, in a stable order.
fn instance_date(rows: &[UnscheduledCandidate]) -> Option<String> {
    rows.iter()
        .find(|row| row.from_event_source && row.date.is_some())
        .and_then(|row| row.date.clone())
        .or_else(|| {
            let mut dates: Vec<&String> = rows.iter().filter_map(|row| row.date.as_ref()).collect();
            dates.sort();
            dates.first().map(|date| (*date).clone())
        })
}

/// The instance `assign_unscheduled` opened for a row (docs/21 §0.7 rule 2).
pub fn unscheduled_member(
    table: &EventTable,
    policy: &crate::decisions::Unscheduled,
    site: &str,
    subject: &str,
    dataset: &str,
    read_seq: u64,
) -> Option<EventInstance> {
    table
        .instances_of(site, subject)
        .iter()
        .find(|instance| {
            instance.source == "assign_unscheduled"
                && instance.event_group == policy.event_group
                && instance.event == policy.event
                && instance.members.iter().any(|(member_dataset, member_seq)| {
                    member_dataset == dataset && *member_seq == read_seq
                })
        })
        .cloned()
}

/// The values of `group_by`, as the RAW text of the row; `partial` when the
/// dataset does not have one of the declared columns.
fn group_key(
    group_by: &[String],
    row: &crate::extract::blocks::SnapshotRow,
    names: &[String],
) -> (Vec<String>, bool) {
    let mut partial = false;
    let values = group_by
        .iter()
        .map(|column| {
            let bare = column.rsplit('.').next().unwrap_or(column);
            match names.iter().position(|name| name == bare) {
                Some(ordinal) => row.cells.get(ordinal).map(raw_text).unwrap_or_default(),
                None => {
                    partial = true;
                    String::new()
                }
            }
        })
        .collect();
    (values, partial)
}

/// The date an event source declares for a row, with the date policy of the
/// row's site in force.
fn declared_date(
    request: &crate::gate3::transform::TransformRequest<'_>,
    declaration: &crate::plan::model::EventDate,
    row: &crate::extract::blocks::SnapshotRow,
    names: &[String],
    site: &str,
) -> Option<String> {
    let bare = declaration
        .source
        .first()
        .map(|source| source.rsplit('.').next().unwrap_or(source).to_string())
        .unwrap_or_default();
    let dataset = declaration
        .source
        .first()
        .and_then(|qualified| qualified.split('.').next())
        .unwrap_or_default()
        .to_string();
    let rule = request
        .decisions
        .and_then(|decisions| decisions.date_rule(&dataset, &bare, site));
    let ops = crate::gate3::transform::ops_with_date_rule(&declaration.ops, rule);
    let component = crate::plan::model::StructureComponent {
        source: declaration.source.clone(),
        ops,
    };
    let ctx = row_context(request, site);
    crate::gate3::transform::component_value(&component, row, names, &ctx)
        .and_then(|value| date_wire(&value))
}

/// The event date of an unscheduled instance for a row of a pair (docs/21
/// §0.7: "the INTERP input that gives the event date").
///
/// The name the policy declares for the dataset is resolved as an item the
/// pair writes, else as a source column of the dataset. A pair the policy does
/// not name uses the input of the same name as one the policy declares, when
/// the pair writes it: the children of a placed visit follow it.
fn policy_date(
    request: &crate::gate3::transform::TransformRequest<'_>,
    policy: &crate::decisions::Unscheduled,
    pair: &crate::plan::compile::CompiledPair,
    row: &crate::extract::blocks::SnapshotRow,
    names: &[String],
    site: &str,
) -> Option<String> {
    let declared = policy.event_date.as_ref()?;
    if let Some(name) = declared.of(&pair.table) {
        return interp_date(request, pair, name, row, names, site);
    }
    for name in declared.names() {
        let bare = name.rsplit('.').next().unwrap_or(name);
        if pair
            .columns
            .iter()
            .any(|column| column.targets.iter().any(|target| target == bare))
        {
            return interp_date(request, pair, bare, row, names, site);
        }
    }
    None
}

/// The date an INTERP input of a pair gives for a row.
fn interp_date(
    request: &crate::gate3::transform::TransformRequest<'_>,
    pair: &crate::plan::compile::CompiledPair,
    name: &str,
    row: &crate::extract::blocks::SnapshotRow,
    names: &[String],
    site: &str,
) -> Option<String> {
    let name = name.rsplit('.').next().unwrap_or(name);
    let column = pair
        .columns
        .iter()
        .find(|column| column.targets.iter().any(|target| target == name))
        .or_else(|| {
            pair.columns.iter().find(|column| {
                column
                    .sources
                    .iter()
                    .any(|source| source.rsplit('.').next().unwrap_or(source) == name)
            })
        })?;
    let bare = column
        .sources
        .first()
        .map(|source| source.rsplit('.').next().unwrap_or(source).to_string())
        .unwrap_or_default();
    let rule = request
        .decisions
        .and_then(|decisions| decisions.date_rule(&pair.table, &bare, site));
    let ops = crate::gate3::transform::ops_with_date_rule(&column.ops, rule);
    let component = crate::plan::model::StructureComponent {
        source: column.sources.clone(),
        ops,
    };
    let ctx = row_context(request, site);
    crate::gate3::transform::component_value(&component, row, names, &ctx)
        .and_then(|value| date_wire(&value))
}

/// The context of a row: the context of the run with the site of the row, so
/// that `parse_timestamp` with `zone = site` resolves (H-258).
fn row_context<'a>(
    request: &'a crate::gate3::transform::TransformRequest<'a>,
    site: &'a str,
) -> crate::transform::ops::Context<'a> {
    crate::transform::ops::Context {
        rulepack: request.context.rulepack,
        tables: request.context.tables,
        source_zone: request.context.source_zone,
        site_zones: request.context.site_zones,
        row_site: Some(site),
    }
}
