//! The contract of a CSV file, from its header (docs/05 §3).
//!
//! > Files | Parquet schema / CSV header / Excel types | **v1**
//!
//! A CSV header gives names and nothing else: every column is declared as
//! `String`, with no length, not required and not unique. The plan compiler
//! treats a value longer than the field's `max_length` as T5
//! `LENGTH_EXCEEDED`; with no length in the contract nothing is refused for
//! length, and the file sink writes what B holds.
//!
//! The **Parquet** schema adapter needs a Parquet reader and arrives with the
//! Parquet work of Phase 2; the **Excel** adapter arrives with the Excel
//! source of Phase 6 (IMPLEMENTATION_NOTES.md D-16).

use crucible_core::contract::{
    Capabilities, Field, FieldType, Identity, Object, ObjectCapabilities, ObjectKind,
};
use crucible_core::csv::{parse, CsvDialect};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use std::collections::BTreeSet;
use std::path::Path;

use crate::generic::GenericContract;
use crate::sinks::declaration;
use crucible_core::taxonomy::SinkKind;

fn err(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("file contract: {what}"))
}

/// A text field of a file contract: what a header can say and nothing more.
fn text_field(object: &str, name: &str) -> Field {
    Field {
        object: object.to_string(),
        name: name.to_string(),
        field_type: FieldType::String,
        max_length: None,
        precision: None,
        required: false,
        required_in_states: Vec::new(),
        applies_to_types: Vec::new(),
        read_only: false,
        server_managed: false,
        picklist: None,
        domain_class: None,
        reference: None,
        case_sensitive: true,
        // A CSV has no NULL: an empty field is the empty string, so the
        // target does not distinguish the two.
        distinguishes_empty: false,
        unique: false,
        decimal_scale: None,
        currency_field: None,
        tz_semantics: None,
    }
}

/// The contract of a CSV file whose header is `header`.
pub fn contract_from_csv_header(
    object: &str,
    header: &[String],
    identity: Identity,
) -> Result<GenericContract> {
    if object.is_empty() {
        return Err(err("an object without a name"));
    }
    if header.is_empty() {
        return Err(err("a header without columns"));
    }
    let mut seen = BTreeSet::new();
    let mut fields = Vec::with_capacity(header.len());
    for name in header {
        if name.is_empty() {
            return Err(err("a column without a name"));
        }
        if !seen.insert(name.clone()) {
            return Err(err("two columns with the same name"));
        }
        fields.push(text_field(object, name));
    }
    Ok(GenericContract {
        identity_prod: identity,
        identity_test: None,
        objects: vec![Object {
            name: object.to_string(),
            label: object.to_string(),
            kind: ObjectKind::Entity,
            record_types: Vec::new(),
            lifecycle: None,
            capabilities: ObjectCapabilities {
                idempotency_field: None,
                idempotency_unique: false,
                idempotency_shared: false,
                supports_upsert: false,
                migration_mode: false,
                no_triggers: false,
                high_volume: false,
            },
        }],
        fields,
        relations: Vec::new(),
        capabilities: declaration(SinkKind::SinkFile).capabilities.clone(),
    })
}

/// Reads the header of a CSV file and builds its contract.
///
/// Only the first record is read; a file whose header does not close within
/// the first mebibyte is refused rather than read whole.
pub fn contract_from_csv_file(
    path: &Path,
    object: &str,
    dialect: &CsvDialect,
    identity: Identity,
) -> Result<GenericContract> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|_| {
        CrucibleError::new(ErrorCode::Io)
            .with_address(format!("file contract: open {}", path.display()))
    })?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take(1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| {
            CrucibleError::new(ErrorCode::Io)
                .with_address(format!("file contract: read {}", path.display()))
        })?;
    let text = String::from_utf8(bytes).map_err(|_| err("the header is not UTF-8"))?;
    let records = parse(&text, dialect).map_err(|_| err("the header is not valid CSV"))?;
    let header = records
        .into_iter()
        .next()
        .ok_or_else(|| err("an empty file"))?;
    contract_from_csv_header(object, &header, identity)
}

/// The identity of a file destination (docs/05 §1.1).
pub fn file_identity(path: &Path) -> Identity {
    Identity {
        kind: crucible_core::contract::IdentityKind::File,
        dsn: Some(path.to_string_lossy().replace('\\', "/")),
        schema: None,
        api_version: None,
        remote_id: None,
        hosts: Vec::new(),
        extra: Default::default(),
    }
}

/// The capabilities a file destination declares (docs/05 §1.4).
pub fn file_capabilities() -> Capabilities {
    declaration(SinkKind::SinkFile).capabilities.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::contract::TargetContract;

    fn header() -> Vec<String> {
        vec![
            "USUBJID".to_string(),
            "VISIT".to_string(),
            "AEVAL".to_string(),
        ]
    }

    #[test]
    fn a_header_becomes_a_text_contract() {
        let contract =
            contract_from_csv_header("ae", &header(), file_identity(Path::new("out/ae.csv")))
                .unwrap();
        assert_eq!(contract.objects.len(), 1);
        assert_eq!(contract.fields.len(), 3);
        for field in &contract.fields {
            assert_eq!(field.field_type, FieldType::String);
            assert_eq!(field.max_length, None);
            assert!(!field.required);
            assert!(!field.unique);
            assert!(!field.distinguishes_empty);
            assert_eq!(field.object, "ae");
        }
        assert!(contract.is_well_formed());
        assert!(!contract.capabilities.mutable_value_sets);
        assert!(!contract.capabilities.aggregate_readback);
    }

    #[test]
    fn a_duplicate_or_empty_column_is_refused() {
        let duplicated = vec!["A".to_string(), "A".to_string()];
        assert!(
            contract_from_csv_header("t", &duplicated, file_identity(Path::new("t.csv"))).is_err()
        );
        let empty = vec!["A".to_string(), String::new()];
        assert!(contract_from_csv_header("t", &empty, file_identity(Path::new("t.csv"))).is_err());
        assert!(contract_from_csv_header("t", &[], file_identity(Path::new("t.csv"))).is_err());
        assert!(
            contract_from_csv_header("", &header(), file_identity(Path::new("t.csv"))).is_err()
        );
    }

    #[test]
    fn the_identity_of_a_file_is_a_path_and_no_host() {
        let identity = file_identity(Path::new(r"C:\data\out\ae.csv"));
        assert_eq!(identity.kind, crucible_core::contract::IdentityKind::File);
        assert_eq!(identity.dsn.as_deref(), Some("C:/data/out/ae.csv"));
        assert!(identity.hosts.is_empty());
        assert_eq!(identity.remote_id, None);
    }
}
