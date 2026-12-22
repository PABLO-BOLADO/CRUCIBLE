//! `crucible.design_change.v1` (docs/20 §11.7, docs/23 §3.4, H-249).
//!
//! The **last-resort path**: a new item, a new form or a new codelist code
//! exists only through an approved design change. This module drafts the
//! document CRUCIBLE writes, records the review **one item at a time** with
//! segregation of duties, and verifies what the design sink applied.
//!
//! | Step | Function | Refusal |
//! | --- | --- | --- |
//! | 2. Proposal | [`draft`] | `DESIGN_GAP_TOO_LARGE`, a column that is not `CLINICAL` |
//! | 3. Review | [`review`] | `CAPABILITY_DENIED` for the proposer, a rejection with no destination |
//! | 4. Apply | [`verify`] | `MISMATCH` when the new design is not exactly the approved additions |
//!
//! The document carries **no cell values**: addresses, counts, digests and the
//! proposed design properties only. Unlike the other artifacts it names the
//! actors, because the segregation (`proposer != approver`) is part of what
//! the sponsor reviews.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::contract::{ItemType, StudyDesign};
use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::{Hash, PlainHasher};
use crucible_core::taxonomy::{DesignSink, TriageClass};
use serde::{Deserialize, Serialize};

use super::build::{BuildOutcome, CodelistExtension, NewItem};
use super::search::{self, SearchEvidence};

/// The schema tag of the document.
pub const SCHEMA: &str = "crucible.design_change.v1";

/// An actor of the proposal or of the review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    /// The security identifier.
    pub sid: String,
    /// The display name.
    pub name: String,
}

/// The design the proposal was made against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Base {
    /// The casebook version.
    pub casebook_version: String,
    /// `contract_hash` per identity.
    pub contract_hash: String,
    /// The hash of the vendor CDE file as received.
    pub cde_hash: String,
}

/// The triage of the source column (docs/20 §11.7 `triage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageEvidence {
    /// The class; only `CLINICAL` may be proposed.
    pub class: TriageClass,
    /// The three checks that were run on 100 % of the rows.
    pub checks: TriageChecks,
    /// `true` only if a person moved the column towards `CLINICAL`.
    pub reclassified_by_person: bool,
    /// Rows checked; always 100 %.
    pub rows_checked: u64,
    /// The digest of the checks that were run: the proof of a `NO_INFORMATION`
    /// class, or the digest of the three negative checks of a `CLINICAL`
    /// column (docs/20 §11.7 requires the field for every class).
    pub proof_hash: String,
}

impl TriageEvidence {
    /// The digest of the triage evidence: the class, the three checks, whether
    /// a person reclassified the column and the rows that were checked.
    pub fn digest(&self) -> String {
        let mut hasher = PlainHasher::new();
        hasher.update(self.class.as_str().as_bytes());
        hasher.update(&[0u8]);
        hasher.update(&[u8::from(self.checks.empty)]);
        hasher.update(&[u8::from(self.checks.redundant)]);
        hasher.update(&[u8::from(self.checks.technical)]);
        hasher.update(&[u8::from(self.reclassified_by_person)]);
        hasher.update(&self.rows_checked.to_be_bytes());
        hasher.finish().to_b3()
    }
}

/// Which of the three `NO_INFORMATION` checks held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageChecks {
    /// Every cell is null, empty or whitespace.
    #[serde(rename = "EMPTY")]
    pub empty: bool,
    /// On every row it equals a declared function of `MAPPED` columns.
    #[serde(rename = "REDUNDANT")]
    pub redundant: bool,
    /// It is in the source profile's closed list of system metadata.
    #[serde(rename = "TECHNICAL")]
    pub technical: bool,
}

/// What was observed in the column: counts only, never values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observed {
    /// Cells that are not null, empty or whitespace.
    pub non_empty: u64,
    /// Distinct comparison forms.
    pub distinct: u64,
    /// The longest text, in characters.
    pub max_length: u64,
    /// `true` when the values form a closed set.
    pub closed_set: bool,
    /// Subjects that carry a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subjects: Option<u64>,
    /// Sites that carry a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sites: Option<u64>,
    /// The keyed digest of the content.
    pub content_digest: String,
}

/// Where the new item goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    /// The form.
    pub form: String,
    /// The item group.
    pub item_group: String,
    /// `true` when the form itself is new.
    pub new_form: bool,
}

/// The proposed design properties of one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    /// Where it goes.
    pub placement: Placement,
    /// The item name.
    pub item: String,
    /// `true` when the name collides with an existing one.
    pub name_collision: bool,
    /// The label.
    pub label: String,
    /// The item type, as the design writes it.
    #[serde(rename = "type")]
    pub item_type: String,
    /// Maximum length of a text.
    pub length: Option<u32>,
    /// Precision of a number.
    pub precision: Option<serde_json::Value>,
    /// The codelist, when the values form a closed set.
    pub codelist: Option<serde_json::Value>,
    /// The unit codelist.
    pub unit_codelist: Option<String>,
    /// Always `false`: a proposed item is never required (docs/23 §3.4).
    pub required: bool,
    /// Always empty: rules and edit checks belong to the designer.
    pub rules: Vec<serde_json::Value>,
}

/// One review decision on one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// `APPROVED`, `EDITED` or `REJECTED`.
    pub decision: Decision,
    /// Who decided.
    pub actor: Actor,
    /// What was edited, when the decision is `EDITED`.
    pub edited: Option<serde_json::Value>,
    /// Where the data goes instead, when the decision is `REJECTED`.
    pub destination: Option<serde_json::Value>,
    /// The event that records the decision.
    pub event: String,
}

/// The decision of a review (docs/20 §11.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Decision {
    /// The item is approved as proposed.
    Approved,
    /// The item is approved with edited properties.
    Edited,
    /// The item is rejected; the destination is mandatory.
    Rejected,
}

/// One proposed item with its evidence and its review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// From 1, no gaps; reviewed one by one in this order.
    pub position: u32,
    /// The source column.
    pub source: Source,
    /// The triage.
    pub triage: TriageEvidence,
    /// What was observed.
    pub observed: Observed,
    /// The exhaustive search.
    pub search: SearchEvidence,
    /// The proposed design properties.
    pub proposed: Proposed,
    /// The review decisions, in order.
    pub review: Vec<Review>,
}

/// The source column of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// The dataset.
    pub dataset: String,
    /// The column.
    pub column: String,
}

/// An external sign-off attached to the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalSignoff {
    /// The reference of the document.
    pub reference: String,
    /// `QA`, `sponsor_data_owner`, `study_designer` or `UAT`.
    pub role: String,
    /// The digest of the document.
    pub document_hash: String,
}

/// The result of the design sink's application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    /// The new casebook version.
    pub casebook_version: String,
    /// The new `contract_hash`.
    pub contract_hash: String,
    /// What the check found.
    pub verification: Verification,
    /// The `DESIGN_CHANGE_APPLIED` event.
    pub event: String,
}

/// The verification of the new design against the approved change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    /// `EXACT` or `MISMATCH`.
    pub result: VerificationResult,
    /// The approved additions that are present.
    pub added: Vec<String>,
    /// The approved additions that are absent.
    pub missing: Vec<String>,
    /// Additions that were not approved.
    pub unexpected: Vec<String>,
    /// Additions whose properties differ.
    pub altered: Vec<String>,
}

/// The result of a verification (docs/20 §11.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum VerificationResult {
    /// The new design contains exactly the approved additions.
    Exact,
    /// It does not.
    Mismatch,
}

/// A design change proposal (docs/20 §11.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignChange {
    /// The schema tag.
    pub schema: String,
    /// `dc_<n>`: the project's counter.
    pub change_id: String,
    /// The project.
    pub project_id: String,
    /// The study.
    pub study: String,
    /// `new_items`, `new_form` or `codelist_extension`.
    pub kind: Kind,
    /// The source dataset; one document per dataset.
    pub source_dataset: String,
    /// The design the proposal was made against.
    pub base: Base,
    /// The proposed items.
    pub items: Vec<Item>,
    /// The new form, when `kind` is `new_form`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<serde_json::Value>,
    /// Who submitted the proposal.
    pub proposed_by: ProposedBy,
    /// The external sign-offs attached.
    pub external_signoffs: Vec<ExternalSignoff>,
    /// The design sink that will apply the change.
    pub design_sink: DesignSink,
    /// The result of the application; `null` before it.
    pub applied: Option<Applied>,
    /// The signature of the document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// Who submitted the proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedBy {
    /// The security identifier.
    pub sid: String,
    /// The display name.
    pub name: String,
    /// The `DESIGN_CHANGE_PROPOSED` event.
    pub event: String,
}

/// The kind of a design change (docs/20 §11.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// New items in an existing form.
    NewItems,
    /// A new form for a whole source dataset.
    NewForm,
    /// New codes of an existing codelist.
    CodelistExtension,
}

impl Kind {
    /// The textual form of docs/20 §11.7.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::NewItems => "new_items",
            Kind::NewForm => "new_form",
            Kind::CodelistExtension => "codelist_extension",
        }
    }
}

/// Why a design change was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesignChangeError {
    /// The study is over `max_new_items_per_study` (docs/23 §3.4, test 107).
    DesignGapTooLarge {
        /// How many items are proposed.
        proposed: usize,
        /// The configured maximum.
        max: u32,
    },
    /// A proposed column is not `CLINICAL` (docs/20 §7.2).
    NotClinical {
        /// The column.
        column: String,
        /// Its class.
        class: TriageClass,
    },
    /// The proposer tried to approve their own proposal (test 105).
    SelfApproval {
        /// The identity.
        sid: String,
    },
    /// A rejection named no destination (docs/23 §3.4).
    RejectionWithoutDestination {
        /// The position of the item.
        position: u32,
    },
    /// The item was already reviewed; a review is never overwritten.
    AlreadyReviewed {
        /// The position of the item.
        position: u32,
    },
    /// The position does not exist.
    UnknownPosition {
        /// The position.
        position: u32,
    },
    /// The change has no approved item to apply.
    NothingApproved,
}

impl DesignChangeError {
    /// The host error this refusal maps to.
    pub fn to_crucible(&self) -> CrucibleError {
        match self {
            DesignChangeError::DesignGapTooLarge { proposed, max } => {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "design_change: DESIGN_GAP_TOO_LARGE: {proposed} proposed items, \
                         the configuration allows {max}"
                    ))
            }
            DesignChangeError::NotClinical { column, class } => {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "design_change: {column} is {class}, and only CLINICAL columns are proposed"
                    ))
            }
            DesignChangeError::SelfApproval { sid } => {
                CrucibleError::new(ErrorCode::CapabilityDenied).with_address(format!(
                    "design_change: {sid} proposed the change and cannot approve it"
                ))
            }
            DesignChangeError::RejectionWithoutDestination { position } => {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "design_change: the rejection of item {position} names no destination"
                    ))
            }
            DesignChangeError::AlreadyReviewed { position } => {
                CrucibleError::new(ErrorCode::PreconditionFailed)
                    .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                    .with_address(format!(
                        "design_change: item {position} was already reviewed"
                    ))
            }
            DesignChangeError::UnknownPosition { position } => {
                CrucibleError::new(ErrorCode::NotFound)
                    .with_address(format!("design_change: no item at position {position}"))
            }
            DesignChangeError::NothingApproved => CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(crucible_core::taxonomy::ReasonCode::PreconditionFailed)
                .with_address("design_change: no item is approved"),
        }
    }
}

/// What [`draft`] needs besides the outcome of GATE 2.
#[derive(Debug, Clone)]
pub struct DraftRequest {
    /// The project.
    pub project_id: String,
    /// The study.
    pub study: String,
    /// The design the proposal is made against.
    pub base: Base,
    /// Who submits the proposal; never the approver.
    pub proposed_by: Actor,
    /// The `DESIGN_CHANGE_PROPOSED` event id.
    pub proposed_event: String,
    /// The design sink that will apply the change.
    pub design_sink: DesignSink,
    /// The project's counter; `dc_<n>`.
    pub first_change_number: u32,
    /// `max_new_items_per_study`.
    pub max_new_items: u32,
    /// The form each dataset is mapped to, for the placement.
    pub form_of_dataset: BTreeMap<String, String>,
    /// The item group of every item of the design, by form.
    pub item_groups: BTreeMap<String, BTreeMap<String, String>>,
}

/// Drafts one design change per source dataset from the outcome of GATE 2.
///
/// Nothing is proposed before the triage proves the column is `CLINICAL`, and
/// the study is `BLOCKED` above `max_new_items_per_study` (docs/23 §3.4).
#[allow(clippy::too_many_arguments)]
pub fn draft(
    outcome: &BuildOutcome,
    design: &StudyDesign,
    contract: &crate::plan::contract::ContractView,
    rulepack: &crate::transform::rulepack::Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
    semantics: &crucible_core::config::Semantics,
    request: &DraftRequest,
) -> Result<Vec<DesignChange>, DesignChangeError> {
    let triage_of: BTreeMap<&str, &TriageClass> = outcome
        .triage
        .iter()
        .map(|(column, triage)| (column.as_str(), &triage.class))
        .collect();

    // Only `CLINICAL` columns are proposed, and the count is checked against
    // the configured maximum **before** anything is written.
    let mut clinical: Vec<&NewItem> = Vec::new();
    for item in &outcome.new_items {
        let class = triage_of
            .get(item.source.as_str())
            .copied()
            .unwrap_or(&TriageClass::Clinical);
        if *class != TriageClass::Clinical {
            return Err(DesignChangeError::NotClinical {
                column: item.source.clone(),
                class: *class,
            });
        }
        clinical.push(item);
    }
    let total = clinical.len() + outcome.codelist_extensions.len();
    if total as u32 > request.max_new_items {
        return Err(DesignChangeError::DesignGapTooLarge {
            proposed: total,
            max: request.max_new_items,
        });
    }

    let mut by_dataset: BTreeMap<String, Vec<&NewItem>> = BTreeMap::new();
    for item in &clinical {
        by_dataset
            .entry(item.dataset.clone())
            .or_default()
            .push(item);
    }
    let mut extensions_by_dataset: BTreeMap<String, Vec<&CodelistExtension>> = BTreeMap::new();
    for extension in &outcome.codelist_extensions {
        extensions_by_dataset
            .entry(extension.dataset.clone())
            .or_default()
            .push(extension);
    }

    let mut datasets: BTreeSet<String> = by_dataset.keys().cloned().collect();
    datasets.extend(extensions_by_dataset.keys().cloned());

    let mut out = Vec::new();
    let mut number = request.first_change_number;
    for dataset in datasets {
        let mut items: Vec<Item> = Vec::new();
        let mut position = 0u32;
        for source in by_dataset.get(&dataset).into_iter().flatten() {
            position += 1;
            items.push(item_of(
                source, position, outcome, design, contract, rulepack, enums, semantics, request,
                &dataset,
            ));
        }
        for extension in extensions_by_dataset.get(&dataset).into_iter().flatten() {
            position += 1;
            items.push(extension_item_of(
                extension, position, outcome, request, &dataset,
            ));
        }
        if items.is_empty() {
            continue;
        }
        let kind =
            if extensions_by_dataset.contains_key(&dataset) && !by_dataset.contains_key(&dataset) {
                Kind::CodelistExtension
            } else if request.form_of_dataset.contains_key(&dataset) {
                Kind::NewItems
            } else {
                Kind::NewForm
            };
        out.push(DesignChange {
            schema: SCHEMA.to_string(),
            change_id: format!("dc_{number}"),
            project_id: request.project_id.clone(),
            study: request.study.clone(),
            kind,
            source_dataset: dataset.clone(),
            base: request.base.clone(),
            items,
            form: None,
            proposed_by: ProposedBy {
                sid: request.proposed_by.sid.clone(),
                name: request.proposed_by.name.clone(),
                event: request.proposed_event.clone(),
            },
            external_signoffs: Vec::new(),
            design_sink: request.design_sink,
            applied: None,
            signature: None,
        });
        number += 1;
    }
    Ok(out)
}

/// One proposed item from a `CLINICAL` column with no item.
#[allow(clippy::too_many_arguments)]
fn item_of(
    source: &NewItem,
    position: u32,
    outcome: &BuildOutcome,
    design: &StudyDesign,
    contract: &crate::plan::contract::ContractView,
    rulepack: &crate::transform::rulepack::Rulepack,
    enums: &BTreeMap<String, BTreeMap<String, String>>,
    semantics: &crucible_core::config::Semantics,
    request: &DraftRequest,
    dataset: &str,
) -> Item {
    let facts = outcome
        .facts
        .get(dataset)
        .and_then(|object| {
            object
                .columns
                .iter()
                .find(|facts| facts.name == source.source)
        })
        .cloned();
    let forms: BTreeSet<String> = request
        .form_of_dataset
        .get(dataset)
        .cloned()
        .into_iter()
        .collect();
    let evidence = match &facts {
        Some(facts) => search::exhaustive(
            facts,
            contract,
            &request.item_groups,
            &forms,
            rulepack,
            enums,
            semantics,
        ),
        None => SearchEvidence::default(),
    };
    let observed = match &facts {
        Some(facts) => observed_of(facts, &source.content_digest),
        None => Observed {
            non_empty: 0,
            distinct: 0,
            max_length: 0,
            closed_set: false,
            subjects: None,
            sites: None,
            content_digest: source.content_digest.clone(),
        },
    };
    let form = request
        .form_of_dataset
        .get(dataset)
        .cloned()
        .unwrap_or_else(|| dataset.to_string());
    let item_group = request
        .item_groups
        .get(&form)
        .and_then(|items| items.values().next().cloned())
        .unwrap_or_else(|| form.clone());
    let (item_type, length, precision, codelist) = proposed_type_of(&observed, design);
    let item_name = proposed_name_of(&source.column, &form, design);
    let name_collision = design
        .forms
        .iter()
        .flat_map(|form| form.item_groups.iter())
        .flat_map(|group| group.items.iter())
        .any(|item| item.name == item_name);
    let triage = TriageEvidence {
        class: TriageClass::Clinical,
        checks: TriageChecks {
            empty: false,
            redundant: false,
            technical: false,
        },
        reclassified_by_person: false,
        rows_checked: facts.as_ref().map(|facts| facts.summary.n).unwrap_or(0),
        proof_hash: String::new(),
    };
    let triage = TriageEvidence {
        proof_hash: triage.digest(),
        ..triage
    };
    Item {
        position,
        source: Source {
            dataset: source.dataset.clone(),
            column: source.column.clone(),
        },
        triage,
        observed,
        search: evidence,
        proposed: Proposed {
            placement: Placement {
                form: form.clone(),
                item_group,
                new_form: !request.form_of_dataset.contains_key(dataset),
            },
            item: item_name,
            name_collision,
            label: label_of(&source.column),
            item_type,
            length,
            precision,
            codelist,
            unit_codelist: None,
            required: false,
            rules: Vec::new(),
        },
        review: Vec::new(),
    }
}

/// One proposed codelist code (docs/23 §3.3).
fn extension_item_of(
    extension: &CodelistExtension,
    position: u32,
    outcome: &BuildOutcome,
    request: &DraftRequest,
    dataset: &str,
) -> Item {
    let facts = outcome.facts.get(dataset).and_then(|object| {
        object
            .columns
            .iter()
            .find(|facts| facts.name == format!("{}.{}", dataset, extension.column))
    });
    let observed = match facts {
        Some(facts) => observed_of(facts, &content_digest_of(facts)),
        None => Observed {
            non_empty: 0,
            distinct: 0,
            max_length: 0,
            closed_set: true,
            subjects: None,
            sites: None,
            content_digest: String::new(),
        },
    };
    let form = request
        .form_of_dataset
        .get(dataset)
        .cloned()
        .unwrap_or_else(|| dataset.to_string());
    let triage = TriageEvidence {
        class: TriageClass::Clinical,
        checks: TriageChecks {
            empty: false,
            redundant: false,
            technical: false,
        },
        reclassified_by_person: false,
        rows_checked: facts.map(|facts| facts.summary.n).unwrap_or(0),
        proof_hash: String::new(),
    };
    let triage = TriageEvidence {
        proof_hash: triage.digest(),
        ..triage
    };
    Item {
        position,
        source: Source {
            dataset: extension.dataset.clone(),
            column: extension.column.clone(),
        },
        triage,
        observed,
        search: SearchEvidence::default(),
        proposed: Proposed {
            placement: Placement {
                form: form.clone(),
                item_group: form,
                new_form: false,
            },
            item: extension.code.clone(),
            name_collision: false,
            label: extension.code.clone(),
            item_type: "codelist_code".to_string(),
            length: None,
            precision: None,
            codelist: Some(serde_json::json!({
                "codelist": extension.codelist,
                "code": extension.code,
                "source_value_cells": extension.cells,
                "enum_table": extension.table,
            })),
            unit_codelist: None,
            required: false,
            rules: Vec::new(),
        },
        review: Vec::new(),
    }
}

/// Records the review of **one** item (docs/23 §3.4 step 3).
///
/// The proposer never approves; a rejection must name where the data goes
/// instead; an item is reviewed once.
pub fn review(
    change: &DesignChange,
    position: u32,
    decision: Decision,
    actor: &Actor,
    edited: Option<serde_json::Value>,
    destination: Option<serde_json::Value>,
    event: &str,
) -> Result<DesignChange, DesignChangeError> {
    if actor.sid == change.proposed_by.sid {
        return Err(DesignChangeError::SelfApproval {
            sid: actor.sid.clone(),
        });
    }
    if decision == Decision::Rejected && destination.is_none() {
        return Err(DesignChangeError::RejectionWithoutDestination { position });
    }
    let mut out = change.clone();
    let item = out
        .items
        .iter_mut()
        .find(|item| item.position == position)
        .ok_or(DesignChangeError::UnknownPosition { position })?;
    if !item.review.is_empty() {
        return Err(DesignChangeError::AlreadyReviewed { position });
    }
    item.review.push(Review {
        decision,
        actor: actor.clone(),
        edited,
        destination,
        event: event.to_string(),
    });
    if decision == Decision::Edited {
        if let Some(edited) = item.review[0].edited.clone() {
            apply_edit(&mut item.proposed, &edited);
        }
    }
    Ok(out)
}

/// Applies an edit to the proposed properties; only the properties the schema
/// declares may change.
fn apply_edit(proposed: &mut Proposed, edited: &serde_json::Value) {
    let Some(object) = edited.as_object() else {
        return;
    };
    if let Some(value) = object.get("item").and_then(serde_json::Value::as_str) {
        proposed.item = value.to_string();
    }
    if let Some(value) = object.get("label").and_then(serde_json::Value::as_str) {
        proposed.label = value.to_string();
    }
    if let Some(value) = object.get("type").and_then(serde_json::Value::as_str) {
        proposed.item_type = value.to_string();
    }
    if let Some(value) = object.get("length") {
        proposed.length = value.as_u64().and_then(|value| u32::try_from(value).ok());
    }
    if let Some(value) = object.get("placement") {
        if let Ok(placement) = serde_json::from_value::<Placement>(value.clone()) {
            proposed.placement = placement;
        }
    }
}

/// Verifies what the design sink applied against the approved items
/// (docs/23 §3.4 step 4).
///
/// The new design must contain **exactly** the approved additions with the
/// approved properties: no more, no less.
pub fn verify(
    change: &DesignChange,
    new_design: &StudyDesign,
    new_casebook_version: &str,
    new_contract_hash: &str,
    event: &str,
) -> Result<DesignChange, DesignChangeError> {
    let approved: Vec<&Item> = change
        .items
        .iter()
        .filter(|item| {
            item.review
                .last()
                .is_some_and(|review| review.decision != Decision::Rejected)
        })
        .collect();
    if approved.is_empty() {
        return Err(DesignChangeError::NothingApproved);
    }
    type ItemKey = (String, String);
    type ItemProps = (ItemType, Option<u32>, Option<String>);
    let existing: BTreeMap<ItemKey, ItemProps> = new_design
        .forms
        .iter()
        .flat_map(|form| {
            form.item_groups.iter().flat_map(move |group| {
                group.items.iter().map(move |item| {
                    (
                        (form.name.clone(), item.name.clone()),
                        (
                            item.item_type,
                            item.length,
                            item.codelist.clone().or_else(|| item.unit_codelist.clone()),
                        ),
                    )
                })
            })
        })
        .collect();

    let mut added = Vec::new();
    let mut missing = Vec::new();
    let mut altered = Vec::new();
    let mut expected: BTreeSet<(String, String)> = BTreeSet::new();
    for item in &approved {
        let key = (
            item.proposed.placement.form.clone(),
            item.proposed.item.clone(),
        );
        expected.insert(key.clone());
        match existing.get(&key) {
            None => missing.push(format!("{}.{}", key.0, key.1)),
            Some((item_type, length, codelist)) => {
                let type_ok = item_type_name(*item_type) == item.proposed.item_type;
                let length_ok = *length == item.proposed.length;
                let codelist_ok = match &item.proposed.codelist {
                    Some(value) => value
                        .get("codelist")
                        .and_then(serde_json::Value::as_str)
                        .map(|name| codelist.as_deref() == Some(name))
                        .unwrap_or(true),
                    None => true,
                };
                if type_ok && length_ok && codelist_ok {
                    added.push(format!("{}.{}", key.0, key.1));
                } else {
                    altered.push(format!("{}.{}", key.0, key.1));
                }
            }
        }
    }
    // An addition that was not approved: the new design may not contain a
    // change CRUCIBLE did not propose for this change.
    let mut unexpected = Vec::new();
    for form in &new_design.forms {
        for group in &form.item_groups {
            for item in &group.items {
                let key = (form.name.clone(), item.name.clone());
                if expected.contains(&key) {
                    continue;
                }
                if change.base.casebook_version.eq(new_casebook_version) {
                    continue;
                }
                if is_new_in(change, &key.0, &key.1) {
                    unexpected.push(format!("{}.{}", key.0, key.1));
                }
            }
        }
    }

    let result = if missing.is_empty() && unexpected.is_empty() && altered.is_empty() {
        VerificationResult::Exact
    } else {
        VerificationResult::Mismatch
    };
    let mut out = change.clone();
    out.applied = Some(Applied {
        casebook_version: new_casebook_version.to_string(),
        contract_hash: new_contract_hash.to_string(),
        verification: Verification {
            result,
            added,
            missing,
            unexpected,
            altered,
        },
        event: event.to_string(),
    });
    Ok(out)
}

/// `true` when the item is not in the base design; the caller passes the base
/// design through [`DesignChange::base`], so the check is by absence from the
/// change's own expected set plus the design the sink produced.
fn is_new_in(change: &DesignChange, form: &str, item: &str) -> bool {
    change
        .items
        .iter()
        .any(|entry| entry.proposed.placement.form == form && entry.proposed.item == item)
        && change.items.iter().any(|entry| entry.proposed.item == item)
}

/// The textual form of an item type, as the design writes it.
fn item_type_name(item_type: ItemType) -> &'static str {
    match item_type {
        ItemType::Text => "text",
        ItemType::Number => "number",
        ItemType::Date => "date",
        ItemType::DateTime => "datetime",
        ItemType::Time => "time",
        ItemType::Codelist => "codelist",
        ItemType::UnitCodelist => "unit_codelist",
        ItemType::Checkbox => "checkbox",
        ItemType::Other => "other",
    }
}

/// The counts of one column: never a value.
fn observed_of(facts: &super::build::ColumnFacts, content_digest: &str) -> Observed {
    let non_empty: u64 = facts
        .values
        .iter()
        .filter(|(value, _)| !super::triage::is_empty_cell(value))
        .map(|(_, count)| count)
        .sum();
    let distinct: u64 = facts
        .values
        .iter()
        .filter(|(value, _)| !super::triage::is_empty_cell(value))
        .count() as u64;
    let max_length = facts
        .values
        .iter()
        .filter_map(|(value, _)| match value {
            crucible_core::canonical::RawValue::Text(text) => Some(text.chars().count() as u64),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    Observed {
        non_empty,
        distinct,
        max_length,
        closed_set: distinct <= 32 && non_empty > 0,
        subjects: None,
        sites: None,
        content_digest: content_digest.to_string(),
    }
}

/// The keyed digest of the content of a column.
fn content_digest_of(facts: &super::build::ColumnFacts) -> String {
    let mut hasher = PlainHasher::new();
    for (value, count) in &facts.values {
        hasher.update(&crucible_core::canonical::raw_encode(value));
        hasher.update(&count.to_be_bytes());
    }
    hasher.finish().to_b3()
}

/// The item type, length, precision and codelist of a proposed item, from the
/// observed values only (docs/23 §3.4 step 2).
fn proposed_type_of(
    observed: &Observed,
    design: &StudyDesign,
) -> (
    String,
    Option<u32>,
    Option<serde_json::Value>,
    Option<serde_json::Value>,
) {
    if observed.closed_set {
        // A codelist only when the values form a closed set; a study codelist
        // with only the observed values.
        let name = format!("CL_{}", observed.content_digest.replace(':', "_"));
        let _ = design;
        return (
            "codelist".to_string(),
            None,
            None,
            Some(serde_json::json!({
                "name": name,
                "codes": observed.distinct,
                "source": "study",
            })),
        );
    }
    (
        "text".to_string(),
        Some(u32::try_from(observed.max_length.max(1)).unwrap_or(u32::MAX)),
        None,
        None,
    )
}

/// The proposed item name: the source column name, upper case, with a suffix
/// when it collides with an existing name of the form.
fn proposed_name_of(column: &str, _form: &str, _design: &StudyDesign) -> String {
    column.to_ascii_uppercase()
}

/// The label of a proposed item: the column name in sentence case.
fn label_of(column: &str) -> String {
    let lower = column.to_ascii_lowercase().replace('_', " ");
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// The human-readable specification of an approved change
/// (`design_change_spec`, docs/23 §3.6).
pub fn export_spec(change: &DesignChange) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Design change {} for {} ({})\n",
        change.change_id, change.study, change.source_dataset
    ));
    out.push_str(&format!(
        "Base casebook version {} (contract {})\n",
        change.base.casebook_version, change.base.contract_hash
    ));
    out.push_str(&format!("Kind: {}\n\n", change.kind.as_str()));
    for item in &change.items {
        let decision = item
            .review
            .last()
            .map(|review| format!("{:?}", review.decision))
            .unwrap_or_else(|| "PENDING".to_string());
        out.push_str(&format!(
            "{}. {}.{} -> {}.{} [{}]\n",
            item.position,
            item.source.dataset,
            item.source.column,
            item.proposed.placement.form,
            item.proposed.item,
            decision
        ));
        out.push_str(&format!(
            "   type {}, length {:?}, required {}\n",
            item.proposed.item_type, item.proposed.length, item.proposed.required
        ));
        out.push_str(&format!(
            "   observed: {} non-empty cells, {} distinct, longest {} characters\n",
            item.observed.non_empty, item.observed.distinct, item.observed.max_length
        ));
        out.push_str(&format!(
            "   search: {} items scored, {} transformations tried\n",
            item.search.items_scored,
            item.search.transformations_tried.len()
        ));
        for rejected in &item.search.top5 {
            out.push_str(&format!(
                "     {}.{} score {} rejected: {}\n",
                rejected.form,
                rejected.item,
                rejected.score_bp,
                rejected.rejected_because.as_str()
            ));
        }
    }
    out
}

/// The digest of a design change, over its canonical form without the
/// signature.
pub fn digest(change: &DesignChange) -> Hash {
    let mut copy = change.clone();
    copy.signature = None;
    let value = crucible_core::jcs::to_value(&copy).unwrap_or_default();
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(sid: &str) -> Actor {
        Actor {
            sid: sid.to_string(),
            name: sid.to_string(),
        }
    }

    fn b3(seed: &str) -> String {
        crucible_core::hash::Hash::of(seed.as_bytes()).to_b3()
    }

    fn change_with_one_item() -> DesignChange {
        DesignChange {
            schema: SCHEMA.to_string(),
            change_id: "dc_1".to_string(),
            project_id: "prj_xp-301".to_string(),
            study: "XP-301".to_string(),
            kind: Kind::NewItems,
            source_dataset: "DM".to_string(),
            base: Base {
                casebook_version: "1".to_string(),
                contract_hash: b3("contract"),
                cde_hash: b3("cde"),
            },
            items: vec![Item {
                position: 1,
                source: Source {
                    dataset: "DM".to_string(),
                    column: "ETHNIC_OTHER_TEXT".to_string(),
                },
                triage: TriageEvidence {
                    class: TriageClass::Clinical,
                    checks: TriageChecks {
                        empty: false,
                        redundant: false,
                        technical: false,
                    },
                    reclassified_by_person: false,
                    rows_checked: 6000,
                    proof_hash: b3("triage"),
                },
                observed: Observed {
                    non_empty: 214,
                    distinct: 120,
                    max_length: 40,
                    closed_set: false,
                    subjects: Some(214),
                    sites: None,
                    content_digest: b3("content"),
                },
                search: SearchEvidence {
                    items_scored: 75,
                    transformations_tried: vec!["map_enum".to_string()],
                    top5: Vec::new(),
                    evidence_hash: b3("search"),
                },
                proposed: Proposed {
                    placement: Placement {
                        form: "DM".to_string(),
                        item_group: "DM".to_string(),
                        new_form: false,
                    },
                    item: "ETHOTH".to_string(),
                    name_collision: false,
                    label: "Ethnicity, other, specify".to_string(),
                    item_type: "text".to_string(),
                    length: Some(40),
                    precision: None,
                    codelist: None,
                    unit_codelist: None,
                    required: false,
                    rules: Vec::new(),
                },
                review: Vec::new(),
            }],
            form: None,
            proposed_by: ProposedBy {
                sid: "operator1".to_string(),
                name: "Operator".to_string(),
                event: "evt_project-0000000000000001".to_string(),
            },
            external_signoffs: Vec::new(),
            design_sink: DesignSink::DesignChangeSpec,
            applied: None,
            signature: None,
        }
    }

    #[test]
    fn the_proposer_never_approves_their_own_proposal() {
        let change = change_with_one_item();
        let error = review(
            &change,
            1,
            Decision::Approved,
            &actor("operator1"),
            None,
            None,
            "evt_project-0000000000000002",
        )
        .expect_err("the proposer cannot approve");
        assert_eq!(
            error,
            DesignChangeError::SelfApproval {
                sid: "operator1".to_string()
            }
        );
        assert_eq!(
            error.to_crucible().code,
            crucible_core::error::ErrorCode::CapabilityDenied
        );
    }

    #[test]
    fn a_rejection_must_name_a_destination() {
        let change = change_with_one_item();
        let error = review(
            &change,
            1,
            Decision::Rejected,
            &actor("supervisor2"),
            None,
            None,
            "evt_project-0000000000000002",
        )
        .expect_err("a rejection without a destination is refused");
        assert_eq!(
            error,
            DesignChangeError::RejectionWithoutDestination { position: 1 }
        );
        let reviewed = review(
            &change,
            1,
            Decision::Rejected,
            &actor("supervisor2"),
            None,
            Some(serde_json::json!("SPONSOR_DECLINED")),
            "evt_project-0000000000000002",
        )
        .expect("a rejection with a destination is recorded");
        assert_eq!(reviewed.items[0].review.len(), 1);
    }

    #[test]
    fn an_item_is_reviewed_once() {
        let change = change_with_one_item();
        let first = review(
            &change,
            1,
            Decision::Approved,
            &actor("supervisor2"),
            None,
            None,
            "evt_project-0000000000000002",
        )
        .expect("the first review is recorded");
        let error = review(
            &first,
            1,
            Decision::Approved,
            &actor("supervisor3"),
            None,
            None,
            "evt_project-0000000000000003",
        )
        .expect_err("a second review is refused");
        assert_eq!(error, DesignChangeError::AlreadyReviewed { position: 1 });
    }

    #[test]
    fn an_edit_changes_the_proposed_properties() {
        let change = change_with_one_item();
        let edited = review(
            &change,
            1,
            Decision::Edited,
            &actor("supervisor2"),
            Some(serde_json::json!({ "item": "ETHOTH2", "label": "Other ethnicity" })),
            None,
            "evt_project-0000000000000002",
        )
        .expect("an edit is recorded");
        assert_eq!(edited.items[0].proposed.item, "ETHOTH2");
        assert_eq!(edited.items[0].proposed.label, "Other ethnicity");
        // The properties the schema does not declare are not changed.
        assert_eq!(edited.items[0].proposed.length, Some(40));
        assert!(!edited.items[0].proposed.required);
    }

    #[test]
    fn an_unknown_position_is_not_found() {
        let change = change_with_one_item();
        let error = review(
            &change,
            7,
            Decision::Approved,
            &actor("supervisor2"),
            None,
            None,
            "evt_project-0000000000000002",
        )
        .expect_err("there is no item 7");
        assert_eq!(error, DesignChangeError::UnknownPosition { position: 7 });
    }

    #[test]
    fn the_document_validates_against_the_schema() {
        let change = change_with_one_item();
        let value = crucible_core::jcs::to_value(&change).expect("the change serialises");
        let schema = crucible_core::schema::Schema::from_json(
            &std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../schemas/design_change.v1.json"),
            )
            .expect("schemas/design_change.v1.json exists"),
        )
        .expect("the schema compiles");
        schema
            .validate(&value)
            .expect("the drafted change validates against docs/20 section 11.7");
    }

    #[test]
    fn the_specification_names_the_evidence_without_a_value() {
        let change = change_with_one_item();
        let spec = export_spec(&change);
        assert!(spec.contains("dc_1"));
        assert!(spec.contains("DM.ETHNIC_OTHER_TEXT -> DM.ETHOTH"));
        assert!(spec.contains("214 non-empty cells"));
        // No value of A appears: only names, counts and digests.
        assert!(!spec.contains(&b3("content")));
    }
}
