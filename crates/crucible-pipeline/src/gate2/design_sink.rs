//! The design sink: applying an approved design-change request to the design
//! (docs/23 §3.6, docs/20 §11.7, H-249).
//!
//! The request is the **design-sink wire form** of a `crucible.design_change.v1`
//! document: the same document the vault double consumes
//! (`vaultsim apply-design-change`), so that CRUCIBLE's own model and the target
//! double agree item for item. It is deliberately *not* the full document of
//! docs/20 §11.7 (which also carries the triage evidence, the exhaustive search
//! and the event references); the evidence lives in the document, the request
//! in what the sink applies.
//!
//! The rules, identical in both implementations:
//!
//! * only **approved** additions are applied — an item whose review decision is
//!   `REJECTED_TO_ITEM` or `SPONSOR_DECLINED` is recorded as skipped, and an
//!   approved item needs the sponsor's external sign-off role;
//! * nothing is ever removed or altered: an unknown form, item group, event
//!   group or codelist, or a name that already exists, refuses the **whole**
//!   change and writes nothing;
//! * an added item always has `required = false` and is never derived (H-249);
//! * the new casebook version is the current one plus one.

use std::collections::{BTreeMap, BTreeSet};

use crucible_core::contract::{
    Codelist, CodelistCode, EventDef, FormDef, ItemDef, ItemGroupDef, ItemPrecision, ItemType,
    StudyDesign, UnitCodelist,
};
use serde_json::Value;

/// The schema tag of a design-change request.
pub const SCHEMA: &str = "crucible.design_change.v1";

/// The decisions a review may carry.
pub const DECISIONS: [&str; 3] = ["APPROVED", "REJECTED_TO_ITEM", "SPONSOR_DECLINED"];

/// The item types the design writes (docs/23 §4).
pub const ITEM_TYPES: [&str; 9] = [
    "text", "integer", "float", "unit", "date", "datetime", "time", "checkbox", "codelist",
];

/// The keys a proposal may carry.
const PROPOSAL_KEYS: [&str; 12] = [
    "form",
    "item_group",
    "item",
    "label",
    "type",
    "length",
    "precision",
    "codelist",
    "required",
    "unit_codelist",
    "allow_unknown",
    "review",
];

/// What the sink applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkSummary {
    /// The change that was applied.
    pub change_id: String,
    /// The casebook version the change was made against.
    pub base_version: String,
    /// The casebook version the design now has.
    pub new_version: String,
    /// `<form>.<item_group>.<item>` of every item added.
    pub items_added: Vec<String>,
    /// Every form added.
    pub forms_added: Vec<String>,
    /// `<codelist>.<code>` of every code added.
    pub codes_added: Vec<String>,
    /// What was proposed and not approved, with its decision.
    pub skipped: Vec<String>,
}

/// The change was refused as a whole; nothing was applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkRefusal {
    /// What is wrong, without any value of A or V.
    pub detail: String,
}

impl std::fmt::Display for SinkRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl std::error::Error for SinkRefusal {}

fn refuse<T>(detail: impl Into<String>) -> Result<T, SinkRefusal> {
    Err(SinkRefusal {
        detail: detail.into(),
    })
}

fn text_of(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|text| !text.is_empty())
}

/// `Some(true)` approved, `Some(false)` not approved, `None` no review given.
fn review_ok(review: Option<&Value>, where_: &str) -> Result<Option<bool>, SinkRefusal> {
    let Some(review) = review else {
        return Ok(None);
    };
    let Some(object) = review.as_object() else {
        return refuse(format!("{where_}: review must be an object"));
    };
    let decision = object.get("decision").and_then(Value::as_str).unwrap_or("");
    if !DECISIONS.contains(&decision) {
        return refuse(format!(
            "{where_}: review.decision {decision} is not one of {DECISIONS:?}"
        ));
    }
    if decision != "APPROVED" {
        return Ok(Some(false));
    }
    if object
        .get("external_signoff_role")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        return refuse(format!(
            "{where_}: approved without the sponsor's external sign-off \
             (review.external_signoff_role)"
        ));
    }
    Ok(Some(true))
}

fn item_type_of(name: &str) -> Option<ItemType> {
    Some(match name {
        "text" => ItemType::Text,
        "integer" | "float" => ItemType::Number,
        "unit" => ItemType::UnitCodelist,
        "date" => ItemType::Date,
        "datetime" => ItemType::DateTime,
        "time" => ItemType::Time,
        "checkbox" => ItemType::Checkbox,
        "codelist" => ItemType::Codelist,
        _ => return None,
    })
}

/// The item a proposal declares, once validated.
fn item_of(
    proposal: &serde_json::Map<String, Value>,
    where_: &str,
    order: u32,
    codelists: &BTreeSet<String>,
    unit_codelists: &BTreeSet<String>,
) -> Result<ItemDef, SinkRefusal> {
    let unknown: Vec<&String> = proposal
        .keys()
        .filter(|key| !PROPOSAL_KEYS.contains(&key.as_str()))
        .collect();
    if !unknown.is_empty() {
        return refuse(format!("{where_}: unknown key(s) {unknown:?}"));
    }
    for key in ["form", "item_group", "item", "label", "type"] {
        if text_of(&Value::Object(proposal.clone()), key).is_none() {
            return refuse(format!("{where_}: missing {key}"));
        }
    }
    let name = text_of(&Value::Object(proposal.clone()), "item").unwrap_or_default();
    let label = text_of(&Value::Object(proposal.clone()), "label").unwrap_or_default();
    let type_name = text_of(&Value::Object(proposal.clone()), "type").unwrap_or_default();
    let Some(item_type) = item_type_of(&type_name) else {
        return refuse(format!("{where_}: unknown type {type_name}"));
    };
    if proposal.get("required").and_then(Value::as_bool) == Some(true) {
        return refuse(format!(
            "{where_}: an added item must have required = false (H-249)"
        ));
    }
    let length = match proposal.get("length") {
        Some(Value::Null) | None => None,
        Some(value) => match value.as_u64() {
            Some(length) if length <= u32::MAX as u64 => Some(length as u32),
            _ => return refuse(format!("{where_}: length is not a whole number")),
        },
    };
    let precision = match proposal.get("precision") {
        Some(Value::Null) | None => None,
        Some(value) => match value.as_u64() {
            Some(scale) if scale <= u8::MAX as u64 => Some(ItemPrecision {
                digits: 0,
                scale: scale as u8,
            }),
            _ => return refuse(format!("{where_}: precision is not a whole number")),
        },
    };
    let codelist = text_of(&Value::Object(proposal.clone()), "codelist");
    let unit_codelist = text_of(&Value::Object(proposal.clone()), "unit_codelist");
    match item_type {
        ItemType::Codelist => {
            let Some(codelist) = codelist.clone() else {
                return refuse(format!("{where_}: a codelist item names no codelist"));
            };
            if !codelists.contains(&codelist) {
                return refuse(format!(
                    "{where_}: codelist {codelist} is not in the design"
                ));
            }
        }
        ItemType::UnitCodelist => {
            let Some(unit_codelist) = unit_codelist.clone() else {
                return refuse(format!("{where_}: a unit item names no unit codelist"));
            };
            if !unit_codelists.contains(&unit_codelist) {
                return refuse(format!(
                    "{where_}: unit codelist {unit_codelist} is not in the design"
                ));
            }
        }
        _ => {
            if codelist.is_some() {
                return refuse(format!("{where_}: codelist given for a {type_name} item"));
            }
        }
    }
    let unknown_parts = proposal
        .get("allow_unknown")
        .and_then(Value::as_array)
        .is_some_and(|parts| !parts.is_empty());
    Ok(ItemDef {
        name,
        label,
        item_type,
        required: false,
        length,
        precision,
        codelist: if item_type == ItemType::Codelist {
            codelist
        } else {
            None
        },
        unit_codelist: if item_type == ItemType::UnitCodelist {
            unit_codelist
        } else {
            None
        },
        unknown_parts,
        order,
        derived_by: None,
    })
}

/// The re-based copy of a design change for a design that is **ahead** of the
/// version the change declares (H-249, H-253).
///
/// A resident vault carries the additions of every migration already applied to
/// it (docs/25 §8.4): a change written against version 1 arrives at a design at
/// version 2. The change is re-based on the version the design holds — its
/// `base_casebook_version` becomes the current one — and the additions the
/// design already holds **with the same definition** are removed first, so that
/// a second study may propose what the first already brought without the
/// destination refusing the alteration (H-249).
///
/// Returns the re-based request and the names of the additions dropped:
/// `<form>.<item>`, `<form>`, `<codelist>.<code>`.
pub fn rebase_on_present(design: &StudyDesign, request: &Value) -> (Value, Vec<String>) {
    let mut rebased = request.clone();
    let mut dropped: Vec<String> = Vec::new();
    let Some(object) = rebased.as_object_mut() else {
        return (rebased, dropped);
    };
    let forms: BTreeMap<&str, &FormDef> = design
        .forms
        .iter()
        .map(|form| (form.name.as_str(), form))
        .collect();
    let codelists: BTreeMap<&str, &Codelist> = design
        .codelists
        .iter()
        .map(|codelist| (codelist.name.as_str(), codelist))
        .collect();
    let item_present = |form: &str, item: &str| -> bool {
        forms.get(form).is_some_and(|definition| {
            definition
                .item_groups
                .iter()
                .any(|group| group.items.iter().any(|entry| entry.name == item))
        })
    };

    // The items whose form and item the design already has.
    if let Some(items) = object.get("items").and_then(Value::as_array) {
        let mut kept = Vec::new();
        for entry in items {
            let proposal = entry.get("proposal");
            let form = proposal
                .and_then(|p| p.get("form"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let item = proposal
                .and_then(|p| p.get("item"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !form.is_empty() && !item.is_empty() && item_present(form, item) {
                dropped.push(format!("{form}.{item}"));
            } else {
                kept.push(entry.clone());
            }
        }
        object.insert("items".to_string(), Value::Array(kept));
    }
    // The new forms the design already has.
    if let Some(new_forms) = object.get("new_forms").and_then(Value::as_array) {
        let mut kept = Vec::new();
        for entry in new_forms {
            let form = entry
                .get("form")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if forms.contains_key(form) {
                dropped.push(form.to_string());
            } else {
                kept.push(entry.clone());
            }
        }
        object.insert("new_forms".to_string(), Value::Array(kept));
    }
    // The codes the design's codelist already holds.
    if let Some(extensions) = object.get("codelist_extensions").and_then(Value::as_array) {
        let mut kept = Vec::new();
        for entry in extensions {
            let name = entry
                .get("codelist")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let code = entry
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let present = codelists
                .get(name)
                .is_some_and(|codelist| codelist.codes.iter().any(|entry| entry.code == code));
            if present {
                dropped.push(format!("{name}.{code}"));
            } else {
                kept.push(entry.clone());
            }
        }
        object.insert("codelist_extensions".to_string(), Value::Array(kept));
    }
    object.insert(
        "base_casebook_version".to_string(),
        Value::String(design.casebook_version.clone()),
    );
    (rebased, dropped)
}

/// Applies an approved design-change request to `design`.
///
/// `applied` holds the identifiers of the changes already applied; the sink
/// refuses a change that is already in it. Nothing is written when the change
/// is refused.
pub fn apply_request(
    design: &mut StudyDesign,
    request: &Value,
    applied: &BTreeSet<String>,
) -> Result<SinkSummary, SinkRefusal> {
    let Some(object) = request.as_object() else {
        return refuse(format!("not a {SCHEMA} document"));
    };
    if object.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        return refuse(format!("not a {SCHEMA} document"));
    }
    let Some(change_id) = text_of(request, "change_id") else {
        return refuse("change_id missing");
    };
    if applied.contains(&change_id) {
        return refuse(format!("{change_id} was already applied"));
    }
    if text_of(request, "study").as_deref() != Some(design.study.as_str()) {
        return refuse(format!(
            "change is for study {:?}, the design holds {:?}",
            text_of(request, "study"),
            design.study
        ));
    }
    let base_version = design.casebook_version.clone();
    let declared_base = object
        .get("base_casebook_version")
        .map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    // A change declared against a **later** version than the design holds is a
    // change of a design this one is not; one declared earlier is re-based on
    // the version the resident carries (H-249, H-253).
    let mut rebased_additions: Vec<String> = Vec::new();
    let request_owned;
    let request = if declared_base == base_version {
        request
    } else {
        let numeric = |value: &str| value.parse::<u32>().ok();
        let newer = numeric(&declared_base)
            .zip(numeric(&base_version))
            .is_some_and(|(declared, current)| declared >= current);
        if newer {
            return refuse(format!(
                "base casebook version {declared_base} is not the current version {base_version}"
            ));
        }
        let (rebased, dropped) = rebase_on_present(design, request);
        rebased_additions = dropped;
        request_owned = rebased;
        &request_owned
    };
    let Some(object) = request.as_object() else {
        return refuse(format!("not a {SCHEMA} document"));
    };

    let before = design.clone();
    let mut summary = SinkSummary {
        change_id: change_id.clone(),
        base_version: base_version.clone(),
        new_version: String::new(),
        items_added: Vec::new(),
        forms_added: Vec::new(),
        codes_added: Vec::new(),
        skipped: Vec::new(),
    };
    // The additions the design already held when the change was re-based on it
    // (H-249): recorded, never applied twice.
    for name in &rebased_additions {
        summary
            .skipped
            .push(format!("{name} (already in the design, H-249)"));
    }

    let empty: Vec<Value> = Vec::new();
    let items = object
        .get("items")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .clone();
    let extensions = object
        .get("codelist_extensions")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .clone();
    let new_forms = object
        .get("new_forms")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .clone();

    // 1. Codelists first, so that an item may name the codelist it brings.
    for (index, entry) in items.iter().enumerate() {
        let where_ = format!("items[{index}]");
        let Some(new_codelist) = entry.get("new_codelist").filter(|value| !value.is_null()) else {
            continue;
        };
        if review_ok(entry.get("review"), &where_)? != Some(true) {
            continue;
        }
        let Some(name) = text_of(new_codelist, "name") else {
            return refuse(format!("{where_}: new_codelist needs a name and entries"));
        };
        let Some(entries) = new_codelist.get("entries").and_then(Value::as_array) else {
            return refuse(format!("{where_}: new_codelist needs a name and entries"));
        };
        if entries.is_empty() {
            return refuse(format!("{where_}: new_codelist needs a name and entries"));
        }
        if design
            .codelists
            .iter()
            .any(|codelist| codelist.name == name)
            || design
                .unit_codelists
                .iter()
                .any(|codelist| codelist.name == name)
        {
            return refuse(format!(
                "{where_}: codelist {name} already exists (alteration)"
            ));
        }
        let mut codes = Vec::new();
        for (position, code) in entries.iter().enumerate() {
            let Some(code_name) = text_of(code, "code") else {
                return refuse(format!(
                    "{where_}: new_codelist entry {} has no code",
                    position + 1
                ));
            };
            codes.push(CodelistCode {
                code: code_name.clone(),
                label: text_of(code, "label")
                    .or_else(|| text_of(code, "decode"))
                    .unwrap_or_else(|| code_name.clone()),
                order: code
                    .get("order")
                    .and_then(Value::as_u64)
                    .map(|order| order as u32)
                    .unwrap_or(position as u32 + 1),
            });
            summary.codes_added.push(format!("{name}.{code_name}"));
        }
        design.codelists.push(Codelist { name, codes });
    }
    for (index, entry) in extensions.iter().enumerate() {
        let where_ = format!("codelist_extensions[{index}]");
        if review_ok(entry.get("review"), &where_)? == Some(false) {
            summary.skipped.push(format!(
                "codelist_extension {}.{}",
                text_of(entry, "codelist").unwrap_or_default(),
                text_of(entry, "code").unwrap_or_default()
            ));
            continue;
        }
        let Some(code) = text_of(entry, "code") else {
            return refuse(format!("{where_}: code missing"));
        };
        let Some(name) = text_of(entry, "codelist") else {
            return refuse(format!("{where_}: codelist missing"));
        };
        let label = text_of(entry, "decode").unwrap_or_else(|| code.clone());
        if let Some(codelist) = design
            .codelists
            .iter_mut()
            .find(|codelist| codelist.name == name)
        {
            if codelist.codes.iter().any(|entry| entry.code == code) {
                return refuse(format!(
                    "{where_}: code {code} already in {name} (alteration)"
                ));
            }
            let order = codelist
                .codes
                .iter()
                .map(|entry| entry.order)
                .max()
                .unwrap_or(0)
                + 1;
            codelist.codes.push(CodelistCode {
                code: code.clone(),
                label,
                order,
            });
        } else if let Some(codelist) = design
            .unit_codelists
            .iter_mut()
            .find(|codelist| codelist.name == name)
        {
            if codelist.units.iter().any(|entry| entry.code == code) {
                return refuse(format!(
                    "{where_}: unit {code} already in {name} (alteration)"
                ));
            }
            codelist.units.push(CodelistCode {
                code: code.clone(),
                label,
                order: 0,
            });
        } else {
            return refuse(format!(
                "{where_}: no codelist or unit codelist {name} in the design"
            ));
        }
        summary.codes_added.push(format!("{name}.{code}"));
    }

    // 2. Which item proposals are approved, and the order they come in: the
    // destination adds them in that order and the design must be the same one.
    let mut order_of_document: Vec<(String, String, String)> = Vec::new();
    let mut approved: BTreeMap<(String, String, String), serde_json::Map<String, Value>> =
        BTreeMap::new();
    for (index, entry) in items.iter().enumerate() {
        let where_ = format!("items[{index}]");
        let Some(review) = entry.get("review") else {
            return refuse(format!(
                "{where_}: no review (items are reviewed one by one, H-249)"
            ));
        };
        if review_ok(Some(review), &where_)? != Some(true) {
            let proposal = entry.get("proposal");
            summary.skipped.push(format!(
                "{}.{}",
                proposal
                    .and_then(|value| text_of(value, "form"))
                    .unwrap_or_default(),
                proposal
                    .and_then(|value| text_of(value, "item"))
                    .unwrap_or_default()
            ));
            continue;
        }
        let Some(proposal) = entry.get("proposal").and_then(Value::as_object) else {
            return refuse(format!("{where_}: approved without a proposal"));
        };
        let key = (
            text_of(entry.get("proposal").unwrap_or(&Value::Null), "form").unwrap_or_default(),
            text_of(entry.get("proposal").unwrap_or(&Value::Null), "item_group")
                .unwrap_or_default(),
            text_of(entry.get("proposal").unwrap_or(&Value::Null), "item").unwrap_or_default(),
        );
        if approved.contains_key(&key) {
            return refuse(format!(
                "{where_}: item {}.{}.{} proposed twice",
                key.0, key.1, key.2
            ));
        }
        order_of_document.push(key.clone());
        approved.insert(key, proposal.clone());
    }

    // 3. New forms.
    let codelist_names: BTreeSet<String> = design
        .codelists
        .iter()
        .map(|codelist| codelist.name.clone())
        .collect();
    let unit_names: BTreeSet<String> = design
        .unit_codelists
        .iter()
        .map(|codelist| codelist.name.clone())
        .collect();
    for (index, entry) in new_forms.iter().enumerate() {
        let where_ = format!("new_forms[{index}]");
        let Some(form_name) = text_of(entry, "form") else {
            return refuse(format!("{where_}: form and label are required"));
        };
        let Some(form_label) = text_of(entry, "label") else {
            return refuse(format!("{where_}: form and label are required"));
        };
        let label = form_label.clone();
        if design.forms.iter().any(|form| form.name == form_name) {
            return refuse(format!(
                "{where_}: form {form_name} already exists (alteration)"
            ));
        }
        let group_name = text_of(entry, "item_group").unwrap_or_else(|| form_name.clone());
        let repeating = entry
            .get("repeating")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut form_items: Vec<ItemDef> = Vec::new();
        for (position, proposal) in entry
            .get("items")
            .and_then(Value::as_array)
            .unwrap_or(&empty)
            .iter()
            .enumerate()
        {
            let item_where = format!("{where_}.items[{position}]");
            let Some(mut proposal) = proposal.as_object().cloned() else {
                return refuse(format!("{item_where}: the proposal is not an object"));
            };
            proposal
                .entry("form".to_string())
                .or_insert_with(|| Value::String(form_name.clone()));
            proposal
                .entry("item_group".to_string())
                .or_insert_with(|| Value::String(group_name.clone()));
            if text_of(&Value::Object(proposal.clone()), "form").as_deref()
                != Some(form_name.as_str())
                || text_of(&Value::Object(proposal.clone()), "item_group").as_deref()
                    != Some(group_name.as_str())
            {
                return refuse(format!(
                    "{item_where}: item is not on {form_name}.{group_name}"
                ));
            }
            let key = (
                form_name.clone(),
                group_name.clone(),
                text_of(&Value::Object(proposal.clone()), "item").unwrap_or_default(),
            );
            let own = review_ok(proposal.get("review"), &item_where)?;
            let proposal = if approved.remove(&key).is_some() {
                proposal
            } else {
                match own {
                    Some(true) => proposal,
                    Some(false) => {
                        summary.skipped.push(format!("{form_name}.{}", key.2));
                        continue;
                    }
                    None => {
                        return refuse(format!(
                            "{item_where}: item {form_name}.{} has no approved review",
                            key.2
                        ))
                    }
                }
            };
            let mut proposal = proposal;
            proposal.remove("review");
            let order = form_items.len() as u32 + 1;
            form_items.push(item_of(
                &proposal,
                &item_where,
                order,
                &codelist_names,
                &unit_names,
            )?);
        }
        for key in order_of_document
            .iter()
            .filter(|key| key.0 == form_name && approved.contains_key(*key))
            .cloned()
            .collect::<Vec<_>>()
        {
            if key.1 != group_name {
                return refuse(format!(
                    "{where_}: item {} names item group {}, the new form has {group_name}",
                    key.2, key.1
                ));
            }
            let proposal = approved.remove(&key).unwrap_or_default();
            let order = form_items.len() as u32 + 1;
            form_items.push(item_of(
                &proposal,
                &format!("{where_}.{}", key.2),
                order,
                &codelist_names,
                &unit_names,
            )?);
        }
        if form_items.is_empty() {
            summary.skipped.push(format!("form {form_name}"));
            continue;
        }
        let mut names: BTreeSet<String> = BTreeSet::new();
        for item in &form_items {
            if !names.insert(item.name.clone()) {
                return refuse(format!("{where_}: duplicate item names"));
            }
        }
        let groups = entry
            .get("event_groups")
            .and_then(Value::as_array)
            .unwrap_or(&empty)
            .clone();
        if groups.is_empty() {
            return refuse(format!(
                "{where_}: the new form must be placed in at least one event group"
            ));
        }
        for group in &groups {
            let Some(group_name_of_event) = group.as_str() else {
                return refuse(format!("{where_}: an event group name is not a string"));
            };
            let Some(event_group) = design
                .event_groups
                .iter_mut()
                .find(|entry| entry.name == group_name_of_event)
            else {
                return refuse(format!(
                    "{where_}: no event group {group_name_of_event} in the design"
                ));
            };
            for event in &mut event_group.events {
                if !event.forms.contains(&form_name) {
                    event.forms.push(form_name.clone());
                }
            }
        }
        summary.items_added.extend(
            form_items
                .iter()
                .map(|item| format!("{form_name}.{group_name}.{}", item.name)),
        );
        summary.forms_added.push(form_name.clone());
        design.forms.push(FormDef {
            name: form_name,
            label,
            repeating: entry
                .get("form_repeating")
                .and_then(Value::as_bool)
                .unwrap_or(repeating),
            max_repeats: None,
            item_groups: vec![ItemGroupDef {
                name: group_name,
                label: text_of(entry, "item_group_label").unwrap_or_else(|| form_label.clone()),
                repeating: entry
                    .get("item_group_repeating")
                    .and_then(Value::as_bool)
                    .unwrap_or(repeating),
                max_repeats: None,
                order: 1,
                items: form_items,
            }],
        });
    }

    // 4. Items on existing forms.
    for key in order_of_document {
        // The items of a new form were placed with it.
        let Some(proposal) = approved.remove(&key) else {
            continue;
        };
        let (form_name, group_name, item_name) = key;
        let where_ = format!("item {form_name}.{group_name}.{item_name}");
        let Some(form) = design.forms.iter_mut().find(|form| form.name == form_name) else {
            return refuse(format!(
                "{where_}: no form {form_name} (a new form must be in new_forms)"
            ));
        };
        if !form
            .item_groups
            .iter()
            .any(|group| group.name == group_name)
        {
            return refuse(format!(
                "{where_}: no item group {group_name} on form {form_name}"
            ));
        }
        if form
            .item_groups
            .iter()
            .any(|group| group.items.iter().any(|item| item.name == item_name))
        {
            return refuse(format!(
                "{where_}: item already exists on form {form_name} (alteration)"
            ));
        }
        let mut proposal = proposal;
        proposal.remove("review");
        let group = form
            .item_groups
            .iter_mut()
            .find(|group| group.name == group_name)
            .expect("the item group was checked above");
        let order = group.items.len() as u32 + 1;
        let item = item_of(&proposal, &where_, order, &codelist_names, &unit_names)?;
        group.items.push(item);
        summary
            .items_added
            .push(format!("{form_name}.{group_name}.{item_name}"));
    }

    if summary.items_added.is_empty()
        && summary.forms_added.is_empty()
        && summary.codes_added.is_empty()
    {
        return refuse(format!("{change_id}: no approved addition"));
    }
    let current: u64 = base_version.parse().map_err(|_| SinkRefusal {
        detail: format!("the current casebook version {base_version} is not a number"),
    })?;
    let new_version = (current + 1).to_string();
    design.casebook_version = new_version.clone();
    summary.new_version = new_version;
    check_superset(&before, design)?;
    Ok(summary)
}

/// Every element of the old design is in the new one, unchanged.
fn check_superset(before: &StudyDesign, after: &StudyDesign) -> Result<(), SinkRefusal> {
    for form in &before.forms {
        let Some(new_form) = after.forms.iter().find(|entry| entry.name == form.name) else {
            return refuse(format!("form {} altered", form.name));
        };
        if (form.label.as_str(), form.repeating) != (new_form.label.as_str(), new_form.repeating) {
            return refuse(format!("form {} altered", form.name));
        }
        for group in &form.item_groups {
            let Some(new_group) = new_form
                .item_groups
                .iter()
                .find(|entry| entry.name == group.name)
            else {
                return refuse(format!("item group {}.{} altered", form.name, group.name));
            };
            if new_group.items.len() < group.items.len()
                || new_group.items[..group.items.len()] != group.items[..]
            {
                return refuse(format!("item group {}.{} altered", form.name, group.name));
            }
        }
    }
    for codelist in &before.codelists {
        let Some(new_codelist) = after
            .codelists
            .iter()
            .find(|entry| entry.name == codelist.name)
        else {
            return refuse(format!("codelist {} altered", codelist.name));
        };
        if new_codelist.codes.len() < codelist.codes.len()
            || new_codelist.codes[..codelist.codes.len()] != codelist.codes[..]
        {
            return refuse(format!("codelist {} altered", codelist.name));
        }
    }
    for codelist in &before.unit_codelists {
        let Some(new_codelist) = after
            .unit_codelists
            .iter()
            .find(|entry| entry.name == codelist.name)
        else {
            return refuse(format!("unit codelist {} altered", codelist.name));
        };
        if new_codelist.units.len() < codelist.units.len()
            || new_codelist.units[..codelist.units.len()] != codelist.units[..]
        {
            return refuse(format!("unit codelist {} altered", codelist.name));
        }
    }
    for group in &before.event_groups {
        let Some(new_group) = after
            .event_groups
            .iter()
            .find(|entry| entry.name == group.name)
        else {
            return refuse(format!("event group {} altered", group.name));
        };
        if new_group.events.len() != group.events.len() {
            return refuse(format!("event group {} altered", group.name));
        }
        for (event, new_event) in group.events.iter().zip(new_group.events.iter()) {
            check_event(event, new_event)?;
        }
    }
    if before.rules != after.rules {
        return refuse("rules altered");
    }
    Ok(())
}

fn check_event(before: &EventDef, after: &EventDef) -> Result<(), SinkRefusal> {
    if (before.name.as_str(), before.label.as_str(), before.order)
        != (after.name.as_str(), after.label.as_str(), after.order)
    {
        return refuse(format!("event {} altered", before.name));
    }
    if after.forms.len() < before.forms.len()
        || after.forms[..before.forms.len()] != before.forms[..]
    {
        return refuse(format!("event {} altered", before.name));
    }
    Ok(())
}

/// The unit codelists of a design, by name, for the callers that need them.
pub fn unit_codelists_of(design: &StudyDesign) -> BTreeMap<String, UnitCodelist> {
    design
        .unit_codelists
        .iter()
        .map(|codelist| (codelist.name.clone(), codelist.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> StudyDesign {
        crucible_load::cde::read_cde_file(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/V_vault/cde.json"
        )))
        .expect("the design loads")
    }

    fn request(text: &str) -> Value {
        serde_json::from_str(text).expect("the request parses")
    }

    #[test]
    fn an_approved_item_is_added_and_the_version_advances() {
        let mut design = design();
        let before = design.casebook_version.clone();
        let summary = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-01",
                  "study": "XP-301",
                  "source_dataset": "AE",
                  "base_casebook_version": 1,
                  "items": [{
                    "source": { "dataset": "AE", "column": "AECONTRT" },
                    "proposal": {
                      "form": "AE", "item_group": "AE", "item": "AECONTRT",
                      "label": "Treatment given", "type": "codelist",
                      "codelist": "NY", "length": null, "precision": null,
                      "required": false
                    },
                    "review": { "decision": "APPROVED",
                                "external_signoff_role": "sponsor_data_owner" }
                  }]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect("the change applies");
        assert_eq!(summary.items_added, vec!["AE.AE.AECONTRT".to_string()]);
        assert_eq!(
            design.casebook_version,
            format!("{}", before.parse::<u64>().unwrap() + 1)
        );
        let form = design
            .forms
            .iter()
            .find(|form| form.name == "AE")
            .expect("AE is in the design");
        let item = form.item_groups[0]
            .items
            .iter()
            .find(|item| item.name == "AECONTRT")
            .expect("the item was added");
        assert_eq!(item.item_type, ItemType::Codelist);
        assert_eq!(item.codelist.as_deref(), Some("NY"));
        assert!(!item.required);
    }

    /// The design keeps the order of the document, as the destination does: an
    /// alphabetical one made every change of several items fail the EXACT check.
    #[test]
    fn several_items_keep_the_order_of_the_document() {
        let item = |name: &str| {
            format!(
                r#"{{ "source": {{ "dataset": "AE", "column": "{name}" }},
                      "proposal": {{ "form": "AE", "item_group": "AE", "item": "{name}",
                                     "label": "{name}", "type": "text", "length": 10,
                                     "required": false }},
                      "review": {{ "decision": "APPROVED",
                                   "external_signoff_role": "sponsor_data_owner" }} }}"#
            )
        };
        let mut design = design();
        let version = design.casebook_version.clone();
        apply_request(
            &mut design,
            &request(&format!(
                r#"{{ "schema": "crucible.design_change.v1", "change_id": "DC-T-30",
                      "study": "XP-301", "source_dataset": "AE",
                      "base_casebook_version": {version}, "items": [{}, {}, {}] }}"#,
                item("ZULU"),
                item("ALPHA"),
                item("MIKE")
            )),
            &BTreeSet::new(),
        )
        .expect("the change applies");
        let form = design
            .forms
            .iter()
            .find(|form| form.name == "AE")
            .expect("AE is in the design");
        let names: Vec<&str> = form.item_groups[0]
            .items
            .iter()
            .rev()
            .take(3)
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, ["MIKE", "ALPHA", "ZULU"]);
    }

    /// A change written against version 1 arrives at a resident design at
    /// version 2, carrying one item the resident already has and one it has
    /// not: the present one is dropped and the change applies on the version
    /// the design holds (H-249, H-253).
    #[test]
    fn a_change_of_an_earlier_version_is_rebased_on_the_design_the_resident_holds() {
        let mut design = design();
        design.casebook_version = "2".to_string();
        let summary = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-20",
                  "study": "XP-301",
                  "source_dataset": "AE",
                  "base_casebook_version": 1,
                  "items": [
                    {
                      "source": { "dataset": "DM", "column": "SEX" },
                      "proposal": { "form": "DM", "item_group": "DM", "item": "SEX",
                                    "label": "Sex", "type": "text", "required": false },
                      "review": { "decision": "APPROVED",
                                  "external_signoff_role": "sponsor_data_owner" }
                    },
                    {
                      "source": { "dataset": "AE", "column": "AECONTRT" },
                      "proposal": { "form": "AE", "item_group": "AE", "item": "AECONTRT",
                                    "label": "Treatment given", "type": "codelist",
                                    "codelist": "NY", "length": null, "precision": null,
                                    "required": false },
                      "review": { "decision": "APPROVED",
                                  "external_signoff_role": "sponsor_data_owner" }
                    }
                  ]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect("the change applies on the version the design holds");
        // Only the addition the design did not have.
        assert_eq!(summary.items_added, vec!["AE.AE.AECONTRT".to_string()]);
        assert_eq!(summary.base_version, "2");
        assert_eq!(design.casebook_version, "3");
        assert!(
            summary.skipped.iter().any(|entry| entry.contains("DM.SEX")),
            "the re-based addition is recorded: {:?}",
            summary.skipped
        );
    }

    /// A change declared against a version the design has not reached is still
    /// refused: it belongs to another design, not to an earlier one.
    #[test]
    fn a_change_of_a_later_version_is_refused() {
        let mut design = design();
        design.casebook_version = "1".to_string();
        let refusal = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-21",
                  "study": "XP-301",
                  "source_dataset": "AE",
                  "base_casebook_version": 7,
                  "items": []
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect_err("a change of a later version is refused");
        assert!(refusal.detail.contains("is not the current version"));
    }

    #[test]
    fn a_declined_item_is_skipped_and_nothing_is_added() {
        let mut design = design();
        let refusal = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-04",
                  "study": "XP-301",
                  "source_dataset": "DM",
                  "base_casebook_version": 1,
                  "items": [{
                    "source": { "dataset": "DM", "column": "ETHOTH" },
                    "proposal": { "form": "DM", "item_group": "DM", "item": "ETHOTH",
                                  "label": "Ethnicity, other", "type": "text",
                                  "length": 200, "required": false },
                    "review": { "decision": "SPONSOR_DECLINED",
                                "destination": "SPONSOR_DECLINED" }
                  }]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect_err("nothing is approved");
        assert!(refusal.detail.contains("no approved addition"), "{refusal}");
    }

    #[test]
    fn a_codelist_extension_adds_the_code() {
        let mut design = design();
        let summary = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-03",
                  "study": "XP-301",
                  "source_dataset": "LBLOC",
                  "base_casebook_version": 1,
                  "items": [],
                  "codelist_extensions": [{
                    "codelist": "LBUNIT", "code": "MMOL_L", "decode": "mmol/L",
                    "nci_code": "C64387",
                    "review": { "decision": "APPROVED",
                                "external_signoff_role": "sponsor_data_owner" }
                  }]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect("the change applies");
        assert_eq!(summary.codes_added, vec!["LBUNIT.MMOL_L".to_string()]);
        let codelist = design
            .codelists
            .iter()
            .find(|codelist| codelist.name == "LBUNIT")
            .expect("LBUNIT is in the design");
        assert_eq!(
            codelist.codes.last().map(|code| code.code.as_str()),
            Some("MMOL_L")
        );
    }

    #[test]
    fn a_wrong_base_version_refuses_the_whole_change() {
        let mut design = design();
        let before = design.clone();
        let refusal = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-09",
                  "study": "XP-301",
                  "source_dataset": "AE",
                  "base_casebook_version": 7,
                  "items": [{
                    "proposal": { "form": "AE", "item_group": "AE", "item": "AECONTRT",
                                  "label": "Treatment given", "type": "codelist",
                                  "codelist": "NY", "required": false },
                    "review": { "decision": "APPROVED",
                                "external_signoff_role": "sponsor_data_owner" }
                  }]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect_err("the base version does not match");
        assert!(
            refusal.detail.contains("is not the current version"),
            "{refusal}"
        );
        assert_eq!(design, before, "nothing was written");
    }

    #[test]
    fn an_approval_without_the_external_signoff_is_refused() {
        let mut design = design();
        let refusal = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-10",
                  "study": "XP-301",
                  "source_dataset": "AE",
                  "base_casebook_version": 1,
                  "items": [{
                    "proposal": { "form": "AE", "item_group": "AE", "item": "AECONTRT",
                                  "label": "Treatment given", "type": "codelist",
                                  "codelist": "NY", "required": false },
                    "review": { "decision": "APPROVED" }
                  }]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect_err("the sponsor has not signed");
        assert!(refusal.detail.contains("external sign-off"), "{refusal}");
    }

    #[test]
    fn a_new_form_is_placed_in_its_event_groups() {
        let mut design = design();
        let summary = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-02",
                  "study": "XP-301",
                  "source_dataset": "SC",
                  "base_casebook_version": 1,
                  "items": [{
                    "new_codelist": { "name": "SCEDU", "source": { "kind": "study" },
                      "entries": [ { "code": "PRIMARY", "label": "Primary", "order": 1 } ] },
                    "proposal": { "form": "SC", "item_group": "SC", "item": "SCEDU",
                                  "label": "Education level", "type": "codelist",
                                  "codelist": "SCEDU", "required": false },
                    "review": { "decision": "APPROVED",
                                "external_signoff_role": "sponsor_data_owner" }
                  }],
                  "new_forms": [{
                    "form": "SC", "item_group": "SC", "label": "Subject Characteristics",
                    "repeating": false, "event_groups": ["SCR"],
                    "items": [ { "form": "SC", "item_group": "SC", "item": "SCEDU",
                                 "label": "Education level", "type": "codelist",
                                 "codelist": "SCEDU", "required": false } ]
                  }]
                }"#,
            ),
            &BTreeSet::new(),
        )
        .expect("the change applies");
        assert_eq!(summary.forms_added, vec!["SC".to_string()]);
        let event = design
            .event_groups
            .iter()
            .find(|group| group.name == "SCR")
            .and_then(|group| group.events.first())
            .expect("SCR has an event");
        assert!(event.forms.contains(&"SC".to_string()));
    }

    #[test]
    fn a_change_already_applied_is_refused() {
        let mut design = design();
        let applied: BTreeSet<String> = ["DC-T-01".to_string()].into_iter().collect();
        let refusal = apply_request(
            &mut design,
            &request(
                r#"{
                  "schema": "crucible.design_change.v1",
                  "change_id": "DC-T-01",
                  "study": "XP-301",
                  "source_dataset": "AE",
                  "base_casebook_version": 1,
                  "items": [{
                    "proposal": { "form": "AE", "item_group": "AE", "item": "AECONTRT",
                                  "label": "Treatment given", "type": "codelist",
                                  "codelist": "NY", "required": false },
                    "review": { "decision": "APPROVED",
                                "external_signoff_role": "sponsor_data_owner" }
                  }]
                }"#,
            ),
            &applied,
        )
        .expect_err("it was already applied");
        assert!(refusal.detail.contains("already applied"), "{refusal}");
    }
}
