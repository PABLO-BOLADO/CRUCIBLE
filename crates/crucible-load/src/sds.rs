//! The SDS rules list and its hash (docs/05 §1.6.1, §1.6.5).
//!
//! > `rules` comes from the SDS when one is supplied; it lists edit checks and
//! > derivations with the items they read and write. CRUCIBLE **does not
//! > execute** Vault rules.
//!
//! The SDS of the test sets is a directory of UTF-8 CSV sheets (docs/25 §2.8);
//! a vendor SDS is a workbook whose bytes are hashed as received. For a
//! directory the hash is defined here, since the plan does not define it:
//! `sds_hash = BLAKE3(JCS({ "<sheet name>": "<b3 of the sheet bytes>" }))`
//! over every `*.csv` sheet of the directory (IMPLEMENTATION_NOTES.md Q-22).
//!
//! Only the `Rules` sheet is read for the rules list; the other sheets are
//! hashed and their names recorded.

use crucible_core::contract::{FormDef, ItemPath, RuleDef, RuleKind};
use crucible_core::csv::{parse_table, CsvDialect};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::jcs;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One row of the `Rules` sheet, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdsRuleRow {
    /// Rule id, e.g. `R02`.
    pub id: String,
    /// Derivation or edit check.
    pub kind: RuleKind,
    /// Target form.
    pub form: String,
    /// Target item group.
    pub item_group: String,
    /// Target item.
    pub item: String,
    /// The closed function the target runs, e.g. `bmi`. Never executed here.
    pub function: String,
    /// Its parameters, as declared.
    pub params: BTreeMap<String, Value>,
    /// The message of an edit check, when it has one.
    pub message: Option<String>,
}

/// The rules list of an SDS and the hash of the whole SDS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdsRules {
    /// Rows of the `Rules` sheet, in sheet order.
    pub rows: Vec<SdsRuleRow>,
    /// Hash of the SDS.
    pub sds_hash: Hash,
    /// Sheet names, sorted.
    pub sheets: Vec<String>,
}

fn err(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("sds: {what}"))
}

const RULE_COLUMNS: [&str; 8] = [
    "rule_id",
    "kind",
    "form",
    "item_group",
    "item",
    "function",
    "params",
    "message",
];

/// Reads the SDS of a directory of CSV sheets.
pub fn read_sds_dir(directory: &Path) -> Result<SdsRules> {
    let entries = std::fs::read_dir(directory).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address(format!("sds: read {}", directory.display()))
    })?;
    let mut sheets: BTreeMap<String, Hash> = BTreeMap::new();
    let mut rules_text: Option<String> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("csv") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return Err(err("a sheet whose name is not UTF-8"));
        };
        let bytes = std::fs::read(&path).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address(format!("sds: read {}", path.display()))
        })?;
        if sheets.insert(stem.to_string(), Hash::of(&bytes)).is_some() {
            return Err(err("two sheets with the same name"));
        }
        if stem == "Rules" {
            rules_text =
                Some(String::from_utf8(bytes).map_err(|_| err("the Rules sheet is not UTF-8"))?);
        }
    }
    if sheets.is_empty() {
        return Err(err("no sheets"));
    }
    let rules_text = rules_text.ok_or_else(|| err("no Rules sheet"))?;

    let mut map = Map::new();
    for (name, hash) in &sheets {
        map.insert(name.clone(), Value::String(hash.to_b3()));
    }
    let sds_hash = Hash::of(
        &jcs::jcs(&Value::Object(map)).map_err(|_| err("the sheet index is not canonical"))?,
    );

    let (header, rows) =
        parse_table(&rules_text, &CsvDialect::default()).map_err(|_| err("the Rules sheet"))?;
    for column in RULE_COLUMNS {
        if !header.iter().any(|name| name == column) {
            return Err(err(&format!("the Rules sheet has no column `{column}`")));
        }
    }
    for name in &header {
        if !RULE_COLUMNS.contains(&name.as_str()) {
            return Err(err(&format!(
                "the Rules sheet has an unknown column `{name}`"
            )));
        }
    }

    let mut ids = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let position = index + 2; // 1-based, the header is record 1
        let get = |column: &str| -> Result<&str> {
            row.get(&header, column)
                .ok_or_else(|| err(&format!("record {position}: no column `{column}`")))
        };
        let id = get("rule_id")?;
        if id.is_empty() {
            return Err(err(&format!("record {position}: an empty rule id")));
        }
        if !ids.insert(id.to_string()) {
            return Err(err(&format!("record {position}: a duplicate rule id")));
        }
        let kind = match get("kind")? {
            "derivation" => RuleKind::Derivation,
            "edit_check" => RuleKind::EditCheck,
            _ => return Err(err(&format!("record {position}: an unknown rule kind"))),
        };
        let form = get("form")?;
        let item_group = get("item_group")?;
        let item = get("item")?;
        if form.is_empty() || item_group.is_empty() || item.is_empty() {
            return Err(err(&format!(
                "record {position}: an empty target component"
            )));
        }
        let function = get("function")?;
        if function.is_empty() {
            return Err(err(&format!("record {position}: an empty function")));
        }
        let params_text = get("params")?;
        let params_value: Value = serde_json::from_str(params_text)
            .map_err(|_| err(&format!("record {position}: the parameters are not JSON")))?;
        let Value::Object(params_object) = params_value else {
            return Err(err(&format!(
                "record {position}: the parameters are not an object"
            )));
        };
        let params: BTreeMap<String, Value> = params_object.into_iter().collect();
        let message = match get("message")? {
            "" => None,
            text => Some(text.to_string()),
        };
        out.push(SdsRuleRow {
            id: id.to_string(),
            kind,
            form: form.to_string(),
            item_group: item_group.to_string(),
            item: item.to_string(),
            function: function.to_string(),
            params,
            message,
        });
    }

    Ok(SdsRules {
        rows: out,
        sds_hash,
        sheets: sheets.into_keys().collect(),
    })
}

impl SdsRules {
    /// Binds the rules to a design: every item a rule names must exist, and
    /// the reads and writes of the normalised rule are derived.
    ///
    /// * `writes`: the target item of a **derivation**; an edit check writes
    ///   nothing.
    /// * `reads`: every parameter value that names an item, either inside the
    ///   target's form and item group (`BRTHDAT`) or across forms
    ///   (`DM.RFICDAT`). Parameters are visited in key order, so the list is
    ///   deterministic.
    pub fn bind(&self, forms: &[FormDef]) -> Result<Vec<RuleDef>> {
        let mut out = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let target = ItemPath::of_item(&row.form, &row.item_group, &row.item);
            require_item(forms, &target, &row.id)?;
            let mut reads: Vec<ItemPath> = Vec::new();
            for value in row.params.values() {
                let Some(text) = value.as_str() else {
                    continue;
                };
                let path = if let Some((form, item)) = text.split_once('.') {
                    let group = group_of(forms, form, item, &row.id)?;
                    ItemPath::of_item(form, &group, item)
                } else {
                    // An item of the target's own form and item group.
                    if !forms
                        .iter()
                        .find(|f| f.name == row.form)
                        .and_then(|f| f.item_groups.iter().find(|g| g.name == row.item_group))
                        .is_some_and(|g| g.items.iter().any(|i| i.name == text))
                    {
                        continue;
                    }
                    ItemPath::of_item(&row.form, &row.item_group, text)
                };
                if !reads.contains(&path) {
                    reads.push(path);
                }
            }
            let writes = match row.kind {
                RuleKind::Derivation => vec![target],
                RuleKind::EditCheck | RuleKind::Other => Vec::new(),
            };
            out.push(RuleDef {
                name: row.id.clone(),
                kind: row.kind,
                reads,
                writes,
            });
        }
        Ok(out)
    }
}

fn require_item(forms: &[FormDef], path: &ItemPath, rule: &str) -> Result<()> {
    let exists = forms
        .iter()
        .find(|f| f.name == path.form())
        .and_then(|f| f.item_groups.iter().find(|g| g.name == path.item_group()))
        .is_some_and(|g| g.items.iter().any(|i| i.name == path.item()));
    if exists {
        Ok(())
    } else {
        Err(err(&format!(
            "rule {rule} names an item that is not in the design"
        )))
    }
}

fn group_of(forms: &[FormDef], form: &str, item: &str, rule: &str) -> Result<String> {
    let Some(form_def) = forms.iter().find(|f| f.name == form) else {
        return Err(err(&format!(
            "rule {rule} names a form that is not in the design"
        )));
    };
    let mut found = form_def
        .item_groups
        .iter()
        .filter(|g| g.items.iter().any(|i| i.name == item));
    let Some(first) = found.next() else {
        return Err(err(&format!(
            "rule {rule} names an item that is not in the design"
        )));
    };
    if found.next().is_some() {
        return Err(err(&format!(
            "rule {rule} names an item that is in two item groups"
        )));
    }
    Ok(first.name.clone())
}
