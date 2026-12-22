//! Ed25519 signing of artifacts and manifests (docs/01 §3.2, docs/14 §4.3).
//!
//! * Artifacts and the report are signed by **the tool** with its Ed25519 key:
//!   this proves the artifact did not change, **not** who approved it
//!   (docs/14 §1.3).
//! * The signing key is **not** in escrow (H-73): to verify, the public key,
//!   published out of band, is enough.
//! * Verification is `verify_strict` (docs/01 §3.2).
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-06).** docs/20 §0.1 fixes the
//! *hash* of an artifact (BLAKE3 of the JCS of the document without the
//! `signature` field) but not the payload that is signed. This implementation
//! signs `DOMAIN ‖ artifact_hash`, with a fixed domain string, so that a
//! signature can never be replayed against another kind of payload.

use crucible_core::b64;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use ed25519_dalek::Signer;
use std::fmt;

/// Domain separation of the signed payload.
pub const SIGNATURE_DOMAIN: &str = "crucible artifact signature v1";

/// An Ed25519 signature, serialized as base64url without padding.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature([u8; 64]);

impl Signature {
    /// The raw bytes.
    pub const fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

    /// Base64url without padding.
    pub fn to_text(&self) -> String {
        b64::base64url_nopad(&self.0)
    }

    /// Inverse of [`to_text`](Self::to_text).
    pub fn from_text(text: &str) -> Result<Signature> {
        let bytes = b64::base64url_nopad_decode(text).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("signature")
        })?;
        let array: [u8; 64] = bytes.try_into().map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("signature")
        })?;
        Ok(Signature(array))
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature({})", self.to_text())
    }
}

/// The installation's signing key.
///
/// It never leaves the engine host and is never written to a log.
pub struct SigningKey(ed25519_dalek::SigningKey);

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print key material.
        f.write_str("SigningKey(<redacted>)")
    }
}

impl SigningKey {
    /// Builds a key from 32 bytes of seed material.
    pub fn from_seed(seed: &[u8; 32]) -> SigningKey {
        SigningKey(ed25519_dalek::SigningKey::from_bytes(seed))
    }

    /// Derives a key from arbitrary material, deterministically (D2: no RNG).
    pub fn from_material(domain: &str, material: &[u8]) -> SigningKey {
        SigningKey::from_seed(&crucible_core::hash::derive_key(domain, material))
    }

    /// The public key.
    pub fn verifying_key(&self) -> VerifyingKey {
        VerifyingKey(self.0.verifying_key())
    }

    /// Signs `payload` with domain separation.
    pub fn sign(&self, payload: &[u8]) -> Signature {
        let mut message = Vec::with_capacity(SIGNATURE_DOMAIN.len() + 1 + payload.len());
        message.extend_from_slice(SIGNATURE_DOMAIN.as_bytes());
        message.push(0x00);
        message.extend_from_slice(payload);
        Signature(self.0.sign(&message).to_bytes())
    }
}

/// The public key of the installation.
#[derive(Clone)]
pub struct VerifyingKey(ed25519_dalek::VerifyingKey);

impl fmt::Debug for VerifyingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VerifyingKey({})", self.to_text())
    }
}

impl VerifyingKey {
    /// Base64url without padding of the 32 public bytes.
    pub fn to_text(&self) -> String {
        b64::base64url_nopad(self.0.as_bytes())
    }

    /// Inverse of [`to_text`](Self::to_text).
    pub fn from_text(text: &str) -> Result<VerifyingKey> {
        let bytes = b64::base64url_nopad_decode(text).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("public key")
        })?;
        let array: [u8; 32] = bytes.try_into().map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("public key")
        })?;
        ed25519_dalek::VerifyingKey::from_bytes(&array)
            .map(VerifyingKey)
            .map_err(|_| CrucibleError::new(ErrorCode::SchemaViolation).with_address("public key"))
    }

    /// `verify_strict` (docs/01 §3.2).
    pub fn verify_strict(&self, payload: &[u8], signature: &Signature) -> Result<()> {
        let mut message = Vec::with_capacity(SIGNATURE_DOMAIN.len() + 1 + payload.len());
        message.extend_from_slice(SIGNATURE_DOMAIN.as_bytes());
        message.push(0x00);
        message.extend_from_slice(payload);
        let signature = ed25519_dalek::Signature::from_bytes(&signature.0);
        self.0
            .verify_strict(&message, &signature)
            .map_err(|_| CrucibleError::new(ErrorCode::Crypto).with_address("signature"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SigningKey {
        SigningKey::from_material("crucible test signing key", b"phase-0")
    }

    #[test]
    fn sign_and_verify_round_trip() {
        let key = key();
        let public = key.verifying_key();
        let signature = key.sign(b"payload");
        assert!(public.verify_strict(b"payload", &signature).is_ok());
    }

    #[test]
    fn a_different_payload_does_not_verify() {
        let key = key();
        let public = key.verifying_key();
        let signature = key.sign(b"payload");
        assert!(public.verify_strict(b"other", &signature).is_err());
    }

    #[test]
    fn a_tampered_signature_does_not_verify() {
        let key = key();
        let public = key.verifying_key();
        let signature = key.sign(b"payload");
        let mut bytes = *signature.as_bytes();
        bytes[0] ^= 0x01;
        assert!(public.verify_strict(b"payload", &Signature(bytes)).is_err());
    }

    #[test]
    fn another_key_does_not_verify() {
        let signature = key().sign(b"payload");
        let other = SigningKey::from_material("crucible test signing key", b"other");
        assert!(other
            .verifying_key()
            .verify_strict(b"payload", &signature)
            .is_err());
    }

    #[test]
    fn keys_are_deterministic_and_never_printed() {
        let a = SigningKey::from_material("d", b"m");
        let b = SigningKey::from_material("d", b"m");
        assert_eq!(a.verifying_key().to_text(), b.verifying_key().to_text());
        assert_eq!(format!("{a:?}"), "SigningKey(<redacted>)");
    }

    #[test]
    fn signature_text_round_trips() {
        let signature = key().sign(b"payload");
        let text = signature.to_text();
        assert_eq!(Signature::from_text(&text).unwrap(), signature);
        assert!(Signature::from_text("nope").is_err());
    }

    #[test]
    fn public_key_text_round_trips() {
        let public = key().verifying_key();
        let text = public.to_text();
        assert_eq!(VerifyingKey::from_text(&text).unwrap().to_text(), text);
    }

    #[test]
    fn the_domain_separates_the_payload() {
        // The same bytes signed in another domain cannot be replayed here.
        let key = key();
        let signature = key.sign(b"payload");
        let public = key.verifying_key();
        assert!(public.verify_strict(b"payload", &signature).is_ok());
        // A signature over DOMAIN ‖ other cannot verify against payload.
        let mut message = Vec::new();
        message.extend_from_slice(b"another domain");
        message.push(0);
        message.extend_from_slice(b"payload");
        let forged = ed25519_dalek::Signature::from_bytes(&signature.as_bytes().clone());
        assert!(public.0.verify_strict(&message, &forged).is_err());
    }
}
