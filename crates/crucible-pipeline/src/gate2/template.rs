//! The mapping template of a source profile (docs/04 §2.17.2, docs/13 §11,
//! docs/20 §11.3, H-227).
//!
//! **GATE 2 proposes from the template first and scores only what the template
//! does not cover.** A template addresses source columns **by name** and
//! targets **by design name**; GATE 2 binds each entry to this study (the
//! source column by name in the extract, the target by name in the design,
//! docs/05 §1.6). An entry whose target is not in the study's design, or whose
//! source column is not in the extract, is **not applicable**: it is listed,
//! its source columns go to scoring and then to the triage, and **the template
//! never creates anything in the design** (H-226, H-249).
//!
//! ## Two wire shapes
//!
//! `docs/20` §11.3 and `schemas/mapping_template.v1.json` declare one shape
//! (`structure` as an object keyed `"<dataset>→<form>"`, `items[]`, `form_set[]`,
//! `rulepack_seed`), while `docs/13` §11.1 shows another (`structure` as an
//! array, `entries[]`, `form_set` as a string, `rulepack` as `"<name>@<version>"`).
//! The generated test templates of `testdata/` use the **`docs/13` §11.1**
//! shape. This reader accepts **both** and reports which one it read; see
//! IMPLEMENTATION_NOTES.md D-83.
//!
//! ## Operation vocabulary
//!
//! The `ops` of an entry are read into the closed vocabulary of docs/21. Two
//! spellings that the generated templates use and docs/21 §3/§4 do not
//! (`cast.to = "integer"`, `parse_date.partial = "none"`) are normalised to the
//! canonical ones (`"int"`, and the parameter removed so that the default
//! `error` applies). The plan CRUCIBLE writes is always canonical; the template
//! is an input and is never rewritten. See IMPLEMENTATION_NOTES.md D-84.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::{ReasonCode, SourceOutcome, TriageClass};
use serde::{Deserialize, Serialize};

use crate::transform::ops::Op;

/// The schema tag.
pub const TEMPLATE_SCHEMA: &str = "crucible.mapping_template.v1";

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("template: {what}"))
}

/// A parse refusal that names the serde diagnostic. A template carries no PHI
/// (docs/20 §11.3), so the diagnostic can never expose a cell value.
fn broken_with(what: &str, error: &serde_json::Error) -> CrucibleError {
    let mut text = error.to_string();
    text.truncate(200);
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("template: {what}: {text}"))
}

/// Which wire shape the reader found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateShape {
    /// `docs/13` §11.1: `structure[]`, `entries[]`, `form_set` as a string.
    Docs13,
    /// `docs/20` §11.3: `structure` as an object, `items[]`, `form_set[]`.
    Docs20,
}

/// How one component of the structural key is derived.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StructureSource {
    /// A constant, e.g. `{ "constant": "SCR" }`.
    Constant {
        /// The value.
        constant: String,
    },
    /// One column, optionally through an enum table, e.g.
    /// `{ "column": "EVENTOID", "map_enum": "event_oid_to_event" }`.
    Column {
        /// The column, without the dataset prefix.
        column: String,
        /// The enum table, when the value is mapped.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        map_enum: Option<String>,
        /// The operations, in the `docs/20` §11.3 shape.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ops: Vec<Op>,
        /// The source columns of the `docs/20` §11.3 shape.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        source: Vec<String>,
    },
}

/// The `sequence` of a structure entry (docs/21 §0.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSequence {
    /// `event_group`, `form` or `item_group`.
    pub level: String,
    /// The source order key. Absent when the level does not repeat.
    #[serde(default)]
    pub order_by: Vec<String>,
    /// The design's order inside the level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_order: Option<String>,
}

/// One `structure` entry: which form a dataset feeds and how its structural key
/// is derived.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateStructure {
    /// The source dataset. Absent in the `docs/20` §11.3 shape, where it is the
    /// key of the `structure` object; the reader fills it in.
    #[serde(default)]
    pub dataset: String,
    /// The destination form; `target` is accepted as a synonym.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// `target`, when the template writes it instead of `form`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The item group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_group: Option<String>,
    /// The `union_tag` of the dataset (H-54).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub union_tag: Option<String>,
    /// The natural key of the dataset (H-124).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub natural_key: Vec<String>,
    /// Site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<StructureSource>,
    /// Subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<StructureSource>,
    /// Event group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_group: Option<StructureSource>,
    /// Event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<StructureSource>,
    /// The sequence rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<TemplateSequence>,
    /// Every declared sequence rule, in order (the `docs/20` shape writes
    /// `sequences[]`; the `docs/13` shape writes one `sequence`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<TemplateSequence>,
    /// The event date of an event-level entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_date: Option<TemplateEventDate>,
    /// When a derived event entry applies. The generated templates write it
    /// as prose; the reader keeps the text and the plan compiler resolves it
    /// against the closed conditions of `plan::model::EventWhen`
    /// (IMPLEMENTATION_NOTES.md D-163).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// The decision that approved the entry, when the template names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    /// The design change that adds the destination form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_change: Option<String>,
    /// The rows the pair reads, when it is not every row of the dataset
    /// (`decided_supplemental`, docs/23 §3.7, H-266).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_scope: Option<String>,
}

/// The event date of an event-level structure entry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateEventDate {
    /// The source columns.
    #[serde(default)]
    pub source: Vec<String>,
    /// The operations.
    #[serde(default)]
    pub ops: Vec<Op>,
    /// The rows the date is read from, as `column = 'value'`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
}

impl TemplateStructure {
    /// The destination form of the dataset.
    pub fn form_name(&self) -> Option<&str> {
        self.form.as_deref().or(self.target.as_deref())
    }
}

/// The `unit` of an entry (docs/20 §11.3).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateUnit {
    /// The source columns of the unit.
    #[serde(default)]
    pub source: Vec<String>,
    /// The operations.
    #[serde(default)]
    pub ops: Vec<Op>,
    /// The destination unit codelist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_codelist: Option<String>,
}

/// One mapping entry of the template.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateEntry {
    /// The entry identifier; synthesised from the source and the target when
    /// the template does not declare one (`docs/13` §11.1 shape).
    #[serde(default)]
    pub entry: String,
    /// The source.
    pub source: TemplateSource,
    /// The targets: one, or the parts of a `split` in output order (the
    /// generated templates write `target` as an array for a split).
    pub targets: Vec<TemplateTarget>,
    /// The operations, in the docs/21 vocabulary. Empty until
    /// [`MappingTemplate::bind`] has run, or when the entry is not applicable.
    #[serde(default)]
    pub ops: Vec<Op>,
    /// The operations exactly as the template writes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops_raw: Vec<serde_json::Value>,
    /// `true` when an operation declared `cast.scale = "source"`, which is not
    /// a scale of docs/21 §3 and is resolved against the destination field and
    /// the column's observed scale (IMPLEMENTATION_NOTES.md D-85).
    #[serde(default)]
    pub scale_from_source: bool,
    /// `true` when the chain left the closed vocabulary of docs/04 §2.11.
    #[serde(default)]
    pub ops_unparsed: bool,
    /// The unit component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<TemplateUnit>,
    /// A free note; never interpreted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The source of an entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSource {
    /// The dataset. Absent in the entries the generated templates write for a
    /// design item with no source; such an entry is not applicable.
    #[serde(default)]
    pub dataset: String,
    /// The column. Absent when the entry declares `columns` (a value and its
    /// unit, or the parts of a split).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// The columns, when the entry takes more than one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// Alternative names the column may carry (`docs/20` §11.3 `match`).
    #[serde(default, rename = "match", skip_serializing_if = "Vec::is_empty")]
    pub match_names: Vec<String>,
    /// The `item_oid` the source declares, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_oid: Option<String>,
    /// `true` when the entry declares no source column at all and the chain is
    /// a single `constant` (the generated templates write
    /// `{ "constant": true }`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub constant: bool,
}

impl TemplateSource {
    /// Every source column of the entry, in order.
    pub fn all_columns(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(column) = &self.column {
            out.push(column.clone());
        }
        for column in &self.columns {
            if !out.contains(column) {
                out.push(column.clone());
            }
        }
        out
    }

    /// The first source column, when there is one.
    pub fn first_column(&self) -> Option<&str> {
        self.column
            .as_deref()
            .or_else(|| self.columns.first().map(String::as_str))
    }
}

impl TemplateEntry {
    /// The first target; the destination of a mapping that is not a split.
    pub fn target(&self) -> Option<&TemplateTarget> {
        self.targets.first()
    }

    /// `true` when the entry maps one source onto several destination fields.
    pub fn is_split(&self) -> bool {
        self.targets.len() > 1
    }
}

/// The target of an entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateTarget {
    /// The form. Absent in the entries the generated templates write for a
    /// structural target (`{ "item": ..., "level": ... }`); such an entry is
    /// not a column mapping and is not applicable.
    #[serde(default)]
    pub form: String,
    /// The item group; absent in the `docs/13` §11.1 shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_group: Option<String>,
    /// The item.
    #[serde(default)]
    pub item: String,
    /// The structural level, when the target is a component of the structural
    /// key rather than an item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// `unit` when the entry supplies the unit component of an item rather
    /// than the item's value (the generated templates write it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// The `union_tag` the entry is restricted to, when it declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub union_tag: Option<String>,
}

/// A column the template declares as not mapped.
///
/// It is a **hint only**: the triage re-proves the class on 100 % of the rows
/// of each study, and a column that turns out `CLINICAL` is never excluded by
/// the template (docs/20 §11.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateExclusion {
    /// The dataset.
    pub dataset: String,
    /// The column.
    pub column: String,
    /// The `item_oid` the source declares, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_oid: Option<String>,
    /// Why.
    pub reason_code: ReasonCode,
    /// The triage class the template expects; re-proved on every study.
    pub triage: TriageClass,
    /// Where the column ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<SourceOutcome>,
    /// The declared deterministic function of a `REDUNDANT` column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<serde_json::Value>,
    /// The text of the loss-register entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss_register_text: Option<String>,
    /// The design change that carries the column, when it is `CLINICAL`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_change: Option<String>,
}

/// A union declared by the template (`docs/20` §11.3 `unions`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateUnion {
    /// The form.
    pub form: String,
    /// The datasets, at least two.
    pub sources: Vec<String>,
}

/// One codelist map (`docs/20` §11.3 `codelist_maps`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodelistMap {
    /// The item.
    pub item: String,
    /// Source value → destination code. Controlled terms only, never a
    /// free-text value seen in a study.
    pub map: BTreeMap<String, String>,
}

/// The evidence of a template (`docs/20` §11.3 `evidence`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateEvidence {
    /// The project the plan came from.
    pub project_id: String,
    /// The signed plan.
    pub plan_hash: String,
}

/// The template.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MappingTemplate {
    /// `crucible.mapping_template.v1`.
    pub schema: String,
    /// `<profile>/<name>`.
    pub template: String,
    /// The version.
    pub version: u32,
    /// The previous version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<String>,
    /// The source profile.
    pub source_profile: String,
    /// The form set; a string in the `docs/13` shape, an array in `docs/20`.
    #[serde(default)]
    pub form_set: Vec<String>,
    /// The rulepack, `"<name>@<version>"` (`docs/13` §11.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rulepack: Option<String>,
    /// The rulepack seed, a digest (`docs/20` §11.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rulepack_seed: Option<String>,
    /// The closed list of technical columns of the source profile (H-255).
    #[serde(default)]
    pub source_profile_technical_list: Vec<String>,
    /// The structure, one entry per dataset.
    #[serde(default)]
    pub structure: Vec<TemplateStructure>,
    /// The mapping entries.
    #[serde(default)]
    pub entries: Vec<TemplateEntry>,
    /// The enum tables.
    #[serde(default)]
    pub enums: BTreeMap<String, BTreeMap<String, String>>,
    /// The codelist maps.
    #[serde(default)]
    pub codelist_maps: Vec<CodelistMap>,
    /// The declared exclusions.
    #[serde(default)]
    pub not_mapped: Vec<TemplateExclusion>,
    /// The entries CRUCIBLE cannot apply, with the reason (D-86).
    #[serde(default)]
    pub inapplicable: Vec<InapplicableEntry>,
    /// The entries that supply the **unit component** of an item rather than
    /// its value; the builder attaches them to the mapping of the item.
    #[serde(default)]
    pub unit_components: Vec<TemplateEntry>,
    /// The unions.
    #[serde(default)]
    pub unions: Vec<TemplateUnion>,
    /// The design changes the template refers to.
    #[serde(default)]
    pub design_changes: Vec<serde_json::Value>,
    /// The evidence.
    #[serde(default)]
    pub evidence: Vec<TemplateEvidence>,
    /// The design additions seen in other studies; a hint, never applied.
    #[serde(default)]
    pub design_additions_seen: Vec<serde_json::Value>,
    /// The study bindings each study supplies at GATE 2; never stored here.
    #[serde(default)]
    pub study_bindings: Vec<String>,
    /// The design items the template declares **not mapped**, as
    /// `<form>.<item>`. The assignment never proposes a source column for one of
    /// them (IMPLEMENTATION_NOTES.md D-125).
    #[serde(default)]
    pub not_mapped_design_items: BTreeSet<String>,
    /// A free note; never interpreted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Which wire shape was read.
    #[serde(skip)]
    pub shape: Option<TemplateShape>,
}

impl MappingTemplate {
    /// Binds the template to a rulepack: the `rulepack` steps are translated
    /// into the closed operations they express, and every entry whose chain
    /// still leaves the vocabulary of docs/04 §2.11 is moved to
    /// [`MappingTemplate::inapplicable`].
    ///
    /// The template is never edited: an entry that cannot be applied is listed
    /// and its source columns go to scoring (IMPLEMENTATION_NOTES.md D-86).
    pub fn bind(&mut self, rulepack: &crate::transform::rulepack::Rulepack) {
        let mut entries = Vec::with_capacity(self.entries.len());
        let mut unit_components = Vec::with_capacity(self.unit_components.len());
        let mut inapplicable = Vec::new();
        for mut entry in std::mem::take(&mut self.entries)
            .into_iter()
            .chain(std::mem::take(&mut self.unit_components))
        {
            let is_unit = entry
                .targets
                .iter()
                .all(|target| target.component.as_deref() == Some("unit"));
            let mut raw = entry.ops_raw.clone();
            for item in raw.iter_mut() {
                if item.get("op").and_then(serde_json::Value::as_str) == Some("rulepack") {
                    if let Some(op) = translate_rulepack_step(item, rulepack) {
                        *item = serde_json::to_value(&op).unwrap_or(serde_json::Value::Null);
                    }
                }
            }
            match parse_ops(&serde_json::Value::Array(raw)) {
                Ok(ops) => {
                    entry.ops = ops;
                    entry.ops_unparsed = false;
                    if is_unit {
                        unit_components.push(entry);
                    } else {
                        entries.push(entry);
                    }
                }
                Err(_) => {
                    inapplicable.push(InapplicableEntry {
                        entry: entry.entry.clone(),
                        dataset: entry.source.dataset.clone(),
                        columns: entry.source.all_columns(),
                        form: entry.target().map(|t| t.form.clone()).unwrap_or_default(),
                        item: entry.target().map(|t| t.item.clone()).unwrap_or_default(),
                        reason: "the chain leaves the closed operation vocabulary of docs/04 section 2.11"
                            .to_string(),
                    });
                }
            }
        }
        self.entries = entries;
        self.unit_components = unit_components;
        self.inapplicable = inapplicable;
    }

    /// `<profile>/<name>@<version>`: the identifier a plan records in
    /// `template.id` (docs/20 §2).
    pub fn id(&self) -> String {
        format!("{}@{}", self.template, self.version)
    }

    /// The **first** structure entry of a dataset.
    pub fn structure_of(&self, dataset: &str) -> Option<&TemplateStructure> {
        self.structure.iter().find(|entry| entry.dataset == dataset)
    }

    /// Every structure entry of a dataset, in template order. A dataset may
    /// feed a form **and** an event (`DS→DS` and `DS→EOT event`).
    pub fn structures_of(&self, dataset: &str) -> Vec<&TemplateStructure> {
        self.structure
            .iter()
            .filter(|entry| entry.dataset == dataset)
            .collect()
    }

    /// The entries that declare an event **without** a dataset: their `when`
    /// condition names the datasets they read (`LOGS event`).
    pub fn derived_event_entries(&self) -> Vec<&TemplateStructure> {
        self.structure
            .iter()
            .filter(|entry| entry.dataset.is_empty())
            .filter(|entry| entry.form.is_none() && entry.item_group.is_none())
            .collect()
    }

    /// Is the entry an **event-level** entry? Its target is not a form of the
    /// design: it declares no `form` and no `item_group`.
    pub fn is_event_entry(entry: &TemplateStructure) -> bool {
        entry.form.is_none() && entry.item_group.is_none()
    }

    /// The entries of a dataset.
    pub fn entries_of(&self, dataset: &str) -> Vec<&TemplateEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.source.dataset == dataset)
            .collect()
    }

    /// The declared exclusion of a column.
    pub fn exclusion_of(&self, dataset: &str, column: &str) -> Option<&TemplateExclusion> {
        self.not_mapped
            .iter()
            .find(|entry| entry.dataset == dataset && entry.column == column)
    }

    /// The enum tables of the template merged with the rulepack's.
    pub fn enums_with(
        &self,
        base: &BTreeMap<String, BTreeMap<String, String>>,
    ) -> BTreeMap<String, BTreeMap<String, String>> {
        let mut out = base.clone();
        for (name, table) in &self.enums {
            out.insert(name.clone(), table.clone());
        }
        // The codelist maps of docs/20 §11.3 are per item; they are exposed
        // under a synthetic table name so that a chain can name them.
        for map in &self.codelist_maps {
            out.insert(format!("codelist_map/{}", map.item), map.map.clone());
        }
        out
    }
}

/// Normalises the `ops` of a template entry to the docs/21 vocabulary.
///
/// Two spellings the generated templates use and docs/21 does not are rewritten
/// (IMPLEMENTATION_NOTES.md D-84):
///
/// * `cast.to = "integer"` → `"int"` (docs/21 §3);
/// * `parse_date.partial = "none"` → the parameter is removed, so that the
///   default `error` applies (docs/21 §4).
pub fn normalize_ops(value: &serde_json::Value) -> serde_json::Value {
    let serde_json::Value::Array(items) = value else {
        return value.clone();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let serde_json::Value::Object(object) = item else {
            out.push(item.clone());
            continue;
        };
        let mut object = object.clone();
        let op = object
            .get("op")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        if op.as_deref() == Some("cast") {
            if object.get("to").and_then(serde_json::Value::as_str) == Some("integer") {
                object.insert(
                    "to".to_string(),
                    serde_json::Value::String("int".to_string()),
                );
            }
            if object.get("scale").and_then(serde_json::Value::as_str) == Some("source") {
                object.remove("scale");
            }
        }
        if op.as_deref() == Some("parse_date")
            && object.get("partial").and_then(serde_json::Value::as_str) == Some("none")
        {
            object.remove("partial");
        }
        out.push(serde_json::Value::Object(object));
    }
    serde_json::Value::Array(out)
}

/// `true` when any operation of the raw list declares `cast.scale = "source"`,
/// which is not a scale of docs/21 §3 (IMPLEMENTATION_NOTES.md D-85).
fn declares_scale_from_source(value: &serde_json::Value) -> bool {
    let serde_json::Value::Array(items) = value else {
        return false;
    };
    items.iter().any(|item| {
        item.get("op").and_then(serde_json::Value::as_str) == Some("cast")
            && item.get("scale").and_then(serde_json::Value::as_str) == Some("source")
    })
}

/// Rewrites the parameter spellings the generated templates use into the
/// docs/21 vocabulary (IMPLEMENTATION_NOTES.md D-84, D-85, D-87).
///
/// * `normalize_unit.analyte = "<name>"` → `{ "fixed": "<name>" }`;
/// * `normalize_unit.units = "units.toml"` → `"units"`;
/// * `null_map.sentinels` → `global` or the column key (`docs/20` §2 writes
///   `rulepack:sentinels/per_column/<column>`; the templates write
///   `sentinels.toml`);
/// * `{"op": "rulepack", "rule": "<id>"}` → the closed operation the rule
///   expresses, when the rule is a text rule that replaces the Unicode hyphens
///   with U+002D: `cast → text` with `hyphens = to_hyphen_minus` (docs/21 §3,
///   H-226). A `rulepack` step whose rule is not of that shape is **not**
///   translated and makes the entry not applicable.
pub fn normalize_params(value: &serde_json::Value) -> serde_json::Value {
    let serde_json::Value::Array(items) = value else {
        return value.clone();
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let serde_json::Value::Object(object) = item else {
            out.push(item.clone());
            continue;
        };
        let mut object = object.clone();
        let op = object
            .get("op")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        match op.as_deref() {
            Some("normalize_unit") => {
                if let Some(analyte) = object.get("analyte").and_then(serde_json::Value::as_str) {
                    object.insert(
                        "analyte".to_string(),
                        serde_json::json!({ "fixed": analyte }),
                    );
                }
                let units = object.get("units").and_then(serde_json::Value::as_str);
                if matches!(units, Some("units.toml") | Some("rulepack_seed.json#units")) {
                    object.insert(
                        "units".to_string(),
                        serde_json::Value::String("units".to_string()),
                    );
                }
            }
            Some("null_map") => {
                let sentinels = object
                    .get("sentinels")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("global")
                    .to_string();
                object.insert(
                    "sentinels".to_string(),
                    serde_json::Value::String(normalize_sentinels(&sentinels)),
                );
            }
            _ => {}
        }
        out.push(serde_json::Value::Object(object));
    }
    serde_json::Value::Array(out)
}

/// The sentinel-list key of a `null_map` (docs/20 §2, docs/21 §8).
pub fn normalize_sentinels(text: &str) -> String {
    if let Some(rest) = text.strip_prefix("rulepack:sentinels/per_column/") {
        return rest.to_string();
    }
    if let Some(rest) = text.strip_prefix("rulepack:sentinels/") {
        return if rest == "global" {
            "global".to_string()
        } else {
            rest.to_string()
        };
    }
    match text {
        "sentinels.toml" | "global" | "" => "global".to_string(),
        other => other.to_string(),
    }
}

/// Translates a `{"op": "rulepack", "rule": "<id>"}` step into the closed
/// operation it expresses, or `None` when the rule is not translatable.
///
/// The 17 operations of docs/04 §2.11 are a closed list and `rulepack` is not
/// one of them. The one shape the generated templates use is the text rule
/// `ascii-hyphen` (docs/13 §3), whose `replace.with` is U+002D over the
/// Unicode hyphens; that is exactly `cast → text` with
/// `hyphens = to_hyphen_minus` (docs/21 §3, H-226).
pub fn translate_rulepack_step(
    item: &serde_json::Value,
    rulepack: &crate::transform::rulepack::Rulepack,
) -> Option<Op> {
    let id = item.get("rule").and_then(serde_json::Value::as_str)?;
    let rule = rulepack.rule(id)?;
    if rule.class != crate::transform::rulepack::RuleClass::Text {
        return None;
    }
    let replace = rule.replace.as_ref()?;
    if replace.with != "-" {
        return None;
    }
    Some(Op::Cast {
        to: crate::transform::ops::CastTo::Text,
        scale: None,
        time_unit: None,
        rounding: None,
        decimal_sep: None,
        group_sep: None,
        true_values: None,
        false_values: None,
        hyphens: Some(crate::transform::ops::Hyphens::ToHyphenMinus),
        utc: None,
        format: None,
        seconds: None,
    })
}

fn parse_ops(value: &serde_json::Value) -> Result<Vec<Op>> {
    let normalized = normalize_ops(&normalize_params(value));
    // `format` is not a parameter of `cast` in docs/21 §3: the only spelling
    // CRUCIBLE accepts is the `HH:mm` of `to = time` (docs/21 §2.3), which is
    // the canonical form of the operation and is therefore not carried in the
    // plan (IMPLEMENTATION_NOTES.md D-98).
    if let serde_json::Value::Array(items) = &normalized {
        for item in items {
            if item.get("op").and_then(serde_json::Value::as_str) != Some("cast") {
                continue;
            }
            let to = item.get("to").and_then(serde_json::Value::as_str);
            match (to, item.get("format").and_then(serde_json::Value::as_str)) {
                (Some("time"), None) | (Some("time"), Some("HH:mm")) => {}
                (_, Some(_)) => {
                    return Err(broken(
                        "a cast declares a format outside the docs/21 vocabulary",
                    ))
                }
                (_, None) => {}
            }
        }
    }
    serde_json::from_value(normalized)
        .map_err(|_| broken("an entry's ops are not in the docs/21 vocabulary"))
}

/// One entry of the template that CRUCIBLE cannot apply.
///
/// The operations of docs/04 §2.11 are a **closed list** and docs/20 §2 says
/// every parameter outside it is refused. An entry whose chain leaves the
/// vocabulary is therefore **not applicable**: its source columns go to
/// scoring and then to the triage, and the reason is listed so that sign-off 1
/// can see it. CRUCIBLE never edits the template (IMPLEMENTATION_NOTES.md
/// D-86).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InapplicableEntry {
    /// The entry identifier, when the template declares one.
    pub entry: String,
    /// The dataset.
    pub dataset: String,
    /// The source columns.
    pub columns: Vec<String>,
    /// The destination form.
    pub form: String,
    /// The destination item.
    pub item: String,
    /// Why the entry is not applicable; never a value of A or V.
    pub reason: String,
}

fn shape_of(raw: &serde_json::Value) -> TemplateShape {
    if raw.get("entries").is_some()
        || raw
            .get("structure")
            .is_some_and(serde_json::Value::is_array)
    {
        TemplateShape::Docs13
    } else {
        TemplateShape::Docs20
    }
}

/// Reads a template from its JSON text.
pub fn from_json(text: &str) -> Result<MappingTemplate> {
    let raw: serde_json::Value =
        serde_json::from_str(text).map_err(|_| broken("the document is not JSON"))?;
    let shape = shape_of(&raw);
    let object = raw
        .as_object()
        .ok_or_else(|| broken("the document is not an object"))?;

    let string_of = |key: &str| -> Option<String> {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    let array_of_strings = |key: &str| -> Vec<String> {
        match object.get(key) {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect(),
            Some(serde_json::Value::String(text)) => vec![text.clone()],
            _ => Vec::new(),
        }
    };

    let schema = string_of("schema").unwrap_or_default();
    if schema != TEMPLATE_SCHEMA {
        return Err(broken("the schema tag"));
    }

    // The structure: an array (`docs/13`) or an object keyed `<dataset>→<form>`
    // (`docs/20`).
    let mut structure: Vec<TemplateStructure> = Vec::new();
    match object.get("structure") {
        Some(serde_json::Value::Array(items)) => {
            for item in items {
                let entry: TemplateStructure =
                    serde_json::from_value(normalize_structure(item.clone()))
                        .map_err(|error| broken_with("a structure entry", &error))?;
                structure.push(entry);
            }
        }
        Some(serde_json::Value::Object(map)) => {
            for (key, item) in map {
                let mut entry: TemplateStructure =
                    serde_json::from_value(normalize_structure(item.clone()))
                        .map_err(|error| broken_with("a structure entry", &error))?;
                // The key is `<dataset>→<target>`; the arrow may be U+2192 or
                // the ASCII `->`. A key **without** an arrow names an entry
                // that reads several datasets through its `when` condition
                // (`LOGS event`), so it has no dataset.
                match split_pair(key) {
                    (dataset, target) if !target.is_empty() => {
                        entry.dataset = dataset;
                        // `SV→event` and `DS→EOT event` declare an event, not
                        // a form: the target is kept in `target` and `form`
                        // stays empty.
                        if !is_event_target(&target) && entry.form.is_none() {
                            entry.form = Some(target);
                        } else if is_event_target(&target) && entry.target.is_none() {
                            entry.target = Some(target);
                        }
                    }
                    (name, _) => {
                        entry.dataset = String::new();
                        if entry.target.is_none() {
                            entry.target = Some(name);
                        }
                    }
                }
                structure.push(entry);
            }
        }
        _ => {}
    }

    // The entries: `entries` (`docs/13`) or `items` (`docs/20`).
    let mut entries: Vec<TemplateEntry> = Vec::new();
    let mut inapplicable_entries: Vec<InapplicableEntry> = Vec::new();
    let mut unit_components: Vec<TemplateEntry> = Vec::new();
    let raw_entries = object
        .get("entries")
        .or_else(|| object.get("items"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    for item in raw_entries {
        // `split_instant` is a template shorthand: the entry becomes one entry
        // per part, each with its own closed chain (D-122).
        let parts = item
            .get("ops")
            .and_then(serde_json::Value::as_array)
            .and_then(|raw_ops| {
                let targets: Vec<TemplateTarget> = match item.get("target") {
                    Some(serde_json::Value::Array(items)) => items
                        .iter()
                        .filter_map(|target| serde_json::from_value(target.clone()).ok())
                        .collect(),
                    Some(other) => serde_json::from_value(other.clone())
                        .map(|target: TemplateTarget| vec![target])
                        .unwrap_or_default(),
                    None => Vec::new(),
                };
                expand_split_instant(raw_ops, &targets)
            });
        let mut expanded: Vec<serde_json::Value> = Vec::new();
        if let Some(parts) = parts {
            let targets = item
                .get("target")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            for (part, target) in parts.into_iter().zip(targets) {
                let mut copy = item.clone();
                if let Some(object) = copy.as_object_mut() {
                    object.insert("target".to_string(), target);
                    object.insert("ops".to_string(), serde_json::Value::Array(part));
                }
                expanded.push(copy);
            }
        } else {
            expanded.push(item);
        }
        for entry_item in expanded {
            match parse_entry(&entry_item)? {
                Ok(entry) => {
                    if entry
                        .targets
                        .iter()
                        .all(|target| target.component.as_deref() == Some("unit"))
                    {
                        unit_components.push(entry);
                    } else {
                        entries.push(entry);
                    }
                }
                Err(inapplicable) => inapplicable_entries.push(inapplicable),
            }
        }
    }

    // The exclusions: `not_mapped` (`docs/13`) or `approved_exclusions`
    // (`docs/20`).
    let mut not_mapped: Vec<TemplateExclusion> = Vec::new();
    let raw_exclusions = object
        .get("not_mapped")
        .or_else(|| object.get("approved_exclusions"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    for item in raw_exclusions {
        not_mapped.push(parse_exclusion(&item)?);
    }

    let enums = match object.get("enums") {
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|_| broken("the enums are not a table of tables"))?,
        None => BTreeMap::new(),
    };
    let codelist_maps = match object.get("codelist_maps") {
        Some(value) => parse_codelist_maps(value, &enums)?,
        None => Vec::new(),
    };
    let unions = match object.get("unions") {
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| broken("the unions"))?,
        None => Vec::new(),
    };
    let evidence = match object.get("evidence") {
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| broken("the evidence"))?,
        None => Vec::new(),
    };
    let design_changes = object
        .get("design_changes")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let design_additions_seen = object
        .get("design_additions_seen")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let not_mapped_design_items: BTreeSet<String> = object
        .get("not_mapped_design_items")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    Ok(MappingTemplate {
        schema,
        template: string_of("template").unwrap_or_default(),
        version: object
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1) as u32,
        predecessor: string_of("predecessor"),
        source_profile: string_of("source_profile").unwrap_or_default(),
        form_set: array_of_strings("form_set"),
        rulepack: string_of("rulepack"),
        rulepack_seed: string_of("rulepack_seed"),
        source_profile_technical_list: array_of_strings("source_profile_technical_list"),
        structure,
        entries,
        enums,
        codelist_maps,
        not_mapped,
        inapplicable: inapplicable_entries,
        unit_components,
        unions,
        evidence,
        design_changes,
        design_additions_seen,
        study_bindings: array_of_strings("study_bindings"),
        not_mapped_design_items,
        note: string_of("note"),
        shape: Some(shape),
    })
}

/// The enum tables a study's `study_bindings.json` supplies.
///
/// The file names, per study, the tables the template declares in
/// `study_bindings`: `visit_to_event` (legacy event OID to event),
/// `visit_name_to_event` (pilot visit name to event) and `site_time_zones`.
/// Only the two lookup tables become enum tables; a table the file does not
/// carry is simply absent and the plan that needs it does not compile.
pub fn study_binding_tables(path: &Path) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("template: study_bindings.json")
    })?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("template: study_bindings.json")
    })?;
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for name in ["visit_to_event", "visit_name_to_event"] {
        let Some(rows) = value.get(name).and_then(serde_json::Value::as_array) else {
            continue;
        };
        let mut table = BTreeMap::new();
        for row in rows {
            let key = match name {
                "visit_to_event" => row
                    .get("legacy_event_oid")
                    .and_then(serde_json::Value::as_str),
                _ => row.get("pilot_visit").and_then(serde_json::Value::as_str),
            };
            let event = row.get("event").and_then(serde_json::Value::as_str);
            if let (Some(key), Some(event)) = (key, event) {
                table.insert(key.to_string(), event.to_string());
            }
        }
        out.insert(name.to_string(), table);
    }
    // The legacy event oid of a visit name, from the rows of `visit_to_event`,
    // which carry both: a form row whose dataset has a visit **name** instead
    // of an `EVENTOID` is placed in the instance of that visit
    // (IMPLEMENTATION_NOTES.md D-164).
    if let Some(rows) = value
        .get("visit_to_event")
        .and_then(serde_json::Value::as_array)
    {
        let mut table = BTreeMap::new();
        for row in rows {
            let name = row.get("pilot_visit").and_then(serde_json::Value::as_str);
            let oid = row
                .get("legacy_event_oid")
                .and_then(serde_json::Value::as_str);
            if let (Some(name), Some(oid)) = (name, oid) {
                table.insert(name.to_string(), oid.to_string());
            }
        }
        out.insert("visit_name_to_legacy_oid".to_string(), table);
    }
    Ok(out)
}

/// Is the target of a structure key an **event** (`event`, `EOT event`)?
fn is_event_target(target: &str) -> bool {
    let lowered = target.to_ascii_lowercase();
    lowered == "event" || lowered.ends_with(" event")
}

/// The site zones a study declares in its bindings (`site_time_zones`, docs/23
/// §2.1): `site -> IANA zone`, for `parse_timestamp` with `zone = site`
/// (H-258). An empty map when the bindings declare none.
pub fn site_zones_of(path: &Path) -> Result<BTreeMap<String, String>> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("template: study_bindings.json")
    })?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("template: study_bindings.json")
    })?;
    let mut out = BTreeMap::new();
    if let Some(map) = value
        .get("site_time_zones")
        .and_then(serde_json::Value::as_object)
    {
        for (site, zone) in map {
            if let Some(zone) = zone.as_str() {
                if !zone.trim().is_empty() {
                    out.insert(site.clone(), zone.trim().to_string());
                }
            }
        }
    }
    Ok(out)
}

/// `<dataset>→<form>`, with U+2192 or the ASCII `->`.
fn split_pair(key: &str) -> (String, String) {
    if let Some((left, right)) = key.split_once('\u{2192}') {
        return (left.trim().to_string(), right.trim().to_string());
    }
    if let Some((left, right)) = key.split_once("->") {
        return (left.trim().to_string(), right.trim().to_string());
    }
    (key.trim().to_string(), String::new())
}

/// Rewrites the `docs/20` structure components into the reader's shape.
fn normalize_structure(value: serde_json::Value) -> serde_json::Value {
    let serde_json::Value::Object(mut object) = value else {
        return value;
    };
    for key in ["site", "subject", "event_group", "event"] {
        let Some(component) = object.get(key).cloned() else {
            continue;
        };
        let serde_json::Value::Object(component) = component else {
            continue;
        };
        // `{ "source": ["VS.SITEID"], "ops": [...] }` → `{ "column": "SITEID", "ops": [...] }`
        if component.contains_key("source") && !component.contains_key("column") {
            let mut rewritten = component.clone();
            let sources = component
                .get("source")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            let first = sources
                .first()
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_string();
            rewritten.insert("column".to_string(), serde_json::Value::String(first));
            object.insert(key.to_string(), serde_json::Value::Object(rewritten));
        }
    }
    // `sequences[]` of docs/20 §2 → the single `sequence` of docs/13 §11.1
    // **and** the whole list, which the plan needs for the event group level.
    if !object.contains_key("sequence") {
        if let Some(sequences) = object
            .get("sequences")
            .and_then(serde_json::Value::as_array)
        {
            if let Some(first) = sequences.first() {
                object.insert("sequence".to_string(), first.clone());
            }
        }
    }
    // The event date of an event-level entry: `{ "source": [...], "ops": [...] }`
    // is read as it is written; a `null` date stays absent.
    if let Some(serde_json::Value::Null) = object.get("event_date") {
        object.remove("event_date");
    }
    serde_json::Value::Object(object)
}

/// Reads the codelist maps of a template.
///
/// `docs/20` §11.3 writes `{ "item": ..., "map": { ... } }`; the generated
/// templates write `{ "item": ..., "source": ..., "table": "<enum table>" }`,
/// which names a table of the template's own `enums`. Both are read; the second
/// is resolved against `enums` so that the reader always holds a map.
fn parse_codelist_maps(
    value: &serde_json::Value,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<Vec<CodelistMap>> {
    let items = value
        .as_array()
        .ok_or_else(|| broken("the codelist maps are not an array"))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let object = item
            .as_object()
            .ok_or_else(|| broken("a codelist map is not an object"))?;
        let name = object
            .get("item")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let map: BTreeMap<String, String> = if let Some(map) = object.get("map") {
            serde_json::from_value(map.clone()).map_err(|_| broken("a codelist map's map"))?
        } else if let Some(table) = object.get("table").and_then(serde_json::Value::as_str) {
            enums.get(table).cloned().unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        out.push(CodelistMap { item: name, map });
    }
    Ok(out)
}

/// `split_instant` (the A_control template): a **template shorthand**, not one of
/// the 17 operations of docs/21 section 1. It names the parts an INSTANT is
/// written to, one per destination field, in the order of `into`.
///
/// The shorthand is expanded here into the closed vocabulary, so that the plan
/// never carries an operation outside it (IMPLEMENTATION_NOTES.md D-122):
///
/// | part | closed operations appended to the chain |
/// | --- | --- |
/// | `date` | `cast to date` (the calendar date in the instant's own offset) |
/// | `time_hh_mm` | `cast to time` with `format = HH:mm`; `seconds` comes from the shorthand and defaults to `error` (docs/21 section 3, H-257) |
///
/// The prefix of the chain (how the INSTANT is produced) is shared by every
/// part. An unknown part name is refused: the entry becomes inapplicable and is
/// listed, never silently dropped.
fn expand_split_instant(
    raw_ops: &[serde_json::Value],
    targets: &[TemplateTarget],
) -> Option<Vec<Vec<serde_json::Value>>> {
    let position = raw_ops
        .iter()
        .position(|op| op.get("op").and_then(serde_json::Value::as_str) == Some("split_instant"))?;
    let into: Vec<String> = raw_ops[position]
        .get("into")
        .and_then(serde_json::Value::as_array)?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_string)
        .collect();
    if into.len() != targets.len() || into.is_empty() {
        return None;
    }
    let mut prefix: Vec<serde_json::Value> = raw_ops[..position].to_vec();
    prefix.extend(raw_ops[position + 1..].iter().cloned());
    // `seconds` of the shorthand becomes `seconds` of `cast to time`
    // (docs/21 section 3, H-257); without it the default is `error`.
    let seconds = raw_ops[position]
        .get("seconds")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("error");
    let mut out = Vec::with_capacity(into.len());
    for part in &into {
        let tail = match part.as_str() {
            "date" => serde_json::json!({ "op": "cast", "to": "date" }),
            "time_hh_mm" => serde_json::json!({
                "op": "cast",
                "to": "time",
                "format": "HH:mm",
                "seconds": seconds,
            }),
            _ => return None,
        };
        let mut chain = prefix.clone();
        chain.push(tail);
        out.push(chain);
    }
    Some(out)
}

fn parse_entry(
    item: &serde_json::Value,
) -> Result<std::result::Result<TemplateEntry, InapplicableEntry>> {
    let object = item
        .as_object()
        .ok_or_else(|| broken("an entry is not an object"))?;
    let source_value = object
        .get("source")
        .ok_or_else(|| broken("an entry has no source"))?;
    let source: TemplateSource = serde_json::from_value(source_value.clone())
        .map_err(|error| broken_with("an entry's source", &error))?;
    let target_value = object
        .get("target")
        .ok_or_else(|| broken("an entry has no target"))?;
    // `target` is an object, or an array for a `split` (one source onto several
    // destination fields, docs/04 §2.2, IMPLEMENTATION_NOTES.md Q-59).
    let mut targets: Vec<TemplateTarget> = match target_value {
        serde_json::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(
                    serde_json::from_value(item.clone())
                        .map_err(|error| broken_with("an entry's target", &error))?,
                );
            }
            out
        }
        other => vec![serde_json::from_value(other.clone())
            .map_err(|error| broken_with("an entry's target", &error))?],
    };
    // A constant entry names the pair it belongs to through `union_tag` (H-54,
    // IMPLEMENTATION_NOTES.md D-123). The generated templates write it twice:
    // inside `target` (b_poor_generic_odm.json) and beside it on the entry
    // (C_massive mapping_template.json). `target.union_tag` wins when both are
    // present; a top-level one fills the targets that do not carry their own.
    if let Some(tag) = object
        .get("union_tag")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
    {
        for target in &mut targets {
            if target.union_tag.is_none() {
                target.union_tag = Some(tag.clone());
            }
        }
    }
    let target = targets.first().cloned().unwrap_or_default();
    let entry_id = object
        .get("entry")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "{}:{}->{}:{}",
                source.dataset,
                source.all_columns().join("+"),
                target.form,
                target.item
            )
        });
    // An entry that names no source column in a dataset, or no destination
    // item, is not a column mapping: it is listed and not applied. A declared
    // constant is the exception: it maps with no source column at all.
    let constant = source.constant;
    if !constant && (source.dataset.is_empty() || source.all_columns().is_empty()) {
        return Ok(Err(InapplicableEntry {
            entry: entry_id,
            dataset: source.dataset.clone(),
            columns: source.all_columns(),
            form: target.form.clone(),
            item: target.item.clone(),
            reason: "the entry names no source column in a dataset of the extract".to_string(),
        }));
    }
    if targets
        .iter()
        .any(|target| target.form.is_empty() || target.item.is_empty())
    {
        return Ok(Err(InapplicableEntry {
            entry: entry_id,
            dataset: source.dataset.clone(),
            columns: source.all_columns(),
            form: target.form.clone(),
            item: target.item.clone(),
            reason: "the entry names no destination item of a form".to_string(),
        }));
    }
    let raw_ops = object
        .get("ops")
        .cloned()
        .unwrap_or(serde_json::Value::Array(Vec::new()));
    let scale_from_source = declares_scale_from_source(&raw_ops);
    let ops_raw: Vec<serde_json::Value> = raw_ops.as_array().cloned().unwrap_or_default();
    // The chain is parsed leniently here; `bind` finalises it against the
    // rulepack and moves what cannot be applied to `inapplicable`.
    let (ops, ops_unparsed) = match parse_ops(&raw_ops) {
        Ok(ops) => (ops, false),
        Err(_) => (Vec::new(), true),
    };
    let unit = match object.get("unit") {
        Some(value) if !value.is_null() => {
            let mut unit: TemplateUnit =
                serde_json::from_value(value.clone()).map_err(|_| broken("an entry's unit"))?;
            let raw_unit_ops = value
                .get("ops")
                .cloned()
                .unwrap_or(serde_json::Value::Array(Vec::new()));
            unit.ops = parse_ops(&raw_unit_ops).unwrap_or_default();
            Some(unit)
        }
        _ => None,
    };
    Ok(Ok(TemplateEntry {
        entry: entry_id,
        source,
        targets,
        ops,
        ops_raw,
        scale_from_source,
        ops_unparsed,
        unit,
        note: object
            .get("note")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    }))
}

fn parse_exclusion(item: &serde_json::Value) -> Result<TemplateExclusion> {
    let object = item
        .as_object()
        .ok_or_else(|| broken("an exclusion is not an object"))?;
    // `docs/20` §11.3 nests the source in `source: {dataset, column}`;
    // `docs/13` §11.1 puts `dataset` and `column` at the top level.
    let (dataset, column) = match object.get("source") {
        Some(source) if source.is_object() => (
            source
                .get("dataset")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            source
                .get("column")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        _ => (
            object
                .get("dataset")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            object
                .get("column")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
    };
    let reason_code: ReasonCode = serde_json::from_value(
        object
            .get("reason_code")
            .cloned()
            .unwrap_or(serde_json::Value::String("NO_TARGET_ITEM".to_string())),
    )
    .map_err(|_| broken("an exclusion's reason_code"))?;
    let triage: TriageClass = serde_json::from_value(
        object
            .get("triage")
            .cloned()
            .ok_or_else(|| broken("an exclusion has no triage class"))?,
    )
    .map_err(|_| broken("an exclusion's triage class"))?;
    let outcome = match object.get("outcome") {
        Some(value) if !value.is_null() => Some(
            serde_json::from_value(value.clone()).map_err(|_| broken("an exclusion's outcome"))?,
        ),
        _ => None,
    };
    Ok(TemplateExclusion {
        dataset,
        column,
        item_oid: object
            .get("item_oid")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        reason_code,
        triage,
        outcome,
        function: object.get("function").cloned(),
        loss_register_text: object
            .get("loss_register_text")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        design_change: object
            .get("design_change")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    })
}

/// Reads a template from a file.
pub fn load(path: &Path) -> Result<MappingTemplate> {
    let text = std::fs::read_to_string(path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("template: the file"))?;
    from_json(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_two_spellings_of_the_generated_templates_are_normalised() {
        let ops = json!([
            { "op": "trim" },
            { "op": "cast", "to": "integer" },
            { "op": "parse_date", "rules": ["date-iso"], "partial": "none" },
            { "op": "parse_date", "rules": ["date-un"], "partial": "un" }
        ]);
        let parsed = parse_ops(&ops).expect("the ops parse");
        assert_eq!(parsed.len(), 4);
        assert!(matches!(
            &parsed[1],
            Op::Cast {
                to: crate::transform::ops::CastTo::Int,
                ..
            }
        ));
        assert!(matches!(&parsed[2], Op::ParseDate { partial: None, .. }));
        assert!(matches!(
            &parsed[3],
            Op::ParseDate {
                partial: Some(crate::transform::ops::Partial::Un),
                ..
            }
        ));
    }

    #[test]
    fn a_docs13_template_is_read() {
        let text = json!({
            "schema": "crucible.mapping_template.v1",
            "template": "generic_odm/b-poor-xp301",
            "version": 1,
            "source_profile": "generic_odm",
            "form_set": "xp301-v-vault",
            "rulepack": "b_poor@1",
            "source_profile_technical_list": ["RECORDID", "ACCSNUM"],
            "structure": [
                { "dataset": "DM", "form": "DM", "item_group": "DM",
                  "event": { "constant": "SCR" } },
                { "dataset": "VS", "form": "VS", "item_group": "VS",
                  "event": { "column": "EVENTOID", "map_enum": "event_oid_to_event" },
                  "sequence": { "level": "item_group", "order_by": ["VSDAT"] } }
            ],
            "entries": [
                { "source": { "dataset": "DM", "column": "AGE" },
                  "target": { "form": "DM", "item": "AGE" },
                  "ops": [ { "op": "trim" }, { "op": "cast", "to": "integer" } ] }
            ],
            "enums": { "event_oid_to_event": { "VISIT1": "SCR" } },
            "not_mapped": [
                { "dataset": "CM", "column": "CMDOSTXT",
                  "reason_code": "NO_TARGET_ITEM", "triage": "EMPTY",
                  "outcome": "NO_INFORMATION" }
            ]
        })
        .to_string();
        let template = from_json(&text).expect("the template parses");
        assert_eq!(template.shape, Some(TemplateShape::Docs13));
        assert_eq!(template.form_set, vec!["xp301-v-vault".to_string()]);
        assert_eq!(template.structure.len(), 2);
        assert_eq!(template.structure[1].form_name(), Some("VS"));
        assert_eq!(template.entries.len(), 1);
        assert_eq!(template.entries[0].entry, "DM:AGE->DM:AGE");
        assert_eq!(template.not_mapped.len(), 1);
        assert_eq!(template.not_mapped[0].triage, TriageClass::Empty);
        assert!(template.enums.contains_key("event_oid_to_event"));
    }

    #[test]
    fn a_docs20_template_is_read() {
        let text = json!({
            "schema": "crucible.mapping_template.v1",
            "template": "generic_odm/generic",
            "version": 2,
            "predecessor": null,
            "source_profile": "generic_odm",
            "form_set": ["cdash-core"],
            "rulepack_seed": "b3:AAAA",
            "structure": {
                "VS\u{2192}VS": {
                    "site": { "source": ["VS.SITEID"], "ops": [ { "op": "trim" } ] },
                    "subject": { "source": ["VS.SUBJID"], "ops": [ { "op": "trim" } ] },
                    "event": { "source": ["VS.EVENTOID"],
                               "ops": [ { "op": "map_enum", "table": "visit_to_event" } ] },
                    "sequences": [ { "level": "item_group", "order_by": ["VS.VSDAT"] } ]
                }
            },
            "study_bindings": ["visit_to_event"],
            "items": [
                { "entry": "vs-weight",
                  "source": { "dataset": "VS", "column": "WEIGHT", "match": ["WEIGHTKG"] },
                  "target": { "form": "VS", "item_group": "VS", "item": "WEIGHT" },
                  "ops": [ { "op": "cast", "to": "decimal", "scale": 1,
                             "rounding": "HALF_EVEN" } ] }
            ],
            "unions": [ { "form": "LB", "sources": ["LB", "LBLOC"] } ],
            "codelist_maps": [ { "item": "SEX", "map": { "Male": "M" } } ],
            "approved_exclusions": [
                { "source": { "dataset": "DM", "column": "AGE" },
                  "reason_code": "NO_TARGET_ITEM", "triage": "REDUNDANT",
                  "function": "copy(DM.BRTHDAT)",
                  "loss_register_text": "derived from the birth date" }
            ],
            "design_additions_seen": [],
            "evidence": [ { "project_id": "prj_a", "plan_hash": "b3:BBBB" } ]
        })
        .to_string();
        let template = from_json(&text).expect("the template parses");
        assert_eq!(template.shape, Some(TemplateShape::Docs20));
        assert_eq!(template.structure.len(), 1);
        assert_eq!(template.structure[0].dataset, "VS");
        assert_eq!(template.structure[0].form_name(), Some("VS"));
        assert!(template.structure[0].sequence.is_some());
        assert_eq!(template.entries.len(), 1);
        assert_eq!(template.entries[0].entry, "vs-weight");
        assert_eq!(
            template.entries[0].target().map(|t| t.item.as_str()),
            Some("WEIGHT")
        );
        assert_eq!(template.unions.len(), 1);
        assert_eq!(template.not_mapped.len(), 1);
        assert_eq!(template.not_mapped[0].column, "AGE");
        assert_eq!(template.codelist_maps.len(), 1);
    }

    #[test]
    fn a_constant_entry_names_its_union_side_on_the_entry_or_in_the_target() {
        let text = json!({
            "schema": "crucible.mapping_template.v1",
            "template": "generic_odm/generic",
            "version": 3,
            "predecessor": null,
            "source_profile": "generic_odm",
            "form_set": ["cdash-core"],
            "rulepack_seed": "b3:AAAA",
            "structure": {},
            "study_bindings": [],
            "items": [
                { "entry": "LB.LBSRC", "source": { "constant": true },
                  "target": { "form": "LB", "item_group": "LB", "item": "LBSRC" },
                  "union_tag": "LB",
                  "ops": [ { "op": "constant", "value": { "kind": "text", "v": "CENTRAL" } } ] },
                { "entry": "LBLOC.LBSRC", "source": { "constant": true },
                  "target": { "form": "LB", "item_group": "LB", "item": "LBSRC",
                              "union_tag": "LBLOC" },
                  "ops": [ { "op": "constant", "value": { "kind": "text", "v": "LOCAL" } } ] }
            ],
            "unions": [],
            "codelist_maps": [],
            "approved_exclusions": [],
            "design_additions_seen": [],
            "evidence": []
        })
        .to_string();
        let template = from_json(&text).expect("the template parses");
        assert_eq!(template.entries.len(), 2);
        // The tag beside `target` (the C_massive template) and the one inside it
        // (b_poor_generic_odm.json) both name the pair the constant belongs to.
        assert_eq!(
            template.entries[0]
                .target()
                .and_then(|target| target.union_tag.as_deref()),
            Some("LB")
        );
        assert_eq!(
            template.entries[1]
                .target()
                .and_then(|target| target.union_tag.as_deref()),
            Some("LBLOC")
        );
    }

    #[test]
    fn a_wrong_schema_tag_is_refused() {
        let text = json!({ "schema": "crucible.other.v1" }).to_string();
        assert!(from_json(&text).is_err());
    }

    #[test]
    fn an_operation_outside_the_vocabulary_is_refused() {
        let ops = json!([{ "op": "teleport" }]);
        assert!(parse_ops(&ops).is_err());
    }
}
