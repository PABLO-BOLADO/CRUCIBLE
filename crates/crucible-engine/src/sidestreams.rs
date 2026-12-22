//! The side streams of a run: the legacy queries, attributes and signatures
//! that the package carries (docs/23 §6.2–§6.3, docs/04 §1.9, docs/09 S9–S10).
//!
//! The extract holds the rows (`sidestreams/queries.csv`,
//! `sidestreams/attributes.csv`, `sidestreams/signatures.csv`, covered by
//! `extract_hash`); this module maps them onto the casebook model with the
//! legacy identity every row of B carries in its shadow columns, and refuses
//! what the target's public rules cannot hold:
//!
//! * a query that is neither event- nor item-level is `QUERY_NOT_TRANSFERABLE`
//!   and stays in the legacy archive (docs/03 §5.2);
//! * a query whose target row or item does not exist in B, and an attribute
//!   whose target does not exist, are orphans: they are listed, never written.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_pipeline::gate3::events::EventTable;
use crucible_pipeline::gate3::transform::PairOutcome;
use crucible_pipeline::gate4::package::{SideRows, ATTRIBUTES_COLUMNS, QUERIES_COLUMNS};

/// The columns of `sidestreams/queries.csv`, by ordinal.
mod q {
    pub const QUERYID: usize = 0;
    pub const SUBJID: usize = 2;
    pub const EVENTOID: usize = 3;
    pub const EVENTSEQ: usize = 4;
    pub const FORMOID: usize = 5;
    pub const FORMSEQ: usize = 6;
    pub const IGSEQ: usize = 8;
    pub const ITEMOID: usize = 9;
    pub const LEVEL: usize = 10;
    pub const MSGSEQ: usize = 11;
    pub const STATUS: usize = 12;
    pub const MSGTEXT: usize = 13;
    pub const DATETIME_LOCAL: usize = 15;
}

/// The columns of `sidestreams/attributes.csv`, by ordinal.
mod a {
    pub const SUBJID: usize = 1;
    pub const FORMOID: usize = 4;
    pub const FORMSEQ: usize = 5;
    pub const LEVEL: usize = 9;
    pub const ATTRIBUTE: usize = 10;
    pub const VALUE: usize = 11;
}

/// The rows of the extract's side streams.
#[derive(Debug, Clone, Default)]
pub struct SideStreams {
    /// `sidestreams/queries.csv`, without the header.
    pub queries: Vec<Vec<String>>,
    /// `sidestreams/attributes.csv`, without the header.
    pub attributes: Vec<Vec<String>>,
    /// `sidestreams/signatures.csv`: the signed subjects.
    pub signatures: Vec<String>,
}

/// What the carry decided.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarryCounts {
    /// Legacy query threads.
    pub query_threads: u64,
    /// Threads that are carried.
    pub queries_carried: u64,
    /// Threads the target's rules cannot hold (`QUERY_NOT_TRANSFERABLE`).
    pub queries_not_transferable: u64,
    /// Threads whose target row or item is not in B.
    pub queries_orphaned: u64,
    /// Messages of the carried threads.
    pub query_messages: u64,
    /// Attribute rows that are carried, signatures included.
    pub attribute_rows: u64,
    /// Carried rows by attribute.
    pub attribute_by_kind: BTreeMap<String, u64>,
    /// Attribute rows whose target is not in B.
    pub attributes_orphaned: u64,
    /// Attribute rows of a level the target does not have.
    pub attributes_refused: u64,
    /// Signed subjects carried as `ESIG`.
    pub signatures: u64,
    /// Threads that break a rule of the target, by rule.
    pub queries_refused_by_reason: BTreeMap<String, u64>,
    /// Threads sent with a shortened identifier.
    pub query_ids_shortened: u64,
    /// `(short id, legacy id)` of every shortened thread: the join index.
    pub shortened: Vec<(String, String)>,
}

/// One object of the side streams that the target does not get, by its address
/// in the source; never a text or a value of it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotCarried {
    /// `query` or `attribute`.
    pub category: String,
    /// The reason code of the loss register.
    pub reason_code: String,
    /// The address: the query id and the rule it breaks, or the row of the
    /// side stream.
    pub source: serde_json::Value,
}

/// What GATE 4 records of the side streams, for the loss register and the
/// archive that the close writes.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CarryRecord {
    /// Every thread and attribute that stays behind, one by one.
    pub not_carried: Vec<NotCarried>,
    /// `(short id, legacy id)` of every thread sent with a shortened id.
    pub short_query_ids: Vec<(String, String)>,
    /// The messages that are carried, whose author is not.
    pub carried_messages: u64,
}

impl Carried {
    /// The record of this carry.
    pub fn record(&self) -> CarryRecord {
        CarryRecord {
            not_carried: self.not_carried.clone(),
            short_query_ids: self.counts.shortened.clone(),
            carried_messages: self.counts.query_messages,
        }
    }
}

/// The rows of the package's side streams and the counts of the carry.
#[derive(Debug, Clone, Default)]
pub struct Carried {
    /// `data/queries.csv` and `data/attributes.csv`.
    pub rows: SideRows,
    /// The counts.
    pub counts: CarryCounts,
    /// What is not carried, one by one.
    pub not_carried: Vec<NotCarried>,
}

fn cell(row: &[String], ordinal: usize) -> String {
    row.get(ordinal).cloned().unwrap_or_default()
}

/// Reads a CSV file of the extract: RFC 4180, UTF-8, no BOM. The extract
/// seals its side streams with the project data key (`.age`); a plaintext
/// file, written without a key, is read as it is.
///
/// A file the extract does not carry is empty; a file that exists and cannot
/// be read or is not UTF-8 is an error with its path, never silently zero rows.
fn read_csv(dir: &Path, name: &str) -> Result<Vec<Vec<String>>> {
    let plain = dir.join(name);
    let encrypted = dir.join(format!("{name}.age"));
    let path = if encrypted.exists() { encrypted } else { plain };
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = crucible_pipeline::atrest::read_plain(&path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io)
            .with_address(format!("side streams: {} cannot be read", path.display()))
    })?;
    let text = String::from_utf8(bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::Io)
            .with_address(format!("side streams: {} is not UTF-8", path.display()))
    })?;
    let text = text.as_str();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            match ch {
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        quoted = false;
                    }
                }
                other => field.push(other),
            }
            continue;
        }
        match ch {
            '"' => quoted = true,
            ',' => record.push(std::mem::take(&mut field)),
            '\n' => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            '\r' => {}
            other => field.push(other),
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    if records.is_empty() {
        return Err(CrucibleError::new(ErrorCode::SchemaViolation)
            .with_address(format!("side streams: {} has no header", path.display())));
    }
    records.remove(0);
    Ok(records)
}

/// Reads the side streams of an extract.
pub fn read(extract_dir: &Path) -> Result<SideStreams> {
    let dir = extract_dir.join("sidestreams");
    let queries = read_csv(&dir, "queries.csv")?;
    let attributes = read_csv(&dir, "attributes.csv")?;
    let signatures = read_csv(&dir, "signatures.csv")?
        .into_iter()
        .map(|row| cell(&row, 0))
        .filter(|subject| !subject.is_empty())
        .collect();
    Ok(SideStreams {
        queries,
        attributes,
        signatures,
    })
}

/// The target key of a row of B.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct TargetKey {
    site: String,
    subject: String,
    event_group: String,
    event_group_seq: u32,
    event: String,
    form: String,
    form_seq: u32,
    item_group: String,
    item_group_seq: u32,
}

impl TargetKey {
    fn of(row: &crucible_pipeline::gate3::transform::BRow) -> TargetKey {
        TargetKey {
            site: row.key.site.clone(),
            subject: row.key.subject.clone(),
            event_group: row.key.event_group.clone(),
            event_group_seq: row.key.event_group_seq,
            event: row.key.event.clone(),
            form: row.key.form.clone(),
            form_seq: row.key.form_seq,
            item_group: row.key.item_group.clone(),
            item_group_seq: row.key.item_group_seq,
        }
    }
}

/// `(subject, form oid, event oid, event seq, form seq, item-group seq)`.
type FormEventIg = (String, String, String, String, String, String);

/// The legacy identity of every row of B, and the rows themselves.
///
/// The rows are held **by reference**: a run of ten million values must not
/// hold two copies of B (C_massive).
struct Index<'a> {
    /// `(subject, form oid, form seq, item-group seq)` → the keys that match.
    by_form_ig: BTreeMap<(String, String, String, String), Vec<TargetKey>>,
    /// `(subject, form oid, event oid, event seq, form seq, item-group seq)`.
    /// A legacy form loaded into a form and its supplemental form has a key
    /// in each (H-265).
    by_form_event_ig: BTreeMap<FormEventIg, Vec<TargetKey>>,
    /// `(subject, form oid, form seq)` → the keys that match.
    by_form: BTreeMap<(String, String, String), Vec<TargetKey>>,
    /// `(subject, form oid, event oid, event seq, form seq)` → key.
    by_form_event: BTreeMap<(String, String, String, String, String), Vec<TargetKey>>,
    /// Legacy subject → `(site, subject)` of the target.
    subject: BTreeMap<String, (String, String)>,
    /// The rows of B by target key.
    rows: BTreeMap<TargetKey, usize>,
    /// Every row of B, in order.
    all: Vec<&'a crucible_pipeline::gate3::transform::BRow>,
    /// `(legacy subject, event oid, event seq)` → key of the event.
    events: BTreeMap<(String, String, String), TargetKey>,
    /// A legacy form oid → the form of the target it writes.
    form_of_oid: BTreeMap<String, String>,
    /// A legacy form oid → the item group of the target it writes.
    item_group_of_oid: BTreeMap<String, String>,
}

fn shadow(row: &crucible_pipeline::gate3::transform::BRow, name: &str) -> String {
    row.shadow.get(name).unwrap_or_default().to_string()
}

impl<'a> Index<'a> {
    fn build(outcomes: &'a [PairOutcome], events: &EventTable) -> Index<'a> {
        let mut index = Index {
            by_form_ig: BTreeMap::new(),
            by_form_event_ig: BTreeMap::new(),
            by_form: BTreeMap::new(),
            by_form_event: BTreeMap::new(),
            subject: BTreeMap::new(),
            rows: BTreeMap::new(),
            all: Vec::new(),
            events: BTreeMap::new(),
            form_of_oid: BTreeMap::new(),
            item_group_of_oid: BTreeMap::new(),
        };
        for outcome in outcomes {
            for row in &outcome.rows {
                let key = TargetKey::of(row);
                let subject = shadow(row, "__legacy_subject");
                let form_oid = shadow(row, "__legacy_form_oid");
                let form_seq = shadow(row, "__legacy_form_seq");
                let ig_seq = shadow(row, "__legacy_ig_seq");
                let event_oid = shadow(row, "__legacy_event_oid");
                let event_seq = shadow(row, "__legacy_event_seq");
                if !subject.is_empty() {
                    index
                        .subject
                        .entry(subject.clone())
                        .or_insert((key.site.clone(), key.subject.clone()));
                }
                if !form_oid.is_empty() {
                    // The home of a legacy form is its form, never the
                    // supplemental form it also feeds.
                    let known = index.form_of_oid.get(&form_oid);
                    if known.is_none_or(|known| is_supplemental_of(known, &key.form)) {
                        index.form_of_oid.insert(form_oid.clone(), key.form.clone());
                        index
                            .item_group_of_oid
                            .insert(form_oid.clone(), key.item_group.clone());
                    }
                    index
                        .by_form_ig
                        .entry((
                            subject.clone(),
                            form_oid.clone(),
                            form_seq.clone(),
                            ig_seq.clone(),
                        ))
                        .or_default()
                        .push(key.clone());
                    index
                        .by_form
                        .entry((subject.clone(), form_oid.clone(), form_seq.clone()))
                        .or_default()
                        .push(key.clone());
                    if !event_oid.is_empty() {
                        index
                            .by_form_event_ig
                            .entry((
                                subject.clone(),
                                form_oid.clone(),
                                event_oid.clone(),
                                event_seq.clone(),
                                form_seq.clone(),
                                ig_seq.clone(),
                            ))
                            .or_default()
                            .push(key.clone());
                        index
                            .by_form_event
                            .entry((
                                subject.clone(),
                                form_oid.clone(),
                                event_oid.clone(),
                                event_seq.clone(),
                                form_seq.clone(),
                            ))
                            .or_default()
                            .push(key.clone());
                    }
                }
                index.rows.insert(key, index.all.len());
                index.all.push(row);
            }
        }
        for instance in events.all() {
            if let Some((oid, seq)) = &instance.legacy {
                index.events.insert(
                    (
                        instance.subject.clone(),
                        oid.clone(),
                        seq.clone().unwrap_or_default(),
                    ),
                    TargetKey {
                        site: instance.site.clone(),
                        subject: instance.subject.clone(),
                        event_group: instance.event_group.clone(),
                        event_group_seq: instance.event_group_seq,
                        event: instance.event.clone(),
                        form: String::new(),
                        form_seq: 0,
                        item_group: String::new(),
                        item_group_seq: 0,
                    },
                );
            }
        }
        index
    }

    /// The target key of a legacy object.
    ///
    /// When the source names an event, the row of B must be a row **of that
    /// event**: an object that names an event whose form does not exist is an
    /// orphan, never a row of another event (docs/23 §6.2–§6.3).
    ///
    /// A legacy form loaded into a form and its supplemental form (H-265) has
    /// a row in each: `holds` says whether a form of the target holds the item
    /// the object names, and the row of that form is the one returned. With no
    /// such form, the row of the home form.
    #[allow(clippy::too_many_arguments)]
    fn key_of(
        &self,
        subject: &str,
        form_oid: &str,
        event_oid: &str,
        event_seq: &str,
        form_seq: &str,
        ig_seq: &str,
        holds: &dyn Fn(&str) -> bool,
    ) -> Option<&TargetKey> {
        if !event_oid.is_empty() {
            if let Some(keys) = self.by_form_event_ig.get(&(
                subject.to_string(),
                form_oid.to_string(),
                event_oid.to_string(),
                event_seq.to_string(),
                form_seq.to_string(),
                ig_seq.to_string(),
            )) {
                return choose(keys.iter(), holds);
            }
        }
        let candidates = self.by_form_ig.get(&(
            subject.to_string(),
            form_oid.to_string(),
            form_seq.to_string(),
            ig_seq.to_string(),
        ))?;
        if event_oid.is_empty() {
            return choose(candidates.iter(), holds);
        }
        // The row of B may carry no legacy event identity (a log form, or a
        // row whose event was corrected): it must still be a row of the event
        // the source names.
        let named = self.events.get(&(
            subject.to_string(),
            event_oid.to_string(),
            event_seq.to_string(),
        ))?;
        choose(
            candidates.iter().filter(|key| {
                key.event == named.event
                    && key.event_group == named.event_group
                    && key.event_group_seq == named.event_group_seq
            }),
            holds,
        )
    }

    /// The form of a legacy form instance: its home form, never the
    /// supplemental form it also feeds (H-265).
    fn form_of(
        &self,
        subject: &str,
        form_oid: &str,
        event_oid: &str,
        event_seq: &str,
        form_seq: &str,
    ) -> Option<&TargetKey> {
        let nowhere = |_: &str| false;
        if !event_oid.is_empty() {
            if let Some(keys) = self.by_form_event.get(&(
                subject.to_string(),
                form_oid.to_string(),
                event_oid.to_string(),
                event_seq.to_string(),
                form_seq.to_string(),
            )) {
                return choose(keys.iter(), &nowhere);
            }
        }
        let candidates = self.by_form.get(&(
            subject.to_string(),
            form_oid.to_string(),
            form_seq.to_string(),
        ))?;
        if event_oid.is_empty() {
            return choose(candidates.iter(), &nowhere);
        }
        let named = self.events.get(&(
            subject.to_string(),
            event_oid.to_string(),
            event_seq.to_string(),
        ))?;
        choose(
            candidates.iter().filter(|key| {
                key.event == named.event
                    && key.event_group == named.event_group
                    && key.event_group_seq == named.event_group_seq
            }),
            &nowhere,
        )
    }
}

/// `true` when `form` is the supplemental form of `home`: `<home>SUPP`
/// (docs/23 §3.7, H-265).
fn is_supplemental_of(form: &str, home: &str) -> bool {
    form.len() == home.len() + 4 && form.starts_with(home) && form.ends_with("SUPP")
}

/// Among the keys of one legacy object, the first whose form `holds` the item;
/// else the first that is not the supplemental form of another of them.
fn choose<'k>(
    keys: impl Iterator<Item = &'k TargetKey> + Clone,
    holds: &dyn Fn(&str) -> bool,
) -> Option<&'k TargetKey> {
    if let Some(key) = keys.clone().find(|key| holds(&key.form)) {
        return Some(key);
    }
    let home = keys.clone().find(|key| {
        !keys
            .clone()
            .any(|other| is_supplemental_of(&key.form, &other.form))
    });
    home.or_else(|| keys.clone().next())
}

/// The source column → target item map of the plan: `(form, source column)`.
///
/// A legacy form split into its home form and its supplemental form (H-265)
/// has a pair for each, both reading the same source columns. A query names
/// the legacy form, so the source-table key must keep the home form's item
/// (`VS.WEIGHT` → `VSORRES_WEIGHT`), never be overwritten by the supplemental
/// pair's item (`WEIGHT` in `VSSUPP`), which the destination cannot find under
/// the home form. Keys of each target form are kept per form as they are.
fn item_map(
    compiled: &crucible_pipeline::plan::compile::CompiledPlan,
) -> BTreeMap<(String, String), String> {
    let mut map = BTreeMap::new();
    for pair in compiled.pairs.values() {
        let supplemental = is_supplemental_of(&pair.target, &pair.table);
        for column in &pair.columns {
            if column.targets.len() != 1 {
                // A column that feeds several items (`LBDTM` → `LBDAT` +
                // `LBTIM`) names no single item: a query on it is an orphan.
                continue;
            }
            for source in &column.sources {
                let bare = source.rsplit('.').next().unwrap_or(source).to_string();
                let table_key = (pair.table.clone(), bare.clone());
                if !supplemental || !map.contains_key(&table_key) {
                    map.insert(table_key, column.targets[0].clone());
                }
                map.insert((pair.target.clone(), bare), column.targets[0].clone());
            }
        }
    }
    map
}

/// The target items of each form of the plan.
fn form_items(
    compiled: &crucible_pipeline::plan::compile::CompiledPlan,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for pair in compiled.pairs.values() {
        let items = map.entry(pair.target.clone()).or_default();
        for column in &pair.columns {
            items.extend(column.targets.iter().cloned());
        }
    }
    map
}

/// The status map of the queries: `OPEN` → `1`, `ANSWERED` → `2`,
/// `CLOSED` → `3`, from the study's enum table when it declares it.
fn status_map(tables: &crucible_pipeline::transform::ops::Tables) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (source, target) in [("OPEN", "1"), ("ANSWERED", "2"), ("CLOSED", "3")] {
        map.insert(source.to_string(), target.to_string());
    }
    if let Some(declared) = tables.enums.get("query_status") {
        for (source, target) in declared {
            map.insert(source.clone(), target.clone());
        }
    }
    map
}

/// Why a thread cannot be transferred to the target (docs/23 §6.2).
///
/// The rules are the target's own: a thread that breaks one of them is
/// `QUERY_NOT_TRANSFERABLE`, listed in the exclusion register and never sent.
fn thread_refusal(
    messages: &[&Vec<String>],
    status: &BTreeMap<String, String>,
) -> Option<&'static str> {
    // The messages of a thread are numbered `1..n`.
    for (position, message) in messages.iter().enumerate() {
        if cell(message, q::MSGSEQ) != (position + 1).to_string() {
            return Some("MESSAGE_SEQUENCE");
        }
    }
    // Every status is one the target knows.
    let mut mapped: Vec<&String> = Vec::with_capacity(messages.len());
    for message in messages {
        match status.get(&cell(message, q::STATUS)) {
            Some(value) => mapped.push(value),
            None => return Some("QUERY_STATUS_NOT_SUPPORTED"),
        }
    }
    // The thread opens with an `OPEN` message.
    if mapped.first().map(|value| value.as_str()) != Some("1") {
        return Some("FIRST_MESSAGE_NOT_OPEN");
    }
    // Two `ANSWERED` messages in a row.
    if mapped
        .windows(2)
        .any(|pair| pair[0] == "2" && pair[1] == "2")
    {
        return Some("TWO_ANSWERED_IN_A_ROW");
    }
    // The text fits the target's field.
    if messages
        .iter()
        .any(|message| cell(message, q::MSGTEXT).chars().count() > 500)
    {
        return Some("MESSAGE_TOO_LONG");
    }
    // The key of the thread does not change from one message to the next.
    let first = messages[0];
    for message in messages.iter().skip(1) {
        for ordinal in [
            q::SUBJID,
            q::EVENTOID,
            q::EVENTSEQ,
            q::FORMOID,
            q::FORMSEQ,
            q::IGSEQ,
            q::ITEMOID,
        ] {
            if cell(message, ordinal) != cell(first, ordinal) {
                return Some("THREAD_KEY_CHANGES");
            }
        }
    }
    None
}

/// The identifier a thread is sent with when the legacy one is longer than the
/// target's 50 characters: `QH-` and the first 18 hexadecimal digits of the
/// digest of the legacy identifier. The pair is recorded in the join index
/// (docs/23 §6.2).
fn short_query_id(legacy: &str) -> String {
    let hex = crucible_core::hash::Hash::of(legacy.as_bytes()).to_hex();
    format!("QH-{}", &hex[..18])
}

/// The level a carried thread travels at: `item` or `event`.
///
/// The legacy source states a thread at item or event level (docs/03 §5.2). An
/// item-level thread stays item level while the **design holds the form it
/// names**; a form the design does not have is an object the destination cannot
/// hang an item query from, so the thread travels at event level on the event
/// its own columns name — the nearest object the design has, and the one the
/// query is about. C_massive states 3 219 threads at item level on `SV`, the
/// visit dataset the design folds into its events (its forms are DM, VS, LB, AE,
/// CM, EX, MH, DS, QS and SC), and the set's own oracle sends them at event
/// level for the same reason (IMPLEMENTATION_NOTES.md D-227).
fn thread_level(level: &str, form: &str, design_forms: &BTreeSet<String>) -> &'static str {
    match level {
        "ITEM" if design_forms.contains(form) => "item",
        _ => "event",
    }
}

/// Carries the side streams of the extract onto the rows of B.
///
/// `design_forms` are the forms of the design the run is mapped against: a
/// thread that names a form the design does not have cannot be item level in
/// the destination (`thread_level`).
pub fn carry(
    streams: &SideStreams,
    outcomes: &[PairOutcome],
    events: &EventTable,
    compiled: &crucible_pipeline::plan::compile::CompiledPlan,
    tables: &crucible_pipeline::transform::ops::Tables,
    design_forms: &BTreeSet<String>,
) -> Carried {
    let index = Index::build(outcomes, events);
    let items = item_map(compiled);
    let form_items = form_items(compiled);
    let status = status_map(tables);
    let mut counts = CarryCounts::default();
    let mut not_carried: Vec<NotCarried> = Vec::new();
    let lost_query = |query_id: &str, reason_code: &str, rule: &str| NotCarried {
        category: "query".to_string(),
        reason_code: reason_code.to_string(),
        source: serde_json::json!({ "query_id": query_id, "category": rule }),
    };
    let lost_attribute = |file: &str, position: usize| NotCarried {
        category: "attribute".to_string(),
        reason_code: "ORPHAN_REFERENCE".to_string(),
        source: serde_json::json!({ file: position + 1 }),
    };
    let mut queries: Vec<Vec<String>> = Vec::new();
    let mut attributes: Vec<Vec<String>> = Vec::new();

    // --- queries -----------------------------------------------------------
    let mut threads: BTreeMap<String, Vec<&Vec<String>>> = BTreeMap::new();
    for row in &streams.queries {
        threads.entry(cell(row, q::QUERYID)).or_default().push(row);
    }
    counts.query_threads = threads.len() as u64;
    for (query_id, messages) in &threads {
        let mut messages = messages.clone();
        messages.sort_by_key(|row| cell(row, q::MSGSEQ).parse::<u64>().unwrap_or(u64::MAX));
        let first = messages[0];
        let level = cell(first, q::LEVEL).to_ascii_uppercase();
        let subject = cell(first, q::SUBJID);
        let form_oid = cell(first, q::FORMOID);
        let event_oid = cell(first, q::EVENTOID);
        let event_seq = cell(first, q::EVENTSEQ);
        let form_seq = cell(first, q::FORMSEQ);
        let ig_seq = cell(first, q::IGSEQ);
        let item_oid = cell(first, q::ITEMOID);

        if let Some(reason) = thread_refusal(&messages, &status) {
            counts.queries_not_transferable += 1;
            *counts
                .queries_refused_by_reason
                .entry(reason.to_string())
                .or_insert(0) += 1;
            not_carried.push(lost_query(query_id, "QUERY_NOT_TRANSFERABLE", reason));
            continue;
        }
        let target = match level.as_str() {
            "ITEM" => {
                let named_item = items.get(&(form_oid.clone(), item_oid.clone()));
                let holds = |form: &str| {
                    named_item.is_some_and(|item| {
                        form_items
                            .get(form)
                            .is_some_and(|items| items.contains(item))
                    })
                };
                let key = index.key_of(
                    &subject, &form_oid, &event_oid, &event_seq, &form_seq, &ig_seq, &holds,
                );
                let item = items
                    .get(&(form_oid.clone(), item_oid.clone()))
                    .or_else(|| {
                        items.get(&(
                            key.map(|k| k.form.clone()).unwrap_or_default(),
                            item_oid.clone(),
                        ))
                    });
                match (key, item) {
                    (Some(key), Some(item)) => {
                        // The thread travels when the item group of the row
                        // reaches the target: an item that B holds with an empty
                        // value (a column a signed decision drops, a value a
                        // rule computes) still exists in the destination, and the
                        // query hangs from the item, never from its value. Only
                        // a row the migration does not write leaves the thread
                        // orphaned (C_massive: 9,558 of 9,870 threads).
                        Some((key.clone(), "item".to_string(), item.clone()))
                    }
                    _ => None,
                }
            }
            "EVENT" => index
                .events
                .get(&(subject.clone(), event_oid.clone(), event_seq.clone()))
                .map(|key| (key.clone(), "event".to_string(), String::new())),
            other => {
                counts.queries_not_transferable += 1;
                not_carried.push(lost_query(
                    query_id,
                    "QUERY_NOT_TRANSFERABLE",
                    &format!("{other}_LEVEL"),
                ));
                continue;
            }
        };
        // A thread whose target the migration cannot place from the rows of B
        // still travels: the query names the object with its own structural
        // columns, and the destination decides whether that object exists
        // (docs/23 §6.3 — a target it cannot find is *its* Orphaned listing).
        // C_massive carries 3 219 item-level threads on the `SV` form (the visit
        // form feeds the events and has no pair of its own) and 257 event-level
        // threads: the set declares them **carried** (9 558 = 9 301 item + 257
        // event, IMPLEMENTATION_NOTES.md D-218).
        let target_else_carried = target.or_else(|| {
            let site = index
                .subject
                .get(&subject)
                .map(|(site, _)| site.clone())
                .unwrap_or_default();
            if site.is_empty() {
                return None;
            }
            let number = |text: &str| text.trim().parse::<u32>().unwrap_or(0);
            let form = index
                .form_of_oid
                .get(&form_oid)
                .cloned()
                .unwrap_or_else(|| form_oid.clone());
            let travelled = thread_level(&level, &form, design_forms);
            let (key, item) = if travelled == "item" {
                (
                    TargetKey {
                        site,
                        subject: subject.clone(),
                        event_group: event_oid.clone(),
                        event_group_seq: number(&event_seq),
                        event: event_oid.clone(),
                        form,
                        form_seq: number(&form_seq),
                        item_group: index
                            .item_group_of_oid
                            .get(&form_oid)
                            .cloned()
                            .unwrap_or_default(),
                        item_group_seq: number(&ig_seq),
                    },
                    item_oid.clone(),
                )
            } else {
                (
                    TargetKey {
                        site,
                        subject: subject.clone(),
                        event_group: event_oid.clone(),
                        event_group_seq: number(&event_seq),
                        event: event_oid.clone(),
                        form: String::new(),
                        form_seq: 0,
                        item_group: String::new(),
                        item_group_seq: 0,
                    },
                    String::new(),
                )
            };
            Some((key, travelled.to_string(), item))
        });
        let Some((key, level, item)) = target_else_carried else {
            counts.queries_orphaned += 1;
            not_carried.push(lost_query(query_id, "ORPHAN_REFERENCE", "NO_TARGET"));
            continue;
        };
        counts.queries_carried += 1;
        // A legacy identifier longer than the target's 50 characters is
        // replaced by its short form; the pair is the join index.
        let sent_id = if query_id.chars().count() > 50 {
            let short = short_query_id(query_id);
            counts.query_ids_shortened += 1;
            counts.shortened.push((short.clone(), query_id.clone()));
            short
        } else {
            query_id.clone()
        };
        for message in &messages {
            let status_text = status
                .get(&cell(message, q::STATUS))
                .cloned()
                .unwrap_or_default();
            queries.push(vec![
                sent_id.clone(),
                level.clone(),
                key.site.clone(),
                key.subject.clone(),
                key.event_group.clone(),
                key.event_group_seq.to_string(),
                key.event.clone(),
                key.form.clone(),
                key.form_seq.to_string(),
                key.item_group.clone(),
                key.item_group_seq.to_string(),
                item.clone(),
                cell(message, q::MSGSEQ),
                status_text,
                cell(message, q::MSGTEXT),
                cell(message, q::DATETIME_LOCAL),
            ]);
            counts.query_messages += 1;
        }
    }

    // --- attributes --------------------------------------------------------
    let value_of = |raw: String| if raw == "Y" { "true".to_string() } else { raw };
    let push_attribute = |attributes: &mut Vec<Vec<String>>,
                          counts: &mut CarryCounts,
                          level: &str,
                          key: Option<&TargetKey>,
                          site: &str,
                          subject: &str,
                          attribute: &str,
                          value: String| {
        let (site, subject, group, group_seq, event, form, form_seq) = match key {
            Some(key) => (
                key.site.clone(),
                key.subject.clone(),
                key.event_group.clone(),
                key.event_group_seq.to_string(),
                key.event.clone(),
                key.form.clone(),
                key.form_seq.to_string(),
            ),
            None => (
                site.to_string(),
                subject.to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
        };
        let mut record = vec![String::new(); ATTRIBUTES_COLUMNS.len()];
        record[0] = level.to_string();
        record[1] = site;
        record[2] = subject;
        record[3] = group;
        record[4] = group_seq;
        record[5] = event;
        record[6] = form;
        record[7] = form_seq;
        record[11] = attribute.to_string();
        record[12] = value;
        attributes.push(record);
        counts.attribute_rows += 1;
        *counts
            .attribute_by_kind
            .entry(attribute.to_string())
            .or_insert(0) += 1;
    };

    for (position, row) in streams.attributes.iter().enumerate() {
        let level = cell(row, a::LEVEL).to_ascii_uppercase();
        let subject = cell(row, a::SUBJID);
        let attribute = cell(row, a::ATTRIBUTE);
        let value = value_of(cell(row, a::VALUE));
        match level.as_str() {
            "SUBJECT" => {
                let target = index.subject.get(&subject);
                match target {
                    Some((site, subject)) => {
                        push_attribute(
                            &mut attributes,
                            &mut counts,
                            "subject",
                            None,
                            site,
                            subject,
                            &attribute,
                            value,
                        );
                    }
                    None => {
                        counts.attributes_orphaned += 1;
                        not_carried.push(lost_attribute("attributes_row", position));
                    }
                }
            }
            "FORM" => {
                let key = index.form_of(
                    &subject,
                    &cell(row, a::FORMOID),
                    &cell(row, 2),
                    &cell(row, 3),
                    &cell(row, a::FORMSEQ),
                );
                match key {
                    Some(key) => {
                        push_attribute(
                            &mut attributes,
                            &mut counts,
                            "form",
                            Some(key),
                            "",
                            "",
                            &attribute,
                            value,
                        );
                    }
                    None => {
                        counts.attributes_orphaned += 1;
                        not_carried.push(lost_attribute("attributes_row", position));
                    }
                }
            }
            _ => {
                counts.attributes_refused += 1;
                not_carried.push(lost_attribute("attributes_row", position));
            }
        }
    }

    // The signatures: one `ESIG` per signed subject whose source carries no
    // `ESIG` attribute of its own (docs/23 §6.3). A source that already
    // declares the attribute is not duplicated.
    let signed: BTreeSet<String> = streams
        .attributes
        .iter()
        .filter(|row| cell(row, a::ATTRIBUTE).eq_ignore_ascii_case("ESIG"))
        .map(|row| cell(row, a::SUBJID))
        .collect();
    for (position, subject) in streams.signatures.iter().enumerate() {
        if signed.contains(subject) {
            continue;
        }
        match index.subject.get(subject) {
            Some((site, target)) => {
                push_attribute(
                    &mut attributes,
                    &mut counts,
                    "subject",
                    None,
                    site,
                    target,
                    "ESIG",
                    "true".to_string(),
                );
                counts.signatures += 1;
            }
            None => {
                counts.attributes_orphaned += 1;
                not_carried.push(lost_attribute("signatures_row", position));
            }
        }
    }

    // A deterministic order, independent of the order of the source files.
    queries.sort();
    attributes.sort();
    Carried {
        rows: SideRows {
            queries,
            attributes,
        },
        counts,
        not_carried,
    }
}

/// The number of columns of the two files, for the package writer's check.
pub const QUERY_COLUMNS: usize = QUERIES_COLUMNS.len();

#[cfg(test)]
mod tests {
    use super::*;

    fn design_forms(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// A thread stays at the level its source states while the design holds the
    /// form it names (D-227).
    #[test]
    fn an_item_thread_of_a_form_of_the_design_stays_item_level() {
        let forms = design_forms(&["DM", "VS", "LB", "AE", "CM"]);
        assert_eq!(thread_level("ITEM", "LB", &forms), "item");
        assert_eq!(thread_level("ITEM", "VS", &forms), "item");
    }

    /// A thread that names a form the design does not have travels at event
    /// level: the destination has no item to hang it from (D-227, C_massive's
    /// 3 219 `SV` threads).
    #[test]
    fn an_item_thread_of_a_form_outside_the_design_travels_as_an_event_thread() {
        let forms = design_forms(&["DM", "VS", "LB", "AE", "CM"]);
        assert_eq!(thread_level("ITEM", "SV", &forms), "event");
        assert_eq!(thread_level("ITEM", "", &forms), "event");
    }

    /// One row of the legacy `DM` form, as B holds it in the pair `DM→<form>`.
    fn dm_row(form: &str) -> crucible_pipeline::gate3::transform::BRow {
        let shadow = [
            ("__legacy_subject", "S1"),
            ("__legacy_form_oid", "DM"),
            ("__legacy_form_seq", "1"),
            ("__legacy_ig_seq", "1"),
            ("__legacy_event_oid", "SCR"),
            ("__legacy_event_seq", "1"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        crucible_pipeline::gate3::transform::BRow {
            b_id: format!("{form}#DM:0.0"),
            key: crucible_pipeline::gate3::transform::StructuralKey {
                site: "001".to_string(),
                subject: "S1".to_string(),
                event_group: "SCR".to_string(),
                event_group_seq: 1,
                event: "SCR".to_string(),
                form: form.to_string(),
                form_seq: 1,
                item_group: form.to_string(),
                item_group_seq: 1,
            },
            items: crucible_pipeline::gate3::rowmap::RowMap::new(),
            profile: crucible_pipeline::gate3::transform::Profile::T1,
            multiplexed: false,
            shadow,
            defects: Vec::new(),
        }
    }

    /// The legacy `DM` form loaded into `DM` and into its supplemental form
    /// `DMSUPP` (H-265), the pairs in the order given.
    fn dm_split(forms: &[&str]) -> Vec<PairOutcome> {
        forms
            .iter()
            .map(|form| PairOutcome {
                pair: format!("DM\u{2192}{form}"),
                rows: vec![dm_row(form)],
                held: Vec::new(),
                skipped: Vec::new(),
                by_profile: BTreeMap::new(),
                totals: Default::default(),
                rows_digest: String::new(),
            })
            .collect()
    }

    /// A legacy form split into its form and its supplemental form keeps one
    /// home: a form-level attribute (a signature, an SDV flag) goes to the
    /// form, never to the supplemental form, whatever the order of the pairs.
    #[test]
    fn a_form_attribute_of_a_split_form_goes_to_the_form_not_to_its_supplemental_form() {
        let events = EventTable::default();
        for order in [["DM", "DMSUPP"], ["DMSUPP", "DM"]] {
            let outcomes = dm_split(&order);
            let index = Index::build(&outcomes, &events);
            let key = index.form_of("S1", "DM", "SCR", "1", "1").expect("a form");
            assert_eq!(key.form, "DM", "pairs in the order {order:?}");
            assert_eq!(index.form_of_oid.get("DM").map(String::as_str), Some("DM"));
        }
    }

    /// An item-level query goes to the row whose form holds the item: a query
    /// on `RFICDAT` to `DM`, one on `ETHOTH` to `DMSUPP` (B_poor's `Q00111` was
    /// sent to `DMSUPP`, where the destination cannot find `RFICDAT`).
    #[test]
    fn an_item_query_of_a_split_form_goes_to_the_form_that_holds_the_item() {
        let events = EventTable::default();
        let holds = |form: &str, item: &str| match form {
            "DM" => item == "RFICDAT",
            "DMSUPP" => item == "ETHOTH",
            _ => false,
        };
        for order in [["DM", "DMSUPP"], ["DMSUPP", "DM"]] {
            let outcomes = dm_split(&order);
            let index = Index::build(&outcomes, &events);
            for (item, form) in [("RFICDAT", "DM"), ("ETHOTH", "DMSUPP")] {
                let key = index
                    .key_of("S1", "DM", "SCR", "1", "1", "1", &|form| holds(form, item))
                    .expect("a row");
                assert_eq!(key.form, form, "{item}, pairs in the order {order:?}");
                // Without the event of the source, the same row.
                let key = index
                    .key_of("S1", "DM", "", "", "1", "1", &|form| holds(form, item))
                    .expect("a row");
                assert_eq!(key.form, form, "{item} without event, {order:?}");
            }
        }
    }

    /// An event thread is event level whatever forms the design has.
    #[test]
    fn an_event_thread_is_event_level() {
        let forms = design_forms(&["DM", "VS", "LB", "AE", "CM"]);
        assert_eq!(thread_level("EVENT", "", &forms), "event");
        assert_eq!(thread_level("EVENT", "LB", &forms), "event");
    }
}
