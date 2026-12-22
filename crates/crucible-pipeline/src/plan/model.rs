//! The plan document (`crucible.plan.v1`, docs/20 §2).
//!
//! The plan is the contract between GATE 2, GATE 3, the two auditors and
//! `verifier-py`: Auditor 2 interprets it **directly from this JSON**. Every
//! field below is the one `schemas/plan.v1.json` declares.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::{Disposition, MappingStatus, ReasonCode, SourceOutcome, TriageClass};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::transform::ops::Op;

/// The tag of the document.
pub const PLAN_SCHEMA: &str = "crucible.plan.v1";

/// The plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// `crucible.plan.v1`.
    pub schema: String,
    /// `plan_<n>`.
    pub plan_id: String,
    /// The version inside the project; the unambiguous identifier is
    /// `plan_hash`.
    pub plan_version: u32,
    /// The previous plans this one re-plans from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
    /// What the plan was built from.
    pub inputs: PlanInputs,
    /// The destination objects, in `load_order`.
    pub objects: Vec<PlanObject>,
    /// The event sources: the pairs that declare the **events** of the
    /// casebooks (docs/04 §2.17.3 "Events"). An event is not a contract
    /// object, so it does not live in `objects[]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub event_sources: Vec<EventSource>,
    /// Casebooks, events and then forms.
    pub load_order: Vec<String>,
    /// What the dry run predicted.
    pub predicted: Predicted,
    /// The signature of the installation; it never enters `plan_hash`
    /// (docs/20 §0.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// What the plan was built from (docs/20 §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanInputs {
    /// The extract.
    pub extract_hash: String,
    /// The contract restricted to what the plan uses, production identity.
    pub contract_hash: String,
    /// The full contract read in GATE 2.
    pub contract_full_hash: String,
    /// The sample of V, or `null` when V was empty.
    pub v_sample_hash: Option<String>,
    /// The Merkle root of `v_lookup/`, or `null` without a `resolve_ref`
    /// with `in_v`.
    pub v_lookup_hash: Option<String>,
    /// The rulepack.
    pub rulepack_hash: String,
    /// The `[semantics]` section of the configuration.
    pub config_hash: String,
}

/// One destination object (an EDC form definition).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanObject {
    /// The destination object.
    pub target: String,
    /// How the source tables feed it.
    pub form: MappingForm,
    /// The source tables.
    pub sources: Vec<PlanSource>,
    /// How an overlapping history is de-duplicated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub union_dedupe: Option<UnionDedupe>,
    /// The idempotency key.
    pub idempotency: Idempotency,
    /// One pair per source table.
    pub pairs: Vec<PlanPair>,
}

/// The three mapping forms of docs/04 §2.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingForm {
    /// 1 table → 1 object.
    TableToObject,
    /// 1 table → N objects.
    ObjectSplit,
    /// N tables → 1 object.
    ObjectUnion,
}

/// One source table of an object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSource {
    /// The table of A.
    pub table: String,
    /// The tag that makes the source part of the identity (H-54).
    pub union_tag: String,
    /// The natural key of the table, per table (H-124).
    pub natural_key: Vec<String>,
}

/// `union_dedupe` (docs/04 §2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnionDedupe {
    /// The columns that identify the same real record.
    pub by: Vec<String>,
    /// The `union_tag` that wins.
    pub prefer: String,
}

/// One event source of the plan (docs/04 §2.17.3 "Events"; H-258).
///
/// The events of a casebook come from an **event source**: a dataset whose
/// rows are visits (`SV` in XP-301), or a declared entry that derives an
/// event from other rows (`DS→EOT event`, `LOGS event`). A form row does not
/// create its event: it is placed in the instance the event source declares,
/// and a row that finds none is `HIERARCHY_INCOMPLETE` (docs/21 §0.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventSource {
    /// `<dataset>→<target>`, or the declared name of a derived entry.
    pub pair: String,
    /// The dataset the entry reads; absent when the entry reads several
    /// datasets through its `when` condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dataset: Option<String>,
    /// Site.
    pub site: StructureComponent,
    /// Subject.
    pub subject: StructureComponent,
    /// Event group.
    pub event_group: StructureComponent,
    /// Event.
    pub event: StructureComponent,
    /// The event date; absent when the event has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_date: Option<EventDate>,
    /// When the entry applies; absent when every row of the dataset is an
    /// event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<EventWhen>,
    /// The columns that identify the **legacy event** of a row, so that a form
    /// row can be placed in the instance of its own visit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_identity: Vec<String>,
    /// `assign_sequence` of the event group (docs/21 §0.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<SequenceRule>,
}

/// The event date of an event source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventDate {
    /// The source columns.
    pub source: Vec<String>,
    /// The operations; the last one produces a DATE.
    pub ops: Vec<Op>,
    /// The rows the date is read from, when the entry declares a filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<ColumnFilter>,
}

/// `column = 'value'` on the RAW text of a source column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnFilter {
    /// The column, `<dataset>.<column>` or bare.
    pub column: String,
    /// The exact text the column must hold.
    pub equals: String,
}

/// The closed conditions of an event source (`when` of a template entry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventWhen {
    /// The subject has no row of `dataset` mapped to `event`.
    EventAbsentFrom {
        /// The dataset that would have declared the event.
        dataset: String,
        /// The event.
        event: String,
    },
    /// The subject has at least one row in one of `datasets`.
    SubjectHasRowIn {
        /// The datasets.
        datasets: Vec<String>,
    },
}

/// The idempotency key of the object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Idempotency {
    /// The field, or `null` for a structural key.
    pub field: Option<String>,
    /// How the key is computed.
    pub mode: IdempotencyMode,
}

/// The mode of the idempotency key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdempotencyMode {
    /// Over the study and the structural key (EDC sinks).
    Structural,
    /// Over a hash of the row.
    Hash,
    /// Over the natural key.
    Natural,
}

/// One (source dataset, form) pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanPair {
    /// `<table>→<target>`.
    pub pair: String,
    /// The rows this pair reads, when it is not every row of the table:
    /// `decided_supplemental` reads only the rows a `LOAD_SUPPLEMENTAL`
    /// decision sends to the supplemental form (docs/23 §3.7, H-266).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_scope: Option<String>,
    /// The derivation of the structural key (EDC sinks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<Structure>,
    /// The mappings.
    pub columns: Vec<Mapping>,
    /// The columns that are not carried.
    pub dropped: Vec<Dropped>,
    /// The overrides in force, in order.
    pub policies: Vec<String>,
    /// The hash of `policies` (H-102).
    pub policy_hash: String,
}

/// The derivation of the structural key (docs/04 §2.17.3, docs/21 §0.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Structure {
    /// Site.
    pub site: StructureComponent,
    /// Subject.
    pub subject: StructureComponent,
    /// Event group.
    pub event_group: StructureComponent,
    /// Event.
    pub event: StructureComponent,
    /// Item group.
    pub item_group: StructureComponent,
    /// `assign_sequence`: the sequence numbers of the repeating levels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<SequenceRule>,
}

/// One component of the structural key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructureComponent {
    /// The source columns; empty for a constant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source: Vec<String>,
    /// The operations, ending with the value of the component.
    pub ops: Vec<Op>,
}

/// One `assign_sequence` declaration (docs/21 §0.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceRule {
    /// `event_group`, `form` or `item_group`.
    pub level: String,
    /// The source order key, in order.
    pub order_by: Vec<String>,
    /// The design's order inside the level, when the design declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_order: Option<String>,
}

/// One mapping of a pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// `m_<n>`.
    pub mapping_id: String,
    /// The source columns, `"<table>.<column>"`.
    pub source: Vec<String>,
    /// The destination field (an item definition for an EDC target).
    pub target: String,
    /// The destination fields of the parts of a `split`, in output order;
    /// `target` is then the first one (IMPLEMENTATION_NOTES.md Q-59).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_targets: Option<Vec<String>>,
    /// The template entry this mapping came from (H-227).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<TemplateRef>,
    /// What happens to the column.
    pub disposition: Disposition,
    /// The state of the mapping.
    pub status: MappingStatus,
    /// The score, in basis points.
    pub score_bp: u32,
    /// The margin over the second best, in basis points.
    pub margin_bp: u32,
    /// The operations of docs/04 §2.11.
    pub ops: Vec<Op>,
    /// The declared losses.
    pub lossy: Vec<LossyOp>,
    /// The conformance the dry run measured, in basis points.
    pub expected_conformance_bp: u32,
    /// The digest of the evidence shown to the human.
    pub evidence_hash: String,
}

/// The template entry a mapping came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateRef {
    /// `<profile>/<name>@<version>`.
    pub id: String,
    /// The entry of the template.
    pub entry: String,
}

/// One declared loss of a mapping (docs/04 §2.11, P1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossyOp {
    /// The operation.
    pub op: String,
    /// What it loses.
    pub loses: String,
}

/// One column that is not carried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    /// `"<table>.<column>"`.
    pub source: String,
    /// Why.
    pub reason_code: ReasonCode,
    /// The keyed digest of the content (docs/02 §A.6).
    pub content_digest: String,
    /// Where the column ends (H-249).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<SourceOutcome>,
    /// The triage class and its proof (H-249).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage: Option<TriageClass>,
    /// The digest of the proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_hash: Option<String>,
}

/// What the dry run predicted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Predicted {
    /// The records that need an individual decision (docs/04 §8.3).
    pub manual_review_count: u64,
    /// The coverage of A, in parts per million.
    pub coverage_ppm: u64,
}

impl Plan {
    /// Parses a plan from its JSON form.
    pub fn from_json(text: &str) -> Result<Plan> {
        let plan: Plan = serde_json::from_str(text).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("plan: the document")
        })?;
        if plan.schema != PLAN_SCHEMA {
            return Err(
                CrucibleError::new(ErrorCode::SchemaViolation).with_address("plan: the schema tag")
            );
        }
        Ok(plan)
    }

    /// The canonical JSON form (JCS) of the plan.
    pub fn to_jcs(&self) -> Result<Vec<u8>> {
        let value = crucible_core::jcs::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address("plan: JCS")
        })?;
        crucible_core::jcs::jcs(&value)
            .map_err(|_| CrucibleError::new(ErrorCode::InvariantBroken).with_address("plan: JCS"))
    }

    /// `plan_hash`: the digest of the document **without** `pairs[].policies`,
    /// `pairs[].policy_hash` and `signature` (docs/20 §2, §0.1).
    pub fn plan_hash(&self) -> Result<Hash> {
        let mut value = crucible_core::jcs::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address("plan: JCS")
        })?;
        if let Some(object) = value.as_object_mut() {
            object.remove("signature");
            if let Some(objects) = object.get_mut("objects").and_then(|v| v.as_array_mut()) {
                for object in objects {
                    if let Some(pairs) = object.get_mut("pairs").and_then(|v| v.as_array_mut()) {
                        for pair in pairs {
                            if let Some(pair) = pair.as_object_mut() {
                                pair.remove("policies");
                                pair.remove("policy_hash");
                            }
                        }
                    }
                }
            }
        }
        let bytes = crucible_core::jcs::jcs(&value).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address("plan: JCS")
        })?;
        Ok(Hash::of(&bytes))
    }

    /// `policy_hash` of a pair: the digest of its ordered list of overrides in
    /// force (H-102).
    pub fn policy_hash_of(pair: &PlanPair) -> Result<Hash> {
        let value = serde_json::json!({ "pair": pair.pair, "policies": pair.policies });
        let bytes = crucible_core::jcs::jcs(&value).map_err(|_| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address("plan: JCS")
        })?;
        Ok(Hash::of(&bytes))
    }

    /// Every pair of the plan, with its object.
    pub fn pairs(&self) -> Vec<(&PlanObject, &PlanPair)> {
        self.objects
            .iter()
            .flat_map(|object| object.pairs.iter().map(move |pair| (object, pair)))
            .collect()
    }

    /// The pair of a name.
    pub fn pair(&self, name: &str) -> Option<(&PlanObject, &PlanPair)> {
        self.pairs().into_iter().find(|(_, pair)| pair.pair == name)
    }
}

/// The destination fields of a plan, by object and field: what the mappings
/// target. Used by the checks that walk the plan as a whole.
pub fn targets_by_object(plan: &Plan) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    let mut out: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    for object in &plan.objects {
        let fields = out.entry(object.target.clone()).or_default();
        for pair in &object.pairs {
            for mapping in &pair.columns {
                fields
                    .entry(mapping.target.clone())
                    .or_default()
                    .push(format!("{}:{}", pair.pair, mapping.mapping_id));
            }
        }
    }
    out
}
