//! The generic object contract, declared in JSON (docs/05 §3, §3.2).
//!
//! > **The generic adapter is the wildcard.** It lets the tool work with any
//! > target that someone can describe in a JSON file, even if there is no
//! > native adapter.
//!
//! The file has the keys of the example of docs/05 §3.2:
//!
//! ```json
//! {
//!   "identity_prod": { "kind": "Http", "dsn": "https://example.invalid", "api_version": "v26.2",
//!                      "hosts": [ { "host": "example.invalid", "port": 443 } ] },
//!   "identity_test": null,
//!   "objects":  [ { "name": "example_object__c", "label": "Example object", "kind": "Entity",
//!                   "record_types": [ { "name": "base__v", "label": "Base", "default": true } ],
//!                   "lifecycle": null,
//!                   "capabilities": { "idempotency_field": "external_id__v",
//!                                     "idempotency_unique": true, "idempotency_shared": false,
//!                                     "supports_upsert": true, "migration_mode": false,
//!                                     "no_triggers": false, "high_volume": false } } ],
//!   "fields":   [ { "object": "example_object__c", "name": "external_id__v", "type": "String",
//!                   "max_length": 64, "required": true, "unique": true } ],
//!   "relations": [],
//!   "capabilities": { "mutable_value_sets": false, "exposes_change_log": false,
//!                     "transactional_scope": "PerBlock", "aggregate_readback": true,
//!                     "readable_sample": true, "lookup_by_field": true,
//!                     "deletes_recoverable": false, "max_batch_records": null,
//!                     "max_filter_values": null }
//! }
//! ```
//!
//! **Enum names.** The JSON uses the names of the type definitions of
//! docs/05 §1.1-§1.4 (`File`, `Sql`, `Http`, `Entity`, `Document`,
//! `PerBlock`, `String`, `Picklist`, …), not the lowercase spellings of the
//! YAML example of §3.2 (IMPLEMENTATION_NOTES.md Q-21).
//!
//! **Strictness.** A key the structures do not define is a reader error: the
//! check is made by re-serialising what was parsed and comparing the key sets,
//! so it cannot drift from the structures.
//!
//! **YAML is not accepted in v1**: `docs/14` §10 lists no YAML parser, and the
//! plan's own inventory is the limit on dependencies (IMPLEMENTATION_NOTES.md
//! D-15).

use crucible_core::contract::{
    Capabilities, Field, Identity, Object, Relation, TargetContract, UsedContractParts,
};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The generic contract as declared in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericContract {
    /// The production identity.
    pub identity_prod: Identity,
    /// The rehearsal identity, when the target has one.
    #[serde(default)]
    pub identity_test: Option<Identity>,
    /// Objects.
    #[serde(default)]
    pub objects: Vec<Object>,
    /// Fields.
    #[serde(default)]
    pub fields: Vec<Field>,
    /// Relations.
    #[serde(default)]
    pub relations: Vec<Relation>,
    /// Capabilities of the target as a whole.
    pub capabilities: Capabilities,
}

fn err(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("contract: {what}"))
}

/// Parses a generic contract from JSON text.
pub fn from_json(text: &str) -> Result<GenericContract> {
    let value: Value = serde_json::from_str(text).map_err(|_| err("not JSON"))?;
    from_value(&value)
}

/// Parses a generic contract from a JSON value, refusing unknown keys.
pub fn from_value(value: &Value) -> Result<GenericContract> {
    let contract: GenericContract = serde_json::from_value(value.clone())
        .map_err(|_| err("the document does not match the contract shape"))?;
    let parsed =
        serde_json::to_value(&contract).map_err(|_| err("the contract is not serialisable"))?;
    check_keys(value, &parsed, "")?;
    check_references(&contract)?;
    Ok(contract)
}

/// Every key of `input` must exist in `parsed` at the same place.
fn check_keys(input: &Value, parsed: &Value, path: &str) -> Result<()> {
    match (input, parsed) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in a {
                let Some(other) = b.get(key) else {
                    return Err(err(&format!("unknown key `{key}` at {path}")));
                };
                check_keys(value, other, &format!("{path}.{key}"))?;
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(b)) => {
            for (index, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                check_keys(x, y, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// What the contract itself must be consistent about (docs/05 §1.0, §1.2).
fn check_references(contract: &GenericContract) -> Result<()> {
    let mut names = std::collections::BTreeSet::new();
    for object in &contract.objects {
        if object.name.is_empty() {
            return Err(err("an object without a name"));
        }
        if !names.insert(object.name.clone()) {
            return Err(err("two objects with the same name"));
        }
    }
    for field in &contract.fields {
        if !names.contains(&field.object) {
            return Err(err("a field whose object is not in the contract"));
        }
        if field.name.is_empty() {
            return Err(err("a field without a name"));
        }
    }
    for relation in &contract.relations {
        if !names.contains(&relation.from.object) || !names.contains(&relation.to.object) {
            return Err(err("a relation whose object is not in the contract"));
        }
    }
    // The idempotency field of an object must exist, be unique and hold at
    // most 255 characters (docs/05 §1.0, H-214).
    for object in &contract.objects {
        let Some(field_name) = &object.capabilities.idempotency_field else {
            continue;
        };
        let Some(field) = contract
            .fields
            .iter()
            .find(|f| f.object == object.name && &f.name == field_name)
        else {
            return Err(err(
                "an idempotency field that is not in the contract snapshot",
            ));
        };
        if !field.unique {
            return Err(err("an idempotency field that is not unique"));
        }
        if field.max_length.is_some_and(|length| length > 255) {
            return Err(err("an idempotency field longer than 255 characters"));
        }
    }
    Ok(())
}

impl TargetContract for GenericContract {
    fn identity_prod(&self) -> &Identity {
        &self.identity_prod
    }

    fn identity_test(&self) -> Option<&Identity> {
        self.identity_test.as_ref()
    }

    fn design(&self) -> Option<&crucible_core::contract::StudyDesign> {
        None
    }

    fn objects(&self) -> &[Object] {
        &self.objects
    }

    fn fields(&self) -> &[Field] {
        &self.fields
    }

    fn relations(&self) -> &[Relation] {
        &self.relations
    }

    fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }
}

/// The binding hash of an object contract over the parts a plan uses
/// (docs/05 §1.0); the trait's default implementation is exactly that, so this
/// is only a convenience with the used set spelled out.
pub fn binding_hash(contract: &GenericContract, used: &UsedContractParts) -> Result<Hash> {
    contract.contract_hash(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"{
      "identity_prod": { "kind": "Http", "dsn": "https://example.invalid", "schema": null,
                         "api_version": "v26.2", "remote_id": null,
                         "hosts": [ { "host": "example.invalid", "port": 443 },
                                    { "host": "login.invalid", "port": 443 } ],
                         "extra": {} },
      "identity_test": null,
      "objects": [
        { "name": "example_object__c", "label": "Example object", "kind": "Entity",
          "record_types": [ { "name": "base__v", "label": "Base", "default": true } ],
          "lifecycle": null,
          "capabilities": { "idempotency_field": "external_id__v", "idempotency_unique": true,
                            "idempotency_shared": false, "supports_upsert": true,
                            "migration_mode": false, "no_triggers": false, "high_volume": false } }
      ],
      "fields": [
        { "object": "example_object__c", "name": "external_id__v", "type": "String",
          "max_length": 64, "precision": null, "required": true, "required_in_states": [],
          "applies_to_types": [], "read_only": false, "server_managed": false, "picklist": null,
          "domain_class": null, "reference": null, "case_sensitive": true,
          "distinguishes_empty": false, "unique": true, "decimal_scale": null,
          "currency_field": null, "tz_semantics": null },
        { "object": "example_object__c", "name": "status__c", "type": "Picklist",
          "max_length": null, "precision": null, "required": false, "required_in_states": [],
          "applies_to_types": [], "read_only": false, "server_managed": false,
          "picklist": { "name": "status__c",
                        "values": [ { "name": "active__c", "label": "Active", "active": true } ],
                        "controlling_field": null, "dependencies": [] },
          "domain_class": null, "reference": null, "case_sensitive": true,
          "distinguishes_empty": false, "unique": false, "decimal_scale": null,
          "currency_field": null, "tz_semantics": null }
      ],
      "relations": [],
      "capabilities": { "mutable_value_sets": false, "exposes_change_log": false,
                        "transactional_scope": "PerBlock", "aggregate_readback": true,
                        "readable_sample": true, "lookup_by_field": true,
                        "deletes_recoverable": false, "max_batch_records": null,
                        "max_filter_values": null }
    }"#;

    #[test]
    fn the_example_of_docs05_reads() {
        let contract = from_json(EXAMPLE).unwrap();
        assert_eq!(contract.objects.len(), 1);
        assert_eq!(contract.fields.len(), 2);
        assert!(contract.is_well_formed());
        assert!(contract.design().is_none());
        assert_eq!(contract.identity_prod().hosts.len(), 2);
        assert_eq!(
            contract.identity_prod().api_version.as_deref(),
            Some("v26.2")
        );
        // Picklist values are mapped by name, never by label (docs/05 §1.2).
        let status = contract
            .fields
            .iter()
            .find(|f| f.name == "status__c")
            .unwrap();
        let picklist = status.picklist.as_ref().unwrap();
        assert_eq!(picklist.values[0].name, "active__c");
    }

    #[test]
    fn an_unknown_key_is_a_reader_error() {
        let text = EXAMPLE.replace(
            "\"identity_test\": null,",
            "\"identity_test\": null, \"extra_top\": 1,",
        );
        let err = from_json(&text).unwrap_err();
        assert_eq!(err.code, ErrorCode::SchemaViolation);
        assert!(err.address.unwrap().contains("extra_top"));

        let text = EXAMPLE.replace("\"case_sensitive\": true,\n          \"distinguishes_empty\": false, \"unique\": true",
            "\"case_sensitive\": true, \"not_a_field\": 1,\n          \"distinguishes_empty\": false, \"unique\": true");
        let err = from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("not_a_field"));
    }

    #[test]
    fn an_unknown_enum_value_is_a_reader_error() {
        let text = EXAMPLE.replace("\"kind\": \"Entity\"", "\"kind\": \"Documentx\"");
        assert!(from_json(&text).is_err());
        let text = EXAMPLE.replace("\"type\": \"String\"", "\"type\": \"Text\"");
        assert!(from_json(&text).is_err());
    }

    #[test]
    fn the_idempotency_field_must_exist_be_unique_and_be_short() {
        // Missing from the snapshot.
        let text = EXAMPLE.replace(
            "\"name\": \"external_id__v\", \"type\": \"String\"",
            "\"name\": \"other__v\", \"type\": \"String\"",
        );
        let err = from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("idempotency field"));

        // Not unique.
        let text = EXAMPLE.replace("\"unique\": true", "\"unique\": false");
        let err = from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("not unique"));

        // Longer than 255 characters.
        let text = EXAMPLE.replace("\"max_length\": 64", "\"max_length\": 256");
        let err = from_json(&text).unwrap_err();
        assert!(err.address.unwrap().contains("255"));
    }

    #[test]
    fn a_field_of_an_object_that_is_not_declared_is_refused() {
        let text = EXAMPLE.replace(
            "\"object\": \"example_object__c\", \"name\": \"status__c\"",
            "\"object\": \"nope__c\", \"name\": \"status__c\"",
        );
        let err = from_json(&text).unwrap_err();
        assert!(err
            .address
            .unwrap()
            .contains("object is not in the contract"));
    }

    #[test]
    fn the_binding_hash_covers_only_what_the_plan_uses() {
        let contract = from_json(EXAMPLE).unwrap();
        let used = UsedContractParts {
            objects: vec!["example_object__c".to_string()],
            fields: vec![
                "example_object__c.external_id__v".to_string(),
                "example_object__c.status__c".to_string(),
            ],
        };
        let with_both = binding_hash(&contract, &used).unwrap();
        let only_one = UsedContractParts {
            objects: vec!["example_object__c".to_string()],
            fields: vec!["example_object__c.external_id__v".to_string()],
        };
        let with_one = binding_hash(&contract, &only_one).unwrap();
        assert_ne!(with_both, with_one);
        // The API version is part of the hash (H-203).
        let mut other = contract.clone();
        other.identity_prod.api_version = Some("v26.3".to_string());
        assert_ne!(with_both, binding_hash(&other, &used).unwrap());
    }
}
