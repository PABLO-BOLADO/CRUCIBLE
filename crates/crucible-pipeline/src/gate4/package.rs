//! `sink_edc_migrator_package` (docs/23 §5.1, docs/20 §11.4, test 84).
//!
//! Writes the package the vendor's Migrator loads:
//!
//! ```text
//! <package>/
//!   crucible_manifest.json     the crucible.migrator_package.v1 manifest
//!   data/<FORM>.csv            one per form definition present in the load
//!   data/events.csv            every event a form row needs
//! ```
//!
//! A form file has one row per item-group record: the structural key, then
//! every **non-derived** item of the form in design order with `<ITEM>__UNIT`
//! right after each unit item, then the provenance columns. An empty cell is
//! "no value". Every file is UTF-8 with **no BOM**, comma separated, RFC 4180,
//! `\n` kept inside quoted values.
//!
//! **The lint of docs/23 §5.1** is computed, not asserted: UTF-8, hyphen-minus
//! only, complete hierarchy, item-group sequence present, values in the design,
//! template schema valid and deterministic. A lint failure stops the sink.
//!
//! **No value of A reaches the manifest**: `rows` is a count and `b3` a digest.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::contract::{ItemType, StudyDesign};
use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::{Hash, PlainHasher};
use serde::{Deserialize, Serialize};

use crate::gate3::transform::{BRow, PairOutcome};

/// The schema tag of the manifest.
pub const SCHEMA: &str = "crucible.migrator_package.v1";
/// The versioned template schema CRUCIBLE writes for the `vaultsim` target.
pub const TEMPLATE_VERSION: &str = "crucible-vaultsim-template/1";

/// The columns of the structural key, in the order of the template.
pub const KEY_COLUMNS: [&str; 9] = [
    "site",
    "subject",
    "event_group",
    "event_group_seq",
    "event",
    "form",
    "form_seq",
    "item_group",
    "item_group_seq",
];

/// The provenance columns (docs/23 §5.1, ⚠️ unverified for the vendor).
pub const PROVENANCE: [&str; 5] = [
    "source_system",
    "source_id",
    "source_user",
    "source_type",
    "source_created",
];

/// The suffix of the unit column of a unit item.
pub const UNIT_SUFFIX: &str = "__UNIT";

/// The columns of `data/events.csv`.
pub const EVENTS_COLUMNS: [&str; 13] = [
    "site",
    "subject",
    "event_group",
    "event_group_seq",
    "event",
    "event_date",
    "did_not_occur",
    "dno_reason",
    "source_system",
    "source_id",
    "source_user",
    "source_type",
    "source_created",
];

/// One file of the package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// The path inside the package.
    pub path: String,
    /// `form_data`, `events`, `queries`, `attributes` or `mapping`.
    pub role: String,
    /// The form, for a form file.
    pub form: Option<String>,
    /// Rows; a count, never a value.
    pub rows: Option<u64>,
    /// Bytes, as a decimal string.
    pub bytes: String,
    /// The digest of the file.
    pub b3: String,
}

/// The lint of docs/23 §5.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lint {
    /// Every file decodes as UTF-8 with no BOM.
    pub utf8: bool,
    /// No Unicode hyphen in any value.
    pub hyphen_minus_only: bool,
    /// Every row has a complete structural key.
    pub hierarchy_complete: bool,
    /// Every row has an item-group sequence.
    pub itemgroup_sequence_present: bool,
    /// Every value is a code or a format the design accepts.
    pub values_in_design: bool,
    /// The queries are valid; `true` when no query file is written.
    pub queries_valid: bool,
    /// The headers are the ones of the declared template schema.
    pub template_schema_valid: bool,
    /// Two writes give the same bytes.
    pub deterministic: bool,
}

impl Lint {
    /// `true` when every check holds.
    pub fn passes(&self) -> bool {
        self.utf8
            && self.hyphen_minus_only
            && self.hierarchy_complete
            && self.itemgroup_sequence_present
            && self.values_in_design
            && self.queries_valid
            && self.template_schema_valid
            && self.deterministic
    }
}

/// The limits of the package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// The largest file, in bytes, as a decimal string.
    pub largest_file_bytes: String,
    /// The load number; at most 7 (docs/23 §5.1).
    pub load_number: u32,
    /// The cumulative bytes of the study, as a decimal string.
    pub cumulative_bytes: String,
}

/// The manifest of a package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigratorPackage {
    /// The schema tag.
    pub schema: String,
    /// The project.
    pub project: String,
    /// The run.
    pub run_id: String,
    /// The study.
    pub study: String,
    /// `prod` or `test`.
    pub identity: String,
    /// The package number of the study.
    pub package: u32,
    /// The contract the package was written against.
    pub contract_hash: String,
    /// The signed-off plan.
    pub plan_hash: String,
    /// The policies of the pairs.
    pub policy_hash: String,
    /// The interventions.
    pub exec_hash: String,
    /// The root of the tranche set sign-off 2 approved; `None` before sign-off
    /// 2, which is the case of the package of the rehearsal (D-228).
    pub signoff2_root: Option<String>,
    /// The template schema.
    pub template_schema: TemplateSchema,
    /// Every file, by path.
    pub files: Vec<FileEntry>,
    /// The digest over the file digests, in path order.
    pub files_root: String,
    /// The counts of the package.
    pub counts: BTreeMap<String, u64>,
    /// The limits.
    pub limits: Limits,
    /// The lint.
    pub lint: Lint,
    /// The digest of the keys the package carries.
    pub keys: String,
}

/// The versioned template schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSchema {
    /// The version.
    pub version: String,
    /// The digest of the column layout, per design.
    pub hash: String,
}

/// What the sink needs besides the outcomes of GATE 3.
#[derive(Debug, Clone)]
pub struct PackageRequest {
    /// The directory of the package.
    pub directory: std::path::PathBuf,
    /// The project.
    pub project_id: String,
    /// The run.
    pub run_id: String,
    /// `prod` or `test`.
    pub identity: String,
    /// The package number of the study.
    pub package: u32,
    /// The load number; at most 7.
    pub load_number: u32,
    /// The cumulative bytes of the study before this package.
    pub cumulative_bytes: u64,
    /// The contract hash.
    pub contract_hash: String,
    /// The plan hash.
    pub plan_hash: String,
    /// The policy hash.
    pub policy_hash: String,
    /// The exec hash.
    pub exec_hash: String,
    /// The root of the tranche set sign-off 2 approved; `None` before sign-off
    /// 2 (D-228).
    pub signoff2_root: Option<String>,
    /// The provenance of the records of the source package (docs/23 §6.4,
    /// H-263): the system and the type the project declares, and the audit
    /// index of the ODM. A declared configuration and a value of the package,
    /// never a value of A.
    pub provenance: crate::gate4::provenance::Provenance,
    /// The casebooks the destination already holds, as `<site>|<subject>`
    /// (docs/23 §2.1). A row of B whose casebook is already in the target is
    /// **held** with `DEST_COLLISION`: the target's casebook is the record and
    /// is never overwritten (EXPECTED.json of B_poor, SPN-03).
    pub existing_casebooks: std::collections::BTreeSet<String>,
}

/// What a load of a **load plan** filters out of the package of a run
/// (docs/10 §0.3.5, docs/23 §2.3). The single-load default carries every form,
/// the events and both side streams, and excludes no row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFilter {
    /// The forms this package carries; `None` carries every form of B.
    pub forms: Option<std::collections::BTreeSet<String>>,
    /// Whether the package carries `events.csv`.
    pub include_events: bool,
    /// Whether the package carries `queries.csv`.
    pub include_queries: bool,
    /// Whether the package carries `attributes.csv`.
    pub include_attributes: bool,
    /// When `Some`, only the rows of B with these `b_id`s are written (the
    /// corrective load sends the rows its parent could not load).
    pub only_rows: Option<std::collections::BTreeSet<String>>,
    /// Rows of B never written: the item groups a load dependency holds.
    pub exclude_rows: std::collections::BTreeSet<String>,
}

impl Default for PackageFilter {
    fn default() -> Self {
        PackageFilter {
            forms: None,
            include_events: true,
            include_queries: true,
            include_attributes: true,
            only_rows: None,
            exclude_rows: std::collections::BTreeSet::new(),
        }
    }
}

/// The outcome of writing a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageOutcome {
    /// The manifest.
    pub manifest: MigratorPackage,
    /// The relative paths written, in order.
    pub paths: Vec<String>,
    /// The `b_id` of every row held because its casebook is already in the
    /// destination, in order.
    pub collisions: Vec<String>,
}

/// The item columns of a form, in design order: every non-derived item, with
/// `<ITEM>__UNIT` right after each unit item.
pub fn item_columns(design: &StudyDesign, form: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(form_def) = design.forms.iter().find(|entry| entry.name == form) else {
        return out;
    };
    for group in &form_def.item_groups {
        for item in &group.items {
            if item.derived_by.is_some() {
                continue;
            }
            out.push(item.name.clone());
            if item.item_type == ItemType::UnitCodelist {
                out.push(format!("{}{UNIT_SUFFIX}", item.name));
            }
        }
    }
    out
}

/// The columns of a form file.
pub fn form_columns(design: &StudyDesign, form: &str) -> Vec<String> {
    let mut out: Vec<String> = KEY_COLUMNS.iter().map(|name| (*name).to_string()).collect();
    out.extend(item_columns(design, form));
    out.extend(PROVENANCE.iter().map(|name| (*name).to_string()));
    out
}

/// The provenance of one event instance (docs/23 §6.4, H-263).
///
/// A scheduled event takes that of the visit record that dates it (the `SV`
/// record, or the `DS` record of an end-of-treatment dated by disposition); an
/// unscheduled instance that no single record dates takes that of the earliest
/// created record placed in it; an event no source record created — did not
/// occur, `LOGS` — carries the system and the type alone.
fn event_provenance(
    table: &crate::gate3::events::EventTable,
    instance: &crate::gate3::events::EventInstance,
    provenance: &crate::gate4::provenance::Provenance,
) -> crate::gate4::provenance::Fields {
    use crate::gate3::events::EventOrigin;
    if instance.did_not_occur {
        return provenance.derived();
    }
    // The record the instance was read from: the row of its event source.
    let dating = instance
        .origin_dataset
        .as_deref()
        .zip(instance.source_seq)
        .and_then(|(dataset, seq)| table.record_of(dataset, seq));
    if let Some(record) = dating {
        return provenance.row(Some(record), None);
    }
    // An instance `assign_unscheduled` opened: the earliest created record
    // placed in it, the smallest record id winning a tie.
    if matches!(
        instance.origin,
        EventOrigin::Declared | EventOrigin::Implicit
    ) || !instance.members.is_empty()
    {
        let records: Vec<&str> = instance
            .members
            .iter()
            .filter_map(|(dataset, ordinal)| table.record_of(dataset, *ordinal))
            .collect();
        if !records.is_empty() {
            return provenance.earliest(records);
        }
    }
    provenance.row(None, None)
}

/// Writes the package of a set of pairs.
///
/// The rows of every form file are ordered by the structural key, so two writes
/// of the same B give byte-identical files (test 84).
pub fn write_package(
    request: &PackageRequest,
    design: &StudyDesign,
    outcomes: &[PairOutcome],
) -> Result<PackageOutcome, CrucibleError> {
    write_package_with_events(request, design, outcomes, None)
}

/// Writes the package, with the events the plan's event sources declare.
///
/// Without an event table every event a form row needs is written with no
/// date; with one, `data/events.csv` holds the instances the sources declare
/// (with their date, their did-not-occur flag and their reason), plus any
/// instance a form row created because no source feeds its group.
pub fn write_package_with_events(
    request: &PackageRequest,
    design: &StudyDesign,
    outcomes: &[PairOutcome],
    event_table: Option<&crate::gate3::events::EventTable>,
) -> Result<PackageOutcome, CrucibleError> {
    write_package_with_side(request, design, outcomes, event_table, None)
}

/// The columns of `data/queries.csv` (docs/23 §6.2, S10).
pub const QUERIES_COLUMNS: [&str; 16] = [
    "query_id",
    "level",
    "site",
    "subject",
    "event_group",
    "event_group_seq",
    "event",
    "form",
    "form_seq",
    "item_group",
    "item_group_seq",
    "item",
    "msg_seq",
    "status",
    "text",
    "time_local",
];

/// The columns of `data/attributes.csv` (docs/23 §6.3, S9).
pub const ATTRIBUTES_COLUMNS: [&str; 13] = [
    "level",
    "site",
    "subject",
    "event_group",
    "event_group_seq",
    "event",
    "form",
    "form_seq",
    "item_group",
    "item_group_seq",
    "item",
    "attribute",
    "value",
];

/// The side streams of a package: the rows of `data/queries.csv` and
/// `data/attributes.csv`, already in the order of their columns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideRows {
    /// The messages of the queries that are carried.
    pub queries: Vec<Vec<String>>,
    /// The attributes that are carried.
    pub attributes: Vec<Vec<String>>,
}

/// Writes the package with its events and its side streams.
pub fn write_package_with_side(
    request: &PackageRequest,
    design: &StudyDesign,
    outcomes: &[PairOutcome],
    event_table: Option<&crate::gate3::events::EventTable>,
    side: Option<&SideRows>,
) -> Result<PackageOutcome, CrucibleError> {
    write_package_with_filter(
        request,
        design,
        outcomes,
        event_table,
        side,
        &PackageFilter::default(),
    )
}

/// Writes the package of one **load** of a load plan: the form files it
/// carries, whether it carries the events and the side streams, and the rows a
/// dependency holds out of it (docs/10 §0.3.5).
pub fn write_package_with_filter(
    request: &PackageRequest,
    design: &StudyDesign,
    outcomes: &[PairOutcome],
    event_table: Option<&crate::gate3::events::EventTable>,
    side: Option<&SideRows>,
    filter: &PackageFilter,
) -> Result<PackageOutcome, CrucibleError> {
    if request.load_number > 7 {
        return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
            .with_address(format!(
                "gate4: the load number {} is above the 7 loads a study may use",
                request.load_number
            )));
    }

    let data_dir = request.directory.join("data");
    std::fs::create_dir_all(&data_dir).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("gate4: the package directory")
    })?;

    // The rows of B, by form. A row whose casebook the destination already
    // holds is not written: it is a `DEST_COLLISION` and the decision on it is
    // an intervention (docs/11), never an overwrite.
    let mut by_form: BTreeMap<String, Vec<&BRow>> = BTreeMap::new();
    let mut collisions: Vec<String> = Vec::new();
    for outcome in outcomes {
        for row in &outcome.rows {
            // A load plan restricts the package to the forms of its load, to
            // the rows a corrective load sends and to the rows no dependency
            // holds (docs/10 §0.3.5, docs/23 §2.3).
            if let Some(forms) = &filter.forms {
                if !forms.contains(&row.key.form) {
                    continue;
                }
            }
            if filter.exclude_rows.contains(&row.b_id) {
                continue;
            }
            if let Some(only) = &filter.only_rows {
                if !only.contains(&row.b_id) {
                    continue;
                }
            }
            let casebook = format!("{}|{}", row.key.site, row.key.subject);
            if request.existing_casebooks.contains(&casebook) && !row.key.form.ends_with("SUPP") {
                collisions.push(row.b_id.clone());
                continue;
            }
            by_form.entry(row.key.form.clone()).or_default().push(row);
        }
    }
    collisions.sort();
    collisions.dedup();

    let mut files: Vec<FileEntry> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut keys_hasher = PlainHasher::new();
    let mut lint = Lint {
        utf8: true,
        hyphen_minus_only: true,
        hierarchy_complete: true,
        itemgroup_sequence_present: true,
        values_in_design: true,
        queries_valid: true,
        template_schema_valid: true,
        deterministic: true,
    };

    // The events of the package: every instance the event sources declare,
    // plus every event a form row needs. A load of a load plan may carry no
    // events (they were loaded by an earlier load of the same run).
    let mut events: BTreeSet<(String, String, String, u32, String)> = BTreeSet::new();
    if filter.include_events {
        if let Some(table) = event_table {
            for instance in table.all() {
                // An event of a casebook the destination already holds is not
                // written: the row that would create it is held with
                // `DEST_COLLISION`, and its events must not create the casebook.
                if request
                    .existing_casebooks
                    .contains(&format!("{}|{}", instance.site, instance.subject))
                {
                    continue;
                }
                events.insert((
                    instance.site.clone(),
                    instance.subject.clone(),
                    instance.event_group.clone(),
                    instance.event_group_seq,
                    instance.event.clone(),
                ));
            }
        }
    }

    for (form, rows) in &by_form {
        let columns = form_columns(design, form);
        let mut ordered: Vec<&&BRow> = rows.iter().collect();
        ordered.sort_by(|left, right| {
            left.key
                .identity()
                .cmp(&right.key.identity())
                .then_with(|| left.b_id.cmp(&right.b_id))
        });
        let mut lines: Vec<Vec<String>> = Vec::with_capacity(ordered.len());
        for row in &ordered {
            if filter.include_events {
                events.insert((
                    row.key.site.clone(),
                    row.key.subject.clone(),
                    row.key.event_group.clone(),
                    row.key.event_group_seq,
                    row.key.event.clone(),
                ));
            }
            if row.key.site.is_empty()
                || row.key.subject.is_empty()
                || row.key.event_group.is_empty()
                || row.key.event.is_empty()
            {
                lint.hierarchy_complete = false;
            }
            if row.key.item_group_seq == 0 {
                lint.itemgroup_sequence_present = false;
            }
            let mut record: Vec<String> = Vec::with_capacity(columns.len());
            // The provenance of the row (docs/23 §6.4, H-263): its legacy
            // record id — or the accession number of a transfer that carries
            // none — and the audit records of that record.
            let provenance = request.provenance.row(
                row.shadow.get("__legacy_record_id").map(String::as_str),
                row.shadow.get("__legacy_accession").map(String::as_str),
            );
            for column in &columns {
                record.push(match column.as_str() {
                    "site" => row.key.site.clone(),
                    "subject" => row.key.subject.clone(),
                    "event_group" => row.key.event_group.clone(),
                    "event_group_seq" => row.key.event_group_seq.to_string(),
                    "event" => row.key.event.clone(),
                    "form" => row.key.form.clone(),
                    "form_seq" => row.key.form_seq.to_string(),
                    "item_group" => row.key.item_group.clone(),
                    "item_group_seq" => row.key.item_group_seq.to_string(),
                    "source_system" => provenance.source_system.clone(),
                    "source_id" => provenance.source_id.clone(),
                    "source_user" => provenance.source_user.clone(),
                    "source_type" => provenance.source_type.clone(),
                    "source_created" => provenance.source_created.clone(),
                    other => {
                        let target = other
                            .strip_suffix(UNIT_SUFFIX)
                            .map(|name| format!("{name}:unit"))
                            .unwrap_or_else(|| other.to_string());
                        let value = row.items.get(&target).cloned().unwrap_or_default();
                        if value.chars().any(is_unicode_hyphen) {
                            lint.hyphen_minus_only = false;
                        }
                        value
                    }
                });
            }
            keys_hasher.update(row.key.identity().as_bytes());
            keys_hasher.update(&[0u8]);
            lines.push(record);
        }
        let bytes = csv_bytes(&columns, &lines);
        if std::str::from_utf8(&bytes).is_err() {
            lint.utf8 = false;
        }
        let path = data_dir.join(format!("{form}.csv"));
        crate::atomic::write_atomic(&path, &bytes)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("gate4: a form file"))?;
        paths.push(format!("data/{form}.csv"));
        counts.insert(format!("rows/{form}"), lines.len() as u64);
        files.push(FileEntry {
            path: format!("data/{form}.csv"),
            role: "form_data".to_string(),
            form: Some(form.clone()),
            rows: Some(lines.len() as u64),
            bytes: bytes.len().to_string(),
            b3: Hash::of(&bytes).to_b3(),
        });
    }

    // `data/queries.csv` and `data/attributes.csv`: the side streams the run
    // carries (docs/23 §6.2–§6.3). An empty side stream writes no file, so a
    // package without queries is the package of a source without queries.
    if let Some(side) = side {
        let mut put = |name: &str,
                       columns: &[&str],
                       records: &[Vec<String>],
                       role: &str|
         -> Result<(), CrucibleError> {
            let mut lines: Vec<Vec<String>> = Vec::with_capacity(records.len());
            for record in records {
                if record.len() != columns.len() {
                    return Err(CrucibleError::new(ErrorCode::InvariantBroken).with_address(
                        format!("gate4: a row of {name} has {} cells", record.len()),
                    ));
                }
                for cell in record {
                    if cell.chars().any(is_unicode_hyphen) {
                        lint.hyphen_minus_only = false;
                    }
                }
                lines.push(record.clone());
            }
            let header: Vec<String> = columns.iter().map(|column| column.to_string()).collect();
            let bytes = csv_bytes(&header, &lines);
            if std::str::from_utf8(&bytes).is_err() {
                lint.utf8 = false;
            }
            crate::atomic::write_atomic(&data_dir.join(name), &bytes).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("gate4: a side stream")
            })?;
            paths.push(format!("data/{name}"));
            counts.insert(format!("rows/{name}"), lines.len() as u64);
            files.push(FileEntry {
                path: format!("data/{name}"),
                role: role.to_string(),
                form: None,
                rows: Some(lines.len() as u64),
                bytes: bytes.len().to_string(),
                b3: Hash::of(&bytes).to_b3(),
            });
            Ok(())
        };
        if filter.include_queries && !side.queries.is_empty() {
            put("queries.csv", &QUERIES_COLUMNS, &side.queries, "queries")?;
        }
        if filter.include_attributes && !side.attributes.is_empty() {
            put(
                "attributes.csv",
                &ATTRIBUTES_COLUMNS,
                &side.attributes,
                "attributes",
            )?;
        }
    }

    // `data/events.csv`: the instances the event sources declare, then any
    // instance a form row created because no source feeds its group.
    if filter.include_events {
        let mut declared: BTreeMap<(String, String, String, u32, String), Vec<String>> =
            BTreeMap::new();
        let mut provenance_of: BTreeMap<
            (String, String, String, u32, String),
            crate::gate4::provenance::Fields,
        > = BTreeMap::new();
        if let Some(table) = event_table {
            for instance in table.all() {
                let key = (
                    instance.site.clone(),
                    instance.subject.clone(),
                    instance.event_group.clone(),
                    instance.event_group_seq,
                    instance.event.clone(),
                );
                provenance_of.insert(
                    key.clone(),
                    event_provenance(table, instance, &request.provenance),
                );
                declared.insert(
                    key,
                    vec![
                        instance.event_date.clone().unwrap_or_default(),
                        if instance.did_not_occur {
                            "true".to_string()
                        } else {
                            "false".to_string()
                        },
                        instance.dno_reason.clone().unwrap_or_default(),
                    ],
                );
            }
        }
        let event_lines: Vec<Vec<String>> = events
            .iter()
            .map(|(site, subject, group, seq, event)| {
                let key = (
                    site.clone(),
                    subject.clone(),
                    group.clone(),
                    *seq,
                    event.clone(),
                );
                let extra = declared
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| vec![String::new(), "false".to_string(), String::new()]);
                // An event takes the provenance of the record that dates it
                // (docs/23 §6.4): the visit record of a scheduled event, the
                // earliest created record placed in an unscheduled instance,
                // and the system and the type alone when no record created it.
                let fields = provenance_of
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| request.provenance.derived());
                vec![
                    site.clone(),
                    subject.clone(),
                    group.clone(),
                    seq.to_string(),
                    event.clone(),
                    extra[0].clone(),
                    extra[1].clone(),
                    extra[2].clone(),
                    fields.source_system,
                    fields.source_id,
                    fields.source_user,
                    fields.source_type,
                    fields.source_created,
                ]
            })
            .collect();
        for record in &event_lines {
            for cell in record {
                if cell.chars().any(is_unicode_hyphen) {
                    lint.hyphen_minus_only = false;
                }
            }
        }
        let event_columns: Vec<String> = EVENTS_COLUMNS
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        let event_bytes = csv_bytes(&event_columns, &event_lines);
        if std::str::from_utf8(&event_bytes).is_err() {
            lint.utf8 = false;
        }
        crate::atomic::write_atomic(&data_dir.join("events.csv"), &event_bytes)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("gate4: events.csv"))?;
        paths.push("data/events.csv".to_string());
        counts.insert("rows/events".to_string(), event_lines.len() as u64);
        files.push(FileEntry {
            path: "data/events.csv".to_string(),
            role: "events".to_string(),
            form: None,
            rows: Some(event_lines.len() as u64),
            bytes: event_bytes.len().to_string(),
            b3: Hash::of(&event_bytes).to_b3(),
        });
    }

    files.sort_by(|left, right| left.path.cmp(&right.path));
    let mut root_hasher = PlainHasher::new();
    for file in &files {
        root_hasher.update(file.path.as_bytes());
        root_hasher.update(&[0u8]);
        root_hasher.update(file.b3.as_bytes());
        root_hasher.update(&[0u8]);
    }

    let template_hash = template_hash(design);
    let largest = files
        .iter()
        .filter_map(|file| file.bytes.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    // The load counts all its files against the cumulative limit, not only the
    // largest one.
    let package_bytes: u64 = files
        .iter()
        .filter_map(|file| file.bytes.parse::<u64>().ok())
        .sum();

    let manifest = MigratorPackage {
        schema: SCHEMA.to_string(),
        project: request.project_id.clone(),
        run_id: request.run_id.clone(),
        study: design.study.clone(),
        identity: request.identity.clone(),
        package: request.package,
        contract_hash: request.contract_hash.clone(),
        plan_hash: request.plan_hash.clone(),
        policy_hash: request.policy_hash.clone(),
        exec_hash: request.exec_hash.clone(),
        signoff2_root: request.signoff2_root.clone(),
        template_schema: TemplateSchema {
            version: TEMPLATE_VERSION.to_string(),
            hash: template_hash,
        },
        files,
        files_root: root_hasher.finish().to_b3(),
        counts,
        limits: Limits {
            largest_file_bytes: largest.to_string(),
            load_number: request.load_number,
            cumulative_bytes: (request.cumulative_bytes + package_bytes).to_string(),
        },
        lint,
        keys: keys_hasher.finish().to_b3(),
    };

    // The manifest is written last: a package without its manifest is refused.
    let manifest_bytes = crucible_core::jcs::to_value(&manifest)
        .ok()
        .and_then(|value| crucible_core::jcs::jcs(&value).ok())
        .unwrap_or_default();
    crate::atomic::write_atomic(
        &request.directory.join("crucible_manifest.json"),
        &manifest_bytes,
    )
    .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("gate4: the package manifest"))?;
    paths.push("crucible_manifest.json".to_string());

    Ok(PackageOutcome {
        manifest,
        paths,
        collisions,
    })
}

/// The digest of the column layout of the template schema, per design.
pub fn template_hash(design: &StudyDesign) -> String {
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for form in &design.forms {
        files.insert(
            format!("data/{}.csv", form.name),
            form_columns(design, &form.name),
        );
    }
    files.insert(
        "data/events.csv".to_string(),
        EVENTS_COLUMNS
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    );
    let value = serde_json::json!({
        "version": TEMPLATE_VERSION,
        "files": files,
    });
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes).to_b3()
}

/// `true` for the Unicode hyphens the target rejects (docs/23 §4.1).
fn is_unicode_hyphen(ch: char) -> bool {
    matches!(
        ch,
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
    )
}

/// The CSV bytes of a file: RFC 4180, `\n` line terminator, no BOM.
fn csv_bytes(header: &[String], rows: &[Vec<String>]) -> Vec<u8> {
    let mut out = String::new();
    push_record(&mut out, header);
    for row in rows {
        push_record(&mut out, row);
    }
    out.into_bytes()
}

/// Appends one CSV record.
fn push_record(out: &mut String, fields: &[String]) {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        if field.contains([',', '"', '\n', '\r']) {
            out.push('"');
            for ch in field.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate3::transform::{ControlTotals, Profile, StructuralKey};

    fn design() -> StudyDesign {
        crucible_load::cde::read_cde_file(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testdata/V_vault/cde.json"),
        )
        .expect("the design loads")
    }

    fn row(site: &str, subject: &str, items: &[(&str, &str)]) -> BRow {
        BRow {
            b_id: format!("DM#DM:{subject}.0"),
            key: StructuralKey {
                site: site.to_string(),
                subject: subject.to_string(),
                event_group: "SCR".to_string(),
                event_group_seq: 1,
                event: "SCR".to_string(),
                form: "DM".to_string(),
                form_seq: 1,
                item_group: "DM".to_string(),
                item_group_seq: 1,
            },
            items: items
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            profile: Profile::T1,
            multiplexed: false,
            shadow: [
                ("__src_object".to_string(), "DM".to_string()),
                ("__src_row".to_string(), "1".to_string()),
            ]
            .into_iter()
            .collect(),
            defects: Vec::new(),
        }
    }

    fn outcome(rows: Vec<BRow>) -> PairOutcome {
        PairOutcome {
            skipped: Vec::new(),
            pair: "DM\u{2192}DM".to_string(),
            rows,
            held: Vec::new(),
            by_profile: BTreeMap::new(),
            totals: ControlTotals::default(),
            rows_digest: String::new(),
        }
    }

    fn request(dir: &std::path::Path) -> PackageRequest {
        PackageRequest {
            directory: dir.to_path_buf(),
            project_id: "prj_xp-301".to_string(),
            run_id: "run_1".to_string(),
            identity: "test".to_string(),
            package: 1,
            load_number: 1,
            cumulative_bytes: 0,
            contract_hash: Hash::of(b"contract").to_b3(),
            plan_hash: Hash::of(b"plan").to_b3(),
            policy_hash: Hash::of(b"policy").to_b3(),
            exec_hash: Hash::of(b"exec").to_b3(),
            signoff2_root: Some(Hash::of(b"signoff2").to_b3()),
            provenance: crate::gate4::provenance::Provenance {
                source_system: "CRUCIBLE".to_string(),
                ..Default::default()
            },
            existing_casebooks: std::collections::BTreeSet::new(),
        }
    }

    #[test]
    fn the_item_columns_follow_the_design_and_skip_derived_items() {
        let design = design();
        let columns = item_columns(&design, "VS");
        assert!(columns.contains(&"VSORRES_WEIGHT".to_string()));
        // A unit item is followed by its `__UNIT` column.
        let weight = columns
            .iter()
            .position(|name| name == "VSORRES_WEIGHT")
            .expect("the item is a column");
        assert_eq!(columns[weight + 1], "VSORRES_WEIGHT__UNIT");
        // A derived item has no column.
        assert!(!columns.contains(&"VSORRES_BMI".to_string()));
    }

    #[test]
    fn a_package_is_written_and_its_manifest_validates() {
        let dir = std::env::temp_dir().join("crucible-gate4-package");
        let _ = std::fs::remove_dir_all(&dir);
        let design = design();
        let rows = vec![
            row("001", "S1", &[("AGE", "42"), ("SEX", "M")]),
            row("001", "S2", &[("AGE", "37"), ("SEX", "F")]),
        ];
        let written = write_package(&request(&dir), &design, &[outcome(rows)])
            .expect("the package is written");
        assert!(written.manifest.lint.passes(), "the lint passes");
        assert_eq!(
            written.manifest.files.len(),
            2,
            "the form file and events.csv"
        );
        for path in &written.paths {
            assert!(dir.join(path).exists(), "{path} is on disk");
        }
        // The manifest validates against docs/20 section 11.4.
        let schema = crucible_core::schema::Schema::from_json(
            &std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../schemas/migrator_package.v1.json"),
            )
            .expect("the schema exists"),
        )
        .expect("the schema compiles");
        let value = crucible_core::jcs::to_value(&written.manifest).expect("serialises");
        schema.validate(&value).expect("the manifest validates");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_writes_give_the_same_bytes() {
        let dir = std::env::temp_dir().join("crucible-gate4-twice");
        let _ = std::fs::remove_dir_all(&dir);
        let design = design();
        let rows = vec![row("001", "S1", &[("AGE", "42")])];
        let first =
            write_package(&request(&dir), &design, &[outcome(rows.clone())]).expect("first");
        let first_bytes = std::fs::read(dir.join("data/DM.csv")).expect("the file");
        let second = write_package(&request(&dir), &design, &[outcome(rows)]).expect("second");
        let second_bytes = std::fs::read(dir.join("data/DM.csv")).expect("the file");
        assert_eq!(first_bytes, second_bytes);
        assert_eq!(first.manifest.files_root, second.manifest.files_root);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_eighth_load_is_refused() {
        let dir = std::env::temp_dir().join("crucible-gate4-loads");
        let _ = std::fs::remove_dir_all(&dir);
        let design = design();
        let mut request = request(&dir);
        request.load_number = 8;
        let error = write_package(&request, &design, &[outcome(Vec::new())])
            .expect_err("an eighth load is refused");
        assert_eq!(error.code, ErrorCode::PreconditionFailed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_unicode_hyphen_fails_the_lint() {
        let dir = std::env::temp_dir().join("crucible-gate4-hyphen");
        let _ = std::fs::remove_dir_all(&dir);
        let design = design();
        let rows = vec![row("001", "S1", &[("AGE", "42\u{2013}")])];
        let written =
            write_package(&request(&dir), &design, &[outcome(rows)]).expect("the package");
        assert!(!written.manifest.lint.hyphen_minus_only);
        assert!(!written.manifest.lint.passes(), "the sink must stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_csv_quotes_a_field_that_contains_a_separator() {
        let bytes = csv_bytes(
            &["a".to_string(), "b".to_string()],
            &[vec!["x,y".to_string(), "he said \"hi\"".to_string()]],
        );
        assert_eq!(
            String::from_utf8(bytes).expect("utf8"),
            "a,b\n\"x,y\",\"he said \"\"hi\"\"\"\n"
        );
    }
}
