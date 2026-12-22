//! The neutral contract view GATE 2 works with, built from a study design
//! (docs/05 §1.6, docs/23 §3.2, docs/04 §2.1).
//!
//! `crucible-pipeline` does not depend on `crucible-load` (docs/01 §2), so the
//! engine hands GATE 2 this view: what the loaded design says about every form
//! and every item, and nothing else. It carries no value of A and no cell of V.
//!
//! The view is a **projection**: it never invents an item. An item that the
//! design marks as derived (`derived_by`) is `derived`, and a mapping onto it
//! does not compile (docs/15 §4 test 79).

use std::collections::BTreeMap;

use crucible_core::contract::{ItemType, StudyDesign};

use super::contract::{AllowedValue, ContractField, ContractObject, ContractView, FieldType};

/// The type of an item, as the contract view names it.
fn field_type(item_type: ItemType) -> FieldType {
    match item_type {
        ItemType::Text => FieldType::Text,
        ItemType::Number => FieldType::Decimal,
        ItemType::Date => FieldType::Date,
        ItemType::DateTime => FieldType::DateTime,
        ItemType::Time => FieldType::Time,
        ItemType::Codelist => FieldType::Codelist,
        ItemType::UnitCodelist => FieldType::UnitCodelist,
        ItemType::Checkbox => FieldType::Boolean,
        // `Other` is not mappable: the hard gate of docs/05 §1.6.2 is the
        // compile check, and the view records a type no source can reach.
        ItemType::Other => FieldType::Binary,
    }
}

/// Builds the contract view of a study design.
///
/// One object per **form**; its fields are the items of every item group of
/// that form, keyed by item name (an item name is unique inside a form). The
/// codelists and unit codelists of the design become the allowed values.
pub fn view_of(design: &StudyDesign) -> ContractView {
    let mut objects: BTreeMap<String, ContractObject> = BTreeMap::new();
    let codelists: BTreeMap<&str, Vec<AllowedValue>> = design
        .codelists
        .iter()
        .map(|codelist| {
            (
                codelist.name.as_str(),
                codelist
                    .codes
                    .iter()
                    .map(|code| AllowedValue {
                        name: code.code.clone(),
                        label: Some(code.label.clone()),
                        active: true,
                    })
                    .collect(),
            )
        })
        .collect();
    let unit_codelists: BTreeMap<&str, Vec<AllowedValue>> = design
        .unit_codelists
        .iter()
        .map(|codelist| {
            (
                codelist.name.as_str(),
                codelist
                    .units
                    .iter()
                    .map(|code| AllowedValue {
                        name: code.code.clone(),
                        label: Some(code.label.clone()),
                        active: true,
                    })
                    .collect(),
            )
        })
        .collect();

    for form in &design.forms {
        let mut fields: BTreeMap<String, ContractField> = BTreeMap::new();
        for group in &form.item_groups {
            for item in &group.items {
                let allowed_values = match item.item_type {
                    ItemType::Codelist => item
                        .codelist
                        .as_deref()
                        .and_then(|name| codelists.get(name))
                        .cloned(),
                    ItemType::UnitCodelist => item
                        .unit_codelist
                        .as_deref()
                        .and_then(|name| unit_codelists.get(name))
                        .cloned(),
                    _ => None,
                };
                fields.insert(
                    item.name.clone(),
                    ContractField {
                        name: item.name.clone(),
                        data_type: field_type(item.item_type),
                        length: item.length,
                        precision: item.precision.as_ref().map(|precision| precision.scale),
                        required: item.required,
                        required_in_initial_state: item.required,
                        read_only: item.derived_by.is_some(),
                        derived: item.derived_by.is_some(),
                        allowed_values,
                        unit_codelist: item.unit_codelist.clone(),
                        unit_field: None,
                        reference: None,
                        unique: false,
                        tz_semantics: None,
                        unknown_parts: item.unknown_parts,
                        case_sensitive: true,
                        distinguishes_empty: false,
                        depends_on: Vec::new(),
                    },
                );
            }
        }
        objects.insert(
            form.name.clone(),
            ContractObject {
                name: form.name.clone(),
                repeating: form.repeating,
                fields,
                object_types: Vec::new(),
                assigned_type: None,
                parent: None,
            },
        );
    }

    ContractView {
        objects,
        load_modes: BTreeMap::new(),
        edc: true,
        casebook_version: Some(design.casebook_version.clone()),
    }
}

/// The view with the items whose **source column is dropped** marked `derived`
/// and `read_only`, exactly like an item with `derived_by`
/// (IMPLEMENTATION_NOTES.md D-209). `dropped` are `<dataset>.<column>` names a
/// signed `NO_INFORMATION` column decision or an `INTENTIONAL_DROP` template
/// exclusion names. C_massive's `DM.AGE` is dropped and the target computes it
/// (rule R01); the same-named item `DM.AGE` is therefore derived and is neither
/// a mapping target nor a required field the migration must send.
pub fn view_with_dropped(
    design: &StudyDesign,
    dropped: &std::collections::BTreeSet<String>,
) -> ContractView {
    let mut view = view_of(design);
    if dropped.is_empty() {
        return view;
    }
    for form in &design.forms {
        let Some(object) = view.objects.get_mut(&form.name) else {
            continue;
        };
        for group in &form.item_groups {
            for item in &group.items {
                if dropped.contains(&format!("{}.{}", form.name, item.name)) {
                    if let Some(field) = object.fields.get_mut(&item.name) {
                        field.derived = true;
                        field.read_only = true;
                    }
                }
            }
        }
    }
    view
}

/// The item groups of a form, by item name: `<form>.<item>` → `<item group>`.
///
/// The plan's `structure.item_group` is a component of the structural key, and
/// an item belongs to exactly one item group of its form.
pub fn item_groups_of(design: &StudyDesign) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for form in &design.forms {
        for group in &form.item_groups {
            for item in &group.items {
                out.insert(format!("{}.{}", form.name, item.name), group.name.clone());
            }
        }
    }
    out
}

/// `true` when the item group of a form repeats in the design.
pub fn item_group_repeats(design: &StudyDesign, form: &str, group: &str) -> bool {
    design
        .forms
        .iter()
        .filter(|entry| entry.name == form)
        .flat_map(|entry| entry.item_groups.iter())
        .any(|entry| entry.name == group && entry.repeating)
}

/// `true` when the form repeats in the design.
pub fn form_repeats(design: &StudyDesign, form: &str) -> bool {
    design
        .forms
        .iter()
        .any(|entry| entry.name == form && entry.repeating)
}

/// The forms attached to each event of the design, and the event groups.
///
/// GATE 2 uses it to check that the `event` a pair derives exists in the
/// design and that the form is attached to it; the check itself is in the
/// compile step of docs/04 §2.8.
pub fn events_of(design: &StudyDesign) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for group in &design.event_groups {
        for event in &group.events {
            out.insert(event.name.clone(), event.forms.clone());
        }
    }
    out
}

/// `true` when the design declares a repeating event group of that name.
pub fn has_repeating_event_group(design: &StudyDesign, name: &str) -> bool {
    design
        .event_groups
        .iter()
        .any(|group| group.repeating && group.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::contract::{
        Codelist, CodelistCode, EventDef, EventGroupDef, FormDef, ItemDef, ItemGroupDef,
    };
    use crucible_core::hash::Hash;

    fn design() -> StudyDesign {
        StudyDesign {
            study: "XP-301".to_string(),
            casebook_version: "1".to_string(),
            cde_hash: Hash::of(b"cde"),
            sds_hash: None,
            event_groups: vec![EventGroupDef {
                name: "SCR".to_string(),
                label: "Screening".to_string(),
                repeating: false,
                max_repeats: None,
                order: 1,
                events: vec![EventDef {
                    name: "SCR".to_string(),
                    label: "Screening".to_string(),
                    order: 1,
                    forms: vec!["DM".to_string()],
                }],
            }],
            forms: vec![FormDef {
                name: "DM".to_string(),
                label: "Demographics".to_string(),
                repeating: false,
                max_repeats: None,
                item_groups: vec![ItemGroupDef {
                    name: "DM".to_string(),
                    label: "Demographics".to_string(),
                    repeating: false,
                    max_repeats: None,
                    order: 1,
                    items: vec![
                        ItemDef {
                            name: "SEX".to_string(),
                            label: "Sex".to_string(),
                            item_type: ItemType::Codelist,
                            required: true,
                            length: None,
                            precision: None,
                            codelist: Some("SEX".to_string()),
                            unit_codelist: None,
                            unknown_parts: false,
                            order: 1,
                            derived_by: None,
                        },
                        ItemDef {
                            name: "BRTHDAT".to_string(),
                            label: "Birth date".to_string(),
                            item_type: ItemType::Date,
                            required: false,
                            length: None,
                            precision: None,
                            codelist: None,
                            unit_codelist: None,
                            unknown_parts: true,
                            order: 2,
                            derived_by: None,
                        },
                        ItemDef {
                            name: "BMI".to_string(),
                            label: "Body mass index".to_string(),
                            item_type: ItemType::Number,
                            required: false,
                            length: None,
                            precision: None,
                            codelist: None,
                            unit_codelist: None,
                            unknown_parts: false,
                            order: 3,
                            derived_by: Some("R-BMI".to_string()),
                        },
                    ],
                }],
            }],
            codelists: vec![Codelist {
                name: "SEX".to_string(),
                codes: vec![
                    CodelistCode {
                        code: "F".to_string(),
                        label: "Female".to_string(),
                        order: 1,
                    },
                    CodelistCode {
                        code: "M".to_string(),
                        label: "Male".to_string(),
                        order: 2,
                    },
                ],
            }],
            unit_codelists: Vec::new(),
            rules: Vec::new(),
            capabilities: crucible_core::contract::Capabilities::edc_common(),
        }
    }

    #[test]
    fn a_form_becomes_an_object_with_its_items() {
        let view = view_of(&design());
        assert!(view.edc);
        assert_eq!(view.casebook_version.as_deref(), Some("1"));
        let object = view.object("DM").expect("the form is an object");
        assert_eq!(object.fields.len(), 3);
        let sex = object.fields.get("SEX").expect("the item is a field");
        assert_eq!(sex.data_type, FieldType::Codelist);
        assert!(sex.required);
        assert_eq!(sex.allowed_names(), vec!["F", "M"]);
    }

    #[test]
    fn a_derived_item_is_read_only_and_derived() {
        let view = view_of(&design());
        let bmi = view.field("DM", "BMI").expect("the item is a field");
        assert!(bmi.derived);
        assert!(bmi.read_only);
    }

    #[test]
    fn a_date_with_unknown_parts_keeps_the_flag() {
        let view = view_of(&design());
        let birth = view.field("DM", "BRTHDAT").expect("the item is a field");
        assert_eq!(birth.data_type, FieldType::Date);
        assert!(birth.unknown_parts);
    }

    #[test]
    fn the_item_group_of_every_item_is_known() {
        let groups = item_groups_of(&design());
        assert_eq!(groups.get("DM.SEX").map(String::as_str), Some("DM"));
    }

    #[test]
    fn the_events_of_the_design_carry_their_forms() {
        let events = events_of(&design());
        assert_eq!(events.get("SCR"), Some(&vec!["DM".to_string()]));
    }
}
