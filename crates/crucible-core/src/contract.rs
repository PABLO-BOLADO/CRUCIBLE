//! The contract of the destination (docs/05 §1, §1.6).
//!
//! > The contract **describes** the target: types, constraints, values,
//! > relations. Writing, reading back, reading a sample of what already exists
//! > and providing a change log is the **sink** (docs/05 §1.5).
//!
//! A contract has **either** a `design` (EDC sinks) **or** `objects` /
//! `fields` / `relations` (every other sink); a plan that mixes them does not
//! compile.
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-02).** docs/05 gives the data
//! shape of `TargetContract` but no method signature; docs/01 §3.1 calls it a
//! trait. The trait below therefore exposes exactly the data of §1 plus the
//! two hash functions the documents define (`hash(Identity)` and
//! `contract_hash`), and nothing else.

use crate::error::{CrucibleError, ErrorCode, Result};
use crate::hash::Hash;
use crate::jcs;
use crate::taxonomy::{Disposition, ReasonCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// A destination identity (docs/05 §1.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// Kind of destination.
    pub kind: IdentityKind,
    /// Scheme + host + database or path.
    pub dsn: Option<String>,
    /// Schema of the destination.
    pub schema: Option<String>,
    /// Pinned target API version; part of `contract_hash` (H-203).
    pub api_version: Option<String>,
    /// Read **from the target**, never declared: in Vault, the session's `vaultId`.
    pub remote_id: Option<String>,
    /// Every host the broker may use, with its port.
    pub hosts: Vec<Host>,
    /// Extra declared attributes.
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

impl Identity {
    /// `hash(Identity) -> contract_identity_hash` (docs/05 §1.1).
    ///
    /// `remote_id` is part of the hash only when it has been read from the
    /// target: hashing only the declared `dsn` proves nothing (docs/05 §1.1).
    pub fn identity_hash(&self) -> Result<Hash> {
        let bytes = jcs::jcs_of(self)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("identity_hash"))?;
        Ok(Hash::of(&bytes))
    }
}

/// Kind of destination (docs/05 §1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum IdentityKind {
    /// A file destination.
    File,
    /// A SQL destination.
    Sql,
    /// An HTTP destination.
    Http,
}

/// A host the broker may connect to, with its port (docs/05 §1.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    /// Host name.
    pub host: String,
    /// Port; 443 by default.
    pub port: u16,
}

/// Capabilities of an object (docs/05 §1.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectCapabilities {
    /// Idempotency field, per object (H-214).
    pub idempotency_field: Option<String>,
    /// Does the target guarantee uniqueness of that field in **this** object?
    pub idempotency_unique: bool,
    /// Do other integrations already use that field?
    pub idempotency_shared: bool,
    /// Does the object support upsert?
    pub supports_upsert: bool,
    /// Declared plan choice: load in Record Migration Mode.
    pub migration_mode: bool,
    /// Only with `migration_mode`: skip triggers too.
    pub no_triggers: bool,
    /// High-volume object: other limits apply.
    pub high_volume: bool,
}

/// A destination object (docs/05 §1.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Object {
    /// Object name.
    pub name: String,
    /// Human label.
    pub label: String,
    /// Entity or document; `Document` is reserved and out of scope.
    pub kind: ObjectKind,
    /// Object types.
    pub record_types: Vec<RecordType>,
    /// Lifecycle states and the initial one.
    pub lifecycle: Option<Lifecycle>,
    /// Capabilities of this object.
    pub capabilities: ObjectCapabilities,
}

/// Kind of an object (docs/05 §1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ObjectKind {
    /// An entity object.
    Entity,
    /// A document object: reserved, out of scope (docs/00 §4).
    Document,
}

/// One object type (docs/05 §1.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordType {
    /// Type name.
    pub name: String,
    /// Human label.
    pub label: String,
    /// Is it the default type?
    pub default: bool,
}

/// Lifecycle of an object (docs/05 §1.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lifecycle {
    /// States.
    pub states: Vec<String>,
    /// Initial state.
    pub initial: String,
}

/// Type of a field (docs/05 §1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldType {
    /// Short text.
    String,
    /// Long text.
    LongText,
    /// Rich text.
    RichText,
    /// Number without decimals.
    Number,
    /// Number with decimals.
    Decimal,
    /// Currency.
    Currency,
    /// Percent.
    Percent,
    /// Date.
    Date,
    /// Date and time.
    DateTime,
    /// Boolean.
    Boolean,
    /// Single-value picklist.
    Picklist,
    /// Multi-value picklist.
    MultiPicklist,
    /// Reference to another object.
    Reference,
    /// Reference to a user.
    UserReference,
    /// Link.
    Link,
    /// Formula: cannot be mapped.
    Formula,
    /// Lookup: cannot be mapped.
    Lookup,
    /// Binary.
    Binary,
    /// System: cannot be mapped.
    System,
}

impl FieldType {
    /// `Formula`, `Lookup` and `System` cannot be mapped (docs/05 §1.3).
    pub const fn is_mappable(self) -> bool {
        !matches!(
            self,
            FieldType::Formula | FieldType::Lookup | FieldType::System
        )
    }
}

/// Time-zone semantics of a field (docs/05 §1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TzSemantics {
    /// Normalized to offset 0.
    Utc,
    /// Keeps its offset.
    Local,
    /// No zone.
    Naive,
}

/// Precision of a field (docs/05 §1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Precision {
    /// Significant digits.
    pub significant_digits: u8,
    /// Time unit for instants.
    pub time_unit: TimeUnit,
}

/// Time unit of a precision (docs/05 §1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeUnit {
    /// Seconds.
    S,
    /// Milliseconds.
    Ms,
    /// Microseconds.
    Us,
    /// Nanoseconds.
    Ns,
}

/// A picklist value (docs/05 §1.3). Values are mapped by `name`, never by `label`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PicklistValue {
    /// Value name (the code).
    pub name: String,
    /// Human label.
    pub label: String,
    /// Is the value active?
    pub active: bool,
}

/// A picklist (docs/05 §1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picklist {
    /// Picklist name.
    pub name: String,
    /// Values.
    pub values: Vec<PicklistValue>,
    /// Controlling field of a dependent picklist.
    pub controlling_field: Option<String>,
    /// Dependencies of a dependent picklist.
    pub dependencies: Vec<PicklistDependency>,
}

/// One dependency of a dependent picklist (docs/05 §1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PicklistDependency {
    /// Controlling value.
    pub controlling_value: String,
    /// Allowed dependent values.
    pub allowed: Vec<String>,
}

/// A field of a destination object (docs/05 §1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    /// Object the field belongs to.
    pub object: String,
    /// Field name.
    pub name: String,
    /// Field type.
    #[serde(rename = "type")]
    pub field_type: FieldType,
    /// Maximum length, from the snapshot (H-221).
    pub max_length: Option<u32>,
    /// Precision.
    pub precision: Option<Precision>,
    /// Required in every state.
    pub required: bool,
    /// Required only in those lifecycle states.
    pub required_in_states: Vec<String>,
    /// Object types where the field exists; empty = all.
    pub applies_to_types: Vec<String>,
    /// Read-only.
    pub read_only: bool,
    /// Filled by the target.
    pub server_managed: bool,
    /// Picklist definition.
    pub picklist: Option<Picklist>,
    /// Domain class, e.g. `birth_date`.
    pub domain_class: Option<String>,
    /// Reference target.
    pub reference: Option<FieldReference>,
    /// Is the field case sensitive?
    pub case_sensitive: bool,
    /// Does the target distinguish `""` from NULL? (Vault: no)
    pub distinguishes_empty: bool,
    /// Is the field unique?
    pub unique: bool,
    /// Scale of a decimal field.
    pub decimal_scale: Option<u8>,
    /// Field holding the currency, for `Currency`.
    pub currency_field: Option<String>,
    /// Time-zone semantics.
    pub tz_semantics: Option<TzSemantics>,
}

/// Reference target of a field (docs/05 §1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldReference {
    /// Referenced object.
    pub object: String,
    /// Referenced field.
    pub field: String,
}

/// A relation between objects (docs/05 §1.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    /// Source.
    pub from: RelationEnd,
    /// Target object.
    pub to: RelationTarget,
    /// Kind of relation.
    pub kind: RelationKind,
    /// Is the relation required?
    pub required: bool,
}

/// Source end of a relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationEnd {
    /// Object name.
    pub object: String,
    /// Field name.
    pub field: String,
}

/// Target end of a relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationTarget {
    /// Object name.
    pub object: String,
}

/// Kind of relation (docs/05 §1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum RelationKind {
    /// Parent relation.
    Parent,
    /// Reference relation.
    Reference,
}

/// Transactional scope of the destination (docs/05 §1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum TransactionalScope {
    /// Per block.
    PerBlock,
    /// All or nothing.
    AllOrNothing,
    /// Forward only.
    ForwardOnly,
}

/// Capabilities of the destination as a whole (docs/05 §1.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Can a picklist be extended?
    pub mutable_value_sets: bool,
    /// Is there a readable audit trail?
    pub exposes_change_log: bool,
    /// Partial-failure policy.
    pub transactional_scope: TransactionalScope,
    /// Can the target compute aggregates filtering by keys?
    pub aggregate_readback: bool,
    /// Can existing records be read?
    pub readable_sample: bool,
    /// Exhaustive lookup by a unique field?
    pub lookup_by_field: bool,
    /// Can a delete be undone? Default **false**.
    pub deletes_recoverable: bool,
    /// Maximum records per batch.
    pub max_batch_records: Option<u32>,
    /// Maximum keys in one value-list query.
    pub max_filter_values: Option<u32>,
}

impl Capabilities {
    /// `upsert` is forbidden when the object supports it but the idempotency
    /// field is not unique **in that object** (docs/05 §1.4).
    pub const fn upsert_allowed(&self, object: &ObjectCapabilities) -> bool {
        object.supports_upsert && object.idempotency_unique
    }

    /// What every EDC sink has in common (docs/05 §1.6.6); the sink-specific
    /// values of that table are applied by the contract adapter.
    pub const fn edc_common() -> Capabilities {
        Capabilities {
            mutable_value_sets: false,
            exposes_change_log: true,
            transactional_scope: TransactionalScope::PerBlock,
            aggregate_readback: false,
            readable_sample: true,
            lookup_by_field: true,
            deletes_recoverable: false,
            max_batch_records: None,
            max_filter_values: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Study design (docs/05 §1.6)
// ---------------------------------------------------------------------------

/// The study design at one casebook version (docs/05 §1.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudyDesign {
    /// Study name in the target, e.g. `XP-301`.
    pub study: String,
    /// Pinned casebook version; a different version is `CONTRACT_DRIFT`.
    pub casebook_version: String,
    /// Hash of the vendor file as received.
    pub cde_hash: Hash,
    /// Hash of the SDS, if one was supplied.
    pub sds_hash: Option<Hash>,
    /// Event groups, in design (schedule) order.
    pub event_groups: Vec<EventGroupDef>,
    /// Forms.
    pub forms: Vec<FormDef>,
    /// Codelists.
    pub codelists: Vec<Codelist>,
    /// Unit codelists.
    pub unit_codelists: Vec<UnitCodelist>,
    /// Rules from the SDS; empty without an SDS.
    pub rules: Vec<RuleDef>,
    /// Capabilities, with the EDC values of docs/05 §1.6.6.
    pub capabilities: Capabilities,
}

/// An event group of the design (docs/05 §1.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventGroupDef {
    /// Name.
    pub name: String,
    /// Label.
    pub label: String,
    /// Does the level repeat?
    pub repeating: bool,
    /// Maximum repeats.
    pub max_repeats: Option<u32>,
    /// Order in the schedule.
    pub order: u32,
    /// Events.
    pub events: Vec<EventDef>,
}

/// An event of the design (docs/05 §1.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventDef {
    /// Name.
    pub name: String,
    /// Label.
    pub label: String,
    /// Order.
    pub order: u32,
    /// Forms attached to the event.
    pub forms: Vec<String>,
}

/// A form of the design (docs/05 §1.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormDef {
    /// Name.
    pub name: String,
    /// Label.
    pub label: String,
    /// Does the form repeat?
    pub repeating: bool,
    /// Maximum repeats.
    pub max_repeats: Option<u32>,
    /// Item groups.
    pub item_groups: Vec<ItemGroupDef>,
}

/// An item group of the design (docs/05 §1.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemGroupDef {
    /// Name.
    pub name: String,
    /// Label.
    pub label: String,
    /// Does the item group repeat?
    pub repeating: bool,
    /// Maximum repeats.
    pub max_repeats: Option<u32>,
    /// Order.
    pub order: u32,
    /// Items.
    pub items: Vec<ItemDef>,
}

/// Type of an item of the design (docs/05 §1.6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemType {
    /// Text.
    Text,
    /// Number.
    Number,
    /// Date.
    Date,
    /// Date and time.
    DateTime,
    /// Time.
    Time,
    /// Codelist.
    Codelist,
    /// Value plus unit code.
    UnitCodelist,
    /// Checkbox.
    Checkbox,
    /// Anything else: **not mappable** (hard gate).
    Other,
}

impl ItemType {
    /// An item of type `Other` cannot be a mapping target (docs/05 §1.6.2).
    pub const fn is_mappable(self) -> bool {
        !matches!(self, ItemType::Other)
    }
}

/// Precision of an item (docs/05 §1.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPrecision {
    /// Total digits.
    pub digits: u8,
    /// Fractional digits.
    pub scale: u8,
}

/// An item of the design (docs/05 §1.6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDef {
    /// Name.
    pub name: String,
    /// Label.
    pub label: String,
    /// Type.
    #[serde(rename = "type")]
    pub item_type: ItemType,
    /// Required; a required item with no source is declared at sign-off 1.
    pub required: bool,
    /// Maximum length for `Text`; from the design, never a constant.
    pub length: Option<u32>,
    /// Precision for `Number` and `UnitCodelist` values.
    pub precision: Option<ItemPrecision>,
    /// Codelist of a `Codelist` item.
    pub codelist: Option<String>,
    /// Unit codelist of a `UnitCodelist` item.
    pub unit_codelist: Option<String>,
    /// `Date`: may carry `UN` for unknown day or month.
    pub unknown_parts: bool,
    /// Order.
    pub order: u32,
    /// Rule that derives this item, when the design declares one (the
    /// CDE-like format of docs/25 §2.8 carries `derived_by`; docs/05 §1.6.2
    /// does not list the field — IMPLEMENTATION_NOTES.md Q-19). A derived item
    /// has **no mapping** in a plan: it is written by the target's rule.
    pub derived_by: Option<String>,
}

/// A codelist of the design (docs/05 §1.6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Codelist {
    /// Name.
    pub name: String,
    /// Codes.
    pub codes: Vec<CodelistCode>,
}

/// One code of a codelist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodelistCode {
    /// The code; codelist items are written with the code, never the label.
    pub code: String,
    /// Human label.
    pub label: String,
    /// Order.
    pub order: u32,
}

/// A unit codelist of the design (docs/05 §1.6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitCodelist {
    /// Name.
    pub name: String,
    /// Units.
    pub units: Vec<CodelistCode>,
}

/// Kind of a rule of the SDS (docs/05 §1.6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleKind {
    /// Edit check.
    EditCheck,
    /// Derivation.
    Derivation,
    /// Anything else.
    Other,
}

/// A rule of the SDS (docs/05 §1.6.5). CRUCIBLE does not execute rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDef {
    /// Rule name.
    pub name: String,
    /// Kind.
    pub kind: RuleKind,
    /// Items read.
    pub reads: Vec<ItemPath>,
    /// Items written.
    pub writes: Vec<ItemPath>,
}

/// Path of an item in the design (docs/05 §1.6.2): names, no sequences.
///
/// It is serialised as the **five-element array** of docs/20 §11.6
/// (`reads: [["*", "*", "VS", "VS", "VSORRES_WEIGHT"]]`). A rule applies
/// within a subject's casebook, so the event group and the event are not
/// determined by the rule: `*` is the documented placeholder for "any".
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemPath(pub [String; 5]);

impl ItemPath {
    /// Builds a path from its five names.
    pub fn new(event_group: &str, event: &str, form: &str, item_group: &str, item: &str) -> Self {
        ItemPath([
            event_group.to_string(),
            event.to_string(),
            form.to_string(),
            item_group.to_string(),
            item.to_string(),
        ])
    }

    /// A path whose event group and event are `*`: the form, item group and
    /// item are what a rule names.
    pub fn of_item(form: &str, item_group: &str, item: &str) -> Self {
        ItemPath::new("*", "*", form, item_group, item)
    }

    /// Event group.
    pub fn event_group(&self) -> &str {
        &self.0[0]
    }
    /// Event.
    pub fn event(&self) -> &str {
        &self.0[1]
    }
    /// Form.
    pub fn form(&self) -> &str {
        &self.0[2]
    }
    /// Item group.
    pub fn item_group(&self) -> &str {
        &self.0[3]
    }
    /// Item.
    pub fn item(&self) -> &str {
        &self.0[4]
    }
}

/// Why the design refuses a mapping target (docs/04 §2.8, docs/05 §1.6.2-§1.6.4,
/// docs/15 test 79). A plan that maps onto such a target does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetRefusal {
    /// The form is not in the design of the declared casebook version.
    UnknownForm,
    /// The item group is not in that form.
    UnknownItemGroup,
    /// The item is not in that item group.
    UnknownItem,
    /// The item type is `Other`: not mappable (hard gate, like `Formula`).
    ItemTypeNotMappable,
    /// The item is derived by a rule of the design: it has no mapping.
    DerivedItem,
    /// The codelist is not in the design.
    UnknownCodelist,
    /// The code is not a code of that codelist.
    UnknownCodelistCode,
    /// The unit codelist is not in the design.
    UnknownUnitCodelist,
    /// The code is not a unit code of that unit codelist.
    UnknownUnitCode,
    /// `value_set_extension` against an EDC target: the path is a codelist
    /// extension inside a design change (docs/03 §2.1, docs/04 §2.14).
    ValueSetExtensionRefused,
}

impl TargetRefusal {
    /// Stable text of the refusal; it names the rule, never a value.
    pub const fn as_str(self) -> &'static str {
        match self {
            TargetRefusal::UnknownForm => "UNKNOWN_FORM",
            TargetRefusal::UnknownItemGroup => "UNKNOWN_ITEM_GROUP",
            TargetRefusal::UnknownItem => "UNKNOWN_ITEM",
            TargetRefusal::ItemTypeNotMappable => "ITEM_TYPE_NOT_MAPPABLE",
            TargetRefusal::DerivedItem => "DERIVED_ITEM",
            TargetRefusal::UnknownCodelist => "UNKNOWN_CODELIST",
            TargetRefusal::UnknownCodelistCode => "UNKNOWN_CODELIST_CODE",
            TargetRefusal::UnknownUnitCodelist => "UNKNOWN_UNIT_CODELIST",
            TargetRefusal::UnknownUnitCode => "UNKNOWN_UNIT_CODE",
            TargetRefusal::ValueSetExtensionRefused => "VALUE_SET_EXTENSION_REFUSED",
        }
    }

    /// The `reason_code` of docs/03 §5 the refusal maps to.
    pub const fn reason_code(self) -> ReasonCode {
        match self {
            TargetRefusal::UnknownForm
            | TargetRefusal::UnknownItemGroup
            | TargetRefusal::UnknownItem => ReasonCode::NoTargetItem,
            TargetRefusal::ItemTypeNotMappable | TargetRefusal::DerivedItem => {
                ReasonCode::ReadOnlyField
            }
            TargetRefusal::UnknownCodelist
            | TargetRefusal::UnknownCodelistCode
            | TargetRefusal::UnknownUnitCodelist
            | TargetRefusal::UnknownUnitCode
            | TargetRefusal::ValueSetExtensionRefused => ReasonCode::CodelistCodeUnknown,
        }
    }
}

impl fmt::Display for TargetRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Result of a target check: the element, or why the design refuses it.
pub type TargetCheck<T> = std::result::Result<T, TargetRefusal>;

/// Schema tag of the normalised contract source (docs/20 §11.6).
pub const CDE_SCHEMA: &str = "crucible.cde.v1";

impl StudyDesign {
    /// The **canonical CDE**: the design serialized in JCS with `capabilities`
    /// left out, since they are declared by the sink, and with the schema tag
    /// of the normalised file (docs/20 §11.6). The file written to disk is
    /// these bytes, so `contract_hash` can be recomputed from the file.
    pub fn canonical_cde(&self) -> Result<Vec<u8>> {
        jcs::jcs(&self.cde_value()?)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("canonical_cde"))
    }

    /// The normalised document as a JSON value (docs/20 §11.6).
    pub fn cde_value(&self) -> Result<serde_json::Value> {
        let mut value = jcs::to_value(self)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("canonical_cde"))?;
        if let serde_json::Value::Object(map) = &mut value {
            map.remove("capabilities");
            map.insert(
                "schema".to_string(),
                serde_json::Value::String(CDE_SCHEMA.to_string()),
            );
        }
        Ok(value)
    }

    /// `contract_hash = BLAKE3(canonical CDE ‖ SDS hash or empty ‖ api_version)`
    /// (docs/05 §1.6.1, docs/20 §11.6).
    pub fn contract_hash(&self, api_version: &str) -> Result<Hash> {
        let mut buf = self.canonical_cde()?;
        if let Some(hash) = &self.sds_hash {
            buf.extend_from_slice(hash.as_bytes());
        }
        buf.extend_from_slice(api_version.as_bytes());
        Ok(Hash::of(&buf))
    }

    /// `contract_full_hash = BLAKE3(JCS(design as read) ‖ SDS hash or empty ‖
    /// api_version)` (docs/20 §2, H-123).
    ///
    /// The **full** contract read in GATE 2: the whole design as the run read
    /// it, `capabilities` included, which the canonical CDE deliberately leaves
    /// out because the sink declares them. It is what makes the proposal
    /// reproducible from the plan's `inputs`; `contract_hash` stays the binding
    /// identity of the contract.
    pub fn contract_full_hash(&self, api_version: &str) -> Result<Hash> {
        let value = jcs::to_value(self).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("contract_full_hash")
        })?;
        let mut buf = jcs::jcs(&value).map_err(|_| {
            CrucibleError::new(ErrorCode::Internal).with_address("contract_full_hash")
        })?;
        if let Some(hash) = &self.sds_hash {
            buf.extend_from_slice(hash.as_bytes());
        }
        buf.extend_from_slice(api_version.as_bytes());
        Ok(Hash::of(&buf))
    }

    /// Finds an item by form, item group and item name.
    pub fn find_item(&self, form: &str, item_group: &str, item: &str) -> Option<&ItemDef> {
        self.forms
            .iter()
            .find(|f| f.name == form)?
            .item_groups
            .iter()
            .find(|g| g.name == item_group)?
            .items
            .iter()
            .find(|i| i.name == item)
    }

    /// `true` when the design declares the item as derived by a rule: a plan
    /// that maps onto it does not compile (docs/15 test 79, docs/05 §3.1).
    pub fn is_derived(&self, form: &str, item_group: &str, item: &str) -> bool {
        self.find_item(form, item_group, item)
            .is_some_and(|i| i.derived_by.is_some())
    }

    /// Number of items of the whole design.
    pub fn item_count(&self) -> usize {
        self.forms
            .iter()
            .flat_map(|f| f.item_groups.iter())
            .map(|g| g.items.len())
            .sum()
    }

    /// `true` when `code` is a code of codelist `name`.
    pub fn codelist_has_code(&self, name: &str, code: &str) -> bool {
        self.codelists
            .iter()
            .find(|c| c.name == name)
            .is_some_and(|c| c.codes.iter().any(|v| v.code == code))
    }

    /// `true` when `code` is a unit code of unit codelist `name`.
    pub fn unit_codelist_has_code(&self, name: &str, code: &str) -> bool {
        self.unit_codelists
            .iter()
            .find(|c| c.name == name)
            .is_some_and(|c| c.units.iter().any(|v| v.code == code))
    }

    /// The form, or [`TargetRefusal::UnknownForm`].
    pub fn check_form(&self, form: &str) -> TargetCheck<&FormDef> {
        self.forms
            .iter()
            .find(|f| f.name == form)
            .ok_or(TargetRefusal::UnknownForm)
    }

    /// The item group of a form, or the refusal that applies.
    pub fn check_item_group(&self, form: &str, item_group: &str) -> TargetCheck<&ItemGroupDef> {
        self.check_form(form)?
            .item_groups
            .iter()
            .find(|g| g.name == item_group)
            .ok_or(TargetRefusal::UnknownItemGroup)
    }

    /// The item a mapping targets, or the refusal that applies: an item that
    /// is not in the design, that is of type `Other` or that a rule derives
    /// cannot be a mapping target (docs/04 §2.8, docs/15 test 79).
    pub fn check_item_target(
        &self,
        form: &str,
        item_group: &str,
        item: &str,
    ) -> TargetCheck<&ItemDef> {
        let found = self
            .check_item_group(form, item_group)?
            .items
            .iter()
            .find(|i| i.name == item)
            .ok_or(TargetRefusal::UnknownItem)?;
        if !found.item_type.is_mappable() {
            return Err(TargetRefusal::ItemTypeNotMappable);
        }
        if found.derived_by.is_some() {
            return Err(TargetRefusal::DerivedItem);
        }
        Ok(found)
    }

    /// A code of a codelist of the design, or the refusal that applies.
    pub fn check_codelist_code(&self, codelist: &str, code: &str) -> TargetCheck<()> {
        let list = self
            .codelists
            .iter()
            .find(|c| c.name == codelist)
            .ok_or(TargetRefusal::UnknownCodelist)?;
        if list.codes.iter().any(|c| c.code == code) {
            Ok(())
        } else {
            Err(TargetRefusal::UnknownCodelistCode)
        }
    }

    /// A unit code of a unit codelist of the design, or the refusal.
    pub fn check_unit_code(&self, unit_codelist: &str, code: &str) -> TargetCheck<()> {
        let list = self
            .unit_codelists
            .iter()
            .find(|c| c.name == unit_codelist)
            .ok_or(TargetRefusal::UnknownUnitCodelist)?;
        if list.units.iter().any(|c| c.code == code) {
            Ok(())
        } else {
            Err(TargetRefusal::UnknownUnitCode)
        }
    }

    /// Whether the design allows a disposition of docs/03 §2.1. For an EDC
    /// design `value_set_extension` is refused: a missing code goes through a
    /// codelist extension inside a design change (docs/23 §3.3-§3.4).
    pub fn check_disposition(&self, disposition: Disposition) -> TargetCheck<()> {
        match disposition {
            Disposition::ValueSetExtension => Err(TargetRefusal::ValueSetExtensionRefused),
            _ => Ok(()),
        }
    }
}

/// The contract of the destination (docs/05 §1).
///
/// See the module documentation for the open point about its method set.
pub trait TargetContract {
    /// The production identity.
    fn identity_prod(&self) -> &Identity;
    /// The rehearsal identity, if any.
    fn identity_test(&self) -> Option<&Identity>;
    /// The study design, for the EDC sinks.
    fn design(&self) -> Option<&StudyDesign>;
    /// Objects, for every other sink.
    fn objects(&self) -> &[Object];
    /// Fields, for every other sink.
    fn fields(&self) -> &[Field];
    /// Relations, for every other sink.
    fn relations(&self) -> &[Relation];
    /// Capabilities of the target as a whole.
    fn capabilities(&self) -> &Capabilities;

    /// A contract has either a design or objects, never both (docs/05 §1).
    fn is_well_formed(&self) -> bool {
        self.design().is_some() != !self.objects().is_empty()
    }

    /// The binding hash (`contract_hash`).
    ///
    /// * EDC sinks: over the whole canonical design, plus the SDS hash and the
    ///   pinned API version (docs/05 §1.6.1).
    /// * Every other sink: only over the objects, fields, picklists and
    ///   relations **that the plan uses**, plus the pinned API version
    ///   (docs/05 §1.0). The used set is supplied by the caller.
    fn contract_hash(&self, used: &UsedContractParts) -> Result<Hash> {
        let api_version = self.identity_prod().api_version.clone().unwrap_or_default();
        if let Some(design) = self.design() {
            return design.contract_hash(&api_version);
        }
        let mut buf = Vec::new();
        for object in self.objects() {
            if used.objects.contains(&object.name) {
                let bytes = jcs::jcs_of(object).map_err(|_| {
                    CrucibleError::new(ErrorCode::Internal).with_address("contract_hash")
                })?;
                buf.extend_from_slice(&bytes);
            }
        }
        for field in self.fields() {
            if used
                .fields
                .contains(&format!("{}.{}", field.object, field.name))
            {
                let bytes = jcs::jcs_of(field).map_err(|_| {
                    CrucibleError::new(ErrorCode::Internal).with_address("contract_hash")
                })?;
                buf.extend_from_slice(&bytes);
            }
        }
        for relation in self.relations() {
            let key = format!("{}.{}", relation.from.object, relation.from.field);
            if used.fields.contains(&key) {
                let bytes = jcs::jcs_of(relation).map_err(|_| {
                    CrucibleError::new(ErrorCode::Internal).with_address("contract_hash")
                })?;
                buf.extend_from_slice(&bytes);
            }
        }
        buf.extend_from_slice(api_version.as_bytes());
        Ok(Hash::of(&buf))
    }
}

/// The parts of an object contract that a plan uses; the binding hash covers
/// only these (docs/05 §1.0).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsedContractParts {
    /// Object names.
    pub objects: Vec<String>,
    /// `object.field` names.
    pub fields: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(api_version: Option<&str>) -> Identity {
        Identity {
            kind: IdentityKind::Http,
            dsn: Some("https://example.invalid".to_string()),
            schema: None,
            api_version: api_version.map(str::to_string),
            remote_id: Some("vault-12345".to_string()),
            hosts: vec![Host {
                host: "example.invalid".to_string(),
                port: 443,
            }],
            extra: BTreeMap::new(),
        }
    }

    fn design() -> StudyDesign {
        StudyDesign {
            study: "XP-301".to_string(),
            casebook_version: "1".to_string(),
            cde_hash: Hash::of(b"cde"),
            sds_hash: Some(Hash::of(b"sds")),
            event_groups: vec![EventGroupDef {
                name: "WK08".to_string(),
                label: "Week 8".to_string(),
                repeating: false,
                max_repeats: None,
                order: 5,
                events: vec![EventDef {
                    name: "WK08".to_string(),
                    label: "Week 8".to_string(),
                    order: 1,
                    forms: vec!["VS".to_string()],
                }],
            }],
            forms: vec![FormDef {
                name: "VS".to_string(),
                label: "Vital Signs".to_string(),
                repeating: false,
                max_repeats: None,
                item_groups: vec![ItemGroupDef {
                    name: "VS".to_string(),
                    label: "Vital Signs".to_string(),
                    repeating: true,
                    max_repeats: None,
                    order: 1,
                    items: vec![
                        ItemDef {
                            name: "VSTIM".to_string(),
                            label: "Time".to_string(),
                            item_type: ItemType::Time,
                            required: false,
                            length: None,
                            precision: None,
                            codelist: None,
                            unit_codelist: None,
                            unknown_parts: false,
                            order: 2,
                            derived_by: None,
                        },
                        ItemDef {
                            name: "VSORRES_WEIGHT".to_string(),
                            label: "Weight".to_string(),
                            item_type: ItemType::UnitCodelist,
                            required: false,
                            length: None,
                            precision: Some(ItemPrecision {
                                digits: 4,
                                scale: 1,
                            }),
                            codelist: None,
                            unit_codelist: Some("UNIT_WEIGHT".to_string()),
                            unknown_parts: false,
                            order: 9,
                            derived_by: None,
                        },
                    ],
                }],
            }],
            codelists: vec![Codelist {
                name: "SEX".to_string(),
                codes: vec![
                    CodelistCode {
                        code: "M".to_string(),
                        label: "Male".to_string(),
                        order: 1,
                    },
                    CodelistCode {
                        code: "F".to_string(),
                        label: "Female".to_string(),
                        order: 2,
                    },
                ],
            }],
            unit_codelists: vec![UnitCodelist {
                name: "UNIT_WEIGHT".to_string(),
                units: vec![CodelistCode {
                    code: "KG".to_string(),
                    label: "kg".to_string(),
                    order: 1,
                }],
            }],
            rules: vec![],
            capabilities: Capabilities {
                mutable_value_sets: false,
                exposes_change_log: true,
                transactional_scope: TransactionalScope::PerBlock,
                aggregate_readback: false,
                readable_sample: true,
                lookup_by_field: true,
                deletes_recoverable: false,
                max_batch_records: None,
                max_filter_values: None,
            },
        }
    }

    #[test]
    fn canonical_cde_leaves_capabilities_out() {
        let bytes = design().canonical_cde().unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("capabilities"));
        assert!(text.contains("\"study\":\"XP-301\""));
        // The normalised file carries the schema tag of docs/20 §11.6.
        assert!(text.contains("\"schema\":\"crucible.cde.v1\""));
        // JCS: keys are sorted, so the tag is not first.
        assert!(text.starts_with('{'));
    }

    #[test]
    fn an_item_path_is_the_five_element_array_of_docs20() {
        let path = ItemPath::of_item("VS", "VS", "VSORRES_WEIGHT");
        let text = serde_json::to_string(&path).unwrap();
        assert_eq!(text, "[\"*\",\"*\",\"VS\",\"VS\",\"VSORRES_WEIGHT\"]");
        let back: ItemPath = serde_json::from_str(&text).unwrap();
        assert_eq!(back, path);
        assert_eq!(back.form(), "VS");
        assert_eq!(back.item(), "VSORRES_WEIGHT");
        assert_eq!(back.event_group(), "*");
    }

    #[test]
    fn the_design_refuses_targets_that_are_not_in_it() {
        let d = design();
        assert!(d.check_item_target("VS", "VS", "VSTIM").is_ok());
        assert_eq!(
            d.check_item_target("NOPE", "VS", "VSTIM"),
            Err(TargetRefusal::UnknownForm)
        );
        assert_eq!(
            d.check_item_target("VS", "NOPE", "VSTIM"),
            Err(TargetRefusal::UnknownItemGroup)
        );
        assert_eq!(
            d.check_item_target("VS", "VS", "NOPE"),
            Err(TargetRefusal::UnknownItem)
        );
        assert_eq!(
            d.check_codelist_code("SEX", "Male"),
            Err(TargetRefusal::UnknownCodelistCode)
        );
        assert_eq!(
            d.check_codelist_code("NOPE", "M"),
            Err(TargetRefusal::UnknownCodelist)
        );
        assert_eq!(
            d.check_unit_code("UNIT_WEIGHT", "kg"),
            Err(TargetRefusal::UnknownUnitCode)
        );
        assert_eq!(
            d.check_unit_code("NOPE", "KG"),
            Err(TargetRefusal::UnknownUnitCodelist)
        );
    }

    #[test]
    fn a_derived_item_and_an_other_item_are_not_mapping_targets() {
        let mut d = design();
        // The test design has no derived item: make one and check it.
        d.forms[0].item_groups[0].items[0].derived_by = Some("R01".to_string());
        let name = d.forms[0].item_groups[0].items[0].name.clone();
        assert_eq!(
            d.check_item_target("VS", "VS", &name),
            Err(TargetRefusal::DerivedItem)
        );
        assert!(d.is_derived("VS", "VS", &name));
        // An item of type `Other` is a hard gate too.
        d.forms[0].item_groups[0].items[1].item_type = ItemType::Other;
        let other = d.forms[0].item_groups[0].items[1].name.clone();
        assert_eq!(
            d.check_item_target("VS", "VS", &other),
            Err(TargetRefusal::ItemTypeNotMappable)
        );
    }

    #[test]
    fn value_set_extension_is_refused_for_an_edc_design() {
        let d = design();
        assert_eq!(
            d.check_disposition(Disposition::ValueSetExtension),
            Err(TargetRefusal::ValueSetExtensionRefused)
        );
        assert!(d.check_disposition(Disposition::Mapped).is_ok());
        assert!(d.check_disposition(Disposition::Dropped).is_ok());
        assert!(d.check_disposition(Disposition::Deferred).is_ok());
    }

    #[test]
    fn every_refusal_names_a_reason_code_of_the_taxonomy() {
        for refusal in [
            TargetRefusal::UnknownForm,
            TargetRefusal::UnknownItemGroup,
            TargetRefusal::UnknownItem,
            TargetRefusal::ItemTypeNotMappable,
            TargetRefusal::DerivedItem,
            TargetRefusal::UnknownCodelist,
            TargetRefusal::UnknownCodelistCode,
            TargetRefusal::UnknownUnitCodelist,
            TargetRefusal::UnknownUnitCode,
            TargetRefusal::ValueSetExtensionRefused,
        ] {
            assert!(!refusal.as_str().is_empty());
            // The mapping is total: every variant has a reason code.
            let _ = refusal.reason_code();
        }
        assert_eq!(
            TargetRefusal::UnknownItem.reason_code(),
            ReasonCode::NoTargetItem
        );
        assert_eq!(
            TargetRefusal::DerivedItem.reason_code(),
            ReasonCode::ReadOnlyField
        );
        assert_eq!(
            TargetRefusal::UnknownUnitCode.reason_code(),
            ReasonCode::CodelistCodeUnknown
        );
    }

    #[test]
    fn the_edc_common_capabilities_are_the_documented_ones() {
        let c = Capabilities::edc_common();
        assert!(!c.mutable_value_sets);
        assert!(c.exposes_change_log);
        assert_eq!(c.transactional_scope, TransactionalScope::PerBlock);
        assert!(!c.aggregate_readback);
        assert!(c.readable_sample);
        assert!(c.lookup_by_field);
        assert!(!c.deletes_recoverable);
        assert_eq!(c.max_batch_records, None);
    }

    #[test]
    fn contract_hash_binds_the_api_version_and_the_sds() {
        let base = design();
        let a = base.contract_hash("v26.2").unwrap();
        let b = base.contract_hash("v26.3").unwrap();
        assert_ne!(a, b);
        let mut without_sds = base.clone();
        without_sds.sds_hash = None;
        assert_ne!(a, without_sds.contract_hash("v26.2").unwrap());
    }

    /// The full contract hash covers what the canonical CDE leaves out: the
    /// capabilities the sink declares. Changing the design in any way changes
    /// one of the two hashes (docs/20 §2, H-123).
    #[test]
    fn contract_full_hash_covers_the_design_as_read() {
        let base = design();
        let full = base.contract_full_hash("v26.2").unwrap();
        assert_eq!(full, base.contract_full_hash("v26.2").unwrap());
        assert_ne!(full, base.contract_full_hash("v26.3").unwrap());
        // The binding hash leaves the capabilities out, the full hash does not.
        let mut other = base.clone();
        other.capabilities = Capabilities::edc_common();
        other.capabilities.mutable_value_sets = !base.capabilities.mutable_value_sets;
        assert_eq!(
            base.contract_hash("v26.2").unwrap(),
            other.contract_hash("v26.2").unwrap(),
            "the binding hash does not cover the capabilities"
        );
        assert_ne!(
            full,
            other.contract_full_hash("v26.2").unwrap(),
            "the full hash covers the capabilities"
        );
        // A changed item changes both.
        let mut item = base.clone();
        item.casebook_version = "2".to_string();
        assert_ne!(
            base.contract_hash("v26.2").unwrap(),
            item.contract_hash("v26.2").unwrap()
        );
        assert_ne!(full, item.contract_full_hash("v26.2").unwrap());
    }

    #[test]
    fn item_and_codelist_lookup() {
        let d = design();
        assert!(d.find_item("VS", "VS", "VSTIM").is_some());
        assert!(d.find_item("VS", "VS", "NOPE").is_none());
        assert!(d.codelist_has_code("SEX", "M"));
        assert!(!d.codelist_has_code("SEX", "Male"));
        assert!(d.unit_codelist_has_code("UNIT_WEIGHT", "KG"));
        assert!(!d.unit_codelist_has_code("UNIT_WEIGHT", "kg"));
    }

    #[test]
    fn unmappable_types_are_flagged() {
        assert!(!ItemType::Other.is_mappable());
        assert!(ItemType::Text.is_mappable());
        assert!(!FieldType::Formula.is_mappable());
        assert!(!FieldType::Lookup.is_mappable());
        assert!(!FieldType::System.is_mappable());
        assert!(FieldType::String.is_mappable());
    }

    #[test]
    fn upsert_needs_uniqueness_in_the_object() {
        let capabilities = Capabilities {
            mutable_value_sets: false,
            exposes_change_log: false,
            transactional_scope: TransactionalScope::PerBlock,
            aggregate_readback: false,
            readable_sample: true,
            lookup_by_field: true,
            deletes_recoverable: false,
            max_batch_records: Some(500),
            max_filter_values: None,
        };
        let unique = ObjectCapabilities {
            idempotency_field: Some("external_id__v".to_string()),
            idempotency_unique: true,
            idempotency_shared: false,
            supports_upsert: true,
            migration_mode: false,
            no_triggers: false,
            high_volume: false,
        };
        let mut not_unique = unique.clone();
        not_unique.idempotency_unique = false;
        assert!(capabilities.upsert_allowed(&unique));
        assert!(!capabilities.upsert_allowed(&not_unique));
    }

    #[test]
    fn identity_hash_changes_with_the_remote_id_read_from_the_target() {
        let a = identity(Some("v26.2"));
        let mut b = a.clone();
        b.remote_id = Some("vault-99999".to_string());
        assert_ne!(a.identity_hash().unwrap(), b.identity_hash().unwrap());
    }
}
