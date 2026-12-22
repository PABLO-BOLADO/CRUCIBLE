//! The CDE reader: the study design at one casebook version (docs/05 §1.6,
//! docs/20 §11.6, docs/23 §3.1-§3.2).
//!
//! > The CDE reader accepts the documented subset and **rejects** any construct
//! > it does not know (compile error), rather than ignoring it.
//!
//! The input is the CDE-like format of docs/25 §2.8, which V_vault ships and
//! which the test double `vaultsim` reads. The output is
//! [`crucible_core::contract::StudyDesign`], CRUCIBLE's normalised view.
//!
//! What the reader does **not** carry into the normalised design, because
//! `docs/05` §1.6.2 has no field for it (the vendor file is kept unchanged as
//! `cde.vendor.json`, docs/20 §11.6):
//!
//! * the study's `label`;
//! * an event's `has_date` and `window`;
//! * a codelist's `source` (kind, CDISC CT code, release) and the
//!   `ct_submission_value` and `nci_code` of its entries;
//! * a unit codelist's `default`;
//! * a rule's `function`, `params` and `message`: the **rules list of the
//!   design comes from the SDS** (docs/05 §1.6.5, docs/20 §11.6), see
//!   [`crate::sds`]. The CDE-like file's `rules[]` is validated (its targets
//!   must exist) and dropped.
//!
//! **Strictness.** Every object has a closed key set; an unknown key, an
//! unknown enum value, a key that does not belong to the item's type, a
//! reference to something that is not in the design and a duplicate name are
//! all reader errors. An error carries the JSON path and the key, never a
//! value.

use crucible_core::contract::{
    Capabilities, Codelist, CodelistCode, EventDef, EventGroupDef, FormDef, ItemDef, ItemGroupDef,
    ItemPrecision, ItemType, StudyDesign, UnitCodelist,
};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

use crate::sds::SdsRules;

/// `format` of the CDE-like file (docs/25 §2.8).
pub const CDE_FORMAT: &str = "crucible-cde-like";
/// `format_version` this reader accepts.
pub const CDE_FORMAT_VERSION: u64 = 1;

// ---------------------------------------------------------------------------
// Strict JSON helpers
// ---------------------------------------------------------------------------

fn err(path: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("cde {path}: {what}"))
}

fn object<'a>(value: &'a Value, path: &str) -> Result<&'a Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| err(path, "an object was expected"))
}

fn array<'a>(value: &'a Value, path: &str) -> Result<&'a Vec<Value>> {
    value
        .as_array()
        .ok_or_else(|| err(path, "an array was expected"))
}

/// Refuses any key outside the closed set of the object.
fn keys(map: &Map<String, Value>, allowed: &[&str], path: &str) -> Result<()> {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(err(path, &format!("unknown key `{key}`")));
        }
    }
    Ok(())
}

fn required<'a>(map: &'a Map<String, Value>, key: &str, path: &str) -> Result<&'a Value> {
    map.get(key)
        .ok_or_else(|| err(path, &format!("missing key `{key}`")))
}

fn optional<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    match map.get(key) {
        Some(Value::Null) | None => None,
        Some(value) => Some(value),
    }
}

fn string(value: &Value, path: &str) -> Result<String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| err(path, "a string was expected"))
}

fn non_empty_string(value: &Value, path: &str) -> Result<String> {
    let text = string(value, path)?;
    if text.is_empty() {
        return Err(err(path, "an empty string"));
    }
    Ok(text)
}

fn boolean(value: &Value, path: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| err(path, "a boolean was expected"))
}

fn u32_of(value: &Value, path: &str) -> Result<u32> {
    let number = value
        .as_u64()
        .ok_or_else(|| err(path, "a non-negative integer was expected"))?;
    u32::try_from(number).map_err(|_| err(path, "an integer that does not fit in 32 bits"))
}

fn string_list(value: &Value, path: &str) -> Result<Vec<String>> {
    let items = array(value, path)?;
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        out.push(non_empty_string(item, &format!("{path}[{index}]"))?);
    }
    Ok(out)
}

/// Refuses a second occurrence of a name.
fn unique(seen: &mut BTreeSet<String>, name: &str, path: &str, what: &str) -> Result<()> {
    if !seen.insert(name.to_string()) {
        return Err(err(path, &format!("duplicate {what} `{name}`")));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The reader
// ---------------------------------------------------------------------------

/// The targets the **derivations** of the design file's own `rules[]` write, as
/// `(form, item_group, item)`.
///
/// The **behaviour** of a rule lives in the SDS (`StudyDesign::rules` is empty
/// without one, docs/05 section 1.6.5), but the design file declares which
/// items a rule writes. A value-level reconciliation needs that to classify a
/// difference as a `RULE_EFFECT` rather than a migration difference (H-229),
/// so it is exposed here and never merged into `StudyDesign::rules`.
pub fn read_rule_targets(bytes: &[u8]) -> Result<BTreeSet<(String, String, String)>> {
    let root: Value = serde_json::from_slice(bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("cde: not JSON")
    })?;
    let root = object(&root, "")?;
    let mut out = BTreeSet::new();
    let Some(value) = optional(root, "rules") else {
        return Ok(out);
    };
    for (index, item) in array(value, "rules")?.iter().enumerate() {
        let path = format!("rules[{index}]");
        let map = object(item, &path)?;
        // An edit check opens a query on its target and writes no value: only a
        // derivation explains a value that is read back different (docs/08
        // §10.3).
        if optional(map, "kind").and_then(Value::as_str) != Some("derivation") {
            continue;
        }
        let Some(target) = optional(map, "target") else {
            continue;
        };
        let target = object(target, &format!("{path}.target"))?;
        let form = non_empty_string(
            required(target, "form", &format!("{path}.target"))?,
            &format!("{path}.target.form"),
        )?;
        let item_group = non_empty_string(
            required(target, "item_group", &format!("{path}.target"))?,
            &format!("{path}.target.item_group"),
        )?;
        let item = non_empty_string(
            required(target, "item", &format!("{path}.target"))?,
            &format!("{path}.target.item"),
        )?;
        out.insert((form, item_group, item));
    }
    Ok(out)
}

/// Reads a CDE-like design file into the normalised design.
///
/// `sds` supplies the rules list and the SDS hash when an SDS was supplied
/// (docs/05 §1.6.1, §1.6.5); without one the design has no rules.
pub fn read_cde_with_sds(bytes: &[u8], sds: Option<&SdsRules>) -> Result<StudyDesign> {
    let root: Value = serde_json::from_slice(bytes).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("cde: not JSON")
    })?;
    let root = object(&root, "")?;
    keys(
        root,
        &[
            "format",
            "format_version",
            "study",
            "event_groups",
            "forms",
            "codelists",
            "unit_codelists",
            "rules",
        ],
        "",
    )?;

    let format = non_empty_string(required(root, "format", "")?, "format")?;
    if format != CDE_FORMAT {
        return Err(err("format", "an unsupported format tag"));
    }
    let version = required(root, "format_version", "format_version")?
        .as_u64()
        .ok_or_else(|| err("format_version", "an integer was expected"))?;
    if version != CDE_FORMAT_VERSION {
        return Err(err("format_version", "an unsupported format version"));
    }

    let study = object(required(root, "study", "study")?, "study")?;
    keys(study, &["name", "casebook_version", "label"], "study")?;
    let study_name = non_empty_string(required(study, "name", "study")?, "study.name")?;
    let casebook_version = non_empty_string(
        required(study, "casebook_version", "study")?,
        "study.casebook_version",
    )?;
    if let Some(label) = optional(study, "label") {
        string(label, "study.label")?;
    }

    let forms = read_forms(required(root, "forms", "forms")?)?;
    let form_names: BTreeSet<String> = forms.iter().map(|f| f.name.clone()).collect();
    let event_groups =
        read_event_groups(required(root, "event_groups", "event_groups")?, &form_names)?;
    let codelists = read_codelists(optional(root, "codelists"))?;
    let codelist_names: BTreeSet<String> = codelists.iter().map(|c| c.name.clone()).collect();
    let unit_codelists = read_unit_codelists(optional(root, "unit_codelists"))?;
    let unit_names: BTreeSet<String> = unit_codelists.iter().map(|c| c.name.clone()).collect();
    let rule_ids = read_rules(optional(root, "rules"), &forms)?;

    // Every reference of an item must resolve inside the design.
    for form in &forms {
        for group in &form.item_groups {
            for item in &group.items {
                if let Some(codelist) = &item.codelist {
                    if !codelist_names.contains(codelist) {
                        return Err(err(
                            &format!("forms/{}/items/{}", form.name, item.name),
                            "the codelist is not in the design",
                        ));
                    }
                }
                if let Some(unit_codelist) = &item.unit_codelist {
                    if !unit_names.contains(unit_codelist) {
                        return Err(err(
                            &format!("forms/{}/items/{}", form.name, item.name),
                            "the unit codelist is not in the design",
                        ));
                    }
                }
                if let Some(rule) = &item.derived_by {
                    if !rule_ids.contains(rule) {
                        return Err(err(
                            &format!("forms/{}/items/{}", form.name, item.name),
                            "derived_by names a rule that is not in the design",
                        ));
                    }
                }
            }
        }
    }

    let (sds_hash, rules) = match sds {
        Some(sds) => {
            let rules = sds.bind(&forms)?;
            // An item the design declares as derived must be derived by a rule
            // the SDS lists: otherwise its post-load values could not be
            // classified (docs/05 §1.6.5).
            let listed: BTreeSet<String> = rules.iter().map(|r| r.name.clone()).collect();
            for form in &forms {
                for group in &form.item_groups {
                    for item in &group.items {
                        if let Some(rule) = &item.derived_by {
                            if !listed.contains(rule) {
                                return Err(err(
                                    &format!("forms/{}/items/{}", form.name, item.name),
                                    "derived_by names a rule that the SDS does not list",
                                ));
                            }
                        }
                    }
                }
            }
            (Some(sds.sds_hash), rules)
        }
        None => (None, Vec::new()),
    };

    Ok(StudyDesign {
        study: study_name,
        casebook_version,
        cde_hash: Hash::of(bytes),
        sds_hash,
        event_groups,
        forms,
        codelists,
        unit_codelists,
        rules,
        capabilities: Capabilities::edc_common(),
    })
}

/// Reads a CDE-like design file with no SDS.
pub fn read_cde(bytes: &[u8]) -> Result<StudyDesign> {
    read_cde_with_sds(bytes, None)
}

/// Reads a CDE-like design file from disk.
pub fn read_cde_file(path: &Path) -> Result<StudyDesign> {
    let bytes = std::fs::read(path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address(format!("cde: read {}", path.display()))
    })?;
    read_cde(&bytes)
}

/// Writes the normalised `cde.json` (docs/20 §11.6) atomically.
///
/// The bytes are the canonical CDE, so `contract_hash` can be recomputed from
/// the file. The vendor file is kept next to it as `cde.vendor.json` by the
/// caller; this function never touches it.
pub fn write_cde(design: &StudyDesign, path: &Path) -> Result<()> {
    let bytes = design.canonical_cde()?;
    crucible_ledger::fsutil::atomic_write(path, &bytes)
}

fn read_event_groups(value: &Value, form_names: &BTreeSet<String>) -> Result<Vec<EventGroupDef>> {
    let items = array(value, "event_groups")?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let path = format!("event_groups[{index}]");
        let map = object(item, &path)?;
        keys(
            map,
            &["name", "label", "order", "repeating", "events"],
            &path,
        )?;
        let name = non_empty_string(required(map, "name", &path)?, &format!("{path}.name"))?;
        unique(&mut seen, &name, &path, "event group")?;
        let label = string(required(map, "label", &path)?, &format!("{path}.label"))?;
        let order = u32_of(required(map, "order", &path)?, &format!("{path}.order"))?;
        let repeating = boolean(
            required(map, "repeating", &path)?,
            &format!("{path}.repeating"),
        )?;
        let events_value = required(map, "events", &path)?;
        let events_items = array(events_value, &format!("{path}.events"))?;
        if events_items.is_empty() {
            return Err(err(
                &format!("{path}.events"),
                "an event group without events",
            ));
        }
        let mut event_names = BTreeSet::new();
        let mut events = Vec::with_capacity(events_items.len());
        for (eindex, event) in events_items.iter().enumerate() {
            let epath = format!("{path}.events[{eindex}]");
            let emap = object(event, &epath)?;
            keys(
                emap,
                &["name", "label", "order", "has_date", "window", "forms"],
                &epath,
            )?;
            let ename =
                non_empty_string(required(emap, "name", &epath)?, &format!("{epath}.name"))?;
            unique(&mut event_names, &ename, &epath, "event")?;
            let elabel = string(required(emap, "label", &epath)?, &format!("{epath}.label"))?;
            let eorder = u32_of(required(emap, "order", &epath)?, &format!("{epath}.order"))?;
            if let Some(has_date) = optional(emap, "has_date") {
                boolean(has_date, &format!("{epath}.has_date"))?;
            }
            if let Some(window) = optional(emap, "window") {
                let wmap = object(window, &format!("{epath}.window"))?;
                keys(
                    wmap,
                    &["anchor", "target_day", "minus", "plus"],
                    &format!("{epath}.window"),
                )?;
                for key in ["anchor", "target_day", "minus", "plus"] {
                    if let Some(v) = optional(wmap, key) {
                        if key == "anchor" {
                            string(v, &format!("{epath}.window.anchor"))?;
                        } else {
                            // A day offset: an integer, possibly negative.
                            if v.as_i64().is_none() {
                                return Err(err(
                                    &format!("{epath}.window.{key}"),
                                    "an integer was expected",
                                ));
                            }
                        }
                    }
                }
            }
            let forms = string_list(required(emap, "forms", &epath)?, &format!("{epath}.forms"))?;
            for form in &forms {
                if !form_names.contains(form) {
                    return Err(err(
                        &format!("{epath}.forms"),
                        "the event names a form that is not in the design",
                    ));
                }
            }
            events.push(EventDef {
                name: ename,
                label: elabel,
                order: eorder,
                forms,
            });
        }
        out.push(EventGroupDef {
            name,
            label,
            repeating,
            max_repeats: None,
            order,
            events,
        });
    }
    if out.is_empty() {
        return Err(err("event_groups", "a design without event groups"));
    }
    Ok(out)
}

fn read_forms(value: &Value) -> Result<Vec<FormDef>> {
    let items = array(value, "forms")?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let path = format!("forms[{index}]");
        let map = object(item, &path)?;
        keys(map, &["name", "label", "repeating", "item_groups"], &path)?;
        let name = non_empty_string(required(map, "name", &path)?, &format!("{path}.name"))?;
        unique(&mut seen, &name, &path, "form")?;
        let label = string(required(map, "label", &path)?, &format!("{path}.label"))?;
        let repeating = boolean(
            required(map, "repeating", &path)?,
            &format!("{path}.repeating"),
        )?;
        let groups_value = required(map, "item_groups", &path)?;
        let groups = array(groups_value, &format!("{path}.item_groups"))?;
        if groups.is_empty() {
            return Err(err(
                &format!("{path}.item_groups"),
                "a form without item groups",
            ));
        }
        let mut group_names = BTreeSet::new();
        let mut item_groups = Vec::with_capacity(groups.len());
        for (gindex, group) in groups.iter().enumerate() {
            let gpath = format!("{path}.item_groups[{gindex}]");
            let gmap = object(group, &gpath)?;
            keys(gmap, &["name", "label", "repeating", "items"], &gpath)?;
            let gname =
                non_empty_string(required(gmap, "name", &gpath)?, &format!("{gpath}.name"))?;
            unique(&mut group_names, &gname, &gpath, "item group")?;
            let glabel = string(required(gmap, "label", &gpath)?, &format!("{gpath}.label"))?;
            let grepeating = boolean(
                required(gmap, "repeating", &gpath)?,
                &format!("{gpath}.repeating"),
            )?;
            let items_value = required(gmap, "items", &gpath)?;
            let items = array(items_value, &format!("{gpath}.items"))?;
            let mut item_names = BTreeSet::new();
            let mut read_items = Vec::with_capacity(items.len());
            for (iindex, item) in items.iter().enumerate() {
                let ipath = format!("{gpath}.items[{iindex}]");
                let imap = object(item, &ipath)?;
                keys(
                    imap,
                    &[
                        "name",
                        "label",
                        "type",
                        "length",
                        "precision",
                        "codelist",
                        "unit_codelist",
                        "allow_unknown",
                        "required",
                        "derived_by",
                    ],
                    &ipath,
                )?;
                let iname =
                    non_empty_string(required(imap, "name", &ipath)?, &format!("{ipath}.name"))?;
                unique(&mut item_names, &iname, &ipath, "item")?;
                let ilabel = string(required(imap, "label", &ipath)?, &format!("{ipath}.label"))?;
                let type_text =
                    non_empty_string(required(imap, "type", &ipath)?, &format!("{ipath}.type"))?;
                let item_type = item_type_of(&type_text, &ipath)?;
                let required_flag = boolean(
                    required(imap, "required", &ipath)?,
                    &format!("{ipath}.required"),
                )?;
                let derived_by = match optional(imap, "derived_by") {
                    Some(value) => Some(non_empty_string(value, &format!("{ipath}.derived_by"))?),
                    None => None,
                };
                let length = match optional(imap, "length") {
                    Some(value) => Some(u32_of(value, &format!("{ipath}.length"))?),
                    None => None,
                };
                let scale = match optional(imap, "precision") {
                    Some(value) => Some(u32_of(value, &format!("{ipath}.precision"))?),
                    None => None,
                };
                let codelist = match optional(imap, "codelist") {
                    Some(value) => Some(non_empty_string(value, &format!("{ipath}.codelist"))?),
                    None => None,
                };
                let unit_codelist = match optional(imap, "unit_codelist") {
                    Some(value) => {
                        Some(non_empty_string(value, &format!("{ipath}.unit_codelist"))?)
                    }
                    None => None,
                };
                let mut unknown_parts = false;
                if let Some(value) = optional(imap, "allow_unknown") {
                    let parts = string_list(value, &format!("{ipath}.allow_unknown"))?;
                    for part in &parts {
                        if part != "day" && part != "month" {
                            return Err(err(
                                &format!("{ipath}.allow_unknown"),
                                "a part other than `day` or `month`",
                            ));
                        }
                    }
                    unknown_parts = !parts.is_empty();
                }

                // Keys that belong to another item type are unknown constructs.
                let numeric = matches!(item_type, ItemType::Number | ItemType::UnitCodelist);
                if codelist.is_some() && item_type != ItemType::Codelist {
                    return Err(err(&ipath, "`codelist` on an item that is not a codelist"));
                }
                if unit_codelist.is_some() && item_type != ItemType::UnitCodelist {
                    return Err(err(
                        &ipath,
                        "`unit_codelist` on an item that is not a unit codelist",
                    ));
                }
                if optional(imap, "allow_unknown").is_some() && item_type != ItemType::Date {
                    return Err(err(&ipath, "`allow_unknown` on an item that is not a date"));
                }
                if item_type == ItemType::Codelist && codelist.is_none() {
                    return Err(err(&ipath, "a codelist item without `codelist`"));
                }
                if item_type == ItemType::UnitCodelist && unit_codelist.is_none() {
                    return Err(err(&ipath, "a unit codelist item without `unit_codelist`"));
                }
                if item_type == ItemType::Text && length.is_none() {
                    return Err(err(&ipath, "a text item without `length`"));
                }
                if numeric && length.is_none() {
                    return Err(err(&ipath, "a numeric item without `length`"));
                }
                if !numeric && item_type != ItemType::Text && length.is_some() {
                    return Err(err(&ipath, "`length` on an item that has no length"));
                }
                if !numeric && scale.is_some() {
                    return Err(err(&ipath, "`precision` on an item that is not numeric"));
                }

                let (out_length, precision) = if numeric {
                    let digits = length.unwrap_or_default();
                    let scale = scale.unwrap_or(0);
                    if scale > digits {
                        return Err(err(&ipath, "a scale larger than the digits"));
                    }
                    let digits = u8::try_from(digits)
                        .map_err(|_| err(&ipath, "more digits than a design can hold"))?;
                    let scale = u8::try_from(scale)
                        .map_err(|_| err(&ipath, "more scale than a design can hold"))?;
                    (None, Some(ItemPrecision { digits, scale }))
                } else {
                    (length, None)
                };

                read_items.push(ItemDef {
                    name: iname,
                    label: ilabel,
                    item_type,
                    required: required_flag,
                    length: out_length,
                    precision,
                    codelist,
                    unit_codelist,
                    unknown_parts,
                    order: u32::try_from(iindex + 1).unwrap_or(u32::MAX),
                    derived_by,
                });
            }
            item_groups.push(ItemGroupDef {
                name: gname,
                label: glabel,
                repeating: grepeating,
                max_repeats: None,
                order: u32::try_from(gindex + 1).unwrap_or(u32::MAX),
                items: read_items,
            });
        }
        out.push(FormDef {
            name,
            label,
            repeating,
            max_repeats: None,
            item_groups,
        });
    }
    if out.is_empty() {
        return Err(err("forms", "a design without forms"));
    }
    Ok(out)
}

fn item_type_of(text: &str, path: &str) -> Result<ItemType> {
    match text {
        "text" => Ok(ItemType::Text),
        "integer" | "float" => Ok(ItemType::Number),
        "unit" => Ok(ItemType::UnitCodelist),
        "date" => Ok(ItemType::Date),
        "datetime" => Ok(ItemType::DateTime),
        "time" => Ok(ItemType::Time),
        "checkbox" => Ok(ItemType::Checkbox),
        "codelist" => Ok(ItemType::Codelist),
        _ => Err(err(&format!("{path}.type"), "an unknown item type")),
    }
}

fn read_codelists(value: Option<&Value>) -> Result<Vec<Codelist>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = array(value, "codelists")?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let path = format!("codelists[{index}]");
        let map = object(item, &path)?;
        keys(map, &["name", "source", "entries"], &path)?;
        let name = non_empty_string(required(map, "name", &path)?, &format!("{path}.name"))?;
        unique(&mut seen, &name, &path, "codelist")?;
        if let Some(source) = optional(map, "source") {
            let smap = object(source, &format!("{path}.source"))?;
            keys(
                smap,
                &["kind", "codelist_code", "release"],
                &format!("{path}.source"),
            )?;
            let kind = non_empty_string(
                required(smap, "kind", &format!("{path}.source"))?,
                &format!("{path}.source.kind"),
            )?;
            // The closed set of codelist sources: CDISC Controlled Terminology
            // (with its code and release), ISO 3166-1 alpha-3 for countries,
            // and a codelist of the sponsor or of the study itself
            // (docs/25 §2.8, docs/23 §3.4).
            match kind.as_str() {
                "cdisc_ct" => {
                    non_empty_string(
                        required(smap, "codelist_code", &format!("{path}.source"))?,
                        &format!("{path}.source.codelist_code"),
                    )?;
                    non_empty_string(
                        required(smap, "release", &format!("{path}.source"))?,
                        &format!("{path}.source.release"),
                    )?;
                }
                "iso_3166_1_alpha3" | "sponsor" | "study" => {
                    for key in ["codelist_code", "release"] {
                        if optional(smap, key).is_some() {
                            return Err(err(
                                &format!("{path}.source.{key}"),
                                "a code or release on a source that has none",
                            ));
                        }
                    }
                }
                _ => {
                    return Err(err(
                        &format!("{path}.source.kind"),
                        "an unknown codelist source kind",
                    ))
                }
            }
        }
        let entries = array(required(map, "entries", &path)?, &format!("{path}.entries"))?;
        let mut codes = BTreeSet::new();
        let mut read_entries = Vec::with_capacity(entries.len());
        for (eindex, entry) in entries.iter().enumerate() {
            let epath = format!("{path}.entries[{eindex}]");
            let emap = object(entry, &epath)?;
            keys(
                emap,
                &["code", "label", "ct_submission_value", "nci_code", "order"],
                &epath,
            )?;
            let code = non_empty_string(required(emap, "code", &epath)?, &format!("{epath}.code"))?;
            unique(&mut codes, &code, &epath, "code")?;
            let label = string(required(emap, "label", &epath)?, &format!("{epath}.label"))?;
            let order = u32_of(required(emap, "order", &epath)?, &format!("{epath}.order"))?;
            for key in ["ct_submission_value", "nci_code"] {
                if let Some(value) = optional(emap, key) {
                    string(value, &format!("{epath}.{key}"))?;
                }
            }
            read_entries.push(CodelistCode { code, label, order });
        }
        if read_entries.is_empty() {
            return Err(err(&format!("{path}.entries"), "a codelist without codes"));
        }
        out.push(Codelist {
            name,
            codes: read_entries,
        });
    }
    Ok(out)
}

fn read_unit_codelists(value: Option<&Value>) -> Result<Vec<UnitCodelist>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = array(value, "unit_codelists")?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let path = format!("unit_codelists[{index}]");
        let map = object(item, &path)?;
        keys(map, &["name", "units", "default"], &path)?;
        let name = non_empty_string(required(map, "name", &path)?, &format!("{path}.name"))?;
        unique(&mut seen, &name, &path, "unit codelist")?;
        let units = array(required(map, "units", &path)?, &format!("{path}.units"))?;
        let mut codes = BTreeSet::new();
        let mut read_units = Vec::with_capacity(units.len());
        for (uindex, unit) in units.iter().enumerate() {
            let upath = format!("{path}.units[{uindex}]");
            let umap = object(unit, &upath)?;
            keys(umap, &["code", "label"], &upath)?;
            let code = non_empty_string(required(umap, "code", &upath)?, &format!("{upath}.code"))?;
            unique(&mut codes, &code, &upath, "unit code")?;
            let label = string(required(umap, "label", &upath)?, &format!("{upath}.label"))?;
            read_units.push(CodelistCode {
                code,
                label,
                order: u32::try_from(uindex + 1).unwrap_or(u32::MAX),
            });
        }
        if read_units.is_empty() {
            return Err(err(
                &format!("{path}.units"),
                "a unit codelist without units",
            ));
        }
        if let Some(default) = optional(map, "default") {
            let default = non_empty_string(default, &format!("{path}.default"))?;
            if !codes.contains(&default) {
                return Err(err(
                    &format!("{path}.default"),
                    "the default is not a unit of the codelist",
                ));
            }
        }
        out.push(UnitCodelist {
            name,
            units: read_units,
        });
    }
    Ok(out)
}

/// Validates the CDE-like file's own rule list and returns its ids.
///
/// The rules themselves are **not** carried: the design's rules list comes
/// from the SDS (docs/05 §1.6.5).
fn read_rules(value: Option<&Value>, forms: &[FormDef]) -> Result<BTreeSet<String>> {
    let mut ids = BTreeSet::new();
    let Some(value) = value else {
        return Ok(ids);
    };
    let items = array(value, "rules")?;
    for (index, item) in items.iter().enumerate() {
        let path = format!("rules[{index}]");
        let map = object(item, &path)?;
        keys(
            map,
            &["id", "kind", "target", "function", "params", "message"],
            &path,
        )?;
        let id = non_empty_string(required(map, "id", &path)?, &format!("{path}.id"))?;
        unique(&mut ids, &id, &path, "rule")?;
        let kind = non_empty_string(required(map, "kind", &path)?, &format!("{path}.kind"))?;
        if kind != "derivation" && kind != "edit_check" {
            return Err(err(&format!("{path}.kind"), "an unknown rule kind"));
        }
        let target = object(required(map, "target", &path)?, &format!("{path}.target"))?;
        keys(
            target,
            &["form", "item_group", "item"],
            &format!("{path}.target"),
        )?;
        let form = non_empty_string(
            required(target, "form", &format!("{path}.target"))?,
            &format!("{path}.target.form"),
        )?;
        let item_group = non_empty_string(
            required(target, "item_group", &format!("{path}.target"))?,
            &format!("{path}.target.item_group"),
        )?;
        let item = non_empty_string(
            required(target, "item", &format!("{path}.target"))?,
            &format!("{path}.target.item"),
        )?;
        let exists = forms
            .iter()
            .find(|f| f.name == form)
            .and_then(|f| f.item_groups.iter().find(|g| g.name == item_group))
            .is_some_and(|g| g.items.iter().any(|i| i.name == item));
        if !exists {
            return Err(err(
                &format!("{path}.target"),
                "the rule targets an item that is not in the design",
            ));
        }
        non_empty_string(
            required(map, "function", &path)?,
            &format!("{path}.function"),
        )?;
        let params = required(map, "params", &path)?;
        object(params, &format!("{path}.params"))?;
        if let Some(message) = optional(map, "message") {
            string(message, &format!("{path}.message"))?;
        }
    }
    Ok(ids)
}
