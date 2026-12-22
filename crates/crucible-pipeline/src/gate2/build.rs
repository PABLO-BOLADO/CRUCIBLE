//! GATE 2: the proposal of the plan (docs/04 §2.0-§2.17, docs/20 §2).
//!
//! The order is the one H-227 fixes:
//!
//! 1. the **mapping template** of the source profile proposes, and the hard
//!    gates of docs/04 §2.5 still apply on this study's profile;
//! 2. **scoring** (docs/04 §2.5-§2.6) proposes what the template does not
//!    cover;
//! 3. every column with no destination goes to the **triage** (docs/23 §3.5).
//!
//! A chain whose coverage is below `rule_coverage_min_bp` is **refused**
//! (docs/15 §4 test 11) and its column goes to the triage, so that no data is
//! lost and the refusal is visible. Nothing here writes to the design.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::canonical::RawValue;
use crucible_core::config::Semantics;
use crucible_core::contract::StudyDesign;
use crucible_core::error::Result;
use crucible_core::hash::Hash;
use crucible_core::taxonomy::{Disposition, MappingStatus, ReasonCode, SourceOutcome};

use crate::extract::{ExtractManifest, ObjectManifest};
use crate::gate2::assign::{assign, Candidate, ColumnCandidates};
use crate::gate2::propose::{self, Chain};
use crate::gate2::read::{self, ColumnSummary, ObjectSummary};
use crate::gate2::scoring::{score, ColumnProfile, FieldProfile, Score};
use crate::gate2::template::{MappingTemplate, TemplateEntry, TemplateStructure};
use crate::gate2::triage::{self, DeclaredFunction, Triage, TriageRow};
use crate::plan::contract::{ContractField, ContractObject, ContractView};
use crate::plan::model::{
    Dropped, Idempotency, IdempotencyMode, Mapping, MappingForm, Plan, PlanInputs, PlanObject,
    PlanPair, PlanSource, Predicted, SequenceRule, Structure, StructureComponent, TemplateRef,
};
use crate::plan::view;
use crate::transform::ops::{Context, Op, Tables};
use crate::transform::rulepack::Rulepack;

/// The enum table that maps an event of the design to its event group
/// (IMPLEMENTATION_NOTES.md D-106).
pub const DESIGN_EVENT_TO_GROUP: &str = "design_event_to_group";

/// One column of clinical information with no item in the design: the input of
/// the design change of H-249 (docs/23 §3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    /// `"<dataset>.<column>"`.
    pub source: String,
    /// The dataset.
    pub dataset: String,
    /// The column in the source.
    pub column: String,
    /// The keyed digest of the content (docs/02 §A.6).
    pub content_digest: String,
}

/// Settles the new items one dataset added from `from` on, once every
/// structure entry of the dataset was read: a column that some form of the
/// dataset maps is not a new item, and a column no form maps is one new item,
/// not one per form (finding F-6: a dataset that feeds a form and its
/// supplemental form, H-265).
fn settle_new_items(new_items: &mut Vec<NewItem>, from: usize, mapped: &BTreeSet<String>) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut index = 0usize;
    new_items.retain(|item| {
        let keep =
            index < from || (!mapped.contains(&item.source) && seen.insert(item.source.clone()));
        index += 1;
        keep
    });
}

/// The source columns the event sources read: their structure, their event
/// date and their legacy identity. Such a column is not a new item of a form of
/// the same dataset (finding F-6: `SV` feeds the visit events and `SVSUPP`).
fn event_source_columns(sources: &[crate::plan::model::EventSource]) -> BTreeSet<String> {
    let mut read: BTreeSet<String> = BTreeSet::new();
    for source in sources {
        for component in [
            &source.site,
            &source.subject,
            &source.event_group,
            &source.event,
        ] {
            read.extend(component.source.iter().cloned());
        }
        if let Some(date) = &source.event_date {
            read.extend(date.source.iter().cloned());
        }
        read.extend(source.legacy_identity.iter().cloned());
    }
    read
}

/// One codelist code a mapping needs and the design does not have: it goes
/// through a **codelist extension** in a design change (docs/04 §2.14,
/// docs/23 §3.3-§3.4, H-249). The value is never dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodelistExtension {
    /// The dataset of the source column.
    pub dataset: String,
    /// The source column.
    pub column: String,
    /// The destination item.
    pub field: String,
    /// The codelist of the item, when the design names one.
    pub codelist: Option<String>,
    /// The enum table of the chain.
    pub table: String,
    /// The source value.
    pub source_value: String,
    /// The code the table writes and the design does not have.
    pub code: String,
    /// The cells of this study that carry the source value.
    pub cells: u64,
}

/// One refusal of the proposal; never a value of A or V.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The column, `"<dataset>.<column>"`.
    pub column: String,
    /// The destination field, when the refusal belongs to one.
    pub target: Option<String>,
    /// The reason code.
    pub reason: ReasonCode,
    /// What is wrong.
    pub detail: String,
}

/// The diff against the template, in the four groups of docs/13 §11.2.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TemplateDiff {
    /// Applied unchanged.
    pub applied: Vec<String>,
    /// Changed for this study; each change needs a reason.
    pub changed: Vec<String>,
    /// Added by scoring.
    pub added: Vec<String>,
    /// Not applicable, with the reason.
    pub not_applicable: Vec<(String, String)>,
}

/// What one column of the extract looks like to GATE 2.
#[derive(Debug, Clone)]
pub struct ColumnFacts {
    /// The qualified name, `"<dataset>.<column>"`.
    pub name: String,
    /// The dataset.
    pub dataset: String,
    /// The column name in the source.
    pub column: String,
    /// The summary of the profile.
    pub summary: ColumnSummary,
    /// The distinct values with their cell counts.
    pub values: Vec<(RawValue, u64)>,
    /// The shapes and their cell counts.
    pub shapes: BTreeMap<String, u64>,
    /// The comparison forms and their cell counts.
    pub forms: BTreeMap<String, u64>,
}

impl ColumnFacts {
    /// The profile the score reads.
    pub fn profile(&self) -> ColumnProfile {
        ColumnProfile {
            name: self.name.clone(),
            source_type: self.summary.source_type(),
            rows: self.summary.n,
            distinct: self.summary.distinct_count,
            null_rate_bp: self.summary.null_rate_bp,
            max_length: self.summary.max_length(),
            max_decimals: None,
            shapes: self.shapes.clone(),
            values: self.forms.clone(),
            domain: None,
            needs_split: false,
        }
    }

    /// The cells of the column.
    pub fn cells(&self) -> u64 {
        self.summary.n
    }
}

/// The facts of one dataset of the extract.
#[derive(Debug, Clone)]
pub struct ObjectFacts {
    /// The dataset.
    pub name: String,
    /// The manifest entry.
    pub object: ObjectManifest,
    /// The per-column summary.
    pub summary: ObjectSummary,
    /// One entry per column, in `col_ordinal` order.
    pub columns: Vec<ColumnFacts>,
}

/// Reads the facts of one dataset of the extract.
pub fn object_facts(directory: &Path, object: &ObjectManifest) -> Result<ObjectFacts> {
    let summary = read::read_summary(directory, object)?;
    let shapes = read::read_distribution(directory, &object.shapes)?;
    let forms = read::read_distribution(directory, &object.forms)?;
    let mut distinct: BTreeMap<u32, Vec<(RawValue, u64)>> = BTreeMap::new();
    read::walk_distinct(directory, object, |ordinal, value, count| {
        distinct
            .entry(ordinal)
            .or_default()
            .push((value.clone(), count));
        Ok(())
    })?;
    let mut columns = Vec::with_capacity(object.columns.len());
    for column in &object.columns {
        let ordinal = u32::from(column.ordinal);
        let column_summary = summary
            .columns
            .iter()
            .find(|entry| entry.ordinal == ordinal)
            .cloned()
            .unwrap_or_default();
        columns.push(ColumnFacts {
            name: format!("{}.{}", object.name, column.name),
            dataset: object.name.clone(),
            column: column.name.clone(),
            summary: column_summary,
            // The distinct values are **moved** into the column: a second copy
            // of every distinct value of every dataset is a second copy of A
            // (block 20b).
            values: distinct.remove(&ordinal).unwrap_or_default(),
            shapes: shapes.get(&ordinal).cloned().unwrap_or_default(),
            forms: forms.get(&ordinal).cloned().unwrap_or_default(),
        });
    }
    Ok(ObjectFacts {
        name: object.name.clone(),
        object: object.clone(),
        summary,
        columns,
    })
}

/// The destination profile of a field, as the score reads it (docs/04 §2.1).
pub fn field_profile(field: &ContractField) -> FieldProfile {
    FieldProfile {
        name: field.name.clone(),
        data_type: field.data_type,
        required: field.required,
        read_only: field.read_only || field.derived,
        claimed: false,
        admits_split: false,
        allowed_values: field
            .allowed_values
            .as_ref()
            .map(|values| values.iter().map(|value| value.name.clone()).collect()),
        sample: BTreeMap::new(),
        domain: None,
        shapes: Vec::new(),
        length: field.length,
        precision: field.precision,
        cardinality: field
            .allowed_values
            .as_ref()
            .map(|values| values.len() as u64),
    }
}

/// What the caller declares for one proposal.
#[derive(Debug, Clone)]
pub struct BuildRequest {
    /// `plan_<n>`.
    pub plan_id: String,
    /// The version inside the project.
    pub plan_version: u32,
    /// The plans this one re-plans from.
    pub parents: Vec<String>,
    /// What the plan was built from.
    pub inputs: PlanInputs,
    /// The zone declared for the source (docs/04 §1.0.1).
    pub source_zone: String,
    /// The source columns a signed `NO_INFORMATION` column decision drops, as
    /// `<dataset>.<column>` (docs/11 §3.2; IMPLEMENTATION_NOTES.md D-209). A
    /// dropped column is carried as `NO_INFORMATION` and is never assigned an
    /// item.
    pub dropped_sources: BTreeSet<String>,
    /// The policies in force per source dataset, in the order they were
    /// decided: the pair's `policies` and its `policy_hash` (docs/20 §3.1,
    /// H-102).
    pub policies: BTreeMap<String, Vec<String>>,
}

/// The result of the proposal.
#[derive(Debug, Clone)]
pub struct BuildOutcome {
    /// The plan, with `predicted` filled by the dry run.
    pub plan: Plan,
    /// The diff against the template.
    pub diff: TemplateDiff,
    /// The refusals; a refusal never carries a value.
    pub refusals: Vec<Refusal>,
    /// The triage of every column with no destination.
    pub triage: Vec<(String, Triage)>,
    /// The columns of clinical information with no item: the design change.
    pub new_items: Vec<NewItem>,
    /// The source columns the plan neither carries nor proves empty of
    /// information, `"<dataset>.<column>"` in order: each one needs a signed
    /// decision before sign-off 2 (docs/04 §4.5.1, H-249, H-250).
    pub undecided: Vec<String>,
    /// The source columns a proof leaves out and no pair of the plan names,
    /// because their dataset has none: the loss register lists them too.
    pub proven_outside_plan: Vec<DroppedOutsidePlan>,
    /// The codelist codes the design does not have: a codelist extension in a
    /// design change (docs/04 §2.14).
    pub codelist_extensions: Vec<CodelistExtension>,
    /// The enum tables bound to this study: `<table>@<mapping_id>` → the
    /// entries that mapping's sources can produce (IMPLEMENTATION_NOTES.md
    /// D-99). The engine assembles them next to the template's tables.
    pub enum_bindings: BTreeMap<String, BTreeMap<String, String>>,
    /// What must be declared in the report.
    pub warnings: Vec<String>,
    /// The facts of every dataset, for the dry run.
    pub facts: BTreeMap<String, ObjectFacts>,
    /// The measured chain of every mapping, by `mapping_id`.
    pub chains: BTreeMap<String, Chain>,
}

/// Proposes the plan of a run.
pub fn build(
    directory: &Path,
    manifest: &ExtractManifest,
    design: &StudyDesign,
    rulepack: &Rulepack,
    template: Option<&MappingTemplate>,
    semantics: &Semantics,
    request: &BuildRequest,
) -> Result<BuildOutcome> {
    let contract = view::view_with_dropped(design, &request.dropped_sources);
    let item_groups = view::item_groups_of(design);
    let enums = match template {
        Some(template) => template.enums_with(&rulepack.enums),
        None => rulepack.enums.clone(),
    };
    // The design's own hierarchy, as an enum table: every event belongs to
    // exactly one event group (docs/05 §1.6.2).
    let mut enums = enums;
    let mut event_group_of: BTreeMap<String, String> = BTreeMap::new();
    for group in &design.event_groups {
        for event in &group.events {
            event_group_of.insert(event.name.clone(), group.name.clone());
        }
    }
    enums.insert(DESIGN_EVENT_TO_GROUP.to_string(), event_group_of.clone());
    let tables = Tables {
        enums: enums.clone(),
        parents_in_b: BTreeMap::new(),
        v_lookup: BTreeMap::new(),
    };
    let ctx = Context {
        rulepack,
        tables: &tables,
        source_zone: &request.source_zone,
        site_zones: None,
        row_site: None,
    };

    let mut facts: BTreeMap<String, ObjectFacts> = BTreeMap::new();
    for object in &manifest.objects {
        facts.insert(object.name.clone(), object_facts(directory, object)?);
    }

    let mut outcome = BuildOutcome {
        plan: Plan {
            schema: crate::plan::model::PLAN_SCHEMA.to_string(),
            plan_id: request.plan_id.clone(),
            plan_version: request.plan_version,
            parents: request.parents.clone(),
            inputs: request.inputs.clone(),
            objects: Vec::new(),
            event_sources: Vec::new(),
            load_order: Vec::new(),
            predicted: Predicted {
                manual_review_count: 0,
                coverage_ppm: 0,
            },
            signature: None,
        },
        diff: TemplateDiff::default(),
        refusals: Vec::new(),
        triage: Vec::new(),
        new_items: Vec::new(),
        undecided: Vec::new(),
        proven_outside_plan: Vec::new(),
        codelist_extensions: Vec::new(),
        enum_bindings: {
            // The design's own hierarchy is a table of this study, exactly like
            // a table bound from a template (D-106).
            let mut bindings = BTreeMap::new();
            bindings.insert(DESIGN_EVENT_TO_GROUP.to_string(), event_group_of.clone());
            bindings
        },
        warnings: Vec::new(),
        // The facts are **moved** in at the end of the build: cloning them here
        // would be a second copy of every distinct value, shape and form of
        // every column of A (block 20b).
        facts: BTreeMap::new(),
        chains: BTreeMap::new(),
    };

    // The pairs: one per (dataset, destination) the template binds. A dataset
    // may feed a form **and** an event (`DS→DS` and `DS→EOT event`), so every
    // structure entry of the dataset is read (IMPLEMENTATION_NOTES.md D-164).
    let mut objects: BTreeMap<String, PlanObject> = BTreeMap::new();
    let mut event_sources: Vec<crate::plan::model::EventSource> = Vec::new();
    let mut mapping_counter = 0u32;
    for (dataset, object_facts) in &facts {
        let structures: Vec<&crate::gate2::template::TemplateStructure> = template
            .map(|t| t.structures_of(dataset))
            .unwrap_or_default();
        if structures.is_empty() {
            // The automatic table->object proposal of docs/04 §2.2 is not
            // implemented (IMPLEMENTATION_NOTES.md G-28): every column of the
            // dataset goes to the triage, which loses nothing.
            for column in &object_facts.columns {
                outcome.triage.push((
                    column.name.clone(),
                    Triage {
                        class: crucible_core::taxonomy::TriageClass::Clinical,
                        proof: None,
                    },
                ));
            }
            outcome.warnings.push(format!(
                "dataset {dataset} has no structure entry in the mapping template; \
                 the automatic table-to-object proposal is not implemented and its \
                 columns are triaged"
            ));
            continue;
        }
        // The new items of this dataset are settled once every structure
        // entry was read (finding F-6).
        let first_new_item = outcome.new_items.len();
        let mut mapped_by_dataset: BTreeSet<String> = BTreeSet::new();
        for structure in structures {
            if crate::gate2::template::MappingTemplate::is_event_entry(structure) {
                match event_source_of(structure, Some(dataset), design, &event_group_of) {
                    Ok(source) => event_sources.push(source),
                    Err(detail) => outcome.warnings.push(format!(
                        "the event entry of {dataset} is not applicable: {detail}"
                    )),
                }
                continue;
            }
            let Some(form) = structure.form_name() else {
                continue;
            };
            let Some(contract_object) = contract.object(form) else {
                // A dataset the template binds to a target that is not a form of
                // the design (B_poor binds `SV` to `event` and `SC` to a form the
                // resident design does not have) produces no pair: its columns are
                // triaged, so that nothing is lost (IMPLEMENTATION_NOTES.md G-30).
                for column in &object_facts.columns {
                    outcome.triage.push((
                        column.name.clone(),
                        Triage {
                            class: crucible_core::taxonomy::TriageClass::Clinical,
                            proof: None,
                        },
                    ));
                }
                outcome.warnings.push(format!(
                    "dataset {dataset} is bound to {form}, which is not a form of the design; \
                 it produces no pair and its columns are triaged"
                ));
                continue;
            };

            let mut pairs: Vec<PlanPair> = Vec::new();
            let pair_name = format!("{dataset}\u{2192}{form}");
            let mut columns: Vec<Mapping> = Vec::new();
            let mut dropped: Vec<Dropped> = Vec::new();
            let mut mapped_sources: BTreeSet<String> = BTreeSet::new();

            // 1. The template entries of this dataset, plus the constant entries
            // the template declares for this `union_tag`: a constant has no source
            // column, so it names the pair it belongs to through `union_tag` (H-54).
            let mut entries: Vec<&TemplateEntry> =
                template.map(|t| t.entries_of(dataset)).unwrap_or_default();
            if let Some(template) = template {
                for entry in &template.entries {
                    if !entry.source.constant {
                        continue;
                    }
                    // A constant entry names its pair through `union_tag` (H-54).
                    // When it names none, it is a constant of the **form** and
                    // belongs to every source of that form
                    // (IMPLEMENTATION_NOTES.md D-123).
                    let named = entry
                        .targets
                        .iter()
                        .any(|target| target.union_tag.as_deref() == Some(dataset));
                    let of_form = entry
                        .targets
                        .iter()
                        .all(|target| target.union_tag.is_none())
                        && entry.targets.iter().any(|target| target.form == form);
                    if named || of_form {
                        entries.push(entry);
                    }
                }
            }
            if let Some(scope) = structure.row_scope.as_deref() {
                if scope != "decided_supplemental" {
                    return Err(crucible_core::error::CrucibleError::new(
                        crucible_core::error::ErrorCode::SchemaViolation,
                    )
                    .with_address(format!(
                        "gate2: the template structure entry {dataset}→{form} declares the unknown row_scope {scope:?}"
                    )));
                }
            }
            let supplemental_scope = structure.row_scope.as_deref() == Some("decided_supplemental");
            for entry in &entries {
                // An entry belongs to the form it names (H-266): a dataset
                // that feeds a form and its supplemental form may have the same
                // item names in both, and an entry of one is never applied to
                // the other.
                if entry
                    .targets
                    .iter()
                    .any(|target| !target.form.is_empty() && target.form != form)
                {
                    continue;
                }
                if entry.source.constant {
                    let Some(target) = entry.target() else {
                        continue;
                    };
                    let Some(field) = contract_object.fields.get(&target.item) else {
                        outcome.diff.not_applicable.push((
                            entry.entry.clone(),
                            format!(
                                "the destination item {}.{} is not in the design",
                                target.form, target.item
                            ),
                        ));
                        continue;
                    };
                    mapping_counter += 1;
                    let mapping_id = format!("m_{mapping_counter}");
                    columns.push(Mapping {
                        mapping_id,
                        source: Vec::new(),
                        target: field.name.clone(),
                        part_targets: None,
                        template: Some(TemplateRef {
                            id: template.map(|t| t.id()).unwrap_or_default(),
                            entry: entry.entry.clone(),
                        }),
                        disposition: Disposition::Mapped,
                        status: MappingStatus::AutoApproved,
                        score_bp: 10_000,
                        margin_bp: 10_000,
                        ops: entry.ops.clone(),
                        lossy: propose::losses_of(&entry.ops),
                        expected_conformance_bp: 10_000,
                        evidence_hash: Hash::of(entry.entry.as_bytes()).to_b3(),
                    });
                    outcome.diff.applied.push(entry.entry.clone());
                    continue;
                }
                let source_columns = entry.source.all_columns();
                // Each source column binds to **its own** extract column; the
                // `match` names of the entry are the alternatives of a column the
                // extract does not name, and a column already bound is never
                // bound twice (the value and the unit of a `columns` entry).
                let mut used_columns: BTreeSet<String> = BTreeSet::new();
                let bound: Vec<String> = source_columns
                    .iter()
                    .filter_map(|column| {
                        let exact = object_facts.columns.iter().find(|facts| {
                            facts.column == *column && !used_columns.contains(&facts.name)
                        });
                        let chosen = exact.or_else(|| {
                            object_facts.columns.iter().find(|facts| {
                                entry.source.match_names.contains(&facts.column)
                                    && !used_columns.contains(&facts.name)
                            })
                        })?;
                        used_columns.insert(chosen.name.clone());
                        Some(chosen.name.clone())
                    })
                    .collect();
                if bound.is_empty() {
                    outcome.diff.not_applicable.push((
                        entry.entry.clone(),
                        "the source column is not in the extract".to_string(),
                    ));
                    continue;
                }
                let mut targets = Vec::new();
                let mut applicable = true;
                for target in &entry.targets {
                    match contract_object.fields.get(&target.item) {
                        Some(field) => targets.push(field.clone()),
                        None => {
                            applicable = false;
                            outcome.diff.not_applicable.push((
                                entry.entry.clone(),
                                format!(
                                    "the destination item {}.{} is not in the design",
                                    target.form, target.item
                                ),
                            ));
                            break;
                        }
                    }
                }
                if !applicable || targets.is_empty() {
                    continue;
                }
                let first = targets[0].clone();
                let mut ops = resolve_ops(entry, &first, &object_facts.columns, &bound, rulepack);
                if ops.is_empty() {
                    outcome.diff.not_applicable.push((
                        entry.entry.clone(),
                        "the chain is empty after binding".to_string(),
                    ));
                    continue;
                }
                // The chain must produce the format of the destination field
                // (docs/04 §2.8); when the template's chain does not, the entry is
                // **changed for this study** and the change is listed (docs/13
                // §11.2).
                let (adapted, changed) = adapt_to_field(&ops, &first);
                // docs/21 §12: an `EMPTY` that can reach a field which does not
                // distinguish it from null **requires** a declared
                // `null_map(empty_as = null)`. The builder adds it, and the change
                // is listed like every adaptation of a template chain (docs/13
                // §11.2).
                let (adapted, closed_empty) = close_empty(&adapted, &first);
                if changed || closed_empty {
                    outcome.diff.changed.push(entry.entry.clone());
                    outcome.warnings.push(format!(
                        "the chain of the template entry {} was adapted to the type of {}.{}",
                        entry.entry, first.name, ""
                    ));
                }
                ops = adapted;
                // The hard gates of docs/04 §2.5 still apply on this study.
                // An entry that declares a `unit` maps the **value** column; the
                // unit component is a mapping of its own (the design's unit item).
                let value_source = bound.first().cloned().unwrap_or_default();
                let column_facts = object_facts
                    .columns
                    .iter()
                    .find(|facts| facts.name == value_source)
                    .cloned();
                let Some(column_facts) = column_facts else {
                    continue;
                };
                let field_profile = field_profile(&first);
                let scored = score(&column_facts.profile(), &field_profile, semantics);
                if scored.veto.is_some() {
                    outcome.diff.changed.push(entry.entry.clone());
                    outcome.warnings.push(format!(
                        "the template entry {} is vetoed by a hard gate on this study and \
                     falls to scoring",
                        entry.entry
                    ));
                    continue;
                }
                let mapping_id = format!("m_{}", mapping_counter + 1);
                let mut ops = ops;
                // A `Codelist` item whose source already holds the **codes** of
                // the item's codelist: the template declares a text chain and
                // the plan must still write a code (docs/21 §7). The builder
                // completes the chain with the identity `map_enum` of this study
                // and lists the change (docs/13 §11.2).
                let identity_name = format!(
                    "{}@{}",
                    bound.first().cloned().unwrap_or_else(|| first.name.clone()),
                    mapping_id
                );
                let (adapted, identity) = close_codelist(
                    &ops,
                    &first,
                    &produced_texts(&ops, &object_facts.columns, &bound, &ctx),
                    &identity_name,
                );
                if let Some((name, table)) = &identity {
                    outcome.enum_bindings.insert(name.clone(), table.clone());
                    outcome.diff.changed.push(entry.entry.clone());
                    outcome.warnings.push(format!(
                        "the chain of the template entry {} was completed with the identity map_enum \
                         {name}: the source holds codes of the codelist of {}",
                        entry.entry, first.name
                    ));
                }
                ops = adapted;
                // The measurement must read the identity table the chain names.
                let identity_tables: Option<Tables> = identity.as_ref().map(|(name, table)| {
                    let mut tables = Tables {
                        enums: ctx.tables.enums.clone(),
                        parents_in_b: ctx.tables.parents_in_b.clone(),
                        v_lookup: ctx.tables.v_lookup.clone(),
                    };
                    tables.enums.insert(name.clone(), table.clone());
                    tables
                });
                let measure_ctx = match &identity_tables {
                    Some(tables) => Context {
                        rulepack,
                        tables,
                        source_zone: &request.source_zone,
                        site_zones: None,
                        row_site: None,
                    },
                    None => Context {
                        rulepack,
                        tables: ctx.tables,
                        source_zone: &request.source_zone,
                        site_zones: None,
                        row_site: None,
                    },
                };
                let bound_entries = bind_enum_table(
                    &mut ops,
                    &mapping_id,
                    &object_facts.columns,
                    &bound,
                    &measure_ctx,
                    &enums,
                    &mut outcome.enum_bindings,
                );
                for extension in codelist_extensions_of(
                    &bound_entries,
                    &first,
                    dataset,
                    &column_facts.column,
                    &ops,
                    codelist_of(design, form, &first.name),
                ) {
                    if !outcome.codelist_extensions.contains(&extension) {
                        outcome.codelist_extensions.push(extension);
                    }
                }
                // Only the columns the chain **consumes** are sources of the
                // mapping: a two-input operation such as `normalize_unit` takes the
                // value and the unit (docs/21 section 12), and a chain that leaves a
                // column in the queue does not read it (docs/04 section 2.11).
                let consumed = propose::sources_consumed(&ops, bound.len());
                let value_sources: Vec<String> = bound.iter().take(consumed).cloned().collect();
                // The measurement must also read the table `bind_enum_table`
                // narrowed to this study and renamed in the chain.
                let narrowed_tables =
                    with_bound_table(&ops, measure_ctx.tables, &outcome.enum_bindings);
                let measure_ctx = match &narrowed_tables {
                    Some(tables) => Context {
                        rulepack,
                        tables,
                        source_zone: &request.source_zone,
                        site_zones: None,
                        row_site: None,
                    },
                    None => measure_ctx,
                };
                let chain = if value_sources.len() > 1 {
                    measure_sources(
                        directory,
                        &object_facts.object,
                        &value_sources,
                        &ops,
                        &measure_ctx,
                    )?
                } else {
                    measure_chain(&ops, &column_facts, &measure_ctx)
                };
                // Below the threshold the **gate** refuses (docs/15 section 4 test
                // 11); the mapping stays, marked for review, so that the uncovered
                // cells are visible as rows needing a decision and nothing is lost.
                let below = chain.measure.coverage_bp() < semantics.rule_coverage_min_bp;
                if below {
                    outcome.refusals.push(Refusal {
                        column: column_facts.name.clone(),
                        target: Some(first.name.clone()),
                        reason: ReasonCode::PlanInadequate,
                        detail: format!(
                            "the chain of the template entry {} covers {} bp of the column, \
                         below the {} bp the configuration requires",
                            entry.entry,
                            chain.measure.coverage_bp(),
                            semantics.rule_coverage_min_bp
                        ),
                    });
                }
                mapping_counter += 1;
                let mapping_id = format!("m_{mapping_counter}");
                let status = if below {
                    MappingStatus::NeedsReview
                } else {
                    status_of(&scored, &chain, semantics, false)
                };
                outcome.chains.insert(mapping_id.clone(), chain.clone());
                for source in &value_sources {
                    mapped_sources.insert(source.clone());
                }
                let part_targets = if targets.len() > 1 {
                    Some(targets.iter().map(|field| field.name.clone()).collect())
                } else {
                    None
                };
                columns.push(Mapping {
                    mapping_id,
                    source: value_sources.clone(),
                    target: first.name.clone(),
                    part_targets: part_targets.clone(),
                    template: Some(TemplateRef {
                        id: template.map(|t| t.id()).unwrap_or_default(),
                        entry: entry.entry.clone(),
                    }),
                    disposition: disposition_of(&ops, part_targets.is_some(), value_sources.len()),
                    status,
                    score_bp: scored.total_bp,
                    margin_bp: scored.total_bp,
                    ops: ops.clone(),
                    lossy: propose::losses_of(&ops),
                    expected_conformance_bp: chain.measure.coverage_bp(),
                    evidence_hash: evidence_of(&chain, &scored),
                });
                outcome.diff.applied.push(entry.entry.clone());
                // The unit component: the `<item>:unit` cell of the item this
                // entry writes (docs/05 §1.6.3, docs/20 §2). It is never a second
                // mapping onto the item itself, and it is never resolved through
                // the unit codelist: two items may share one codelist.
                if let Some(unit) = &entry.unit {
                    let unit_target = format!("{}:unit", first.name);
                    let unit_sources: Vec<String> = unit
                        .source
                        .iter()
                        .map(|column| {
                            if column.contains('.') {
                                column.clone()
                            } else {
                                format!("{dataset}.{column}")
                            }
                        })
                        .collect();
                    let (mut unit_ops, _closed) =
                        close_empty(&resolve_unit_ops(unit, &first), &first);
                    let unit_sources_count = unit_sources.len();
                    if !unit_ops.is_empty() {
                        mapping_counter += 1;
                        let unit_mapping_id = format!("m_{mapping_counter}");
                        // A `normalize_unit` that converts only `when_unit` to
                        // the canonical `to` rewrites the unit component of a
                        // converted row to `to` before the unit's `map_enum`
                        // (IMPLEMENTATION_NOTES.md D-207): the oracle writes
                        // `LB → kg → KG`, and so does the engine.
                        if let Some((when, to)) = normalize_unit_gate(&ops) {
                            let name = format!("normalize_unit_unit@{unit_mapping_id}");
                            let mut table = BTreeMap::new();
                            table.insert(when, to);
                            outcome.enum_bindings.insert(name.clone(), table);
                            unit_ops.insert(
                                0,
                                Op::MapEnum {
                                    table: name,
                                    on_missing: Some(crate::transform::ops::OnMissing::Passthrough),
                                    target: None,
                                },
                            );
                        }
                        // One table for every unit of the form holds codes of
                        // several unit codelists: it is narrowed to the texts
                        // this unit column produces (D-99).
                        bind_enum_table(
                            &mut unit_ops,
                            &unit_mapping_id,
                            &object_facts.columns,
                            &unit_sources,
                            &ctx,
                            &enums,
                            &mut outcome.enum_bindings,
                        );
                        columns.push(Mapping {
                            mapping_id: unit_mapping_id,
                            source: unit_sources,
                            target: unit_target,
                            part_targets: None,
                            template: Some(TemplateRef {
                                id: template.map(|t| t.id()).unwrap_or_default(),
                                entry: format!("{}#unit", entry.entry),
                            }),
                            disposition: disposition_of(&unit_ops, false, unit_sources_count),
                            status,
                            score_bp: scored.total_bp,
                            margin_bp: scored.total_bp,
                            ops: unit_ops.clone(),
                            lossy: propose::losses_of(&unit_ops),
                            expected_conformance_bp: 10_000,
                            evidence_hash: evidence_of(&chain, &scored),
                        });
                    }
                }
            }

            // 1b. The unit components: an entry whose target declares
            // `component = unit` writes the `<item>:unit` cell of a `UnitCodelist`
            // item (docs/05 §1.6.3, docs/20 §2). It is a mapping of its own,
            // never a second mapping onto the item itself.
            if let Some(template) = template {
                for entry in &template.unit_components {
                    if entry.source.dataset != dataset.as_str() {
                        continue;
                    }
                    let Some(target) = entry.target() else {
                        continue;
                    };
                    let Some(field) = contract_object.fields.get(&target.item) else {
                        outcome.diff.not_applicable.push((
                            entry.entry.clone(),
                            format!(
                                "the destination item {}.{} is not in the design",
                                target.form, target.item
                            ),
                        ));
                        continue;
                    };
                    if field.data_type != crate::plan::contract::FieldType::UnitCodelist {
                        outcome.diff.not_applicable.push((
                            entry.entry.clone(),
                            format!(
                                "the item {}.{} is not a unit codelist item",
                                target.form, target.item
                            ),
                        ));
                        continue;
                    }
                    let unit_target = format!("{}:unit", field.name);
                    let mapping_id = format!("m_{}", mapping_counter + 1);
                    if entry.source.constant {
                        mapping_counter += 1;
                        columns.push(Mapping {
                            mapping_id,
                            source: Vec::new(),
                            target: unit_target,
                            part_targets: None,
                            template: Some(TemplateRef {
                                id: template.id(),
                                entry: entry.entry.clone(),
                            }),
                            disposition: Disposition::Mapped,
                            status: MappingStatus::AutoApproved,
                            score_bp: 10_000,
                            margin_bp: 10_000,
                            ops: entry.ops.clone(),
                            lossy: propose::losses_of(&entry.ops),
                            expected_conformance_bp: 10_000,
                            evidence_hash: Hash::of(entry.entry.as_bytes()).to_b3(),
                        });
                        outcome.diff.applied.push(entry.entry.clone());
                        continue;
                    }
                    let unit_bound: Vec<String> = entry
                        .source
                        .all_columns()
                        .iter()
                        .filter_map(|column| {
                            object_facts
                                .columns
                                .iter()
                                .find(|facts| {
                                    facts.column == *column
                                        || entry.source.match_names.contains(&facts.column)
                                })
                                .map(|facts| facts.name.clone())
                        })
                        .collect();
                    if unit_bound.is_empty() {
                        outcome.diff.not_applicable.push((
                            entry.entry.clone(),
                            "the source column is not in the extract".to_string(),
                        ));
                        continue;
                    }
                    let Some(unit_facts) = object_facts
                        .columns
                        .iter()
                        .find(|facts| facts.name == unit_bound[0])
                        .cloned()
                    else {
                        continue;
                    };
                    let mut unit_ops =
                        resolve_ops(entry, field, &object_facts.columns, &unit_bound, rulepack);
                    if unit_ops.is_empty() {
                        outcome.diff.not_applicable.push((
                            entry.entry.clone(),
                            "the chain is empty after binding".to_string(),
                        ));
                        continue;
                    }
                    let bound_entries = bind_enum_table(
                        &mut unit_ops,
                        &mapping_id,
                        &object_facts.columns,
                        &unit_bound,
                        &ctx,
                        &enums,
                        &mut outcome.enum_bindings,
                    );
                    for extension in codelist_extensions_of(
                        &bound_entries,
                        field,
                        dataset,
                        &unit_facts.column,
                        &unit_ops,
                        codelist_of(design, form, &field.name),
                    ) {
                        if !outcome.codelist_extensions.contains(&extension) {
                            outcome.codelist_extensions.push(extension);
                        }
                    }
                    let unit_tables =
                        with_bound_table(&unit_ops, ctx.tables, &outcome.enum_bindings);
                    let unit_chain = match &unit_tables {
                        Some(tables) => measure_chain(
                            &unit_ops,
                            &unit_facts,
                            &Context {
                                rulepack,
                                tables,
                                source_zone: &request.source_zone,
                                site_zones: None,
                                row_site: None,
                            },
                        ),
                        None => measure_chain(&unit_ops, &unit_facts, &ctx),
                    };
                    let unit_scored =
                        score(&unit_facts.profile(), &field_profile(field), semantics);
                    mapping_counter += 1;
                    // Below the threshold the gate refuses and the mapping stays,
                    // marked for review (docs/15 section 4 test 11).
                    let unit_below =
                        unit_chain.measure.coverage_bp() < semantics.rule_coverage_min_bp;
                    if unit_below {
                        outcome.refusals.push(Refusal {
                            column: unit_facts.name.clone(),
                            target: Some(unit_target.clone()),
                            reason: ReasonCode::PlanInadequate,
                            detail: format!(
                                "the chain of the template entry {} covers {} bp of the column, \
                             below the {} bp the configuration requires",
                                entry.entry,
                                unit_chain.measure.coverage_bp(),
                                semantics.rule_coverage_min_bp
                            ),
                        });
                    }
                    let unit_status = if unit_below {
                        MappingStatus::NeedsReview
                    } else {
                        status_of(&unit_scored, &unit_chain, semantics, false)
                    };
                    outcome
                        .chains
                        .insert(mapping_id.clone(), unit_chain.clone());
                    for source in &unit_bound {
                        mapped_sources.insert(source.clone());
                    }
                    columns.push(Mapping {
                        mapping_id,
                        source: unit_bound.clone(),
                        target: unit_target,
                        part_targets: None,
                        template: Some(TemplateRef {
                            id: template.id(),
                            entry: entry.entry.clone(),
                        }),
                        disposition: disposition_of(&unit_ops, false, unit_bound.len()),
                        status: unit_status,
                        score_bp: unit_scored.total_bp,
                        margin_bp: unit_scored.total_bp,
                        ops: unit_ops.clone(),
                        lossy: propose::losses_of(&unit_ops),
                        expected_conformance_bp: unit_chain.measure.coverage_bp(),
                        evidence_hash: evidence_of(&unit_chain, &unit_scored),
                    });
                    outcome.diff.applied.push(entry.entry.clone());
                }
            }

            // 1c. A `decided_supplemental` pair (docs/23 §3.7, H-266): every
            // source column of the dataset maps to the item of the same name
            // in `<FORM>SUPP` as RAW-exact text, plus SUPPREASON and
            // SUPPSRCKEY. The explicit template entries of that form (the
            // columns of H-265) keep their mapping; the transform applies the
            // generated all-column mappings only to the decided rows.
            if supplemental_scope {
                for column in &object_facts.columns {
                    if mapped_sources.contains(&column.name) {
                        continue;
                    }
                    let Some(field) = contract_object.fields.get(&column.column) else {
                        return Err(crucible_core::error::CrucibleError::new(
                            crucible_core::error::ErrorCode::PreconditionFailed,
                        )
                        .with_reason(crucible_core::taxonomy::ReasonCode::PlanInadequate)
                        .with_address(format!(
                            "gate2: the supplemental form {form} has no item {} for the source column {}.{} (docs/23 §3.7)",
                            column.column, dataset, column.column
                        )));
                    };
                    mapping_counter += 1;
                    let mapping_id = format!("m_{mapping_counter}");
                    mapped_sources.insert(column.name.clone());
                    columns.push(Mapping {
                        mapping_id: mapping_id.clone(),
                        source: vec![column.name.clone()],
                        target: field.name.clone(),
                        part_targets: None,
                        template: None,
                        disposition: Disposition::Mapped,
                        status: MappingStatus::AutoApproved,
                        score_bp: 10_000,
                        margin_bp: 10_000,
                        ops: vec![Op::Identity],
                        lossy: Vec::new(),
                        expected_conformance_bp: 10_000,
                        evidence_hash: Hash::of(
                            format!("supplemental:{dataset}.{}", column.column).as_bytes(),
                        )
                        .to_b3(),
                    });
                }
                for control in ["SUPPREASON", "SUPPSRCKEY"] {
                    if columns.iter().any(|column| column.target == control) {
                        continue;
                    }
                    let Some(field) = contract_object.fields.get(control) else {
                        return Err(crucible_core::error::CrucibleError::new(
                            crucible_core::error::ErrorCode::PreconditionFailed,
                        )
                        .with_reason(crucible_core::taxonomy::ReasonCode::PlanInadequate)
                        .with_address(format!(
                            "gate2: the supplemental form {form} has no item {control} (docs/23 §3.7)"
                        )));
                    };
                    mapping_counter += 1;
                    let mapping_id = format!("m_{mapping_counter}");
                    columns.push(Mapping {
                        mapping_id,
                        source: Vec::new(),
                        target: field.name.clone(),
                        part_targets: None,
                        template: None,
                        disposition: Disposition::Mapped,
                        status: MappingStatus::AutoApproved,
                        score_bp: 10_000,
                        margin_bp: 10_000,
                        ops: vec![Op::Identity],
                        lossy: Vec::new(),
                        expected_conformance_bp: 10_000,
                        evidence_hash: Hash::of(format!("supplemental:{control}").as_bytes())
                            .to_b3(),
                    });
                }
            }

            // 2. Scoring for what the template does not cover. A field the template
            // already claimed is not a candidate (the `claimed` hard gate of
            // docs/04 §2.5).
            let claimed_fields: BTreeSet<String> = columns
                .iter()
                .flat_map(|mapping| {
                    mapping
                        .part_targets
                        .clone()
                        .unwrap_or_else(|| vec![mapping.target.clone()])
                })
                .collect();
            // The closed technical list of the source profile (docs/23 §3.5): a
            // column on it carries no clinical information and is never a
            // candidate for an item; it belongs to the triage.
            let technical = triage::technical_list_of(
                &manifest.source.profile,
                &template
                    .map(|t| t.source_profile_technical_list.clone())
                    .unwrap_or_default(),
            );
            // The sources of the derived structural key: the template's declared
            // components, or the design's own hierarchy for the event group
            // (D-106). The scoring and the natural key are decided against those.
            let pre_structure = structure_of(
                structure,
                dataset,
                &item_groups,
                form,
                view::form_repeats(design, form),
                design,
                &[],
                &event_group_of,
                None,
            )
            .expect("the structure is always derived");
            // A column that identifies the **package** and not the record (the
            // study identifier, the ODM hierarchy) is never a candidate for an
            // item the template leaves free (IMPLEMENTATION_NOTES.md D-192).
            let profile_structural = triage::profile_structural_list_of(&manifest.source.profile);
            let candidates = build_candidates(
                object_facts,
                contract_object,
                semantics,
                &mapped_sources,
                &claimed_fields,
                &structural_key_columns(&pre_structure, dataset)
                    .into_iter()
                    .chain(
                        profile_structural
                            .iter()
                            .map(|name| format!("{dataset}.{name}")),
                    )
                    .collect::<BTreeSet<String>>(),
                rulepack,
                &enums,
                &technical,
                template
                    .map(|template| &template.not_mapped_design_items)
                    .unwrap_or(&BTreeSet::new()),
                &request.dropped_sources,
            );
            let assignment = assign(&candidates, semantics.s_min_assign_bp);
            for entry in &assignment.assignments {
                let Some(field) = &entry.field else {
                    continue;
                };
                let Some(column_facts) = object_facts
                    .columns
                    .iter()
                    .find(|facts| facts.name == entry.column)
                else {
                    continue;
                };
                let Some(contract_field) = contract_object.fields.get(field) else {
                    continue;
                };
                let proposal = propose::propose(
                    &column_facts.summary,
                    contract_field,
                    rulepack,
                    &enums,
                    &request.source_zone,
                    || column_facts.values.clone(),
                );
                let Some(chain) = proposal.best().cloned() else {
                    outcome.refusals.push(Refusal {
                        column: column_facts.name.clone(),
                        target: Some(field.clone()),
                        reason: ReasonCode::PlanInadequate,
                        detail: "no candidate chain reaches the format of the field".to_string(),
                    });
                    continue;
                };
                let scored_mapping_id = format!("m_{}", mapping_counter + 1);
                let mut scored_ops = chain.ops.clone();
                let bound_entries = bind_enum_table(
                    &mut scored_ops,
                    &scored_mapping_id,
                    &object_facts.columns,
                    std::slice::from_ref(&column_facts.name),
                    &ctx,
                    &enums,
                    &mut outcome.enum_bindings,
                );
                for extension in codelist_extensions_of(
                    &bound_entries,
                    contract_field,
                    dataset,
                    &column_facts.column,
                    &scored_ops,
                    codelist_of(design, form, &contract_field.name),
                ) {
                    if !outcome.codelist_extensions.contains(&extension) {
                        outcome.codelist_extensions.push(extension);
                    }
                }
                let below = chain.measure.coverage_bp() < semantics.rule_coverage_min_bp;
                if below {
                    outcome.refusals.push(Refusal {
                        column: column_facts.name.clone(),
                        target: Some(field.clone()),
                        reason: ReasonCode::PlanInadequate,
                        detail: format!(
                            "the proposed chain covers {} bp of the column, below the {} bp \
                         the configuration requires",
                            chain.measure.coverage_bp(),
                            semantics.rule_coverage_min_bp
                        ),
                    });
                }
                let scored = score(
                    &column_facts.profile(),
                    &field_profile(contract_field),
                    semantics,
                );
                mapping_counter += 1;
                let mapping_id = scored_mapping_id;
                let status = if below {
                    MappingStatus::NeedsReview
                } else {
                    status_of(&scored, &chain, semantics, proposal.is_ambiguous())
                };
                outcome.chains.insert(mapping_id.clone(), chain.clone());
                mapped_sources.insert(column_facts.name.clone());
                columns.push(Mapping {
                    mapping_id,
                    source: vec![column_facts.name.clone()],
                    target: field.clone(),
                    part_targets: None,
                    template: None,
                    disposition: Disposition::Mapped,
                    status,
                    score_bp: entry.score_bp,
                    margin_bp: entry.margin_bp,
                    ops: scored_ops.clone(),
                    lossy: chain.lossy.clone(),
                    expected_conformance_bp: chain.measure.coverage_bp(),
                    evidence_hash: evidence_of(&chain, &scored),
                });
                outcome.diff.added.push(column_facts.name.clone());
            }

            let natural_key = if structure.natural_key.is_empty() {
                let structural = structural_key_columns(&pre_structure, dataset);
                let declared = natural_key_of(&object_facts.object);
                // The compile requires every natural-key column to be mapped, part
                // of the structure, or on the source profile's closed technical
                // list: a technical column is carried by the provenance path and by
                // the audit archive join key, so it may be the key
                // (IMPLEMENTATION_NOTES.md D-93, D-109).
                let usable = |column: &String| -> bool {
                    structural.contains(column)
                        || mapped_sources.contains(column)
                        || is_technical(column, &technical)
                };
                if declared.is_empty() || !declared.iter().all(usable) {
                    structural
                } else {
                    declared
                }
            } else {
                // A natural-key column is consumed by the key (docs/03 section 2.1)
                // and the compile requires it to be mapped or part of the
                // structure; a technical column is neither, so it cannot stay in
                // the key. The change is recorded (docs/13 section 11.2).
                let structural = structural_key_columns(&pre_structure, dataset);
                // A template may write the key's columns bare (`SUBJID`) or already
                // qualified (`LB.SUBJID`): qualifying twice would make every
                // column unusable and leave the table without a key.
                let prefix = format!("{dataset}.");
                let declared: Vec<String> = structure
                    .natural_key
                    .iter()
                    .map(|column| {
                        if column.starts_with(&prefix) {
                            column.clone()
                        } else {
                            format!("{prefix}{column}")
                        }
                    })
                    .collect();
                let kept: Vec<String> = declared
                    .iter()
                    .filter(|column| {
                        structural.contains(*column)
                            || mapped_sources.contains(*column)
                            || is_technical(column, &technical)
                    })
                    .cloned()
                    .collect();
                for column in &declared {
                    if !kept.contains(column) {
                        outcome.warnings.push(format!(
                            "the natural key of {dataset} declared {column}, which is neither \
                         mapped nor part of the structural key; it is not part of the key"
                        ));
                    }
                }
                kept
            };
            // 3. The triage of every column with no destination. A column the
            // structural key consumes is **not** dropped: its cells are consumed by
            // the key (docs/03 §2.1).
            let pair_structure = structure_of(
                structure,
                dataset,
                &item_groups,
                form,
                view::form_repeats(design, form),
                design,
                &natural_key,
                &event_group_of,
                Some(&mut outcome.warnings),
            );
            let structural_sources: BTreeSet<String> = pair_structure
                .as_ref()
                .map(|value| {
                    [
                        &value.site,
                        &value.subject,
                        &value.event_group,
                        &value.event,
                        &value.item_group,
                    ]
                    .iter()
                    .flat_map(|component| component.source.iter().cloned())
                    .collect()
                })
                .unwrap_or_default();
            // The columns a triage reads, with the function each one declares.
            // Only these get rows, and each row carries only the other columns
            // its function reads (block 20b).
            let mut wanted: BTreeMap<String, Option<DeclaredFunction>> = BTreeMap::new();
            for column in &object_facts.columns {
                if mapped_sources.contains(&column.name)
                    || structural_sources.contains(&column.name)
                {
                    continue;
                }
                wanted.insert(
                    column.column.clone(),
                    declared_function_for(template, dataset, column),
                );
            }
            let rows = triage_rows(directory, object_facts, &wanted)?;
            for column in &object_facts.columns {
                if mapped_sources.contains(&column.name)
                    || structural_sources.contains(&column.name)
                {
                    continue;
                }
                let function = wanted.get(&column.column).cloned().flatten();
                let column_rows: Vec<&TriageRow> = rows
                    .iter()
                    .filter(|row| row.column == column.column)
                    .collect();
                // A signed `NO_INFORMATION` column decision drops the source
                // column: it is carried with its proof and never assigned an
                // item (docs/11 §3.2; C_massive's `DM.AGE`, D-209).
                //
                // The proof is the triage evidence of the column when the
                // engine can re-prove the class on this study. A declared
                // function the engine cannot evaluate has no computed proof:
                // the proof is then the **declaration that authorises the
                // drop** — the template's exclusion, hashed — and the engine
                // says so instead of inventing a verification (D-233). A drop
                // with no declaration and no proof stays without one, and the
                // compile refuses it.
                if request.dropped_sources.contains(&column.name) {
                    let verdict = triage::triage(
                        &column.name,
                        column_rows.iter().copied(),
                        function.as_ref(),
                        &technical,
                        &BTreeMap::new(),
                        &BTreeMap::new(),
                    );
                    let exclusion = template.and_then(|t| t.exclusion_of(dataset, &column.column));
                    let (class, proof_hash) = if verdict.proves_no_information() {
                        (verdict.class, verdict.proof_hash())
                    } else {
                        match exclusion {
                            Some(exclusion) => {
                                (exclusion.triage, Some(declared_exclusion_hash(exclusion)))
                            }
                            None => (crucible_core::taxonomy::TriageClass::Redundant, None),
                        }
                    };
                    dropped.push(Dropped {
                        source: column.name.clone(),
                        reason_code: ReasonCode::NoTargetItem,
                        content_digest: content_digest_of(column),
                        outcome: Some(SourceOutcome::NoInformation),
                        triage: Some(class),
                        proof_hash,
                    });
                    continue;
                }
                let verdict = triage::triage(
                    &column.name,
                    column_rows.iter().copied(),
                    function.as_ref(),
                    &technical,
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                );
                let content_digest = content_digest_of(column);
                if verdict.proves_no_information() {
                    dropped.push(Dropped {
                        source: column.name.clone(),
                        reason_code: ReasonCode::NoTargetItem,
                        content_digest,
                        outcome: Some(SourceOutcome::NoInformation),
                        triage: Some(verdict.class),
                        proof_hash: verdict.proof_hash(),
                    });
                } else {
                    // A `CLINICAL` column is **not** dropped: with an EDC target a
                    // dropped column must be `NO_INFORMATION` or
                    // `SPONSOR_DECLINED`, and clinical information with no item goes
                    // to the design change of H-249.
                    outcome.new_items.push(NewItem {
                        source: column.name.clone(),
                        dataset: dataset.clone(),
                        column: column.column.clone(),
                        content_digest,
                    });
                }
                outcome.triage.push((column.name.clone(), verdict));
            }
            mapped_by_dataset.extend(mapped_sources.iter().cloned());

            let policies = request.policies.get(dataset).cloned().unwrap_or_default();
            let policy_hash = Plan::policy_hash_of_pair(&pair_name, &policies);
            pairs.push(PlanPair {
                pair: pair_name.clone(),
                row_scope: structure.row_scope.clone(),
                structure: pair_structure,
                columns,
                dropped,
                policies,
                policy_hash,
            });

            let union_tag = structure
                .union_tag
                .clone()
                .unwrap_or_else(|| dataset.clone());
            let object = objects
                .entry(form.to_string())
                .or_insert_with(|| PlanObject {
                    target: form.to_string(),
                    form: MappingForm::TableToObject,
                    sources: Vec::new(),
                    union_dedupe: None,
                    idempotency: Idempotency {
                        field: None,
                        mode: IdempotencyMode::Structural,
                    },
                    pairs: Vec::new(),
                });
            object.sources.push(PlanSource {
                table: dataset.clone(),
                union_tag,
                natural_key,
            });
            if object.sources.len() > 1 {
                object.form = MappingForm::ObjectUnion;
            }
            object.pairs.extend(pairs);
        } // one structure entry of the dataset
        settle_new_items(&mut outcome.new_items, first_new_item, &mapped_by_dataset);
    }

    // The entries that declare an event without a dataset: their `when`
    // condition names the datasets they read (`LOGS event`).
    for entry in template
        .map(|t| t.derived_event_entries())
        .unwrap_or_default()
    {
        match event_source_of(entry, None, design, &event_group_of) {
            Ok(source) => event_sources.push(source),
            Err(detail) => outcome.warnings.push(format!(
                "the event entry {} is not applicable: {detail}",
                entry.target.clone().unwrap_or_default()
            )),
        }
    }
    // An event source whose structure entry declares no `event_date` takes it
    // from the mapping entry the template writes for the event date of the
    // event level (`{"form": "(event)", "item": "event_date"}`): the date is
    // an INTERP input of the event, not a column of the form (docs/21 §0.7).
    if let Some(template) = template {
        for source in event_sources.iter_mut() {
            if source.event_date.is_some() {
                continue;
            }
            let Some(dataset) = source.dataset.clone() else {
                continue;
            };
            let Some(entry) = template.entries.iter().find(|entry| {
                entry.source.dataset == dataset
                    && entry.target().is_some_and(|target| {
                        target.form == "(event)" && target.item == "event_date"
                    })
            }) else {
                continue;
            };
            let Some(column) = entry.source.first_column() else {
                continue;
            };
            source.event_date = Some(crate::plan::model::EventDate {
                source: vec![format!("{dataset}.{column}")],
                ops: entry.ops.clone(),
                filter: None,
            });
        }
    }
    // A column an event source reads is consumed by the event, not a new item
    // of a form of its dataset (finding F-6).
    let read_by_events = event_source_columns(&event_sources);
    settle_new_items(&mut outcome.new_items, 0, &read_by_events);
    outcome.plan.event_sources = event_sources;

    outcome.plan.objects = objects.into_values().collect();
    outcome.plan.load_order = outcome
        .plan
        .objects
        .iter()
        .map(|object| object.target.clone())
        .collect();

    // A mapping that does not compile is **not** proposed: it is removed and
    // its source columns go to the triage, so that nothing is lost and the plan
    // that reaches sign-off 1 is one the compile accepts (docs/04 section 2.8).
    let mut bound_tables = Tables {
        enums: enums.clone(),
        parents_in_b: BTreeMap::new(),
        v_lookup: BTreeMap::new(),
    };
    for (name, table) in &outcome.enum_bindings {
        bound_tables.enums.insert(name.clone(), table.clone());
    }
    let removed = prune_uncompilable(
        &mut outcome.plan,
        &contract,
        rulepack,
        &bound_tables,
        semantics,
        &facts,
        &mut outcome.new_items,
        &mut outcome.warnings,
    );
    for entry in &removed {
        outcome.diff.not_applicable.push((
            entry.clone(),
            "the mapping does not compile and was not proposed".to_string(),
        ));
    }
    (outcome.undecided, outcome.proven_outside_plan) =
        columns_outside_plan(directory, manifest, template, &facts, &outcome.plan)?;
    outcome.facts = facts;
    Ok(outcome)
}

/// The source columns the plan neither carries nor proves empty of information
/// (docs/04 §4.5.1, H-249, H-250).
///
/// It is read from the **finished** plan and from the columns of the extract,
/// not from what each step of the build remembered to report: a column of a
/// dataset with no pair, of a dataset that only feeds events or of a mapping
/// that did not compile is on the list like any other. The hierarchy columns
/// of the source profile are not: every row of B carries them as its legacy
/// identity (docs/04 §3.3).
///
/// The second list is the ones a proof does leave out, with the proof.
fn columns_outside_plan(
    directory: &Path,
    manifest: &ExtractManifest,
    template: Option<&MappingTemplate>,
    facts: &BTreeMap<String, ObjectFacts>,
    plan: &Plan,
) -> Result<(Vec<String>, Vec<DroppedOutsidePlan>)> {
    let structural = triage::profile_structural_list_of(&manifest.source.profile);
    let technical = triage::technical_list_of(
        &manifest.source.profile,
        &template
            .map(|t| t.source_profile_technical_list.clone())
            .unwrap_or_default(),
    );
    let consumed = consumed_sources(plan);
    let mut undecided = Vec::new();
    let mut proven = Vec::new();
    for (dataset, object_facts) in facts {
        let mut wanted: BTreeMap<String, Option<DeclaredFunction>> = BTreeMap::new();
        for column in &object_facts.columns {
            if consumed.contains(&column.name) || is_technical(&column.name, &structural) {
                continue;
            }
            wanted.insert(
                column.column.clone(),
                declared_function_for(template, dataset, column),
            );
        }
        let verdicts = |wanted: &BTreeMap<String, Option<DeclaredFunction>>,
                        rows: &[TriageRow]|
         -> Vec<(&ColumnFacts, Triage)> {
            object_facts
                .columns
                .iter()
                .filter_map(|column| {
                    let function = wanted.get(&column.column)?;
                    let verdict = triage::triage(
                        &column.name,
                        rows.iter().filter(|row| row.column == column.column),
                        function.as_ref(),
                        &technical,
                        &BTreeMap::new(),
                        &BTreeMap::new(),
                    );
                    Some((column, verdict))
                })
                .collect()
        };
        let (mut left_out, open): (Vec<_>, Vec<_>) =
            verdicts(&wanted, &triage_rows(directory, object_facts, &wanted)?)
                .into_iter()
                .partition(|(_, verdict)| verdict.proves_no_information());
        // The label of the visit repeats the event of the row: it is tried on
        // what is left, in the datasets whose profile names the event.
        let event = format!("{dataset}.{}", triage::EVENT_COLUMN);
        let names_event = is_technical(triage::EVENT_COLUMN, &structural)
            && object_facts
                .columns
                .iter()
                .any(|column| column.name == event);
        let retried = if names_event {
            let copy = DeclaredFunction::Copy { of: event.clone() };
            let mut wanted: BTreeMap<String, Option<DeclaredFunction>> = open
                .iter()
                .map(|(column, _)| (column.column.clone(), Some(copy.clone())))
                .collect();
            let rows = triage_rows(directory, object_facts, &wanted)?;
            for (column, function) in &mut wanted {
                *function = triage::event_label_function(
                    rows.iter().filter(|row| row.column == *column),
                    &event,
                );
            }
            verdicts(&wanted, &rows)
        } else {
            open
        };
        for (column, verdict) in retried {
            if verdict.proves_no_information() {
                left_out.push((column, verdict));
            } else {
                undecided.push(column.name.clone());
            }
        }
        proven.extend(
            left_out
                .into_iter()
                .map(|(column, verdict)| DroppedOutsidePlan {
                    object: dataset.clone(),
                    rows: object_facts.object.rows,
                    dropped: Dropped {
                        source: column.name.clone(),
                        reason_code: ReasonCode::NoTargetItem,
                        content_digest: content_digest_of(column),
                        outcome: Some(SourceOutcome::NoInformation),
                        triage: Some(verdict.class),
                        proof_hash: verdict.proof_hash(),
                    },
                }),
        );
    }
    Ok((undecided, proven))
}

/// A column a proof leaves out of a dataset that has no pair in the plan.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DroppedOutsidePlan {
    /// The dataset.
    pub object: String,
    /// Its rows.
    pub rows: u64,
    /// The column, its reason and the hash of its proof.
    pub dropped: Dropped,
}

/// Every source column a plan reads: the mappings, the columns it drops with a
/// proof, the structural keys and the event sources.
fn consumed_sources(plan: &Plan) -> BTreeSet<String> {
    fn component(out: &mut BTreeSet<String>, value: &StructureComponent) {
        out.extend(value.source.iter().cloned());
    }
    let qualified = |dataset: &str, name: &str| {
        if name.contains('.') {
            name.to_string()
        } else {
            format!("{dataset}.{name}")
        }
    };
    let mut out = BTreeSet::new();
    for (_, pair) in plan.pairs() {
        let dataset = pair.pair.split('\u{2192}').next().unwrap_or_default();
        for mapping in &pair.columns {
            out.extend(mapping.source.iter().cloned());
        }
        out.extend(pair.dropped.iter().map(|dropped| dropped.source.clone()));
        if let Some(structure) = &pair.structure {
            for value in [
                &structure.site,
                &structure.subject,
                &structure.event_group,
                &structure.event,
                &structure.item_group,
            ] {
                component(&mut out, value);
            }
            for rule in &structure.sequences {
                out.extend(rule.order_by.iter().map(|name| qualified(dataset, name)));
            }
        }
    }
    for source in &plan.event_sources {
        let dataset = source.dataset.as_deref().unwrap_or_default();
        for value in [
            &source.site,
            &source.subject,
            &source.event_group,
            &source.event,
        ] {
            component(&mut out, value);
        }
        if let Some(date) = &source.event_date {
            out.extend(date.source.iter().map(|name| qualified(dataset, name)));
            if let Some(filter) = &date.filter {
                out.insert(qualified(dataset, &filter.column));
            }
        }
        out.extend(
            source
                .legacy_identity
                .iter()
                .map(|name| qualified(dataset, name)),
        );
        for rule in &source.sequences {
            out.extend(rule.order_by.iter().map(|name| qualified(dataset, name)));
        }
    }
    out
}

/// The event source of an event-level structure entry (docs/04 §2.17.3).
///
/// `dataset` is `None` for an entry that reads several datasets through its
/// `when` condition (`LOGS event`); the site and the subject then come from
/// the row that satisfies the condition.
fn event_source_of(
    entry: &crate::gate2::template::TemplateStructure,
    dataset: Option<&str>,
    design: &StudyDesign,
    event_group_of: &BTreeMap<String, String>,
) -> std::result::Result<crate::plan::model::EventSource, String> {
    use crate::gate2::template::StructureSource;
    use crate::plan::model::{EventDate, EventSource, SequenceRule};

    let name = dataset
        .map(|dataset| {
            format!(
                "{dataset}\u{2192}{}",
                entry.target.clone().unwrap_or_else(|| "event".to_string())
            )
        })
        .unwrap_or_else(|| entry.target.clone().unwrap_or_else(|| "event".to_string()));

    let component = |source: &Option<StructureSource>, fallback: &str| -> StructureComponent {
        match source {
            Some(StructureSource::Constant { constant }) => StructureComponent {
                source: Vec::new(),
                ops: vec![Op::Constant {
                    value: crate::transform::ops::ConstValue::Text {
                        v: constant.clone(),
                    },
                }],
            },
            Some(StructureSource::Column {
                column,
                map_enum,
                ops,
                source,
            }) => {
                let sources = if source.is_empty() {
                    vec![format!("{}.{column}", dataset.unwrap_or(""))]
                } else {
                    source.clone()
                };
                let mut operations = ops.clone();
                if operations.is_empty() {
                    operations.push(Op::Trim {
                        side: crate::transform::text::Side::Both,
                    });
                    if let Some(table) = map_enum {
                        operations.push(Op::MapEnum {
                            table: table.clone(),
                            on_missing: Some(crate::transform::ops::OnMissing::Error),
                            target: Some(crate::transform::ops::EnumTarget::Codelist),
                        });
                    }
                }
                StructureComponent {
                    source: sources,
                    ops: operations,
                }
            }
            None => StructureComponent {
                source: vec![format!("{}.{fallback}", dataset.unwrap_or(""))],
                ops: vec![Op::Trim {
                    side: crate::transform::text::Side::Both,
                }],
            },
        }
    };

    let event = component(&entry.event, "EVENTOID");
    let event_group = match &entry.event_group {
        Some(_) => component(&entry.event_group, "EVENTOID"),
        None => {
            // An event belongs to exactly one event group (docs/05 §1.6.2).
            let constant_event = entry.event.as_ref().and_then(|source| match source {
                StructureSource::Constant { constant } => Some(constant.clone()),
                _ => None,
            });
            match constant_event {
                Some(event) => {
                    let group = event_group_of
                        .get(&event)
                        .cloned()
                        .unwrap_or_else(|| event.clone());
                    StructureComponent {
                        source: Vec::new(),
                        ops: vec![Op::Constant {
                            value: crate::transform::ops::ConstValue::Text { v: group },
                        }],
                    }
                }
                None => {
                    let mut ops = event.ops.clone();
                    ops.push(Op::MapEnum {
                        table: DESIGN_EVENT_TO_GROUP.to_string(),
                        on_missing: Some(crate::transform::ops::OnMissing::Error),
                        target: Some(crate::transform::ops::EnumTarget::Codelist),
                    });
                    StructureComponent {
                        source: event.source.clone(),
                        ops,
                    }
                }
            }
        }
    };

    // The event must be an event of the design: an event source never invents
    // one (docs/04 §2.17.3).
    let declared = match &entry.event {
        Some(StructureSource::Constant { constant }) => Some(constant.clone()),
        _ => None,
    };
    if let Some(event) = &declared {
        if !design
            .event_groups
            .iter()
            .flat_map(|group| group.events.iter())
            .any(|candidate| &candidate.name == event)
        {
            return Err(format!("the event {event} is not an event of the design"));
        }
    }

    let event_date = match &entry.event_date {
        None => None,
        Some(date) => Some(EventDate {
            source: date.source.clone(),
            ops: date.ops.clone(),
            filter: match &date.filter {
                None => None,
                Some(text) => Some(parse_column_filter(text)?),
            },
        }),
    };

    let when = match &entry.when {
        None => None,
        Some(text) => Some(parse_when(text)?),
    };

    let prefix = |column: &String| -> String {
        match dataset {
            Some(dataset) if !column.contains('.') => format!("{dataset}.{column}"),
            _ => column.clone(),
        }
    };
    let sequences: Vec<SequenceRule> = entry
        .sequences
        .iter()
        .chain(entry.sequence.iter())
        .filter(|sequence| sequence.level == "event_group")
        .map(|sequence| SequenceRule {
            level: "event_group".to_string(),
            order_by: sequence.order_by.iter().map(prefix).collect(),
            design_order: sequence.design_order.clone(),
        })
        .collect();

    Ok(EventSource {
        pair: name,
        dataset: dataset.map(str::to_string),
        site: component(&entry.site, "SITEID"),
        subject: component(&entry.subject, "SUBJID"),
        event_group,
        event,
        event_date,
        when: when.clone(),
        // The legacy identity of a visit is the `generic_odm` pair
        // `EVENTOID`/`EVENTSEQ` (IMPLEMENTATION_NOTES.md D-164); a derived
        // entry declares no visit identity.
        legacy_identity: match (dataset, when.as_ref()) {
            (Some(dataset), None) => {
                vec![format!("{dataset}.EVENTOID"), format!("{dataset}.EVENTSEQ")]
            }
            _ => Vec::new(),
        },
        sequences,
    })
}

/// `column = 'value'` (the only filter an event date may declare).
fn parse_column_filter(
    text: &str,
) -> std::result::Result<crate::plan::model::ColumnFilter, String> {
    let (left, right) = text
        .split_once('=')
        .ok_or_else(|| format!("the filter `{text}` is not `column = 'value'`"))?;
    let column = left.trim().to_string();
    let value = right.trim();
    let value = value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .ok_or_else(|| format!("the filter `{text}` does not compare with a quoted text"))?;
    if column.is_empty() {
        return Err(format!("the filter `{text}` names no column"));
    }
    Ok(crate::plan::model::ColumnFilter {
        column,
        equals: value.to_string(),
    })
}

/// The closed `when` conditions of an event entry.
///
/// The generated templates write the condition as prose; exactly two shapes
/// are recognised, and any other text is refused so that a plan never depends
/// on an interpretation nobody declared (IMPLEMENTATION_NOTES.md D-163):
///
/// * `the subject has no <DATASET> row mapped to <EVENT>`;
/// * `the subject has a row in <D1>, <D2> ... or <Dn>`.
fn parse_when(text: &str) -> std::result::Result<crate::plan::model::EventWhen, String> {
    use crate::plan::model::EventWhen;
    let trimmed = text.trim().trim_end_matches('.');
    let lowered = trimmed.to_ascii_lowercase();
    if let Some(rest) = lowered.strip_prefix("the subject has no ") {
        // The dataset and the event keep the case of the template.
        let original = &trimmed[trimmed.len() - rest.len()..];
        let (dataset, event) = original
            .split_once(" row mapped to ")
            .ok_or_else(|| format!("`{text}` is not a recognised condition"))?;
        return Ok(EventWhen::EventAbsentFrom {
            dataset: dataset.trim().to_string(),
            event: event.trim().to_string(),
        });
    }
    if let Some(rest) = lowered.strip_prefix("the subject has a row in ") {
        let original = &trimmed[trimmed.len() - rest.len()..];
        let datasets: Vec<String> = original
            .split(',')
            .flat_map(|part| part.split(" or "))
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect();
        if datasets.is_empty() {
            return Err(format!("`{text}` names no dataset"));
        }
        return Ok(EventWhen::SubjectHasRowIn { datasets });
    }
    Err(format!(
        "`{text}` is not one of the declared conditions of an event entry"
    ))
}

/// The codelist of an item of the design, when it names one (docs/05 §1.6.2).
fn codelist_of(design: &StudyDesign, form: &str, item: &str) -> Option<String> {
    design
        .forms
        .iter()
        .filter(|entry| entry.name == form)
        .flat_map(|entry| entry.item_groups.iter())
        .flat_map(|group| group.items.iter())
        .find(|entry| entry.name == item)
        .and_then(|entry| entry.codelist.clone())
}

/// The TEXT values a chain's prefix produces from the distinct values of its
/// sources, with their cell counts.
fn produced_texts(
    prefix: &[Op],
    columns: &[ColumnFacts],
    bound: &[String],
    ctx: &Context<'_>,
) -> BTreeMap<String, u64> {
    let mut out: BTreeMap<String, u64> = BTreeMap::new();
    for name in bound {
        let Some(facts) = columns.iter().find(|facts| facts.name == *name) else {
            continue;
        };
        for (value, count) in &facts.values {
            let (produced, _) =
                crate::gate2::propose::run_chain_inputs(prefix, std::slice::from_ref(value), ctx);
            if let crucible_core::canonical::Value::Text(text) = produced {
                *out.entry(text).or_insert(0) += count;
            }
        }
    }
    out
}

/// The index of the `map_enum` a chain writes its value with.
///
/// A trailing `null_map` that only converts `EMPTY` to `NULL` produces no
/// value (docs/21 §12), so the compile reads the operation before it; the
/// builder reads the same operation.
fn effective_map_enum(ops: &[Op]) -> Option<usize> {
    ops.iter()
        .rposition(|op| !matches!(op, Op::NullMap { to: None, .. }))
        .filter(|index| matches!(ops[*index], Op::MapEnum { .. }))
}

/// Binds the enum table of a chain that ends with `map_enum` to this study.
///
/// A template table is shared by every item of a form set, so it holds entries
/// no row of this study reaches for this mapping; such an entry must not make
/// the plan uncompilable (docs/04 §2.8 checks the values the plan can write).
/// The plan therefore names `<table>@<mapping_id>`, a table narrowed to the
/// entries the mapping's sources produce; the engine assembles it next to the
/// template's tables (IMPLEMENTATION_NOTES.md D-99). The **unit component** of
/// a `UnitCodelist` item is narrowed the same way: one table for every unit of
/// a form (`vs_unit_to_code`) holds codes of several unit codelists.
///
/// Returns the bound entries with their cell counts.
#[allow(clippy::too_many_arguments)]
fn bind_enum_table(
    ops: &mut [Op],
    mapping_id: &str,
    columns: &[ColumnFacts],
    bound: &[String],
    ctx: &Context<'_>,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
    bindings: &mut BTreeMap<String, BTreeMap<String, String>>,
) -> BTreeMap<String, (String, u64)> {
    let mut out: BTreeMap<String, (String, u64)> = BTreeMap::new();
    let Some(index) = effective_map_enum(ops) else {
        return out;
    };
    // The texts the chain produces **before** the `map_enum`: the source values
    // of the table.
    let produced = produced_texts(&ops[..index], columns, bound, ctx);
    let Op::MapEnum { table, .. } = &mut ops[index] else {
        return out;
    };
    let Some(full) = enums.get(table.as_str()) else {
        return out;
    };
    let narrowed: BTreeMap<String, String> = full
        .iter()
        .filter(|(source_value, _)| produced.contains_key(*source_value))
        .map(|(source_value, code)| (source_value.clone(), code.clone()))
        .collect();
    for (source_value, code) in &narrowed {
        let cells = produced.get(source_value).copied().unwrap_or(0);
        out.insert(source_value.clone(), (code.clone(), cells));
    }
    if narrowed.len() < full.len() {
        let name = format!("{table}@{mapping_id}");
        bindings.insert(name.clone(), narrowed);
        *table = name;
    }
    out
}

/// The tables a chain reads once `bind_enum_table` has narrowed its `map_enum`
/// table to the values of this study under a new name: `None` when the chain
/// names a table the base tables already hold (nothing was narrowed).
fn with_bound_table(
    ops: &[Op],
    base: &Tables,
    bindings: &BTreeMap<String, BTreeMap<String, String>>,
) -> Option<Tables> {
    let index = effective_map_enum(ops)?;
    let Op::MapEnum { table, .. } = &ops[index] else {
        return None;
    };
    if base.enums.contains_key(table.as_str()) {
        return None;
    }
    let narrowed = bindings.get(table.as_str())?;
    let mut tables = base.clone();
    tables.enums.insert(table.clone(), narrowed.clone());
    Some(tables)
}

/// The codelist codes a chain writes and the design does not have: they need a
/// **codelist extension** in a design change (docs/04 §2.14, H-249). Only the
/// codes this study actually produces are listed.
fn codelist_extensions_of(
    entries: &BTreeMap<String, (String, u64)>,
    field: &ContractField,
    dataset: &str,
    column: &str,
    ops: &[Op],
    codelist: Option<String>,
) -> Vec<CodelistExtension> {
    let mut out = Vec::new();
    if field.data_type != crate::plan::contract::FieldType::Codelist
        && field.data_type != crate::plan::contract::FieldType::UnitCodelist
    {
        return out;
    }
    let Some(index) = effective_map_enum(ops) else {
        return out;
    };
    let Op::MapEnum { table, .. } = &ops[index] else {
        return out;
    };
    for (source_value, (code, cells)) in entries {
        if field.allows(code) || *cells == 0 {
            continue;
        }
        // A label is not a missing code: the plan must map codes (docs/04 §2.8).
        let is_label = field
            .allowed_values
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|value| value.label.as_deref() == Some(code.as_str()) && value.name != *code);
        if is_label {
            continue;
        }
        out.push(CodelistExtension {
            dataset: dataset.to_string(),
            column: column.to_string(),
            field: field.name.clone(),
            codelist: codelist.clone(),
            table: table.clone(),
            source_value: source_value.clone(),
            code: code.clone(),
            cells: *cells,
        });
    }
    out
}

/// Removes every mapping the compile refuses, until the plan compiles.
///
/// The loop is bounded by the number of mappings: each pass removes at least
/// one. A refusal that names no mapping and no pair is not fixable here and
/// stops the loop, so the caller sees the plan as it is.
#[allow(clippy::too_many_arguments)]
fn prune_uncompilable(
    plan: &mut Plan,
    contract: &ContractView,
    rulepack: &Rulepack,
    tables: &Tables,
    semantics: &Semantics,
    facts: &BTreeMap<String, ObjectFacts>,
    new_items: &mut Vec<NewItem>,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let mut removed: Vec<String> = Vec::new();
    let limit = plan
        .pairs()
        .iter()
        .map(|(_, pair)| pair.columns.len())
        .sum::<usize>()
        + 1;
    for _ in 0..limit {
        let compiled = crate::plan::compile::compile(
            plan,
            contract,
            rulepack,
            tables,
            semantics,
            &crate::plan::compile::Approvals::default(),
        );
        let error = match compiled {
            Ok(_) => break,
            Err(error) => error,
        };
        // A codelist code the design does not have is not a defect of the
        // mapping: the plan needs a codelist extension in a design change
        // (docs/04 §2.14, H-249). The mapping stays and the plan does not
        // compile until the design change is applied.
        if error.reason == ReasonCode::PicklistValueAbsent {
            warnings.push(format!(
                "the plan needs a codelist extension before it compiles: {}",
                error.detail
            ));
            break;
        }
        // A refusal that names no mapping is not something pruning can fix: it
        // is a finding about the plan (a required field with no mapping, for
        // instance) and the caller must see the plan as it is.
        let Some(mapping_id) = error.mapping_id.clone() else {
            warnings.push(format!(
                "the compile refused the plan and the refusal names no mapping: {}",
                error.detail
            ));
            break;
        };
        let mut removed_here: Vec<String> = Vec::new();
        let mut removed_sources: Vec<String> = Vec::new();
        for object in plan.objects.iter_mut() {
            for pair in object.pairs.iter_mut() {
                let matches_pair = error.pair.as_deref() == Some(pair.pair.as_str());
                if !matches_pair {
                    continue;
                }
                pair.columns.retain(|mapping| {
                    let drop_it = mapping.mapping_id == mapping_id;
                    if drop_it {
                        removed_here.push(mapping.mapping_id.clone());
                        removed_sources.extend(mapping.source.iter().cloned());
                        warnings.push(format!(
                            "mapping {} ({} -> {}, template {:?}) does not compile: {} ops {:?}",
                            mapping.mapping_id,
                            mapping.source.join("+"),
                            mapping.target,
                            mapping.template.as_ref().map(|t| t.entry.clone()),
                            error.detail,
                            mapping.ops.iter().map(|op| op.name()).collect::<Vec<_>>()
                        ));
                    }
                    !drop_it
                });
            }
        }
        if removed_here.is_empty() {
            warnings.push(format!(
                "the compile refused the plan and the refusal names no mapping: {}",
                error.detail
            ));
            break;
        }
        for id in &removed_here {
            if !removed.contains(id) {
                removed.push(id.clone());
            }
        }
        // The sources of a removed mapping have no destination: they are
        // clinical information with no item, which is the input of the design
        // change of H-249 (docs/23 section 3.4). A source another mapping
        // still consumes is not one of them.
        for source in &removed_sources {
            let still_mapped = plan.objects.iter().any(|object| {
                object.pairs.iter().any(|pair| {
                    pair.columns
                        .iter()
                        .any(|mapping| mapping.source.contains(source))
                })
            });
            if still_mapped || new_items.iter().any(|item| item.source == *source) {
                continue;
            }
            let (dataset, column) = match source.split_once('.') {
                Some((dataset, column)) => (dataset.to_string(), column.to_string()),
                None => (String::new(), source.clone()),
            };
            let content_digest = facts
                .get(&dataset)
                .and_then(|object| object.columns.iter().find(|facts| facts.name == *source))
                .map(content_digest_of)
                .unwrap_or_default();
            new_items.push(NewItem {
                source: source.clone(),
                dataset,
                column,
                content_digest,
            });
        }
    }
    removed
}

/// `policy_hash` of a pair with an empty policy list.
trait PolicyHashOf {
    fn policy_hash_of_pair(pair: &str, policies: &[String]) -> String;
}

impl PolicyHashOf for Plan {
    fn policy_hash_of_pair(pair: &str, policies: &[String]) -> String {
        let value = serde_json::json!({ "pair": pair, "policies": policies });
        let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
        Hash::of(&bytes).to_b3()
    }
}

/// The candidate fields of every column of a dataset that the template did not
/// claim (docs/04 §2.5-§2.6).
#[allow(clippy::too_many_arguments)]
fn build_candidates(
    object: &ObjectFacts,
    contract_object: &ContractObject,
    semantics: &Semantics,
    claimed: &BTreeSet<String>,
    claimed_fields: &BTreeSet<String>,
    structural: &BTreeSet<String>,
    rulepack: &Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
    technical: &[String],
    not_mapped_design_items: &BTreeSet<String>,
    dropped_sources: &BTreeSet<String>,
) -> Vec<ColumnCandidates> {
    let mut out = Vec::new();
    for column in &object.columns {
        // A column the structural key consumes is not a candidate for an item,
        // and neither is a column of the source profile's closed technical
        // list: it is carried by another path and never reaches an item
        // (docs/23 §3.5).
        if claimed.contains(&column.name) || structural.contains(&column.name) {
            continue;
        }
        // A column a signed `NO_INFORMATION` decision drops is never a candidate
        // (IMPLEMENTATION_NOTES.md D-209).
        if dropped_sources.contains(&column.name) {
            continue;
        }
        let bare = column
            .name
            .rsplit('.')
            .next()
            .unwrap_or(&column.name)
            .to_ascii_uppercase();
        if technical
            .iter()
            .any(|entry| entry.to_ascii_uppercase() == bare)
        {
            continue;
        }
        let profile = column.profile();
        let mut candidates = Vec::new();
        for field in contract_object.fields.values() {
            if claimed_fields.contains(&field.name) {
                continue;
            }
            // A field the target computes — `derived_by` or a rule of the design
            // that writes it — is never a mapping target (D-209; C_massive's
            // `DM.AGE`, rule R01).
            if field.derived {
                continue;
            }
            // A design item the template declares **not mapped** is never a
            // candidate: the assignment must not give it a source column
            // (IMPLEMENTATION_NOTES.md D-125).
            if not_mapped_design_items.contains(&format!("{}.{}", contract_object.name, field.name))
            {
                continue;
            }
            let scored = score(&profile, &field_profile(field), semantics);
            if scored.veto.is_some() {
                continue;
            }
            // docs/04 §2.4 proposes the chain before §2.5 scores the pair: a
            // pair with no candidate chain is not a candidate at all, so the
            // assignment never assigns a column to a field it cannot reach.
            if propose::candidates(&column.summary, field, rulepack, enums).is_empty() {
                continue;
            }
            candidates.push(Candidate {
                field: field.name.clone(),
                score_bp: scored.total_bp,
            });
        }
        out.push(ColumnCandidates {
            column: column.name.clone(),
            candidates,
        });
    }
    out
}

/// Resolves the operations of a template entry against this study.
fn resolve_ops(
    entry: &TemplateEntry,
    field: &ContractField,
    columns: &[ColumnFacts],
    bound: &[String],
    rulepack: &Rulepack,
) -> Vec<Op> {
    let observed_scale = bound
        .first()
        .and_then(|name| columns.iter().find(|facts| facts.name == *name))
        .and_then(|facts| {
            facts
                .values
                .iter()
                .filter_map(|(value, _)| match value {
                    RawValue::Decimal { scale, .. } => Some(*scale),
                    _ => None,
                })
                .max()
        })
        .unwrap_or(0);
    let mut out = Vec::with_capacity(entry.ops.len());
    let is_text = bound
        .first()
        .and_then(|name| columns.iter().find(|facts| facts.name == *name))
        .map(|facts| facts.summary.has_text())
        .unwrap_or(true);
    // A text operation is legal when the **item** holds text (docs/21 §2): a
    // column of digits that the design files as `text` — C_massive's
    // `LB.LBORRES` — is a text column, and its `null_map` must survive. Without
    // this the entry keeps no operation at all and the item is silently
    // unmapped, which loses 1.1 M values of the study.
    let target_is_text = matches!(
        field.data_type,
        crate::plan::contract::FieldType::Text | crate::plan::contract::FieldType::Codelist
    );
    let source_is_text = is_text;
    let is_text = is_text || target_is_text;
    for op in &entry.ops {
        let mut op = op.clone();
        // A text operation is an error on a numeric, date or boolean column
        // (docs/21 §2); the template's leading `trim` is dropped for such a
        // column and the change is recorded by the caller (docs/13 §11.2).
        if !is_text
            && out.is_empty()
            && matches!(
                op,
                Op::Trim { .. } | Op::NormalizeCase { .. } | Op::NullMap { .. }
            )
        {
            continue;
        }
        if entry.scale_from_source {
            if let Op::Cast {
                to: crate::transform::ops::CastTo::Decimal,
                scale,
                ..
            } = &mut op
            {
                if scale.is_none() {
                    *scale = Some(field.precision.unwrap_or(observed_scale));
                }
            }
        }
        // docs/21 §3: a cast that can lose precision declares its rounding, and
        // a text → number cast declares its separators. A template that omits
        // them is completed with the declared defaults and the change is listed
        // by the caller (docs/13 §11.2).
        if let Op::Cast {
            to,
            scale,
            rounding,
            decimal_sep,
            group_sep,
            ..
        } = &mut op
        {
            if matches!(
                to,
                crate::transform::ops::CastTo::Int | crate::transform::ops::CastTo::Decimal
            ) {
                if rounding.is_none() {
                    *rounding = Some(crate::transform::decimal::Rounding::HalfEven);
                }
                if decimal_sep.is_none() {
                    *decimal_sep = Some('.');
                }
                if group_sep.is_none() {
                    *group_sep = Some(crate::transform::ops::GroupSep::None);
                }
                if matches!(to, crate::transform::ops::CastTo::Decimal) && scale.is_none() {
                    *scale = Some(field.precision.unwrap_or(observed_scale));
                }
            }
        }
        if let Op::NullMap { sentinels, .. } = &mut op {
            if sentinels == "global" && bound.len() == 1 {
                let column = &bound[0];
                if rulepack.sentinels.per_column.contains_key(column) {
                    *sentinels = column.clone();
                }
            }
        }
        out.push(op);
    }
    // `normalize_unit` reads a **numeric** value and a text unit (docs/21
    // §12). A text value column therefore needs a cast in front of it.
    let value_is_numeric = bound
        .first()
        .and_then(|name| columns.iter().find(|facts| facts.name == *name))
        .map(|facts| {
            matches!(
                facts.summary.source_type(),
                crate::gate2::scoring::SourceType::Integer
                    | crate::gate2::scoring::SourceType::Decimal
                    | crate::gate2::scoring::SourceType::Float
            )
        })
        .unwrap_or(false);
    if !value_is_numeric
        && out.iter().any(|op| matches!(op, Op::NormalizeUnit { .. }))
        && !matches!(out.first(), Some(Op::Cast { .. }))
    {
        out.insert(
            0,
            Op::Cast {
                to: crate::transform::ops::CastTo::Decimal,
                scale: Some(
                    field
                        .precision
                        .unwrap_or(observed_scale)
                        .max(observed_scale),
                ),
                time_unit: None,
                rounding: Some(crate::transform::decimal::Rounding::HalfEven),
                decimal_sep: Some('.'),
                group_sep: Some(crate::transform::ops::GroupSep::None),
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            },
        );
    }

    // A `RAW_FLOAT` column has no initial value: its first operation must be a
    // `cast` or a serial rule (docs/21 §0.2). A template chain that starts with
    // anything else gets the declared conversion in front of it.
    let is_float = bound
        .first()
        .and_then(|name| columns.iter().find(|facts| facts.name == *name))
        .map(|facts| facts.summary.source_type() == crate::gate2::scoring::SourceType::Float)
        .unwrap_or(false);
    if is_float && !out.first().map(Op::accepts_float).unwrap_or(false) {
        out.insert(
            0,
            Op::Cast {
                to: crate::transform::ops::CastTo::Decimal,
                scale: Some(
                    field
                        .precision
                        .unwrap_or(observed_scale)
                        .max(observed_scale),
                ),
                time_unit: None,
                rounding: Some(crate::transform::decimal::Rounding::HalfEven),
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            },
        );
    }
    // A cast whose target does not produce the format of the destination field
    // is replaced by the cast that does (docs/04 §2.8); the caller lists the
    // change as "changed for this study" (docs/13 §11.2).
    //
    // An item with **no decimals** keeps the `int` the template declared: both
    // casts produce the format of the field, and the text differs (`07` vs
    // `7`, IMPLEMENTATION_NOTES.md D-184). A `cast to decimal` on such an item
    // stays a decimal: its text is the text as entered.
    if let Some(Op::Cast { to, scale, .. }) = out.last_mut() {
        let integral = field.precision.unwrap_or(0) == 0;
        let wanted = match field.data_type {
            crate::plan::contract::FieldType::Decimal => {
                if integral && matches!(to, crate::transform::ops::CastTo::Int) {
                    None
                } else {
                    Some(crate::transform::ops::CastTo::Decimal)
                }
            }
            crate::plan::contract::FieldType::Integer => Some(crate::transform::ops::CastTo::Int),
            _ => None,
        };
        if let Some(wanted) = wanted {
            if *to != wanted {
                *to = wanted;
                if matches!(wanted, crate::transform::ops::CastTo::Decimal) && scale.is_none() {
                    *scale = Some(field.precision.unwrap_or(observed_scale));
                }
            }
        }
    }
    // A `null_map` that does not map `EMPTY` and `WHITESPACE` to null is
    // completed when the destination does not distinguish them (docs/21 §8).
    if !field.distinguishes_empty {
        if let Some(Op::NullMap {
            empty_as, space_as, ..
        }) = out.last_mut()
        {
            if !matches!(empty_as, Some(crate::transform::ops::EmptyAs::Null)) {
                *empty_as = Some(crate::transform::ops::EmptyAs::Null);
            }
            if !matches!(space_as, Some(crate::transform::ops::SpaceAs::Null)) {
                *space_as = Some(crate::transform::ops::SpaceAs::Null);
            }
        }
    }
    // A destination that does not distinguish an empty string from null needs a
    // `null_map` (docs/21 §8); without it the plan does not compile. It goes
    // **before** the operation that produces the field's format, because the
    // compile requires the last operation to be that producer.
    if !field.distinguishes_empty && is_text && !matches!(out.last(), Some(Op::NullMap { .. })) {
        let column = bound
            .first()
            .cloned()
            .unwrap_or_else(|| "global".to_string());
        let null_map = Op::NullMap {
            sentinels: if rulepack.sentinels.per_column.contains_key(&column) {
                column
            } else {
                "global".to_string()
            },
            to: Some(crate::transform::ops::NullTo::Null),
            empty_as: Some(crate::transform::ops::EmptyAs::Null),
            space_as: Some(crate::transform::ops::SpaceAs::Null),
        };
        let append = matches!(
            (out.last(), field.data_type),
            (
                Some(
                    Op::Identity
                        | Op::Trim { .. }
                        | Op::NormalizeCase { .. }
                        | Op::RegexExtract { .. }
                        | Op::Split { .. }
                        | Op::Concat { .. }
                        | Op::Coalesce { .. }
                        | Op::Constant { .. }
                        | Op::Cast {
                            to: crate::transform::ops::CastTo::Text,
                            ..
                        }
                ),
                crate::plan::contract::FieldType::Text
            )
        );
        if append || out.is_empty() {
            out.push(null_map);
        } else {
            let last = out.len() - 1;
            out.insert(last, null_map);
        }
    }
    // A text item fed by a column that holds no text needs the `cast` that
    // produces the item's format (docs/04 §2.8). `resolve_ops` keeps the
    // template's `null_map` for such a column (D-211), and a chain made only of
    // type-preserving operations still yields the source's type: C_massive's
    // `LB.LBORRES` is a column of digits and the design files `LBORRES` as
    // `text`, so without this cast the chain produces an integer and the
    // compile drops the mapping — 1 101 787 `LB` values and 12 480 `LBLOC`
    // values silently unmapped.
    if target_is_text && !source_is_text {
        let type_preserving = out
            .iter()
            .all(|op| matches!(op, Op::NullMap { .. } | Op::Identity));
        if type_preserving {
            let cell = out.last_mut();
            let null_map = if matches!(cell, Some(Op::NullMap { .. })) {
                out.pop()
            } else {
                None
            };
            out.push(Op::Cast {
                to: crate::transform::ops::CastTo::Text,
                scale: None,
                time_unit: None,
                rounding: None,
                decimal_sep: None,
                group_sep: None,
                true_values: None,
                false_values: None,
                hyphens: None,
                utc: None,
                format: None,
                seconds: None,
            });
            // The sentinel mapping goes **after** the cast: a sentinel is a raw
            // text, and the cast is what turns a number into the item's text.
            if let Some(null_map) = null_map {
                out.push(null_map);
            }
        }
    }
    out
}

/// Measures a chain that takes **several** source columns, over every row of
/// the object (docs/04 §8.2: the coverage is exact, never estimated).
fn measure_sources(
    directory: &Path,
    object: &ObjectManifest,
    sources: &[String],
    ops: &[Op],
    ctx: &Context<'_>,
) -> Result<Chain> {
    let names: Vec<&str> = object
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let ordinals: Vec<usize> = sources
        .iter()
        .filter_map(|source| {
            source
                .rsplit('.')
                .next()
                .and_then(|name| names.iter().position(|candidate| *candidate == name))
        })
        .collect();
    let mut measure = crate::gate2::propose::ChainMeasure::default();
    let mut walk = read::RowWalk::new(directory, object);
    while let Some(row) = walk.next_row()? {
        let inputs: Vec<RawValue> = ordinals
            .iter()
            .filter_map(|ordinal| row.cells.get(*ordinal).cloned())
            .collect();
        measure.cells += 1;
        let (value, reasons) = propose::run_chain_inputs(ops, &inputs, ctx);
        if value == crucible_core::canonical::Value::Error {
            measure.uncovered_cells += 1;
            for reason in reasons {
                if reason == ReasonCode::AmbiguousFormat {
                    measure.ambiguous_cells += 1;
                }
                *measure.reasons.entry(reason).or_insert(0) += 1;
            }
        } else {
            measure.covered_cells += 1;
        }
    }
    Ok(Chain {
        ops: ops.to_vec(),
        lossy: propose::losses_of(ops),
        measure,
        rule_ids: Vec::new(),
    })
}

/// Measures a chain over the distinct values of a column.
fn measure_chain(ops: &[Op], column: &ColumnFacts, ctx: &Context<'_>) -> Chain {
    let measure = propose::measure(ops, column.values.iter().cloned(), ctx);
    Chain {
        ops: ops.to_vec(),
        lossy: propose::losses_of(ops),
        measure,
        rule_ids: Vec::new(),
    }
}

/// The status of a mapping (docs/04 §2.13, docs/03 §11.1).
fn status_of(
    scored: &Score,
    chain: &Chain,
    semantics: &Semantics,
    ambiguous: bool,
) -> MappingStatus {
    let auto = scored.veto.is_none()
        && chain.measure.coverage_bp() == 10_000
        && !ambiguous
        && !chain.measure.has_ambiguity();
    if auto {
        MappingStatus::AutoApproved
    } else {
        let _ = semantics.tau_auto_bp;
        MappingStatus::NeedsReview
    }
}

/// The digest of the evidence shown to the human for a mapping: the coverage,
/// the reasons of the uncovered cells and the score components. Never a value.
fn evidence_of(chain: &Chain, scored: &Score) -> String {
    let value = serde_json::json!({
        "chain": chain.describe(),
        "cells": chain.measure.cells,
        "covered": chain.measure.covered_cells,
        "uncovered": chain.measure.uncovered_cells,
        "ambiguous": chain.measure.ambiguous_cells,
        "reasons": chain.measure.reasons.iter()
            .map(|(reason, count)| (reason.as_str().to_string(), *count))
            .collect::<BTreeMap<String, u64>>(),
        "rules": chain.rule_ids,
        "score_bp": scored.total_bp,
        "renormalized": scored.renormalized,
    });
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes).to_b3()
}

/// The keyed digest of the content of a column (docs/02 §A.6).
fn content_digest_of(column: &ColumnFacts) -> String {
    let mut hasher = crucible_core::hash::PlainHasher::new();
    for (value, count) in &column.values {
        hasher.update(&crucible_core::canonical::raw_encode(value));
        hasher.update(&count.to_le_bytes());
    }
    hasher.finish().to_b3()
}

/// The rows of a dataset, as the triage reads them.
fn triage_rows(
    directory: &Path,
    object: &ObjectFacts,
    wanted: &BTreeMap<String, Option<DeclaredFunction>>,
) -> Result<Vec<TriageRow>> {
    let mut out = Vec::new();
    if wanted.is_empty() {
        return Ok(out);
    }
    let names: Vec<String> = object
        .object
        .columns
        .iter()
        .map(|column| format!("{}.{}", object.name, column.name))
        .collect();
    // The other columns **each** declared function reads, by the column the
    // function belongs to. A row carries only the columns its own function
    // reads — never the union of every function of the table — so a table
    // whose one column declares a copy does not put a map on the rows of
    // every other triaged column (block 20b).
    let mut needed_of: BTreeMap<String, Vec<(usize, &String)>> = BTreeMap::new();
    for (bare, function) in wanted {
        let Some(function) = function else { continue };
        let reads: BTreeSet<String> = function.columns_read_in(&object.name).into_iter().collect();
        let ordinals: Vec<(usize, &String)> = names
            .iter()
            .enumerate()
            .filter(|(_, name)| reads.contains(*name))
            .collect();
        if !ordinals.is_empty() {
            needed_of.insert(bare.clone(), ordinals);
        }
    }
    let mut walk = read::RowWalk::new(directory, &object.object);
    while let Some(row) = walk.next_row()? {
        // One `TriageRow` per column that needs a triage, so that the caller
        // can filter by column.
        for (index, name) in names.iter().enumerate() {
            let bare = name.rsplit('.').next().unwrap_or(name);
            if !wanted.contains_key(bare) {
                continue;
            }
            let Some(value) = row.cells.get(index) else {
                continue;
            };
            let mut others = BTreeMap::new();
            if let Some(ordinals) = needed_of.get(bare) {
                for (position, other) in ordinals {
                    if let Some(value) = row.cells.get(*position) {
                        others.insert((*other).clone(), value.clone());
                    }
                }
            }
            out.push(TriageRow {
                row_ordinal: row.row_ordinal,
                value: value.clone(),
                others,
                column: bare.to_string(),
                dataset: object.name.clone(),
            });
        }
    }
    Ok(out)
}

/// The declared function of a column with no destination: the template's
/// exclusion, or the constant function when the column holds one value on
/// every row (docs/23 §3.5).
fn declared_function_for(
    template: Option<&MappingTemplate>,
    dataset: &str,
    column: &ColumnFacts,
) -> Option<DeclaredFunction> {
    template
        .and_then(|t| t.exclusion_of(dataset, &column.column))
        .and_then(|exclusion| exclusion.function.as_ref())
        .and_then(declared_function_of)
        .or_else(|| {
            let distinct: BTreeSet<Vec<u8>> = column
                .values
                .iter()
                .map(|(value, _)| crucible_core::canonical::raw_encode(value))
                .collect();
            if distinct.len() == 1 && !triage::is_empty_cell(&column.values[0].0) {
                Some(DeclaredFunction::Constant)
            } else {
                None
            }
        })
}

/// `true` when the column is on the source profile's closed technical list
/// (docs/23 section 3.5). The list holds bare, upper-case names.
fn is_technical(column: &str, technical: &[String]) -> bool {
    let bare = column
        .rsplit('.')
        .next()
        .unwrap_or(column)
        .to_ascii_uppercase();
    technical
        .iter()
        .any(|entry| entry.to_ascii_uppercase() == bare)
}

/// The natural key of a table the template does not declare (H-124).
///
/// The extract's declared key when it is unique; otherwise the first candidate
/// key the extract wrote, in byte order of its column letters. A candidate key
/// of one column is written only for a column whose values are all distinct
/// (docs/02 §B.8), so it is a key by construction
/// (IMPLEMENTATION_NOTES.md D-93).
fn natural_key_of(object: &ObjectManifest) -> Vec<String> {
    if let (Some(key), Some(true)) = (&object.declared_key, object.declared_key_unique) {
        return key
            .iter()
            .map(|column| format!("{}.{column}", object.name))
            .collect();
    }
    let letters: BTreeMap<&str, &str> = object
        .columns
        .iter()
        .map(|column| (column.letter.as_str(), column.name.as_str()))
        .collect();
    let mut names: Vec<&str> = object
        .keymaps
        .keys()
        .min_by_key(|key| (key.matches('+').count(), key.as_str().to_string()))
        .map(|key| key.split('+').collect::<Vec<_>>())
        .unwrap_or_default()
        .iter()
        .filter_map(|letter| letters.get(letter).copied())
        .collect();
    names.dedup();
    names
        .into_iter()
        .map(|column| format!("{}.{column}", object.name))
        .collect()
}

/// The source columns of the structural key's components, in order, qualified
/// with the dataset.
///
/// The structure is the **derived** one: a component the template does not
/// declare is resolved here, so the natural key is decided against the sources
/// the plan really consumes (IMPLEMENTATION_NOTES.md D-106).
fn structural_key_columns(structure: &Structure, dataset: &str) -> Vec<String> {
    let mut out = Vec::new();
    for component in [
        &structure.site,
        &structure.subject,
        &structure.event_group,
        &structure.event,
        &structure.item_group,
    ] {
        for source in &component.source {
            let qualified = if source.contains('.') {
                source.clone()
            } else {
                format!("{dataset}.{source}")
            };
            if !out.contains(&qualified) {
                out.push(qualified);
            }
        }
    }
    out
}

/// Adapts a chain whose last operation does not produce the destination
/// field's format (docs/04 §2.8).
///
/// A `map_enum` whose table writes `true`/`false` onto a **checkbox** item, for
/// instance, needs a `cast → bool` after it. The adaptation is a declared
/// operation of the closed vocabulary, never a guess about the data, and the
/// caller records it as a change for this study (docs/13 §11.2).
///
/// A `parse_date` also declares what an unknown part becomes, and the
/// **destination** decides (docs/04 §2.8): a chain that declares `un` for a
/// field that does not allow unknown parts becomes `error`, so that a date with
/// an unknown part is a cell needing a decision and never a truncated date;
/// a chain that declares `error` for a field that allows them becomes `un`.
fn adapt_to_field(ops: &[Op], field: &ContractField) -> (Vec<Op>, bool) {
    let mut out = ops.to_vec();
    let mut changed = false;
    if field.data_type == crate::plan::contract::FieldType::Date {
        for op in out.iter_mut() {
            if let Op::ParseDate { partial, .. } = op {
                let un = matches!(partial, Some(crate::transform::ops::Partial::Un));
                if un != field.unknown_parts {
                    *partial = Some(if field.unknown_parts {
                        crate::transform::ops::Partial::Un
                    } else {
                        crate::transform::ops::Partial::Error
                    });
                    changed = true;
                }
            }
        }
    }
    let last = out.last().cloned();
    let is_text_producer = matches!(
        last,
        Some(
            Op::Identity
                | Op::Trim { .. }
                | Op::NormalizeCase { .. }
                | Op::MapEnum { .. }
                | Op::RegexExtract { .. }
                | Op::Concat { .. }
                | Op::Coalesce { .. }
                | Op::Constant { .. }
                | Op::Cast {
                    to: crate::transform::ops::CastTo::Text,
                    ..
                }
        )
    );
    if !is_text_producer {
        return (out, changed);
    }
    let cast = match field.data_type {
        crate::plan::contract::FieldType::Boolean => Some(Op::Cast {
            to: crate::transform::ops::CastTo::Bool,
            scale: None,
            time_unit: None,
            rounding: None,
            decimal_sep: None,
            group_sep: None,
            true_values: Some(
                ["true", "Y", "YES", "1"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            false_values: Some(
                ["false", "N", "NO", "0"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        }),
        crate::plan::contract::FieldType::Integer => Some(Op::Cast {
            to: crate::transform::ops::CastTo::Int,
            scale: None,
            time_unit: None,
            rounding: Some(crate::transform::decimal::Rounding::HalfEven),
            decimal_sep: Some('.'),
            group_sep: Some(crate::transform::ops::GroupSep::None),
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        }),
        crate::plan::contract::FieldType::Decimal => Some(Op::Cast {
            to: crate::transform::ops::CastTo::Decimal,
            scale: Some(field.precision.unwrap_or(0)),
            time_unit: None,
            rounding: Some(crate::transform::decimal::Rounding::HalfEven),
            decimal_sep: Some('.'),
            group_sep: Some(crate::transform::ops::GroupSep::None),
            true_values: None,
            false_values: None,
            hyphens: None,
            utc: None,
            format: None,
            seconds: None,
        }),
        _ => None,
    };
    match cast {
        Some(cast) => {
            out.push(cast);
            (out, true)
        }
        None => (out, changed),
    }
}

/// Completes a chain that produces TEXT for a `Codelist` item.
///
/// A `Codelist` item is written with the **code** of its codelist, never with a
/// label (docs/05 §1.6.3, docs/21 §7, H-226), and the compile accepts only a
/// `map_enum` or a constant for it. A source column that already holds the codes
/// (`N`, `Y`, `DNC`) is declared by its template with a text chain (`trim`); the
/// builder appends the **identity `map_enum` of this study**: every text the
/// chain produces that is an active code of the item's codelist maps to itself,
/// and the table is bound to the plan like a narrowed template table (D-99).
///
/// A text that is not a code (a label, an unknown value) is **not** in the
/// table: `on_missing = error` makes the row `CODELIST_CODE_UNKNOWN`, which
/// needs a decision (docs/03 §5.1). The plan never guesses a code and never
/// sends a label; when no value of the study is a code the chain is left as the
/// template declares it, so the mapping is not proposed at all.
///
/// Returns the chain and the bound table (`name`, `source → code`) when one was
/// appended.
#[allow(clippy::type_complexity)]
fn close_codelist(
    ops: &[Op],
    field: &ContractField,
    produced: &BTreeMap<String, u64>,
    table: &str,
) -> (Vec<Op>, Option<(String, BTreeMap<String, String>)>) {
    if field.data_type != crate::plan::contract::FieldType::Codelist {
        return (ops.to_vec(), None);
    }
    if ops
        .iter()
        .any(|op| matches!(op, Op::MapEnum { .. } | Op::Constant { .. }))
    {
        return (ops.to_vec(), None);
    }
    // The operation the compile reads: a trailing `null_map` that only converts
    // `EMPTY` to `NULL` produces no value (docs/21 §12).
    let effective = ops
        .iter()
        .rposition(|op| !matches!(op, Op::NullMap { to: None, .. }));
    let produces_text = matches!(
        effective.map(|index| &ops[index]),
        Some(
            Op::Identity
                | Op::Trim { .. }
                | Op::NormalizeCase { .. }
                | Op::RegexExtract { .. }
                | Op::Concat { .. }
                | Op::Coalesce { .. }
                | Op::Cast {
                    to: crate::transform::ops::CastTo::Text,
                    ..
                }
        )
    );
    if !produces_text {
        return (ops.to_vec(), None);
    }
    let identity: BTreeMap<String, String> = produced
        .iter()
        .filter(|(text, _)| field.allows(text))
        .map(|(text, _)| (text.clone(), text.clone()))
        .collect();
    if identity.is_empty() {
        return (ops.to_vec(), None);
    }
    let mut out = ops.to_vec();
    let position = effective.map(|index| index + 1).unwrap_or(out.len());
    out.insert(
        position,
        Op::MapEnum {
            table: table.to_string(),
            on_missing: Some(crate::transform::ops::OnMissing::Error),
            target: Some(crate::transform::ops::EnumTarget::Codelist),
        },
    );
    (out, Some((table.to_string(), identity)))
}

/// The disposition a chain implies (docs/03 §2, docs/04 §2.2).
///
/// `concatenated` needs **several** source columns: a `concat` over one source
/// is a mapping like any other.
fn disposition_of(ops: &[Op], split: bool, sources: usize) -> Disposition {
    if matches!(ops.last(), Some(Op::Explode { .. })) {
        return Disposition::Multiplexed;
    }
    if ops.iter().any(|op| matches!(op, Op::ResolveRef { .. })) {
        return Disposition::Reference;
    }
    if split || ops.iter().any(|op| matches!(op, Op::Split { .. })) {
        return Disposition::Split;
    }
    // Several columns of A onto one field of V is `concatenated` whatever the
    // operation that combines them (docs/03 §2).
    if sources > 1 {
        return Disposition::Concatenated;
    }
    if ops.iter().any(|op| matches!(op, Op::ToJson { .. })) {
        return Disposition::JsonParked;
    }
    Disposition::Mapped
}

/// Appends the `null_map(empty_as = null)` an `EMPTY` needs to reach a field
/// that does not distinguish it from null (docs/21 §12, docs/04 §2.8).
///
/// Returns the chain and whether one was appended.
fn close_empty(ops: &[Op], field: &ContractField) -> (Vec<Op>, bool) {
    let mut out = ops.to_vec();
    if field.distinguishes_empty {
        return (out, false);
    }
    let mut empty_open = false;
    for op in ops {
        match op {
            Op::NullMap { empty_as, .. } => {
                if matches!(empty_as, Some(crate::transform::ops::EmptyAs::Null)) {
                    empty_open = false;
                }
            }
            Op::Coalesce { skip, .. } => {
                if skip
                    .clone()
                    .unwrap_or_default()
                    .contains(&crate::transform::ops::SkipKind::Empty)
                {
                    empty_open = false;
                }
            }
            Op::Trim { .. }
            | Op::Split { .. }
            | Op::RegexExtract { .. }
            | Op::Concat { .. }
            | Op::Cast {
                to: crate::transform::ops::CastTo::Text,
                ..
            } => empty_open = true,
            _ => {}
        }
    }
    if !empty_open {
        return (out, false);
    }
    out.push(Op::NullMap {
        sentinels: "global".to_string(),
        to: None,
        empty_as: Some(crate::transform::ops::EmptyAs::Null),
        space_as: None,
    });
    (out, true)
}

/// The operations of the unit component, with the sentinel list resolved.
fn resolve_unit_ops(unit: &crate::gate2::template::TemplateUnit, field: &ContractField) -> Vec<Op> {
    let _ = field;
    unit.ops.clone()
}

/// The `(when_unit, to)` of the first `normalize_unit` of a value chain that
/// converts only one unit to a canonical one (IMPLEMENTATION_NOTES.md D-207).
/// The unit component of such an item must be rewritten to `to` before its
/// `map_enum`, so a converted row carries the canonical unit's code.
fn normalize_unit_gate(ops: &[Op]) -> Option<(String, String)> {
    ops.iter().find_map(|op| match op {
        Op::NormalizeUnit {
            when_unit: Some(when),
            to: Some(to),
            ..
        } => Some((when.clone(), to.clone())),
        _ => None,
    })
}

/// The declared function of an exclusion, when this engine can evaluate it.
fn declared_function_of(value: &serde_json::Value) -> Option<DeclaredFunction> {
    serde_json::from_value(value.clone()).ok()
}

/// The digest of a template exclusion: the declaration that authorises a drop
/// the engine cannot re-prove on this study (D-233).
///
/// It is the hash of the document that exists — dataset, column, reason code,
/// the class the template expects, the declared function and the text of the
/// loss-register entry — in canonical form. Changing the declaration changes
/// the hash; nothing is computed that the engine did not read.
fn declared_exclusion_hash(exclusion: &crate::gate2::template::TemplateExclusion) -> String {
    let value = crucible_core::jcs::to_value(exclusion).unwrap_or_default();
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes).to_b3()
}

/// The structural key of a pair, from the template's structure entry
/// (docs/04 §2.17.3, docs/21 §0.6).
#[allow(clippy::too_many_arguments)]
fn structure_of(
    entry: &TemplateStructure,
    dataset: &str,
    item_groups: &BTreeMap<String, String>,
    form: &str,
    form_repeats: bool,
    design: &StudyDesign,
    _natural_key: &[String],
    event_group_of: &BTreeMap<String, String>,
    warnings: Option<&mut Vec<String>>,
) -> Option<Structure> {
    let component = |source: &Option<crate::gate2::template::StructureSource>,
                     fallback: &str|
     -> StructureComponent {
        match source {
            Some(crate::gate2::template::StructureSource::Constant { constant }) => {
                StructureComponent {
                    source: Vec::new(),
                    ops: vec![Op::Constant {
                        value: crate::transform::ops::ConstValue::Text {
                            v: constant.clone(),
                        },
                    }],
                }
            }
            Some(crate::gate2::template::StructureSource::Column {
                column,
                map_enum,
                ops,
                source,
            }) => {
                let sources = if source.is_empty() {
                    vec![format!("{dataset}.{column}")]
                } else {
                    source.clone()
                };
                let mut operations = ops.clone();
                if operations.is_empty() {
                    operations.push(Op::Trim {
                        side: crate::transform::text::Side::Both,
                    });
                    if let Some(table) = map_enum {
                        operations.push(Op::MapEnum {
                            table: table.clone(),
                            on_missing: Some(crate::transform::ops::OnMissing::Error),
                            target: Some(crate::transform::ops::EnumTarget::Codelist),
                        });
                    }
                }
                StructureComponent {
                    source: sources,
                    ops: operations,
                }
            }
            None => {
                // The `generic_odm` profile names the site and the subject
                // `SITEID` and `SUBJID` (IMPLEMENTATION_NOTES.md D-94).
                let fallback = match fallback {
                    "" => None,
                    other => Some(other.to_string()),
                };
                let column = fallback.unwrap_or_else(|| "SITEID".to_string());
                StructureComponent {
                    source: vec![format!("{dataset}.{column}")],
                    ops: vec![Op::Trim {
                        side: crate::transform::text::Side::Both,
                    }],
                }
            }
        }
    };
    let item_group = entry
        .item_group
        .clone()
        .or_else(|| {
            item_groups
                .iter()
                .find(|(key, _)| key.starts_with(&format!("{form}.")))
                .map(|(_, group)| group.clone())
        })
        .unwrap_or_else(|| form.to_string());
    let item_group_repeats = view::item_group_repeats(design, form, &item_group);
    // The event group the template does not declare is derived from the
    // **design**: an event belongs to exactly one event group, so the group is
    // the design's `map_enum` of the event (docs/05 §1.6.2). A constant event
    // gives a constant group; a derived event gives the same source with the
    // design's table appended (IMPLEMENTATION_NOTES.md D-106).
    let event = component(&entry.event, "EVENTOID");
    let event_group = match &entry.event_group {
        Some(_) => component(&entry.event_group, "EVENTOID"),
        None => {
            let constant_event = entry.event.as_ref().and_then(|source| match source {
                crate::gate2::template::StructureSource::Constant { constant } => {
                    Some(constant.clone())
                }
                _ => None,
            });
            match constant_event {
                Some(event) => {
                    let group = event_group_of
                        .get(&event)
                        .cloned()
                        .unwrap_or_else(|| event.clone());
                    StructureComponent {
                        source: Vec::new(),
                        ops: vec![Op::Constant {
                            value: crate::transform::ops::ConstValue::Text { v: group },
                        }],
                    }
                }
                None => {
                    let mut ops = event.ops.clone();
                    ops.push(Op::MapEnum {
                        table: DESIGN_EVENT_TO_GROUP.to_string(),
                        on_missing: Some(crate::transform::ops::OnMissing::Error),
                        target: Some(crate::transform::ops::EnumTarget::Codelist),
                    });
                    StructureComponent {
                        source: event.source.clone(),
                        ops,
                    }
                }
            }
        }
    };
    Some(Structure {
        site: component(&entry.site, "SITEID"),
        subject: component(&entry.subject, "SUBJID"),
        event_group,
        event,
        item_group: StructureComponent {
            source: Vec::new(),
            ops: vec![Op::Constant {
                value: crate::transform::ops::ConstValue::Text { v: item_group },
            }],
        },
        // Every level the **design** repeats needs a sequence; a level that does
        // not repeat always gets 1 (docs/21 section 0.6). The template's rule
        // supplies the `order_by` and `design_order` of the level it names; a
        // repeating level the template does not name holds **one instance per
        // parent partition** and the rows inside it are its records, so the
        // rule declares no order (docs/21 section 0.6: the derivation is
        // declared per pair, and nothing invents one).
        sequences: {
            let declared: Vec<&crate::gate2::template::TemplateSequence> = entry
                .sequences
                .iter()
                .chain(entry.sequence.iter())
                .collect();
            let prefix = |column: &String| -> String {
                if column.contains('.') {
                    column.clone()
                } else {
                    format!("{dataset}.{column}")
                }
            };
            let rule = |level: &str| -> Option<SequenceRule> {
                declared
                    .iter()
                    .find(|sequence| sequence.level == level)
                    .map(|sequence| SequenceRule {
                        level: level.to_string(),
                        order_by: sequence.order_by.iter().map(prefix).collect(),
                        design_order: sequence.design_order.clone(),
                    })
            };
            let mut rules = Vec::new();
            if form_repeats {
                rules.extend(rule("form"));
            }
            if item_group_repeats {
                rules.extend(rule("item_group"));
            }
            // A repeating level this pair leaves without a rule holds one
            // instance per parent partition (IMPLEMENTATION_NOTES.md D-179);
            // it is declared in the report, never silent.
            if let Some(warnings) = warnings {
                for (level, repeats) in [("form", form_repeats), ("item_group", item_group_repeats)]
                {
                    if repeats && rule(level).is_none() {
                        warnings.push(format!(
                            "{dataset}->{form} declares no {level} sequence and the {level} repeats in the design: it holds one instance per parent partition"
                        ));
                    }
                }
            }
            rules
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exclusion(function: &str) -> crate::gate2::template::TemplateExclusion {
        crate::gate2::template::TemplateExclusion {
            dataset: "DM".to_string(),
            column: "AGE".to_string(),
            item_oid: None,
            reason_code: ReasonCode::IntentionalDrop,
            triage: crucible_core::taxonomy::TriageClass::Redundant,
            outcome: None,
            function: Some(serde_json::Value::String(function.to_string())),
            loss_register_text: Some("Vault sets AGE by rule R01.".to_string()),
            design_change: None,
        }
    }

    /// The proof of a drop the engine cannot re-prove is the digest of the
    /// declaration that authorises it: the same declaration hashes the same,
    /// and a changed declared function changes the hash (D-233).
    fn new_item(source: &str) -> NewItem {
        let (dataset, column) = source.split_once('.').unwrap();
        NewItem {
            source: source.to_string(),
            dataset: dataset.to_string(),
            column: column.to_string(),
            content_digest: format!("d:{source}"),
        }
    }

    fn sources(items: &[NewItem]) -> Vec<&str> {
        items.iter().map(|item| item.source.as_str()).collect()
    }

    /// Finding F-6: `DM` feeds `DM` and its supplemental form `DMSUPP`. The
    /// pass of each form saw the columns the other form maps as having no
    /// destination; a column mapped by either form is not a new item.
    #[test]
    fn a_column_another_form_of_the_dataset_maps_is_not_a_new_item() {
        let mut items = vec![
            // Pass DM→DM: the columns DMSUPP maps look unmapped.
            new_item("DM.RIDRETH3"),
            new_item("DM.DMDEDUC2"),
            // Pass DM→DMSUPP: the columns DM maps look unmapped.
            new_item("DM.RIAGENDR"),
        ];
        let mapped: BTreeSet<String> = ["DM.RIDRETH3", "DM.DMDEDUC2", "DM.RIAGENDR"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        settle_new_items(&mut items, 0, &mapped);
        assert!(items.is_empty(), "{:?}", sources(&items));
    }

    /// A column no form of the dataset maps is one new item, not one per
    /// form; the new items of the datasets before it are left as they are.
    #[test]
    fn a_column_no_form_maps_is_one_new_item_and_earlier_datasets_are_kept() {
        let mut items = vec![
            new_item("CM.RXDCOUNT"),
            new_item("CM.RXDCOUNT"),
            new_item("DM.WTINT2YR"),
            new_item("DM.RIAGENDR"),
            new_item("DM.WTINT2YR"),
        ];
        let mapped: BTreeSet<String> = ["DM.RIAGENDR".to_string()].into_iter().collect();
        settle_new_items(&mut items, 2, &mapped);
        assert_eq!(
            sources(&items),
            vec!["CM.RXDCOUNT", "CM.RXDCOUNT", "DM.WTINT2YR"]
        );
    }

    /// Finding F-6: `SV` feeds the visit events and the supplemental form
    /// `SVSUPP`. The visit date is read by the event source, not by a form: it
    /// is not a new item of `SVSUPP`.
    #[test]
    fn a_column_the_event_source_reads_is_not_a_new_item() {
        let component = |column: &str| serde_json::json!({"source": [column], "ops": []});
        let source: crate::plan::model::EventSource = serde_json::from_value(serde_json::json!({
            "pair": "SV\u{2192}event",
            "dataset": "SV",
            "site": component("SV.SITEID"),
            "subject": component("SV.SUBJID"),
            "event_group": component("SV.EVENTOID"),
            "event": component("SV.EVENTOID"),
            "event_date": {"source": ["SV.SVSTDAT"], "ops": []},
            "legacy_identity": ["SV.EVENTOID", "SV.EVENTSEQ"],
            "sequences": []
        }))
        .unwrap();
        let read = event_source_columns(std::slice::from_ref(&source));
        let mut items = vec![new_item("SV.SVSTDAT"), new_item("SV.VISITNOTE")];
        settle_new_items(&mut items, 0, &read);
        assert_eq!(sources(&items), vec!["SV.VISITNOTE"]);
    }

    #[test]
    fn the_proof_of_a_declared_drop_is_the_digest_of_the_declaration() {
        let first = declared_exclusion_hash(&exclusion("age from BRTHDAT"));
        let again = declared_exclusion_hash(&exclusion("age from BRTHDAT"));
        assert_eq!(first, again, "the same declaration hashes the same");
        assert!(first.starts_with("b3:"), "a digest, not a label");
        assert_ne!(
            first,
            declared_exclusion_hash(&exclusion("age from RFICDAT")),
            "a changed declared function changes the proof"
        );
        let mut other = exclusion("age from BRTHDAT");
        other.loss_register_text = Some("Another text.".to_string());
        assert_ne!(
            first,
            declared_exclusion_hash(&other),
            "a changed loss-register text changes the proof"
        );
    }

    fn codelist_field(codes: &[&str]) -> ContractField {
        ContractField {
            name: "AESER".to_string(),
            data_type: crate::plan::contract::FieldType::Codelist,
            length: None,
            precision: None,
            required: true,
            required_in_initial_state: true,
            read_only: false,
            derived: false,
            allowed_values: Some(
                codes
                    .iter()
                    .map(|code| crate::plan::contract::AllowedValue {
                        name: (*code).to_string(),
                        label: None,
                        active: true,
                    })
                    .collect(),
            ),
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

    fn trim() -> Op {
        Op::Trim {
            side: crate::transform::Side::Both,
        }
    }

    fn null_map() -> Op {
        Op::NullMap {
            sentinels: "global".to_string(),
            to: None,
            empty_as: Some(crate::transform::ops::EmptyAs::Null),
            space_as: None,
        }
    }

    #[test]
    fn a_source_that_holds_the_codes_gets_the_identity_map_enum() {
        let field = codelist_field(&["Y", "N"]);
        let chain = vec![trim(), null_map()];
        let produced: BTreeMap<String, u64> = [("N", 14_906u64), ("Y", 44), ("Male", 1)]
            .into_iter()
            .map(|(text, count)| (text.to_string(), count))
            .collect();
        let (ops, bound) = close_codelist(&chain, &field, &produced, "AE.AESER@m_7");
        // The `map_enum` goes after the operation that produces the text and
        // before the trailing `null_map`.
        assert_eq!(ops.len(), 3);
        assert_eq!(ops[1].name(), "map_enum");
        assert!(matches!(ops[2], Op::NullMap { .. }));
        let (name, table) = bound.expect("a table is bound");
        assert_eq!(name, "AE.AESER@m_7");
        // A label is not a code: it stays out of the table.
        assert_eq!(table.len(), 2);
        assert_eq!(table.get("N").map(String::as_str), Some("N"));
        assert_eq!(table.get("Y").map(String::as_str), Some("Y"));
        assert!(!table.contains_key("Male"));
        match &ops[1] {
            Op::MapEnum {
                table: named,
                on_missing,
                target,
            } => {
                assert_eq!(named, "AE.AESER@m_7");
                assert_eq!(
                    *on_missing,
                    Some(crate::transform::ops::OnMissing::Error),
                    "a value that is not a code must be CODELIST_CODE_UNKNOWN, never sent"
                );
                assert_eq!(*target, Some(crate::transform::ops::EnumTarget::Codelist));
            }
            other => panic!("not a map_enum: {other:?}"),
        }
    }

    #[test]
    fn a_chain_that_already_maps_or_is_constant_is_left_alone() {
        let field = codelist_field(&["Y", "N"]);
        let produced: BTreeMap<String, u64> = [("N", 1u64)]
            .into_iter()
            .map(|(t, c)| (t.to_string(), c))
            .collect();
        let mapped = vec![
            trim(),
            Op::MapEnum {
                table: "ny".to_string(),
                on_missing: None,
                target: None,
            },
        ];
        assert!(close_codelist(&mapped, &field, &produced, "t").1.is_none());
        let constant = vec![Op::Constant {
            value: crate::transform::ops::ConstValue::Text { v: "Y".to_string() },
        }];
        assert!(close_codelist(&constant, &field, &produced, "t")
            .1
            .is_none());
        // A field that is not a codelist is never completed.
        let mut text = codelist_field(&["Y"]);
        text.data_type = crate::plan::contract::FieldType::Text;
        assert!(close_codelist(&[trim()], &text, &produced, "t").1.is_none());
    }

    fn date_field(unknown_parts: bool) -> ContractField {
        let mut field = codelist_field(&[]);
        field.name = "RFICDAT".to_string();
        field.data_type = crate::plan::contract::FieldType::Date;
        field.allowed_values = None;
        field.unknown_parts = unknown_parts;
        field
    }

    fn parse_date(partial: Option<crate::transform::ops::Partial>) -> Op {
        Op::ParseDate {
            rules: vec!["date-dmon-y-un".to_string()],
            century_pivot: None,
            partial,
        }
    }

    #[test]
    fn a_parse_date_follows_the_unknown_parts_of_the_destination() {
        // The design does not allow unknown parts: `un` becomes `error`, so a
        // date with an unknown part is a cell needing a decision.
        let field = date_field(false);
        let (ops, changed) = adapt_to_field(
            &[trim(), parse_date(Some(crate::transform::ops::Partial::Un))],
            &field,
        );
        assert!(changed);
        match &ops[1] {
            Op::ParseDate { partial, .. } => {
                assert_eq!(*partial, Some(crate::transform::ops::Partial::Error))
            }
            other => panic!("not a parse_date: {other:?}"),
        }
        // A chain that already agrees with the field is not changed.
        let (ops, changed) = adapt_to_field(
            &[
                trim(),
                parse_date(Some(crate::transform::ops::Partial::Error)),
            ],
            &field,
        );
        assert!(!changed);
        assert_eq!(ops.len(), 2);
        // The other direction: a field that allows unknown parts.
        let field = date_field(true);
        let (ops, changed) = adapt_to_field(&[trim(), parse_date(None)], &field);
        assert!(changed);
        match &ops[1] {
            Op::ParseDate { partial, .. } => {
                assert_eq!(*partial, Some(crate::transform::ops::Partial::Un))
            }
            other => panic!("not a parse_date: {other:?}"),
        }
    }

    fn unit_facts(name: &str, values: &[(&str, u64)]) -> ColumnFacts {
        ColumnFacts {
            name: name.to_string(),
            dataset: "VS".to_string(),
            column: name.rsplit('.').next().unwrap_or(name).to_string(),
            summary: Default::default(),
            values: values
                .iter()
                .map(|(text, count)| {
                    (
                        crucible_core::canonical::RawValue::Text((*text).to_string()),
                        *count,
                    )
                })
                .collect(),
            shapes: BTreeMap::new(),
            forms: BTreeMap::new(),
        }
    }

    #[test]
    fn the_effective_map_enum_is_the_one_before_a_trailing_null_map() {
        let map = Op::MapEnum {
            table: "t".to_string(),
            on_missing: None,
            target: None,
        };
        assert_eq!(
            effective_map_enum(&[trim(), map.clone(), null_map()]),
            Some(1)
        );
        assert_eq!(effective_map_enum(&[trim(), null_map()]), None);
        assert_eq!(effective_map_enum(&[map]), Some(0));
    }

    #[test]
    fn a_table_shared_by_every_unit_is_narrowed_to_the_texts_of_the_unit_column() {
        let rulepack = crate::transform::rulepack::Rulepack::default();
        let mut enums: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        enums.insert(
            "vs_unit_to_code".to_string(),
            [
                ("C", "C"),
                ("F", "F"),
                ("beats/min", "BPM"),
                ("cm", "CM"),
                ("kg", "KG"),
                ("mmHg", "MMHG"),
            ]
            .into_iter()
            .map(|(source, code)| (source.to_string(), code.to_string()))
            .collect(),
        );
        let tables = Tables {
            enums: enums.clone(),
            parents_in_b: BTreeMap::new(),
            v_lookup: BTreeMap::new(),
        };
        let ctx = Context {
            rulepack: &rulepack,
            tables: &tables,
            source_zone: "UTC",
            site_zones: None,
            row_site: None,
        };
        let columns = vec![unit_facts("VS.SYSBPU", &[("mmHg", 61_212)])];
        let bound = vec!["VS.SYSBPU".to_string()];
        let mut ops = vec![
            trim(),
            Op::MapEnum {
                table: "vs_unit_to_code".to_string(),
                on_missing: None,
                target: None,
            },
            null_map(),
        ];
        let mut bindings: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let entries = bind_enum_table(
            &mut ops,
            "m_51",
            &columns,
            &bound,
            &ctx,
            &enums,
            &mut bindings,
        );
        // Only the code of `UNIT_BP` is left: the plan can write nothing else.
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries.get("mmHg").map(|entry| entry.0.as_str()),
            Some("MMHG")
        );
        match &ops[1] {
            Op::MapEnum { table, .. } => assert_eq!(table, "vs_unit_to_code@m_51"),
            other => panic!("not a map_enum: {other:?}"),
        }
        assert_eq!(
            bindings
                .get("vs_unit_to_code@m_51")
                .map(|table| table.len())
                .unwrap_or(0),
            1
        );
        // A column whose every value is in the table keeps the table's name.
        let mut ops = vec![
            trim(),
            Op::MapEnum {
                table: "vs_unit_to_code".to_string(),
                on_missing: None,
                target: None,
            },
        ];
        let columns = vec![unit_facts(
            "VS.TEMPU",
            &[
                ("C", 1),
                ("F", 1),
                ("beats/min", 1),
                ("cm", 1),
                ("kg", 1),
                ("mmHg", 1),
            ],
        )];
        bind_enum_table(
            &mut ops,
            "m_52",
            &columns,
            &["VS.TEMPU".to_string()],
            &ctx,
            &enums,
            &mut bindings,
        );
        match &ops[1] {
            Op::MapEnum { table, .. } => assert_eq!(table, "vs_unit_to_code"),
            other => panic!("not a map_enum: {other:?}"),
        }
    }

    #[test]
    fn no_code_in_the_study_leaves_the_chain_as_the_template_declares_it() {
        let field = codelist_field(&["Y", "N"]);
        let produced: BTreeMap<String, u64> = [("Yes", 3u64), ("No", 4)]
            .into_iter()
            .map(|(text, count)| (text.to_string(), count))
            .collect();
        let (ops, bound) = close_codelist(&[trim()], &field, &produced, "t");
        assert!(bound.is_none());
        assert_eq!(ops.len(), 1);
    }
}
