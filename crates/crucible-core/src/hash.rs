//! Keyed BLAKE3 and the digest type (docs/02 §A.6-A.7, docs/20 §0).
//!
//! * Every **data** digest is keyed: `BLAKE3_keyed(K_derived, bytes)` where
//!   `K_derived = derive_key(<domain>, K)`. A plain digest of a low-entropy
//!   field (`SEX ∈ {M, F, U}`) can be inverted by enumeration (D6).
//! * Chain, Merkle and artifact hashes are **plain** BLAKE3: they are verified
//!   without `K` (docs/20 §1.2.1, §0.1).
//!
//! The four key domains are fixed strings (docs/02 §A.6, §A.7.1, §A.9,
//! docs/04 §5.3); a RAW digest can never match an INTERP digest.

use crate::b64;
use std::fmt;

/// Domain of the RAW layer digests.
pub const DOMAIN_RAW: &str = "crucible raw v1";
/// Domain of the INTERP layer digests.
pub const DOMAIN_INTERP: &str = "crucible interp v1";
/// Domain of `key_hash` (docs/02 §A.9).
pub const DOMAIN_KEYMAP: &str = "crucible keymap v1";
/// Domain of the idempotency key (docs/04 §5.3).
pub const DOMAIN_IDEMPOTENCY: &str = "crucible idempotency v1";
/// Prefix that binds the first event of a chain (docs/20 §1.2.2).
pub const CHAIN_BINDING: &str = "crucible chain v1";
/// Domain of the key-check value used by GATE 0 #5.
pub const DOMAIN_KEY_CHECK: &str = "crucible key check v1";

/// A 32-byte BLAKE3 digest.
///
/// The textual form is `b3:<base64url without padding>` (docs/20 §0); the
/// short code of docs/10 §0 is the first 12 hexadecimal characters.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hash([u8; 32]);

impl Hash {
    /// Wraps 32 raw bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Hash(bytes)
    }

    /// The raw digest bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Plain BLAKE3 of `data` (no key): chains, Merkle nodes, artifacts.
    pub fn of(data: &[u8]) -> Hash {
        Hash(*blake3::hash(data).as_bytes())
    }

    /// Keyed BLAKE3 of `data` (docs/02 §A.6).
    pub fn keyed(key: &[u8; 32], data: &[u8]) -> Hash {
        Hash(*blake3::keyed_hash(key, data).as_bytes())
    }

    /// `b3:<base64url without padding>`.
    pub fn to_b3(&self) -> String {
        format!("b3:{}", b64::base64url_nopad(&self.0))
    }

    /// Parses `b3:<base64url without padding>`.
    pub fn from_b3(text: &str) -> Result<Hash, crate::error::CrucibleError> {
        let rest = text.strip_prefix("b3:").ok_or_else(|| {
            crate::error::CrucibleError::new(crate::error::ErrorCode::SchemaViolation)
                .with_address("digest")
        })?;
        let bytes = b64::base64url_nopad_decode(rest).map_err(|_| {
            crate::error::CrucibleError::new(crate::error::ErrorCode::SchemaViolation)
                .with_address("digest")
        })?;
        let array: [u8; 32] = bytes.try_into().map_err(|_| {
            crate::error::CrucibleError::new(crate::error::ErrorCode::SchemaViolation)
                .with_address("digest")
        })?;
        Ok(Hash(array))
    }

    /// Lowercase hexadecimal, 64 characters.
    pub fn to_hex(&self) -> String {
        b64::hex_lower(&self.0)
    }

    /// The 12-character short code of docs/10 §0 (first 12 hex characters).
    pub fn short_code(&self) -> String {
        self.to_hex()[..12].to_string()
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash({})", self.to_b3())
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_b3())
    }
}

impl serde::Serialize for Hash {
    /// Serialized as `b3:<base64url without padding>` (docs/20 §0).
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_b3())
    }
}

impl<'de> serde::Deserialize<'de> for Hash {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Hash::from_b3(&text)
            .map_err(|_| serde::de::Error::custom("digest must be b3:<base64url without padding>"))
    }
}

/// Derives a 32-byte key for a domain from key material `k` (docs/02 §A.6).
pub fn derive_key(domain: &str, key_material: &[u8]) -> [u8; 32] {
    blake3::derive_key(domain, key_material)
}

/// A streaming **plain** BLAKE3 hasher, for artifacts that are hashed without
/// being held in memory (a package file of gigabytes).
///
/// Plain, not keyed: file-level integrity digests are verified without `K`
/// (docs/20 §10.3), unlike the digests of cells (docs/02 §A.6).
#[derive(Debug, Clone)]
pub struct PlainHasher(blake3::Hasher);

impl PlainHasher {
    /// A new hasher.
    pub fn new() -> PlainHasher {
        PlainHasher(blake3::Hasher::new())
    }

    /// Feeds bytes.
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    /// The digest of everything fed so far.
    pub fn finish(self) -> Hash {
        Hash(*self.0.finalize().as_bytes())
    }
}

impl Default for PlainHasher {
    fn default() -> Self {
        PlainHasher::new()
    }
}

/// A project digest key `K` with its four derived domains (docs/02 §A.7.1).
///
/// `K` is 32 bytes, one per project, and cannot be rotated (H-175). This type
/// exists so that no caller can accidentally use the RAW domain for an INTERP
/// digest.
#[derive(Clone)]
pub struct DigestKeys {
    raw: [u8; 32],
    interp: [u8; 32],
    keymap: [u8; 32],
    idempotency: [u8; 32],
}

impl fmt::Debug for DigestKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print key material.
        f.write_str("DigestKeys(<redacted>)")
    }
}

impl DigestKeys {
    /// Derives every domain from `k`.
    pub fn from_project_key(k: &[u8; 32]) -> Self {
        DigestKeys {
            raw: derive_key(DOMAIN_RAW, k),
            interp: derive_key(DOMAIN_INTERP, k),
            keymap: derive_key(DOMAIN_KEYMAP, k),
            idempotency: derive_key(DOMAIN_IDEMPOTENCY, k),
        }
    }

    /// Derives the cell and keymap domains from the project key `k`, and takes
    /// the idempotency domain from `k_idem`, the key of the project's
    /// `idempotency_domain` (docs/02 §A.7, H-175).
    ///
    /// `K_idem` belongs to the **domain** (study × target vault), not to the
    /// project: a second wave or a re-done project of the same domain must
    /// upsert the same records in V instead of duplicating them.
    pub fn from_project_and_domain_key(k: &[u8; 32], k_idem: &[u8; 32]) -> Self {
        DigestKeys {
            raw: derive_key(DOMAIN_RAW, k),
            interp: derive_key(DOMAIN_INTERP, k),
            keymap: derive_key(DOMAIN_KEYMAP, k),
            idempotency: *k_idem,
        }
    }

    /// The idempotency key this set of domains uses.
    pub fn idempotency_key(&self) -> [u8; 32] {
        self.idempotency
    }

    /// Digest of a RAW-encoded cell.
    pub fn cell_digest_raw(&self, canonical_bytes: &[u8]) -> Hash {
        Hash::keyed(&self.raw, canonical_bytes)
    }

    /// Digest of an INTERP-encoded cell.
    pub fn cell_digest_interp(&self, canonical_bytes: &[u8]) -> Hash {
        Hash::keyed(&self.interp, canonical_bytes)
    }

    /// `row_digest(r) = BLAKE3_keyed(K, n_cols(u32 BE) ‖ cell_digest(c1) ‖ …)`
    /// (docs/02 §A.6), in `col_ordinal` order.
    pub fn row_digest(&self, layer: Layer, cell_digests: &[Hash]) -> Hash {
        let mut buf = Vec::with_capacity(4 + cell_digests.len() * 32);
        buf.extend_from_slice(&(cell_digests.len() as u32).to_be_bytes());
        for digest in cell_digests {
            buf.extend_from_slice(digest.as_bytes());
        }
        self.digest_layer(layer, &buf)
    }

    /// `col_block_digest(j,b) = BLAKE3_keyed(K, n_rows(u64 BE) ‖ cell_digest…)`
    /// (docs/02 §A.6), in ascending `row_ordinal`.
    pub fn col_block_digest(&self, layer: Layer, cell_digests: &[Hash]) -> Hash {
        let mut buf = Vec::with_capacity(8 + cell_digests.len() * 32);
        buf.extend_from_slice(&(cell_digests.len() as u64).to_be_bytes());
        for digest in cell_digests {
            buf.extend_from_slice(digest.as_bytes());
        }
        self.digest_layer(layer, &buf)
    }

    /// `key_hash = BLAKE3_keyed(K_keymap, composite_key)` (docs/02 §A.9).
    pub fn key_hash(&self, composite_key: &[u8]) -> Hash {
        Hash::keyed(&self.keymap, composite_key)
    }

    /// Keyed digest in the idempotency domain (docs/04 §5.3).
    pub fn idempotency_digest(&self, payload: &[u8]) -> Hash {
        Hash::keyed(&self.idempotency, payload)
    }

    /// Key-check value: proves that `K` unwrapped correctly (GATE 0 #5).
    pub fn key_check_value(k: &[u8; 32]) -> Hash {
        Hash::keyed(&derive_key(DOMAIN_KEY_CHECK, k), b"crucible")
    }

    fn digest_layer(&self, layer: Layer, data: &[u8]) -> Hash {
        match layer {
            Layer::Raw => Hash::keyed(&self.raw, data),
            Layer::Interp => Hash::keyed(&self.interp, data),
        }
    }
}

/// The two canonical layers (docs/02 §A.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Lossless, independent of the rulepack: what was in A.
    Raw,
    /// Interpreted: what the value means in the destination.
    Interp,
}

/// The fixed test key of `tests/vectors/digest.jsonl`: `000102…1f`.
pub const TEST_KEY: [u8; 32] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blake3_matches_the_official_empty_input_vector() {
        // BLAKE3 of the empty input, from the reference implementation.
        assert_eq!(
            Hash::of(b"").to_hex(),
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
    }

    #[test]
    fn raw_and_interp_domains_never_collide() {
        let keys = DigestKeys::from_project_key(&TEST_KEY);
        let raw = keys.cell_digest_raw(b"x");
        let interp = keys.cell_digest_interp(b"x");
        assert_ne!(raw, interp);
    }

    #[test]
    fn b3_round_trips_and_short_code_is_twelve_hex() {
        let hash = Hash::of(b"crucible");
        let text = hash.to_b3();
        assert!(text.starts_with("b3:"));
        assert_eq!(Hash::from_b3(&text).unwrap(), hash);
        assert_eq!(hash.short_code().len(), 12);
        assert!(hash.to_hex().starts_with(&hash.short_code()));
    }

    #[test]
    fn derived_domains_are_distinct() {
        let k = &TEST_KEY;
        assert_ne!(derive_key(DOMAIN_RAW, k), derive_key(DOMAIN_INTERP, k));
        assert_ne!(derive_key(DOMAIN_RAW, k), derive_key(DOMAIN_KEYMAP, k));
        assert_ne!(
            derive_key(DOMAIN_KEYMAP, k),
            derive_key(DOMAIN_IDEMPOTENCY, k)
        );
    }

    #[test]
    fn two_projects_of_one_domain_share_the_idempotency_key() {
        // docs/02 §A.7, H-175: `K_idem` belongs to the domain, so a second
        // project of the same domain upserts the same records.
        let first = DigestKeys::from_project_and_domain_key(&[1u8; 32], &[9u8; 32]);
        let second = DigestKeys::from_project_and_domain_key(&[2u8; 32], &[9u8; 32]);
        assert_eq!(
            first.idempotency_digest(b"VS|4471|1"),
            second.idempotency_digest(b"VS|4471|1")
        );
        // Their cell digests still differ: `K` is per project.
        assert_ne!(
            first.cell_digest_raw(b"4471"),
            second.cell_digest_raw(b"4471")
        );
        // A project that derives the domain from its own `K` does not share it.
        let alone = DigestKeys::from_project_key(&[1u8; 32]);
        assert_ne!(
            alone.idempotency_digest(b"VS|4471|1"),
            first.idempotency_digest(b"VS|4471|1")
        );
        assert_eq!(first.idempotency_key(), [9u8; 32]);
    }
}
