//! The destination contract as GATE 2 sees it (docs/05 §1.2, docs/23 §3.2).
//!
//! The pipeline crate does not depend on `crucible-load` (docs/01 §2), so the
//! engine hands GATE 2 this neutral view of the contract: what the loaded
//! design says about every object and every field, and nothing else. It
//! carries no value of A and no cell of V.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The contract of one identity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractView {
    /// The objects (EDC: form definitions), by name.
    pub objects: BTreeMap<String, ContractObject>,
    /// The load mode of each object; a reference cycle between objects that
    /// are not `upsert` does not compile (docs/04 §2.8, §5.2).
    #[serde(default)]
    pub load_modes: BTreeMap<String, LoadMode>,
    /// `true` for an EDC casebook target (docs/23).
    #[serde(default)]
    pub edc: bool,
    /// The declared casebook version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub casebook_version: Option<String>,
}

/// How an object is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadMode {
    /// Create or update.
    Upsert,
    /// Create only.
    Insert,
}

/// One object of the contract.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractObject {
    /// Its name.
    pub name: String,
    /// Whether its rows repeat (a log form).
    #[serde(default)]
    pub repeating: bool,
    /// Its fields (EDC: items), by name.
    #[serde(default)]
    pub fields: BTreeMap<String, ContractField>,
    /// The object types it can have; several without an assignment is a
    /// warning (docs/04 §2.8).
    #[serde(default)]
    pub object_types: Vec<String>,
    /// The assigned object type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_type: Option<String>,
    /// The object this one hangs from in the destination hierarchy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

/// One field of an object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractField {
    /// Its name.
    pub name: String,
    /// Its type.
    pub data_type: FieldType,
    /// Maximum length of a text, in characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
    /// Decimals of a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    /// Whether a value is required.
    #[serde(default)]
    pub required: bool,
    /// Whether a value is required in the initial lifecycle state.
    #[serde(default)]
    pub required_in_initial_state: bool,
    /// Whether the destination computes it (read-only).
    #[serde(default)]
    pub read_only: bool,
    /// Whether it is a `Formula`, `Lookup`, `System` or `server_managed` field.
    #[serde(default)]
    pub derived: bool,
    /// The allowed values (picklist names, codelist codes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_values: Option<Vec<AllowedValue>>,
    /// The unit codelist, when the field has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_codelist: Option<String>,
    /// The field that carries the unit component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_field: Option<String>,
    /// The parent object, for a reference field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Whether the field is unique.
    #[serde(default)]
    pub unique: bool,
    /// `UTC`, `local` or `none` for an instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz_semantics: Option<String>,
    /// Whether a date may carry unknown parts (`UN`).
    #[serde(default)]
    pub unknown_parts: bool,
    /// Whether the comparison of a text is case-sensitive.
    #[serde(default = "yes")]
    pub case_sensitive: bool,
    /// Whether the destination distinguishes an empty string from null.
    #[serde(default)]
    pub distinguishes_empty: bool,
    /// The dependencies of a picklist, when the contract declares any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
}

fn yes() -> bool {
    true
}

/// The type of a field (docs/05 §1.2, docs/23 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// Text.
    Text,
    /// Integer.
    Integer,
    /// Exact decimal.
    Decimal,
    /// Boolean (EDC: checkbox).
    Boolean,
    /// Date.
    Date,
    /// Date and time.
    DateTime,
    /// Time of day.
    Time,
    /// A picklist or an EDC codelist.
    Codelist,
    /// A value with a unit code.
    UnitCodelist,
    /// A reference to a parent record.
    Reference,
    /// JSON or long text.
    Json,
    /// Bytes.
    Binary,
}

/// One allowed value of a picklist or codelist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedValue {
    /// The name (EDC: the code).
    pub name: String,
    /// The label; never sent, only used to map a source label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the value is active.
    #[serde(default = "yes")]
    pub active: bool,
}

impl ContractView {
    /// The object of a name.
    pub fn object(&self, name: &str) -> Option<&ContractObject> {
        self.objects.get(name)
    }

    /// The field of an object.
    pub fn field(&self, object: &str, field: &str) -> Option<&ContractField> {
        self.objects
            .get(object)
            .and_then(|object| object.fields.get(field))
    }
}

impl ContractField {
    /// The names of the allowed values.
    pub fn allowed_names(&self) -> Vec<&str> {
        self.allowed_values
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|value| value.name.as_str())
            .collect()
    }

    /// Whether `name` is an **active** allowed value.
    pub fn allows(&self, name: &str) -> bool {
        self.allowed_values
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|value| value.name == name && value.active)
    }
}
