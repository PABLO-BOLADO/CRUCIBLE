//! Manifests: seal and verify (docs/01 §3.2, docs/20 §0.1).
//!
//! > An artifact's hash is the `BLAKE3` of the JCS of the document **without**
//! > the `signature` field (docs/20 §0.1).
//!
//! A sealed document is the document plus its `signature`; the hash covers the
//! document without it, and the signature covers the hash (see [`crate::sign`]
//! for the signed payload).

use crate::sign::{Signature, SigningKey, VerifyingKey};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::jcs;
use serde_json::Value;

/// A document with its signature, as written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    /// The document, without the `signature` field.
    pub document: Value,
    /// The signature over the artifact hash.
    pub signature: Signature,
    /// The artifact hash the signature covers.
    pub artifact_hash: Hash,
}

impl Sealed {
    /// The document as it is written: the document plus its `signature`.
    pub fn to_value(&self) -> Result<Value> {
        let mut value = self.document.clone();
        if let Value::Object(map) = &mut value {
            map.insert(
                "signature".to_string(),
                Value::String(self.signature.to_text()),
            );
        }
        Ok(value)
    }

    /// Canonical bytes of the written form.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        jcs::jcs(&self.to_value()?)
            .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("sealed document"))
    }
}

/// `artifact_hash = BLAKE3(JCS(document without "signature"))` (docs/20 §0.1).
pub fn artifact_hash(document: &Value) -> Result<Hash> {
    let mut without = document.clone();
    if let Value::Object(map) = &mut without {
        map.remove("signature");
    }
    let bytes = jcs::jcs(&without)
        .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("artifact hash"))?;
    Ok(Hash::of(&bytes))
}

/// Seals a document: computes its hash and signs it.
pub fn seal(document: Value, key: &SigningKey) -> Result<Sealed> {
    let hash = artifact_hash(&document)?;
    let signature = key.sign(hash.as_bytes());
    Ok(Sealed {
        document,
        signature,
        artifact_hash: hash,
    })
}

/// Verifies a sealed document against a public key.
pub fn verify(sealed: &Sealed, key: &VerifyingKey) -> Result<()> {
    let hash = artifact_hash(&sealed.document)?;
    if hash != sealed.artifact_hash {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("artifact hash does not match the document"));
    }
    key.verify_strict(hash.as_bytes(), &sealed.signature)
}

/// Reads a sealed document from its written form.
pub fn from_value(value: &Value) -> Result<Sealed> {
    let mut document = value.clone();
    let signature_text = match &mut document {
        Value::Object(map) => map.remove("signature"),
        _ => None,
    };
    let signature_text = signature_text
        .and_then(|v| v.as_str().map(str::to_string))
        .ok_or_else(|| CrucibleError::new(ErrorCode::SchemaViolation).with_address("signature"))?;
    let signature = Signature::from_text(&signature_text)?;
    let hash = artifact_hash(&document)?;
    Ok(Sealed {
        document,
        signature,
        artifact_hash: hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key() -> SigningKey {
        SigningKey::from_material("crucible test signing key", b"phase-0")
    }

    #[test]
    fn the_hash_ignores_the_signature_field() {
        let without = json!({ "schema": "crucible.run_manifest.v1", "rows": 3 });
        let mut with = without.clone();
        with.as_object_mut()
            .unwrap()
            .insert("signature".to_string(), json!("whatever"));
        assert_eq!(
            artifact_hash(&without).unwrap(),
            artifact_hash(&with).unwrap()
        );
    }

    #[test]
    fn seal_and_verify_round_trip() {
        let document = json!({ "schema": "crucible.run_manifest.v1", "rows": 3 });
        let sealed = seal(document.clone(), &key()).unwrap();
        assert!(verify(&sealed, &key().verifying_key()).is_ok());
        assert_eq!(sealed.document, document);
    }

    #[test]
    fn a_changed_document_does_not_verify() {
        let sealed = seal(json!({ "rows": 3 }), &key()).unwrap();
        let mut tampered = sealed.clone();
        tampered.document = json!({ "rows": 4 });
        assert!(verify(&tampered, &key().verifying_key()).is_err());
    }

    #[test]
    fn another_key_does_not_verify() {
        let sealed = seal(json!({ "rows": 3 }), &key()).unwrap();
        let other = SigningKey::from_material("crucible test signing key", b"other");
        assert!(verify(&sealed, &other.verifying_key()).is_err());
    }

    #[test]
    fn the_written_form_round_trips() {
        let sealed = seal(json!({ "rows": 3 }), &key()).unwrap();
        let value = sealed.to_value().unwrap();
        assert!(value.get("signature").is_some());
        let read = from_value(&value).unwrap();
        assert_eq!(read, sealed);
        assert!(verify(&read, &key().verifying_key()).is_ok());
    }

    #[test]
    fn a_document_without_a_signature_is_refused() {
        assert!(from_value(&json!({ "rows": 3 })).is_err());
    }

    #[test]
    fn floats_and_non_ascii_keys_are_refused() {
        assert!(artifact_hash(&json!({ "x": 1.5 })).is_err());
        assert!(artifact_hash(&json!({ "á": 1 })).is_err());
    }
}
