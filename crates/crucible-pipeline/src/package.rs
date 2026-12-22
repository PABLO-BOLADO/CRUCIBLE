//! The declaration of a `generic_odm` package (docs/04 §1.8, docs/25 §6.2).
//!
//! `package.json` is the package's own description: the study, the datasets,
//! which file supplies each dataset and how the XPT variables map to the ODM
//! items. CRUCIBLE reads it as **configuration**: an unknown key is a reader
//! error, never a field that is silently ignored, and the declared columns
//! must be the variables of the file, in the same order — the column ordinal
//! is the identity of a column (docs/02 §B.1), so a different order would
//! silently move every address.
//!
//! The format is `crucible-generic-odm-package` version 1; another format or
//! version is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use serde_json::{Map, Value};

use crate::source::odm::DatasetItems;

/// The only package format this engine reads.
pub const PACKAGE_FORMAT: &str = "crucible-generic-odm-package";
/// The only version of that format.
pub const PACKAGE_FORMAT_VERSION: u64 = 1;
/// The profile a package of this format belongs to.
pub const PACKAGE_PROFILE: &str = "generic_odm";
/// The file that holds the declaration.
pub const PACKAGE_FILE: &str = "package.json";

fn refused(path: &str, what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("package {path}: {what}"))
}

/// The role a column plays, as the package declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ColumnRole {
    /// A structural key column (site, subject, event, form, item group,
    /// record id).
    Structural,
    /// An item value.
    Item,
    /// The unit of a measurement.
    Unit,
    /// A technical column of the export (last change, form status, flags).
    Technical,
    /// The continuation of an item longer than 200 bytes.
    Continuation,
    /// A decode column of the export.
    Decode,
    /// A value column of a lab-transfer dataset (`LB`, `LBLOC`): it is not a
    /// CRF item and has no ODM item (IMPLEMENTATION_NOTES.md D-62).
    Lab,
}

impl ColumnRole {
    /// Every role, in canonical order.
    pub const ALL: [ColumnRole; 7] = [
        ColumnRole::Structural,
        ColumnRole::Item,
        ColumnRole::Unit,
        ColumnRole::Technical,
        ColumnRole::Continuation,
        ColumnRole::Decode,
        ColumnRole::Lab,
    ];

    /// Stable identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            ColumnRole::Structural => "structural",
            ColumnRole::Item => "item",
            ColumnRole::Unit => "unit",
            ColumnRole::Technical => "technical",
            ColumnRole::Continuation => "continuation",
            ColumnRole::Decode => "decode",
            ColumnRole::Lab => "lab",
        }
    }

    /// Parses the identifier of a role.
    pub fn parse(name: &str) -> Option<ColumnRole> {
        ColumnRole::ALL
            .into_iter()
            .find(|role| role.as_str() == name)
    }
}

/// The kind of dataset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatasetKind {
    /// A CRF dataset: structural columns, then the items.
    Crf,
    /// A central-lab transfer: no CRF structure and no ODM history.
    LabTransfer,
}

impl DatasetKind {
    /// Stable identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            DatasetKind::Crf => "crf",
            DatasetKind::LabTransfer => "lab_transfer",
        }
    }

    /// Parses the identifier of a kind.
    pub fn parse(name: &str) -> Option<DatasetKind> {
        match name {
            "crf" => Some(DatasetKind::Crf),
            "lab_transfer" => Some(DatasetKind::LabTransfer),
            _ => None,
        }
    }
}

/// One column as the package declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredColumn {
    /// The XPT variable name.
    pub xpt: String,
    /// The ODM `ItemOID` the column maps to, when it has one.
    pub item_oid: Option<String>,
    /// The label, as the XPT carries it.
    pub label: String,
    /// The role of the column.
    pub role: ColumnRole,
}

/// One dataset as the package declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredDataset {
    /// The dataset name; the name of the source object.
    pub name: String,
    /// The file that supplies the dataset, relative to the package.
    pub file: String,
    /// The kind of dataset.
    pub kind: DatasetKind,
    /// The number of rows the package declares.
    pub rows: u64,
    /// Whether the dataset also exists in `odm.xml`.
    pub in_odm: bool,
    /// Human label of the dataset, when the package declares one. It is an
    /// annotation, never the identity (IMPLEMENTATION_NOTES.md D-61).
    pub label: Option<String>,
    /// The columns, in XPT order.
    pub columns: Vec<DeclaredColumn>,
}

impl DeclaredDataset {
    /// The item OIDs of the columns that have one.
    pub fn item_oids(&self) -> BTreeSet<String> {
        self.columns
            .iter()
            .filter_map(|column| column.item_oid.clone())
            .collect()
    }

    /// `col_ordinal` of a variable name.
    pub fn column_of(&self, xpt: &str) -> Option<u16> {
        self.columns
            .iter()
            .position(|column| column.xpt == xpt)
            .map(|index| index as u16)
    }
}

/// The declaration of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageDeclaration {
    /// The format identifier.
    pub format: String,
    /// The version of the format.
    pub format_version: u64,
    /// The profile the package belongs to.
    pub profile: String,
    /// The study.
    pub study: String,
    /// The source system, as the ODM declares it.
    pub source_system: String,
    /// The encoding the package declares.
    pub encoding: String,
    /// The ODM file.
    pub odm: String,
    /// The queries file.
    pub queries: String,
    /// The attributes file.
    pub attributes: String,
    /// The datasets, in declaration order.
    pub datasets: Vec<DeclaredDataset>,
}

impl PackageDeclaration {
    /// Reads `package.json` from a package directory.
    pub fn read(directory: &Path) -> Result<PackageDeclaration> {
        let path = directory.join(PACKAGE_FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|_| refused(PACKAGE_FILE, "the file cannot be read"))?;
        PackageDeclaration::from_json(&text)
    }

    /// Parses the declaration. Every key is checked: an unknown key, a missing
    /// key or a value of the wrong type is a reader error.
    pub fn from_json(text: &str) -> Result<PackageDeclaration> {
        let value: Value = serde_json::from_str(text)
            .map_err(|_| refused(PACKAGE_FILE, "the file is not JSON"))?;
        let root = object(
            &value,
            PACKAGE_FILE,
            &[
                "format",
                "format_version",
                "profile",
                "study",
                "source_system",
                "encoding",
                "datasets",
                "odm",
                "queries",
                "attributes",
            ],
        )?;
        let format = string(root, "format", PACKAGE_FILE)?;
        if format != PACKAGE_FORMAT {
            return Err(refused(
                PACKAGE_FILE,
                "the format is not crucible-generic-odm-package",
            ));
        }
        let format_version = unsigned(root, "format_version", PACKAGE_FILE)?;
        if format_version != PACKAGE_FORMAT_VERSION {
            return Err(refused(PACKAGE_FILE, "the format version is not 1"));
        }
        let profile = string(root, "profile", PACKAGE_FILE)?;
        if profile != PACKAGE_PROFILE {
            return Err(refused(PACKAGE_FILE, "the profile is not generic_odm"));
        }
        let datasets_value = root
            .get("datasets")
            .and_then(Value::as_array)
            .ok_or_else(|| refused("datasets", "it is not an array"))?;
        let mut datasets = Vec::with_capacity(datasets_value.len());
        for (index, dataset) in datasets_value.iter().enumerate() {
            let path = format!("datasets[{index}]");
            datasets.push(dataset_from(dataset, &path)?);
        }
        if datasets.is_empty() {
            return Err(refused("datasets", "the package declares no dataset"));
        }
        let declaration = PackageDeclaration {
            format,
            format_version,
            profile,
            study: string(root, "study", PACKAGE_FILE)?,
            source_system: string(root, "source_system", PACKAGE_FILE)?,
            encoding: string(root, "encoding", PACKAGE_FILE)?,
            odm: string(root, "odm", PACKAGE_FILE)?,
            queries: string(root, "queries", PACKAGE_FILE)?,
            attributes: string(root, "attributes", PACKAGE_FILE)?,
            datasets,
        };
        declaration.check_unique()?;
        Ok(declaration)
    }

    fn check_unique(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        let mut files = BTreeSet::new();
        for dataset in &self.datasets {
            if !names.insert(dataset.name.clone()) {
                return Err(refused("datasets", "two datasets have the same name"));
            }
            if !files.insert(dataset.file.clone()) {
                return Err(refused(
                    "datasets",
                    "two datasets are supplied by the same file",
                ));
            }
            let mut variables = BTreeSet::new();
            for column in &dataset.columns {
                if !variables.insert(column.xpt.clone()) {
                    return Err(refused(
                        &format!("datasets.{}", dataset.name),
                        "two columns have the same XPT name",
                    ));
                }
            }
        }
        for file in [&self.odm, &self.queries, &self.attributes] {
            if file.is_empty() {
                return Err(refused(PACKAGE_FILE, "a side file has no name"));
            }
            if files.contains(file) {
                return Err(refused(
                    PACKAGE_FILE,
                    "a side file is also declared as a dataset file",
                ));
            }
        }
        if files.contains(PACKAGE_FILE) {
            return Err(refused(
                PACKAGE_FILE,
                "a dataset is supplied by package.json",
            ));
        }
        Ok(())
    }

    /// The dataset of a name.
    pub fn dataset(&self, name: &str) -> Option<&DeclaredDataset> {
        self.datasets.iter().find(|dataset| dataset.name == name)
    }

    /// The datasets that also exist in `odm.xml`, with their item OIDs.
    pub fn odm_datasets(&self) -> DatasetItems {
        let mut items = DatasetItems::default();
        for dataset in &self.datasets {
            if dataset.in_odm {
                items.declare(&dataset.name, dataset.item_oids());
            }
        }
        items
    }

    /// Every file of the package, in a stable order: the declaration, the
    /// dataset files in declaration order, then the ODM and the two side
    /// streams.
    pub fn files(&self) -> Vec<String> {
        let mut files = Vec::with_capacity(self.datasets.len() + 4);
        files.push(PACKAGE_FILE.to_string());
        for dataset in &self.datasets {
            files.push(dataset.file.clone());
        }
        files.push(self.odm.clone());
        files.push(self.queries.clone());
        files.push(self.attributes.clone());
        files
    }

    /// `col_ordinal` of the legacy record id of a dataset, when it has one.
    pub fn record_id_column(&self, dataset: &str) -> Option<u16> {
        self.dataset(dataset)
            .and_then(|declared| declared.column_of("RECORDID"))
    }

    /// The declared row counts, per dataset.
    pub fn declared_rows(&self) -> BTreeMap<String, u64> {
        self.datasets
            .iter()
            .map(|dataset| (dataset.name.clone(), dataset.rows))
            .collect()
    }
}

fn object<'a>(value: &'a Value, path: &str, allowed: &[&str]) -> Result<&'a Map<String, Value>> {
    object_with_optional(value, path, allowed, &[])
}

/// Like [`object`], with keys that may be absent.
fn object_with_optional<'a>(
    value: &'a Value,
    path: &str,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a Map<String, Value>> {
    let map = value
        .as_object()
        .ok_or_else(|| refused(path, "it is not an object"))?;
    for key in map.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err(refused(
                path,
                &format!("the key `{key}` is not one this reader knows"),
            ));
        }
    }
    for key in required {
        if !map.contains_key(*key) {
            return Err(refused(path, &format!("the key `{key}` is missing")));
        }
    }
    Ok(map)
}

fn string(map: &Map<String, Value>, key: &str, path: &str) -> Result<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| refused(path, &format!("`{key}` is not a string")))
}

fn unsigned(map: &Map<String, Value>, key: &str, path: &str) -> Result<u64> {
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| refused(path, &format!("`{key}` is not an unsigned integer")))
}

fn boolean(map: &Map<String, Value>, key: &str, path: &str) -> Result<bool> {
    map.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| refused(path, &format!("`{key}` is not a boolean")))
}

fn dataset_from(value: &Value, path: &str) -> Result<DeclaredDataset> {
    let map = object_with_optional(
        value,
        path,
        &["name", "file", "kind", "rows", "in_odm", "columns"],
        &["label"],
    )?;
    let name = string(map, "name", path)?;
    let file = string(map, "file", path)?;
    let kind_name = string(map, "kind", path)?;
    let kind = DatasetKind::parse(&kind_name)
        .ok_or_else(|| refused(path, "`kind` is neither crf nor lab_transfer"))?;
    let rows = unsigned(map, "rows", path)?;
    let in_odm = boolean(map, "in_odm", path)?;
    let label = match map.get("label") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return Err(refused(path, "`label` is not a string")),
    };
    let columns_value = map
        .get("columns")
        .and_then(Value::as_array)
        .ok_or_else(|| refused(path, "`columns` is not an array"))?;
    if columns_value.is_empty() {
        return Err(refused(path, "the dataset declares no column"));
    }
    let mut columns = Vec::with_capacity(columns_value.len());
    for (index, column) in columns_value.iter().enumerate() {
        let column_path = format!("{path}.columns[{index}]");
        let column_map = object(column, &column_path, &["xpt", "item_oid", "label", "role"])?;
        let role_name = string(column_map, "role", &column_path)?;
        let role = ColumnRole::parse(&role_name)
            .ok_or_else(|| refused(&column_path, "`role` is not one this reader knows"))?;
        let item_oid = match column_map.get("item_oid") {
            Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.clone()),
            _ => {
                return Err(refused(
                    &column_path,
                    "`item_oid` is neither a string nor null",
                ))
            }
        };
        columns.push(DeclaredColumn {
            xpt: string(column_map, "xpt", &column_path)?,
            item_oid,
            label: string(column_map, "label", &column_path)?,
            role,
        });
    }
    Ok(DeclaredDataset {
        name,
        file,
        kind,
        rows,
        in_odm,
        label,
        columns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"{
      "format": "crucible-generic-odm-package",
      "format_version": 1,
      "profile": "generic_odm",
      "study": "XP-301",
      "source_system": "T",
      "encoding": "UTF-8",
      "datasets": [
        {
          "name": "DM",
          "file": "DM.xpt",
          "kind": "crf",
          "rows": 2,
          "in_odm": true,
          "columns": [
            { "xpt": "STUDYID", "item_oid": null, "label": "Study identifier", "role": "structural" },
            { "xpt": "BRTHDAT", "item_oid": "BRTHDAT", "label": "Birth date", "role": "item" }
          ]
        },
        {
          "name": "LB",
          "file": "LB.xpt",
          "kind": "lab_transfer",
          "rows": 5,
          "in_odm": false,
          "columns": [
            { "xpt": "LBDTM", "item_oid": null, "label": "Collection date-time", "role": "item" }
          ]
        }
      ],
      "odm": "odm.xml",
      "queries": "queries.csv",
      "attributes": "attributes.csv"
    }"#;

    #[test]
    fn a_declaration_is_read_with_its_datasets_and_columns() {
        let declaration = PackageDeclaration::from_json(MINIMAL).unwrap();
        assert_eq!(declaration.study, "XP-301");
        assert_eq!(declaration.encoding, "UTF-8");
        assert_eq!(declaration.datasets.len(), 2);
        let dm = declaration.dataset("DM").unwrap();
        assert_eq!(dm.kind, DatasetKind::Crf);
        assert!(dm.in_odm);
        assert_eq!(dm.rows, 2);
        assert_eq!(dm.columns.len(), 2);
        assert_eq!(dm.columns[0].role, ColumnRole::Structural);
        assert_eq!(dm.columns[0].item_oid, None);
        assert_eq!(dm.columns[1].item_oid.as_deref(), Some("BRTHDAT"));
        assert_eq!(dm.column_of("BRTHDAT"), Some(1));
        assert_eq!(
            declaration.dataset("LB").unwrap().kind,
            DatasetKind::LabTransfer
        );
        assert_eq!(
            declaration.files(),
            vec![
                "package.json",
                "DM.xpt",
                "LB.xpt",
                "odm.xml",
                "queries.csv",
                "attributes.csv"
            ]
        );
        assert_eq!(declaration.declared_rows().get("LB"), Some(&5));
        assert_eq!(declaration.record_id_column("DM"), None);
    }

    #[test]
    fn the_odm_datasets_carry_their_item_oids() {
        let declaration = PackageDeclaration::from_json(MINIMAL).unwrap();
        let items = declaration.odm_datasets();
        assert!(items.declares("DM"));
        assert!(!items.declares("LB"));
        assert!(items.items["DM"].contains("BRTHDAT"));
        assert!(!items.items["DM"].contains("STUDYID"));
    }

    #[test]
    fn an_unknown_key_is_a_reader_error() {
        let text = MINIMAL.replace("\"study\":", "\"unknown\": 1, \"study\":");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("unknown"));
    }

    #[test]
    fn a_missing_key_is_a_reader_error() {
        let text = MINIMAL.replace("\"source_system\": \"T\",", "");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("source_system"));
    }

    #[test]
    fn another_format_or_version_is_refused() {
        let text = MINIMAL.replace("crucible-generic-odm-package", "other-package");
        assert!(PackageDeclaration::from_json(&text).is_err());
        let text = MINIMAL.replace("\"format_version\": 1", "\"format_version\": 2");
        assert!(PackageDeclaration::from_json(&text).is_err());
        let text = MINIMAL.replace("\"profile\": \"generic_odm\"", "\"profile\": \"rave\"");
        assert!(PackageDeclaration::from_json(&text).is_err());
    }

    #[test]
    fn an_unknown_role_or_kind_is_refused() {
        let text = MINIMAL.replace("\"role\": \"structural\"", "\"role\": \"mystery\"");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("role"));
        let text = MINIMAL.replace("\"kind\": \"crf\"", "\"kind\": \"mystery\"");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("kind"));
    }

    #[test]
    fn two_datasets_may_not_share_a_name_or_a_file() {
        let text = MINIMAL.replace("\"name\": \"LB\"", "\"name\": \"DM\"");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("same name"));
        let text = MINIMAL.replace("\"file\": \"LB.xpt\"", "\"file\": \"DM.xpt\"");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("same file"));
    }

    #[test]
    fn two_columns_may_not_share_an_xpt_name() {
        let text = MINIMAL.replace("\"xpt\": \"BRTHDAT\"", "\"xpt\": \"STUDYID\"");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("same XPT name"));
    }

    #[test]
    fn a_side_file_may_not_also_be_a_dataset_file() {
        let text = MINIMAL.replace("\"odm\": \"odm.xml\"", "\"odm\": \"DM.xpt\"");
        let err = PackageDeclaration::from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("side file"));
    }
}
