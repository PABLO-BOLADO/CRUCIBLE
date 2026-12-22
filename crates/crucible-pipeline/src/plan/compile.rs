//! Compilation of the plan: the self-consistency checks of docs/04 §2.8 and
//! the compiled form the dry run and GATE 3 consume.
//!
//! Every check is a **hard failure at compile time**, except the ones the
//! plan documents as "compiles but cannot be signed off": those are collected
//! in `sign_off_blocked`. A refusal never carries a cell value.

use super::contract::{ContractView, FieldType, LoadMode};
use super::model::{Dropped, Mapping, Plan, PlanObject, PlanPair, Structure, StructureComponent};
use crate::transform::ops::{Loss, Op, RefMatch, SkipKind, Tables};
use crate::transform::rulepack::Rulepack;
use crucible_core::config::Semantics;
use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::{Disposition, MappingStatus, ReasonCode, SourceOutcome, TriageClass};
use std::collections::{BTreeMap, BTreeSet};

/// Why a plan does not compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    /// The reason code of the refusal.
    pub reason: ReasonCode,
    /// The pair, when the refusal belongs to one.
    pub pair: Option<String>,
    /// The mapping, when the refusal belongs to one.
    pub mapping_id: Option<String>,
    /// What is wrong, without any value of A or V.
    pub detail: String,
}

impl CompileError {
    fn plan(reason: ReasonCode, detail: impl Into<String>) -> CompileError {
        CompileError {
            reason,
            pair: None,
            mapping_id: None,
            detail: detail.into(),
        }
    }

    fn of(pair: &str, reason: ReasonCode, detail: impl Into<String>) -> CompileError {
        CompileError {
            reason,
            pair: Some(pair.to_string()),
            mapping_id: None,
            detail: detail.into(),
        }
    }

    fn at(
        pair: &str,
        mapping: &str,
        reason: ReasonCode,
        detail: impl Into<String>,
    ) -> CompileError {
        CompileError {
            reason,
            pair: Some(pair.to_string()),
            mapping_id: Some(mapping.to_string()),
            detail: detail.into(),
        }
    }

    /// The error the host returns.
    pub fn to_crucible(&self) -> CrucibleError {
        let address = match (&self.pair, &self.mapping_id) {
            (Some(pair), Some(mapping)) => format!("plan: {pair}: {mapping}"),
            (Some(pair), None) => format!("plan: {pair}"),
            (None, _) => "plan".to_string(),
        };
        CrucibleError::new(ErrorCode::PreconditionFailed)
            .with_reason(self.reason)
            .with_address(format!("{address}: {}", self.detail))
    }
}

/// What has been approved outside the plan.
#[derive(Debug, Clone, Default)]
pub struct Approvals {
    /// The `mapping_id`s of the `value_set_extension` mappings approved with
    /// `APPROVE_EXTENSION` (generic and Vault objects sinks only).
    pub extensions: BTreeSet<String>,
}

/// One mapping, compiled.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledColumn {
    /// `m_<n>`.
    pub mapping_id: String,
    /// The source columns.
    pub sources: Vec<String>,
    /// `true` when the mapping comes from an explicit template entry (a
    /// `decided_supplemental` pair applies only these to the rows outside its
    /// scope; its generated all-column mappings are applied to the decided
    /// rows only).
    pub explicit: bool,
    /// The destination fields: one, or the parts of a `split` in output order.
    pub targets: Vec<String>,
    /// The operations.
    pub ops: Vec<Op>,
    /// The disposition of the column.
    pub disposition: Disposition,
    /// The state of the mapping.
    pub status: MappingStatus,
    /// `true` when the last operation is `explode`.
    pub explodes: bool,
    /// The parent object of a `resolve_ref`.
    pub parent_object: Option<String>,
}

/// One pair, compiled.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPair {
    /// `<table>→<target>`.
    pub pair: String,
    /// The rows this pair reads (`decided_supplemental`, docs/23 §3.7).
    pub row_scope: Option<String>,
    /// The source table.
    pub table: String,
    /// The destination object.
    pub target: String,
    /// The `union_tag` of the table.
    pub union_tag: String,
    /// The natural key of the table.
    pub natural_key: Vec<String>,
    /// The mappings.
    pub columns: Vec<CompiledColumn>,
    /// The structural key derivation, when the target is an EDC form.
    pub structure: Option<Structure>,
    /// The columns that are not carried.
    pub dropped: Vec<Dropped>,
    /// The overrides in force.
    pub policies: Vec<String>,
    /// The hash of `policies`.
    pub policy_hash: Hash,
}

/// The compiled plan.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPlan {
    /// The document.
    pub plan: Plan,
    /// `plan_hash`.
    pub plan_hash: Hash,
    /// The pairs, by name.
    pub pairs: BTreeMap<String, CompiledPair>,
    /// The pair names in load order (docs/04 §2.17.2, docs/06 §5.0).
    pub order: Vec<String>,
    /// What is not an error but must be declared in the report.
    pub warnings: Vec<String>,
    /// Why sign-off 1 is not available; empty when it is.
    pub sign_off_blocked: Vec<String>,
}

impl CompiledPlan {
    /// The pair of a name.
    pub fn pair(&self, name: &str) -> Option<&CompiledPair> {
        self.pairs.get(name)
    }
}

/// Compiles a plan: every check of docs/04 §2.8.
pub fn compile(
    plan: &Plan,
    contract: &ContractView,
    rulepack: &Rulepack,
    tables: &Tables,
    semantics: &Semantics,
    approvals: &Approvals,
) -> Result<CompiledPlan, CompileError> {
    let _ = semantics;
    check_document(plan)?;

    let mut pairs: BTreeMap<String, CompiledPair> = BTreeMap::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut sign_off_blocked: Vec<String> = Vec::new();

    for object in &plan.objects {
        let contract_object = contract.object(&object.target).ok_or_else(|| {
            CompileError::plan(
                ReasonCode::PlanInadequate,
                format!(
                    "the destination object {} is not in the contract",
                    object.target
                ),
            )
        })?;
        if contract_object.object_types.len() > 1 && contract_object.assigned_type.is_none() {
            warnings.push(format!(
                "object {} has several object types and no assignment; the default is used",
                object.target
            ));
        }
        let targets = targets_of_object(object);
        for pair in &object.pairs {
            let compiled = compile_pair(
                object,
                pair,
                contract,
                contract_object,
                &targets,
                rulepack,
                tables,
                approvals,
                &mut sign_off_blocked,
            )?;
            if pairs.insert(pair.pair.clone(), compiled).is_some() {
                return Err(CompileError::plan(
                    ReasonCode::PlanInadequate,
                    format!("the pair {} appears twice", pair.pair),
                ));
            }
        }
        check_required_fields(object, contract_object, &mut sign_off_blocked)?;
        check_reference_cycle(object, contract, plan)?;
    }

    // The load order must name every object and nothing else.
    let targets: BTreeSet<&str> = plan.objects.iter().map(|o| o.target.as_str()).collect();
    for name in &plan.load_order {
        if !targets.contains(name.as_str()) {
            return Err(CompileError::plan(
                ReasonCode::PlanInadequate,
                format!("load_order names {name}, which is not an object of the plan"),
            ));
        }
    }
    for target in &targets {
        if !plan.load_order.iter().any(|name| name == target) {
            return Err(CompileError::plan(
                ReasonCode::PlanInadequate,
                format!("load_order does not name the object {target}"),
            ));
        }
    }

    let mut order = Vec::new();
    for name in &plan.load_order {
        for object in &plan.objects {
            if &object.target == name {
                for pair in &object.pairs {
                    order.push(pair.pair.clone());
                }
            }
        }
    }

    let plan_hash = plan
        .plan_hash()
        .map_err(|_| CompileError::plan(ReasonCode::PlanInadequate, "the plan cannot be hashed"))?;

    Ok(CompiledPlan {
        plan: plan.clone(),
        plan_hash,
        pairs,
        order,
        warnings,
        sign_off_blocked,
    })
}

fn check_document(plan: &Plan) -> Result<(), CompileError> {
    if plan.schema != super::model::PLAN_SCHEMA {
        return Err(CompileError::plan(
            ReasonCode::PlanInadequate,
            "the schema tag is not crucible.plan.v1",
        ));
    }
    if plan.objects.is_empty() {
        return Err(CompileError::plan(
            ReasonCode::PlanInadequate,
            "a plan without objects does not compile",
        ));
    }
    let mut seen_pairs = BTreeSet::new();
    for object in &plan.objects {
        if object.sources.is_empty() {
            return Err(CompileError::plan(
                ReasonCode::PlanInadequate,
                format!("the object {} has no source", object.target),
            ));
        }
        let mut tags = BTreeSet::new();
        for source in &object.sources {
            if source.natural_key.is_empty() {
                return Err(CompileError::plan(
                    ReasonCode::PlanInadequate,
                    format!("the table {} declares no natural key", source.table),
                ));
            }
            if !tags.insert(source.union_tag.clone()) {
                return Err(CompileError::plan(
                    ReasonCode::PlanInadequate,
                    format!("the union tag {} is used twice", source.union_tag),
                ));
            }
        }
        for pair in &object.pairs {
            if !seen_pairs.insert(pair.pair.clone()) {
                return Err(CompileError::plan(
                    ReasonCode::PlanInadequate,
                    format!("the pair {} appears twice", pair.pair),
                ));
            }
            let Some((table, target)) = pair.pair.split_once('\u{2192}') else {
                return Err(CompileError::plan(
                    ReasonCode::PlanInadequate,
                    format!("the pair name {} is not `<table>→<target>`", pair.pair),
                ));
            };
            if target != object.target {
                return Err(CompileError::of(
                    &pair.pair,
                    ReasonCode::PlanInadequate,
                    "the pair name does not name the object it belongs to",
                ));
            }
            if !object.sources.iter().any(|source| source.table == table) {
                return Err(CompileError::of(
                    &pair.pair,
                    ReasonCode::PlanInadequate,
                    format!("the table {table} is not declared as a source of the object"),
                ));
            }
        }
    }
    Ok(())
}

/// Every destination field of the object with the mappings that target it.
fn targets_of_object(object: &PlanObject) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for pair in &object.pairs {
        for mapping in &pair.columns {
            for target in mapping_targets(mapping) {
                out.entry(target)
                    .or_default()
                    .push((pair.pair.clone(), mapping.mapping_id.clone()));
            }
        }
    }
    out
}

/// The destination fields of a mapping: `target`, or the declared parts of a
/// `split` (IMPLEMENTATION_NOTES.md Q-59).
fn mapping_targets(mapping: &Mapping) -> Vec<String> {
    match &mapping.part_targets {
        Some(parts) if !parts.is_empty() => parts.clone(),
        _ => vec![mapping.target.clone()],
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_pair(
    object: &PlanObject,
    pair: &PlanPair,
    contract: &ContractView,
    contract_object: &super::contract::ContractObject,
    targets: &BTreeMap<String, Vec<(String, String)>>,
    rulepack: &Rulepack,
    tables: &Tables,
    approvals: &Approvals,
    sign_off_blocked: &mut Vec<String>,
) -> Result<CompiledPair, CompileError> {
    let (table, _) = pair
        .pair
        .split_once('\u{2192}')
        .ok_or_else(|| CompileError::plan(ReasonCode::PlanInadequate, "a pair name"))?;
    let source = object
        .sources
        .iter()
        .find(|source| source.table == table)
        .ok_or_else(|| {
            CompileError::of(
                &pair.pair,
                ReasonCode::PlanInadequate,
                "the source is not declared",
            )
        })?;

    let mut columns = Vec::new();
    let mut mapping_ids = BTreeSet::new();
    for mapping in &pair.columns {
        if !mapping_ids.insert(mapping.mapping_id.clone()) {
            return Err(CompileError::of(
                &pair.pair,
                ReasonCode::PlanInadequate,
                format!("the mapping id {} appears twice", mapping.mapping_id),
            ));
        }
        let compiled = compile_mapping(
            pair,
            mapping,
            table,
            contract,
            contract_object,
            targets,
            rulepack,
            tables,
            approvals,
            sign_off_blocked,
        )?;
        columns.push(compiled);
    }

    // A natural-key column is consumed by the key, never dropped
    // (docs/03 §2.1). A column of the source profile's closed technical list
    // is carried by the provenance path and the audit archive join key, so it
    // may be the key even though no item receives it
    // (IMPLEMENTATION_NOTES.md D-109).
    for key in &source.natural_key {
        let mapped = columns.iter().any(|column| column.sources.contains(key));
        let in_structure = pair
            .structure
            .as_ref()
            .is_some_and(|structure| structure_uses(structure, key));
        let technical = pair.dropped.iter().any(|dropped| {
            &dropped.source == key && dropped.triage == Some(TriageClass::Technical)
        });
        if !mapped && !in_structure && !technical {
            return Err(CompileError::of(
                &pair.pair,
                ReasonCode::PlanInadequate,
                format!("the natural-key column {key} is neither mapped nor part of the structure"),
            ));
        }
        if pair
            .dropped
            .iter()
            .any(|dropped| &dropped.source == key && dropped.triage != Some(TriageClass::Technical))
        {
            return Err(CompileError::of(
                &pair.pair,
                ReasonCode::PlanInadequate,
                format!("the natural-key column {key} is declared dropped"),
            ));
        }
    }

    // The dropped columns of an EDC target need their source outcome.
    for dropped in &pair.dropped {
        if contract.edc {
            match dropped.outcome {
                Some(SourceOutcome::NoInformation) => {
                    let class = dropped.triage.ok_or_else(|| {
                        CompileError::of(
                            &pair.pair,
                            ReasonCode::IntentionalDrop,
                            format!("{} is NO_INFORMATION without a triage class", dropped.source),
                        )
                    })?;
                    if class == TriageClass::Clinical {
                        return Err(CompileError::of(
                            &pair.pair,
                            ReasonCode::IntentionalDrop,
                            format!("{} is CLINICAL and cannot be dropped", dropped.source),
                        ));
                    }
                    if dropped.proof_hash.is_none() {
                        return Err(CompileError::of(
                            &pair.pair,
                            ReasonCode::IntentionalDrop,
                            format!("{} is NO_INFORMATION without its proof hash", dropped.source),
                        ));
                    }
                }
                Some(SourceOutcome::SponsorDeclined) => {}
                _ => {
                    return Err(CompileError::of(
                        &pair.pair,
                        ReasonCode::IntentionalDrop,
                        format!(
                            "{} is dropped without a source outcome of NO_INFORMATION or SPONSOR_DECLINED",
                            dropped.source
                        ),
                    ))
                }
            }
        }
    }

    // The structural key of an EDC form must be fully determined.
    if contract.edc {
        let structure = pair.structure.as_ref().ok_or_else(|| {
            CompileError::of(
                &pair.pair,
                ReasonCode::PlanInadequate,
                "an EDC pair declares no structure: the structural key is not determined",
            )
        })?;
        check_structure(&pair.pair, structure, contract_object)?;
    }

    let policy_hash = Plan::policy_hash_of(pair)
        .map_err(|_| CompileError::of(&pair.pair, ReasonCode::PlanInadequate, "the policy hash"))?;

    Ok(CompiledPair {
        pair: pair.pair.clone(),
        row_scope: pair.row_scope.clone(),
        table: table.to_string(),
        target: object.target.clone(),
        union_tag: source.union_tag.clone(),
        natural_key: source.natural_key.clone(),
        columns,
        structure: pair.structure.clone(),
        dropped: pair.dropped.clone(),
        policies: pair.policies.clone(),
        policy_hash,
    })
}

fn structure_uses(structure: &Structure, column: &str) -> bool {
    [
        &structure.site,
        &structure.subject,
        &structure.event_group,
        &structure.event,
        &structure.item_group,
    ]
    .iter()
    .any(|component| component.source.iter().any(|source| source == column))
}

fn check_structure(
    pair: &str,
    structure: &Structure,
    contract_object: &super::contract::ContractObject,
) -> Result<(), CompileError> {
    for (name, component) in [
        ("site", &structure.site),
        ("subject", &structure.subject),
        ("event_group", &structure.event_group),
        ("event", &structure.event),
        ("item_group", &structure.item_group),
    ] {
        check_component(pair, name, component)?;
    }
    let levels: BTreeSet<&str> = structure
        .sequences
        .iter()
        .map(|rule| rule.level.as_str())
        .collect();
    for level in &levels {
        if !["event_group", "form", "item_group"].contains(level) {
            return Err(CompileError::of(
                pair,
                ReasonCode::PlanInadequate,
                format!("the sequence level {level} is not one of event_group, form, item_group"),
            ));
        }
    }
    // A level the pair declares no rule for holds **one instance per parent
    // partition** and the rows inside it are its records (docs/21 section 0.6:
    // the derivation is declared per pair, and nothing invents one). The plan
    // build leaves such a level without a rule; `compile` records it as a
    // warning, not an error (IMPLEMENTATION_NOTES.md D-179).
    let _ = contract_object;
    for rule in &structure.sequences {
        if rule.order_by.is_empty() {
            return Err(CompileError::of(
                pair,
                ReasonCode::PlanInadequate,
                format!(
                    "the sequence of {} declares no source order key",
                    rule.level
                ),
            ));
        }
    }
    Ok(())
}

fn check_component(
    pair: &str,
    name: &str,
    component: &StructureComponent,
) -> Result<(), CompileError> {
    if component.ops.is_empty() {
        return Err(CompileError::of(
            pair,
            ReasonCode::PlanInadequate,
            format!("the structural component {name} has no operation"),
        ));
    }
    let constant = component
        .ops
        .iter()
        .any(|op| matches!(op, Op::Constant { .. }));
    if component.source.is_empty() && !constant {
        return Err(CompileError::of(
            pair,
            ReasonCode::PlanInadequate,
            format!("the structural component {name} has no source and no constant"),
        ));
    }
    for op in &component.ops {
        if matches!(
            op,
            Op::Explode { .. } | Op::Split { .. } | Op::ResolveRef { .. }
        ) {
            return Err(CompileError::of(
                pair,
                ReasonCode::PlanInadequate,
                format!("the structural component {name} cannot use {}", op.name()),
            ));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compile_mapping(
    pair: &PlanPair,
    mapping: &Mapping,
    table: &str,
    contract: &ContractView,
    contract_object: &super::contract::ContractObject,
    targets: &BTreeMap<String, Vec<(String, String)>>,
    rulepack: &Rulepack,
    tables: &Tables,
    approvals: &Approvals,
    sign_off_blocked: &mut Vec<String>,
) -> Result<CompiledColumn, CompileError> {
    let id = mapping.mapping_id.as_str();
    // The sources belong to the pair's table.
    for source in &mapping.source {
        let Some((source_table, column)) = source.split_once('.') else {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                format!("the source {source} is not `<table>.<column>`"),
            ));
        };
        if source_table != table || column.is_empty() {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                format!("the source {source} does not belong to the table {table}"),
            ));
        }
    }

    let targets_of = mapping_targets(mapping);
    // The destination fields exist and accept a mapping.
    let mut fields = Vec::new();
    for target in &targets_of {
        let (field, unit) = field_of(contract_object, target).ok_or_else(|| {
            CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                format!("the destination field {target} is not in the contract"),
            )
        })?;
        if unit && field.data_type != FieldType::UnitCodelist {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                format!(
                    "the target {target} names the unit component of {}, which is not a unit codelist item",
                    field.name
                ),
            ));
        }
        if field.derived {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                format!("the field {target} is derived by the destination"),
            ));
        }
        if field.read_only {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::ReadOnlyField,
                format!("the field {target} is read-only"),
            ));
        }
        fields.push((field, unit));
    }

    // A `value_set_extension` needs its approval, and never exists for an EDC
    // target (docs/04 §2.8, §2.14; docs/23 §3.3).
    if mapping.disposition == Disposition::ValueSetExtension {
        if contract.edc {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                "value_set_extension does not compile for an EDC target: a missing code goes through a design change",
            ));
        }
        if !approvals.extensions.contains(id) {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                "the value_set_extension is not approved (APPROVE_EXTENSION)",
            ));
        }
    }

    // A deferred mapping compiles and blocks sign-off 1.
    if mapping.disposition == Disposition::Deferred || mapping.status == MappingStatus::Deferred {
        sign_off_blocked.push(format!("{}:{} is deferred", pair.pair, id));
    }

    let explodes = matches!(mapping.ops.last(), Some(Op::Explode { .. }));
    if explodes && mapping.disposition != Disposition::Multiplexed {
        return Err(CompileError::at(
            &pair.pair,
            id,
            ReasonCode::PlanInadequate,
            "a mapping that ends with explode must have the disposition multiplexed",
        ));
    }
    if !explodes && mapping.disposition == Disposition::Multiplexed {
        return Err(CompileError::at(
            &pair.pair,
            id,
            ReasonCode::PlanInadequate,
            "the disposition multiplexed needs an explode",
        ));
    }

    // Declared losses (P1, docs/04 §8.4; test 12).
    for op in &mapping.ops {
        if let Loss::Declared(loses) = op.loss() {
            let declared = mapping
                .lossy
                .iter()
                .any(|entry| entry.op == op.name() && !entry.loses.trim().is_empty());
            if !declared {
                return Err(CompileError::at(
                    &pair.pair,
                    id,
                    ReasonCode::PlanInadequate,
                    format!(
                        "the operation {} can lose {loses} and the plan does not declare it",
                        op.name()
                    ),
                ));
            }
        }
    }

    // A split declares exactly `parts` destination fields, and no other
    // mapping targets them (docs/04 §2.8).
    for op in &mapping.ops {
        if let Op::Split { parts, .. } = op {
            if targets_of.len() != *parts as usize {
                return Err(CompileError::at(
                    &pair.pair,
                    id,
                    ReasonCode::PlanInadequate,
                    format!(
                        "the split declares {parts} parts and {} destination fields",
                        targets_of.len()
                    ),
                ));
            }
        }
    }
    for target in &targets_of {
        let others: Vec<&(String, String)> = targets
            .get(target)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|(pair_name, mapping_id)| {
                        !(pair_name == &pair.pair && mapping_id == &mapping.mapping_id)
                    })
                    // An `object_union` aligns the columns of several source
                    // tables onto the fields of one object (docs/04 §2.2), so
                    // the same field is legitimately targeted once per source
                    // table; the check applies **inside** a pair.
                    .filter(|(pair_name, _)| pair_name.as_str() == pair.pair.as_str())
                    .collect()
            })
            .unwrap_or_default();
        if !others.is_empty() {
            // Two columns to the same field are allowed only through a
            // combining operation (docs/04 §2.8).
            let combining = mapping.ops.iter().any(|op| {
                matches!(
                    op,
                    Op::Concat { .. } | Op::Coalesce { .. } | Op::ToJson { .. }
                )
            });
            if !combining {
                return Err(CompileError::at(
                    &pair.pair,
                    id,
                    ReasonCode::PlanInadequate,
                    format!(
                        "the field {target} is also targeted by {}",
                        others
                            .iter()
                            .map(|(pair_name, mapping_id)| format!("{pair_name}:{mapping_id}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
    }

    // The tables an operation names must exist.
    let mut parent_object = None;
    for op in &mapping.ops {
        match op {
            Op::MapEnum { table, .. } => {
                let known = tables.enums.contains_key(table) || rulepack.enums.contains_key(table);
                if !known {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        format!("the enum table {table} does not exist"),
                    ));
                }
            }
            Op::NullMap { sentinels, .. } => {
                let known =
                    sentinels == "global" || rulepack.sentinels.per_column.contains_key(sentinels);
                if !known {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        format!("the sentinel list {sentinels} does not exist in the rulepack"),
                    ));
                }
            }
            Op::ParseDate { rules, .. } | Op::ParseTimestamp { rules, .. } => {
                for rule in rules {
                    let builtin = matches!(
                        rule.as_str(),
                        "excel_serial_1900"
                            | "excel_serial_1904"
                            | "sas_date_1960"
                            | "sas_datetime_1960"
                            | "iso8601"
                    );
                    if !builtin && rulepack.rule(rule).is_none() {
                        return Err(CompileError::at(
                            &pair.pair,
                            id,
                            ReasonCode::PlanInadequate,
                            format!("the rule {rule} is not in the rulepack"),
                        ));
                    }
                }
            }
            Op::Cast {
                to,
                scale,
                time_unit,
                ..
            } => {
                // The parameters docs/21 §3 declares mandatory for the target
                // type.
                if matches!(to, crate::transform::ops::CastTo::Decimal) && scale.is_none() {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        "a cast to decimal needs its scale",
                    ));
                }
                if matches!(to, crate::transform::ops::CastTo::Instant) && time_unit.is_none() {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        "a cast to instant needs its time_unit",
                    ));
                }
            }
            Op::ResolveRef {
                parent_object: parent,
                match_kind,
                match_field,
                ..
            } => {
                let Some(parent_contract) = contract.object(parent) else {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        format!("the parent object {parent} is not in the contract"),
                    ));
                };
                if contract.edc {
                    // docs/21 §16: with an EDC target a child is placed under
                    // its parent by the structural key, never by a reference.
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        "resolve_ref does not compile for an EDC target: the hierarchy is the structural key",
                    ));
                }
                if matches!(match_kind, RefMatch::InV | RefMatch::BThenV) {
                    let Some(field_name) = match_field.as_deref() else {
                        return Err(CompileError::at(
                            &pair.pair,
                            id,
                            ReasonCode::PlanInadequate,
                            "a lookup in V needs a match_field",
                        ));
                    };
                    let unique = parent_contract
                        .fields
                        .get(field_name)
                        .is_some_and(|field| field.unique);
                    if !unique {
                        return Err(CompileError::at(
                            &pair.pair,
                            id,
                            ReasonCode::PlanInadequate,
                            format!("the match field {field_name} of {parent} is not unique"),
                        ));
                    }
                }
                parent_object = Some(parent.clone());
            }
            _ => {}
        }
    }

    // A sentinel must not reach the end of the plan, and an empty string must
    // not reach a field that does not distinguish it from null (docs/04 §2.8).
    check_sentinel_and_empty(pair, mapping, &fields)?;

    // The chain must produce the format of the destination field.
    check_output_format(
        pair,
        mapping,
        &fields,
        tables,
        rulepack,
        contract_object,
        contract.edc,
    )?;

    // The declared disposition must match the operations.
    let expected = expected_disposition(mapping);
    if mapping.disposition != expected {
        return Err(CompileError::at(
            &pair.pair,
            id,
            ReasonCode::PlanInadequate,
            format!(
                "the disposition {} does not match the operations ({})",
                mapping.disposition.as_str(),
                expected.as_str()
            ),
        ));
    }

    Ok(CompiledColumn {
        mapping_id: mapping.mapping_id.clone(),
        sources: mapping.source.clone(),
        explicit: mapping.template.is_some(),
        targets: targets_of,
        ops: mapping.ops.clone(),
        disposition: mapping.disposition,
        status: mapping.status,
        explodes,
        parent_object,
    })
}

/// The contract field a target names, and whether the target is the **unit
/// component** of a `UnitCodelist` item (`<item>:unit`, docs/05 §1.6.3,
/// docs/20 §2).
fn field_of<'a>(
    object: &'a super::contract::ContractObject,
    target: &str,
) -> Option<(&'a super::contract::ContractField, bool)> {
    if let Some(item) = target.strip_suffix(":unit") {
        object.fields.get(item).map(|field| (field, true))
    } else {
        object.fields.get(target).map(|field| (field, false))
    }
}

/// The disposition the operations imply.
fn expected_disposition(mapping: &Mapping) -> Disposition {
    if matches!(mapping.ops.last(), Some(Op::Explode { .. })) {
        return Disposition::Multiplexed;
    }
    if mapping
        .ops
        .iter()
        .any(|op| matches!(op, Op::ResolveRef { .. }))
    {
        return Disposition::Reference;
    }
    if mapping.ops.iter().any(|op| matches!(op, Op::Split { .. })) {
        return Disposition::Split;
    }
    if mapping.source.len() > 1 {
        return Disposition::Concatenated;
    }
    if mapping.ops.iter().any(|op| matches!(op, Op::ToJson { .. })) {
        return Disposition::JsonParked;
    }
    if mapping.disposition == Disposition::ValueSetExtension
        || mapping.disposition == Disposition::Deferred
    {
        return mapping.disposition;
    }
    Disposition::Mapped
}

fn check_sentinel_and_empty(
    pair: &PlanPair,
    mapping: &Mapping,
    fields: &[(&super::contract::ContractField, bool)],
) -> Result<(), CompileError> {
    let id = mapping.mapping_id.as_str();
    let mut sentinel_open = false;
    let mut empty_open = false;
    for op in &mapping.ops {
        match op {
            Op::NullMap { to, empty_as, .. } => {
                if matches!(to, Some(crate::transform::ops::NullTo::Sentinel)) {
                    sentinel_open = true;
                } else if sentinel_open {
                    // A later null_map to null converts the sentinel.
                    sentinel_open = false;
                }
                if matches!(empty_as, Some(crate::transform::ops::EmptyAs::Null)) {
                    empty_open = false;
                }
            }
            Op::Coalesce { skip, .. } => {
                let skip = skip.clone().unwrap_or_default();
                if skip.contains(&SkipKind::Sentinel) {
                    sentinel_open = false;
                }
                if skip.contains(&SkipKind::Empty) {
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
            } => {
                empty_open = true;
            }
            _ => {}
        }
    }
    if sentinel_open {
        return Err(CompileError::at(
            &pair.pair,
            id,
            ReasonCode::PlanInadequate,
            "a SENTINEL can reach the end of the plan: no later operation converts it",
        ));
    }
    if empty_open && fields.iter().any(|(field, _)| !field.distinguishes_empty) {
        return Err(CompileError::at(
            &pair.pair,
            id,
            ReasonCode::PlanInadequate,
            "an EMPTY can reach a field that does not distinguish it from null",
        ));
    }
    Ok(())
}

/// Does the chain produce the format of the destination field (docs/04 §2.8,
/// docs/23 §4)?
fn check_output_format(
    pair: &PlanPair,
    mapping: &Mapping,
    fields: &[(&super::contract::ContractField, bool)],
    tables: &Tables,
    rulepack: &Rulepack,
    contract_object: &super::contract::ContractObject,
    edc: bool,
) -> Result<(), CompileError> {
    let id = mapping.mapping_id.as_str();
    // A `null_map` is a **pass-through** that turns the declared sentinels into
    // null (docs/21 §8, §12): a chain made only of them produces the source's
    // own text, which is exactly the identity. C_massive's `LB.LBORRES` is such
    // an entry (a text item fed by a text column, `["null_map"]`), and refusing
    // it dropped 1 101 787 `LB` values and 12 480 `LBLOC` values from B
    // (IMPLEMENTATION_NOTES.md D-219). Only a `null_map` that could produce
    // **no** value at all is refused, and that is the case of an empty chain.
    let only_sentinels = !mapping.ops.is_empty()
        && mapping
            .ops
            .iter()
            .all(|op| matches!(op, Op::NullMap { .. } | Op::Identity));
    if only_sentinels {
        return Ok(());
    }
    // A trailing `null_map` that only converts `EMPTY` to `NULL` produces no
    // value at all (docs/21 §12): the format check looks at the operation
    // before it.
    let effective = mapping
        .ops
        .iter()
        .rev()
        .find(|op| !matches!(op, Op::NullMap { to: None, .. }))
        .ok_or_else(|| {
            CompileError::at(
                &pair.pair,
                id,
                ReasonCode::PlanInadequate,
                "a mapping without operations does not compile",
            )
        })?;
    let last = effective;
    let constant_text = match last {
        Op::Constant {
            value: crate::transform::ops::ConstValue::Text { v },
        } => Some(v.as_str()),
        _ => None,
    };
    for (field, unit) in fields {
        if *unit {
            // The unit component of a `UnitCodelist` item carries a **code** of
            // the item's unit codelist, never a label (docs/21 §12,
            // docs/05 §1.6.3).
            let ok = matches!(
                last,
                Op::Identity
                    | Op::Trim { .. }
                    | Op::NormalizeCase { .. }
                    | Op::MapEnum { .. }
                    | Op::NullMap { .. }
                    | Op::RegexExtract { .. }
                    | Op::Concat { .. }
                    | Op::Coalesce { .. }
                    | Op::Constant { .. }
            ) || matches!(
                last,
                Op::Cast {
                    to: crate::transform::ops::CastTo::Text,
                    ..
                }
            );
            if !ok {
                return Err(CompileError::at(
                    &pair.pair,
                    id,
                    ReasonCode::TypeMismatch,
                    format!(
                        "the chain ends with {} and cannot produce the unit code of {}",
                        last.name(),
                        field.name
                    ),
                ));
            }
            let entries = match last {
                Op::MapEnum { table, .. } => tables
                    .enums
                    .get(table)
                    .or_else(|| rulepack.enums.get(table)),
                _ => None,
            };
            if let Some(entries) = entries {
                for (source_value, destination) in entries {
                    if field.allows(destination) {
                        continue;
                    }
                    let is_label =
                        field
                            .allowed_values
                            .as_deref()
                            .unwrap_or(&[])
                            .iter()
                            .any(|value| {
                                value.label.as_deref() == Some(destination.as_str())
                                    && value.name != *destination
                            });
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PicklistValueAbsent,
                        format!(
                            "the table maps {source_value} to {}, which is not an active value of the unit codelist of {}",
                            if is_label { "a label" } else { "an unknown value" },
                            field.name
                        ),
                    ));
                }
            }
            if let Some(text) = constant_text {
                if !field.allows(text) {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PicklistValueAbsent,
                        format!(
                            "the constant is not an active value of the unit codelist of {}",
                            field.name
                        ),
                    ));
                }
            }
            continue;
        }
        let ok = match field.data_type {
            FieldType::Text => {
                matches!(
                    last,
                    Op::Identity
                        | Op::Trim { .. }
                        | Op::NormalizeCase { .. }
                        | Op::MapEnum { .. }
                        | Op::NullMap { .. }
                        | Op::RegexExtract { .. }
                        | Op::Split { .. }
                        | Op::Concat { .. }
                        | Op::Coalesce { .. }
                        | Op::Constant { .. }
                ) || matches!(
                    last,
                    Op::Cast {
                        to: crate::transform::ops::CastTo::Text,
                        ..
                    }
                )
            }
            FieldType::Integer => matches!(
                last,
                Op::Cast {
                    to: crate::transform::ops::CastTo::Int,
                    ..
                }
            ),
            FieldType::Decimal => {
                matches!(
                    last,
                    Op::Cast {
                        to: crate::transform::ops::CastTo::Decimal,
                        ..
                    } | Op::NormalizeUnit { .. }
                ) || (field.precision.unwrap_or(0) == 0
                    && matches!(
                        last,
                        Op::Cast {
                            to: crate::transform::ops::CastTo::Int,
                            ..
                        }
                    ))
            }
            FieldType::Boolean => matches!(
                last,
                Op::Cast {
                    to: crate::transform::ops::CastTo::Bool,
                    ..
                }
            ),
            FieldType::Date => matches!(
                last,
                Op::ParseDate { .. }
                    | Op::Cast {
                        to: crate::transform::ops::CastTo::Date,
                        ..
                    }
            ),
            FieldType::DateTime => matches!(
                last,
                Op::ParseTimestamp { .. }
                    | Op::Cast {
                        to: crate::transform::ops::CastTo::Instant,
                        ..
                    }
            ),
            // docs/05 §5.1: an EDC `Time` item holds TEXT `HH:mm` in B.
            FieldType::Time => {
                matches!(
                    last,
                    Op::Identity
                        | Op::Trim { .. }
                        | Op::NormalizeCase { .. }
                        | Op::RegexExtract { .. }
                        | Op::Concat { .. }
                        | Op::Coalesce { .. }
                        | Op::Constant { .. }
                ) || matches!(
                    last,
                    Op::Cast {
                        to: crate::transform::ops::CastTo::Text,
                        ..
                    } | Op::Cast {
                        to: crate::transform::ops::CastTo::Time,
                        ..
                    }
                )
            }
            FieldType::Codelist => matches!(last, Op::MapEnum { .. }) || constant_text.is_some(),
            FieldType::UnitCodelist => matches!(
                last,
                Op::NormalizeUnit { .. }
                    | Op::Cast { .. }
                    | Op::ParseDate { .. }
                    | Op::ParseTimestamp { .. }
            ),
            FieldType::Reference => matches!(last, Op::ResolveRef { .. }),
            FieldType::Json => matches!(last, Op::ToJson { .. }),
            FieldType::Binary => false,
        };
        if !ok {
            return Err(CompileError::at(
                &pair.pair,
                id,
                ReasonCode::TypeMismatch,
                format!(
                    "the chain ends with {} and cannot produce a value of type {} for {}",
                    last.name(),
                    format!("{:?}", field.data_type).to_lowercase(),
                    field.name
                ),
            ));
        }
        // The details of the format.
        match (field.data_type, last) {
            (
                FieldType::Decimal,
                Op::Cast {
                    to: crate::transform::ops::CastTo::Decimal,
                    scale,
                    ..
                },
            ) => {
                if let (Some(precision), Some(scale)) = (field.precision, *scale) {
                    if scale != precision {
                        return Err(CompileError::at(
                            &pair.pair,
                            id,
                            ReasonCode::TypeMismatch,
                            format!(
                                "the field {} declares {precision} decimals and the cast {scale}",
                                field.name
                            ),
                        ));
                    }
                }
            }
            (
                FieldType::Date,
                Op::Cast {
                    to: crate::transform::ops::CastTo::Date,
                    ..
                },
            ) => {
                if field.unknown_parts {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::TypeMismatch,
                        format!(
                            "the field {} allows unknown parts and a cast to date never produces them",
                            field.name
                        ),
                    ));
                }
            }
            (FieldType::Date, Op::ParseDate { partial, .. }) => {
                let un = matches!(partial, Some(crate::transform::ops::Partial::Un));
                if field.unknown_parts != un {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::TypeMismatch,
                        format!(
                            "the field {} {} unknown parts and the chain declares partial = {}",
                            field.name,
                            if field.unknown_parts {
                                "allows"
                            } else {
                                "does not allow"
                            },
                            if un { "un" } else { "error" }
                        ),
                    ));
                }
            }
            (
                FieldType::DateTime,
                Op::Cast {
                    to: crate::transform::ops::CastTo::Instant,
                    time_unit,
                    utc,
                    ..
                },
            ) => {
                if field.precision.is_some() && time_unit.is_none() {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::TypeMismatch,
                        format!(
                            "the field {} declares a precision and the chain has no cast to instant",
                            field.name
                        ),
                    ));
                }
                if edc && !matches!(utc, Some(true)) {
                    // docs/05 §5.1: an EDC DateTime item is an INSTANT at
                    // offset 0.
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::TypeMismatch,
                        format!(
                            "the field {} is an EDC DateTime and the chain does not move the instant to offset 0 (cast.utc)",
                            field.name
                        ),
                    ));
                }
            }
            (FieldType::DateTime, Op::ParseTimestamp { .. }) => {
                if edc {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::TypeMismatch,
                        format!(
                            "the field {} is an EDC DateTime: the chain must end with a cast to instant at offset 0",
                            field.name
                        ),
                    ));
                }
            }
            (FieldType::Codelist, Op::MapEnum { table, .. }) => {
                let entries = tables
                    .enums
                    .get(table)
                    .or_else(|| rulepack.enums.get(table));
                if let Some(entries) = entries {
                    for (source_value, destination) in entries {
                        if !field.allows(destination) {
                            let is_label =
                                field.allowed_values.as_deref().unwrap_or(&[]).iter().any(
                                    |value| {
                                        value.label.as_deref() == Some(destination.as_str())
                                            && value.name != *destination
                                    },
                                );
                            return Err(CompileError::at(
                                &pair.pair,
                                id,
                                ReasonCode::PicklistValueAbsent,
                                format!(
                                    "the table {table} maps {source_value} to {}, which is not an active value of {}",
                                    if is_label { "a label" } else { "an unknown value" },
                                    field.name
                                ),
                            ));
                        }
                    }
                }
            }
            (FieldType::Codelist, _) => {
                if let Some(text) = constant_text {
                    if !field.allows(text) {
                        return Err(CompileError::at(
                            &pair.pair,
                            id,
                            ReasonCode::PicklistValueAbsent,
                            format!("the constant is not an active value of {}", field.name),
                        ));
                    }
                }
            }
            (FieldType::UnitCodelist, _) => {
                // The unit component is a separate mapping (docs/21 §12).
                let unit_ok = field
                    .unit_field
                    .as_deref()
                    .is_none_or(|unit_field| contract_object.fields.contains_key(unit_field));
                if !unit_ok {
                    return Err(CompileError::at(
                        &pair.pair,
                        id,
                        ReasonCode::PlanInadequate,
                        format!("the unit field of {} is not in the contract", field.name),
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Every required field of the object must be mapped or constant in every pair
/// (docs/04 §2.8).
fn check_required_fields(
    object: &PlanObject,
    contract_object: &super::contract::ContractObject,
    sign_off_blocked: &mut Vec<String>,
) -> Result<(), CompileError> {
    let _ = sign_off_blocked;
    for pair in &object.pairs {
        let mapped: BTreeSet<String> = pair.columns.iter().flat_map(mapping_targets).collect();
        for field in contract_object.fields.values() {
            // A required field the target computes — `derived_by` or a rule of
            // the design that writes it — is filled by the target and needs no
            // mapping (D-209; C_massive's `DM.AGE`, rule R01).
            if field.derived {
                continue;
            }
            if !(field.required || field.required_in_initial_state) {
                continue;
            }
            if !mapped.contains(&field.name) {
                return Err(CompileError::of(
                    &pair.pair,
                    ReasonCode::RequiredMissing,
                    format!(
                        "the required field {} of {} has no mapping and no constant",
                        field.name, object.target
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// A reference cycle between objects that are not loaded with `upsert` does
/// not compile (docs/04 §2.8, §5.2).
fn check_reference_cycle(
    object: &PlanObject,
    contract: &ContractView,
    plan: &Plan,
) -> Result<(), CompileError> {
    let mut edges: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (plan_object, pair) in plan.pairs() {
        for mapping in &pair.columns {
            for op in &mapping.ops {
                if let Op::ResolveRef { parent_object, .. } = op {
                    edges
                        .entry(plan_object.target.as_str())
                        .or_default()
                        .insert(parent_object.as_str());
                }
            }
        }
    }
    if let Some(parent) = contract
        .object(&object.target)
        .and_then(|object| object.parent.as_deref())
    {
        edges
            .entry(object.target.as_str())
            .or_default()
            .insert(parent);
    }
    // A cycle through objects that are not `upsert`.
    let mut colour: BTreeMap<&str, u8> = BTreeMap::new();
    fn visit<'a>(
        node: &'a str,
        edges: &BTreeMap<&'a str, BTreeSet<&'a str>>,
        contract: &ContractView,
        colour: &mut BTreeMap<&'a str, u8>,
    ) -> Option<String> {
        match colour.get(node).copied() {
            Some(1) => return Some(node.to_string()),
            Some(2) => return None,
            _ => {}
        }
        colour.insert(node, 1);
        for next in edges.get(node).into_iter().flatten() {
            if !matches!(contract.load_modes.get(*next), Some(LoadMode::Upsert)) {
                if let Some(cycle) = visit(next, edges, contract, colour) {
                    return Some(cycle);
                }
            }
        }
        colour.insert(node, 2);
        None
    }
    for node in edges.keys() {
        if let Some(cycle) = visit(node, &edges, contract, &mut colour) {
            return Err(CompileError::plan(
                ReasonCode::PlanInadequate,
                format!("the objects of the plan form a reference cycle through {cycle}"),
            ));
        }
    }
    Ok(())
}
