//! Personal signatures of the sign-off acts (docs/14 §1.3, target model).
//!
//! Re-authentication ([`crate::reauth`]) proves that the person at the
//! keyboard knows the account's password; it is not a personal signature.
//! This module adds one:
//!
//! * **A key per person.** Each person holds an ECDSA P-256 key in the
//!   Microsoft Software Key Storage Provider of their own Windows profile
//!   ([`UserKey`], CNG). The private key is not exportable and never leaves
//!   the profile. docs/14 places the key in the TPM through Windows Hello; this
//!   installation keeps the software provider, and says so in every event
//!   ([`ALGORITHM`]).
//! * **Enrolment.** A Supervisor enrols the public key in `signers.toml`
//!   under the data root (`signer.enroll`); `SIGNER_ENROLLED` records it.
//! * **The act.** Before a sign-off the client asks `signer.challenge` for the
//!   method and parameters it is about to send. The host answers a text of
//!   fixed meaning per act ([`meaning`]) that names the project, the run, the
//!   digest of the parameters, the caller's SID and a fresh nonce. The key
//!   signs that text; the act carries
//!   `"personal_signature": {"challenge_id", "signature"}`. The host checks the
//!   signature against the enrolled key, once, for that caller, method and
//!   parameters, within [`CHALLENGE_TTL`]. Every event of the act carries the
//!   text, the signature and the key id, so the signature can be checked again
//!   later against `signers.toml`.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::ReasonCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Schema tag of `signers.toml`.
pub const SIGNERS_SCHEMA: &str = "crucible.signers.v1";

/// The file of the enrolled keys, under `<data_root>/config/`.
pub const SIGNERS_FILE: &str = "signers.toml";

/// How long a challenge waits for its act.
pub const CHALLENGE_TTL: Duration = Duration::from_secs(300);

/// The signature scheme, as the events name it.
pub const ALGORITHM: &str = "ecdsa-p256-sha256/cng-software-ksp";

/// The name of the person's key in their CNG key store.
pub const KEY_NAME: &str = "CRUCIBLE personal signing key";

/// The fixed meaning of each sign-off act (docs/14 §1.3: "what is signed
/// carries its meaning in writing, always the same per sign-off type").
pub fn meaning(method: &str) -> Option<&'static str> {
    Some(match method {
        "gate.signoff1" => "I approve the mapping plan of this run for transformation.",
        "gate.signoff2" => "I approve this transformed run for loading into the destination.",
        "gate.cutover" => "I record the cutover decision of this run.",
        "gate.close" => "I approve the close of this run.",
        "project.close" => "I sign the close act of this study.",
        _ => return None,
    })
}

/// `true` when `method` is a sign-off act that a personal signature covers.
pub fn required(method: &str) -> bool {
    meaning(method).is_some()
}

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(ReasonCode::CapabilityDenied)
        .with_address(format!("personal signature: {what}"))
}

fn invalid(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvalidArgument).with_address(format!("signer: {what}"))
}

/// The digest a challenge binds: the parameters of the act without the
/// `reauth` and `personal_signature` fields, canonical (JCS).
pub fn params_digest(params: &Value) -> Result<String> {
    let mut bound = params.clone();
    if let Some(object) = bound.as_object_mut() {
        object.remove("reauth");
        object.remove("personal_signature");
    }
    let bytes = crucible_core::jcs::jcs(&bound)
        .map_err(|_| refused("the parameters cannot be canonicalised"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// The id of a public key: its BLAKE3 digest.
pub fn key_id(public_key: &[u8]) -> String {
    Hash::of(public_key).to_b3()
}

/// One enrolled key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignerEntry {
    /// The person's Windows SID.
    pub sid: String,
    /// `DOMAIN\user`, as the Supervisor enrolled it.
    pub name: String,
    /// The public key: X and Y of the P-256 point, base64url (64 bytes).
    pub public_key: String,
    /// [`key_id`] of the public key.
    pub key_id: String,
    /// [`ALGORITHM`].
    pub algorithm: String,
    /// The SID of the Supervisor who enrolled it.
    pub enrolled_by: String,
    /// When, in Unix milliseconds.
    pub enrolled_at: i64,
}

impl SignerEntry {
    /// The decoded public key.
    pub fn public_key_bytes(&self) -> Result<Vec<u8>> {
        let bytes = crucible_core::b64::base64url_nopad_decode(&self.public_key)
            .map_err(|_| invalid("an enrolled public key is not base64url"))?;
        if bytes.len() != 64 {
            return Err(invalid("an enrolled public key is not a P-256 point"));
        }
        Ok(bytes)
    }
}

/// The content of `signers.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignersFile {
    /// Schema tag.
    pub schema: String,
    /// One entry per enrolled person.
    #[serde(default)]
    pub signer: Vec<SignerEntry>,
}

impl Default for SignersFile {
    fn default() -> Self {
        SignersFile {
            schema: SIGNERS_SCHEMA.to_string(),
            signer: Vec::new(),
        }
    }
}

impl SignersFile {
    /// The enrolled key of a SID.
    pub fn of(&self, sid: &str) -> Option<&SignerEntry> {
        self.signer.iter().find(|entry| entry.sid == sid)
    }

    /// Enrols an entry; the key of the same SID, if any, is replaced and
    /// returned.
    pub fn enrol(&mut self, entry: SignerEntry) -> Option<SignerEntry> {
        let previous = self
            .signer
            .iter()
            .position(|existing| existing.sid == entry.sid)
            .map(|index| self.signer.remove(index));
        self.signer.push(entry);
        self.signer.sort_by(|a, b| a.sid.cmp(&b.sid));
        previous
    }
}

/// `<data_root>/config/signers.toml`.
pub fn signers_path(data_root: &Path) -> PathBuf {
    data_root.join("config").join(SIGNERS_FILE)
}

/// Reads `signers.toml`; an absent file is an empty enrolment.
pub fn read_signers(data_root: &Path) -> Result<SignersFile> {
    let path = signers_path(data_root);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(SignersFile::default()),
        Err(_) => return Err(CrucibleError::new(ErrorCode::Io).with_address("config/signers.toml")),
    };
    let file: SignersFile = toml::from_str(&text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("config/signers.toml")
    })?;
    if file.schema != SIGNERS_SCHEMA {
        return Err(CrucibleError::new(ErrorCode::SchemaViolation)
            .with_address("config/signers.toml: schema"));
    }
    Ok(file)
}

/// Writes `signers.toml` atomically.
pub fn write_signers(data_root: &Path, file: &SignersFile) -> Result<()> {
    let text = toml::to_string(file).map_err(|_| invalid("signers.toml does not serialise"))?;
    let path = signers_path(data_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("config: the directory"))?;
    }
    crucible_ledger::fsutil::atomic_write(&path, text.as_bytes())
}

/// The text a person signs for an act.
pub fn challenge_text(
    method: &str,
    params: &Value,
    caller_sid: &str,
    nonce: &str,
) -> Result<String> {
    let meaning = meaning(method).ok_or_else(|| invalid("the method is not a sign-off act"))?;
    let field = |name: &str| {
        params
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("—")
            .to_string()
    };
    Ok(format!(
        "CRUCIBLE personal signature\n{meaning}\nact: {method}\nproject: {}\nrun: {}\nparameters: {}\nsigner: {caller_sid}\nchallenge: {nonce}\n",
        field("project_id"),
        field("run_id"),
        params_digest(params)?,
    ))
}

struct Challenge {
    caller_sid: String,
    method: String,
    digest: String,
    text: String,
    started: Instant,
}

/// The open challenges of the host.
#[derive(Default)]
pub struct Challenges {
    next: u64,
    open: BTreeMap<String, Challenge>,
}

impl std::fmt::Debug for Challenges {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Challenges")
            .field("open", &self.open.len())
            .finish()
    }
}

impl Challenges {
    fn expire(&mut self) {
        self.open
            .retain(|_, challenge| challenge.started.elapsed() < CHALLENGE_TTL);
    }

    /// Opens a challenge for an act of `method` with `params`; `nonce` is
    /// fresh random bytes. Returns the id and the text to sign.
    pub fn issue(
        &mut self,
        caller_sid: &str,
        method: &str,
        params: &Value,
        nonce: &[u8],
    ) -> Result<(String, String)> {
        self.expire();
        if nonce.len() < 16 {
            return Err(refused("the nonce is too short"));
        }
        let nonce = crucible_core::b64::base64url_nopad(nonce);
        let text = challenge_text(method, params, caller_sid, &nonce)?;
        self.next += 1;
        let id = format!("pc-{}", self.next);
        self.open.insert(
            id.clone(),
            Challenge {
                caller_sid: caller_sid.to_string(),
                method: method.to_string(),
                digest: params_digest(params)?,
                text: text.clone(),
                started: Instant::now(),
            },
        );
        Ok((id, text))
    }

    /// Consumes the challenge an act names and checks the signature with the
    /// enrolled key of the caller. Returns the stamp the events of the act
    /// carry (`data.personal_signature`).
    pub fn consume(
        &mut self,
        caller_sid: &str,
        method: &str,
        params: &Value,
        signer: &SignerEntry,
    ) -> Result<Value> {
        self.expire();
        let field = params
            .get("personal_signature")
            .ok_or_else(|| refused(&format!("{method} needs the person's signature")))?;
        let id = field
            .get("challenge_id")
            .and_then(Value::as_str)
            .ok_or_else(|| refused("no challenge_id"))?;
        let signature = field
            .get("signature")
            .and_then(Value::as_str)
            .and_then(|text| crucible_core::b64::base64url_nopad_decode(text).ok())
            .ok_or_else(|| refused("the signature is not base64url"))?;
        let challenge = self
            .open
            .remove(id)
            .ok_or_else(|| refused("the challenge does not exist, has expired or was used"))?;
        if challenge.caller_sid != caller_sid {
            return Err(refused("the challenge was issued to another account"));
        }
        if challenge.method != method {
            return Err(refused("the challenge was issued for another act"));
        }
        if challenge.digest != params_digest(params)? {
            return Err(refused("the challenge was issued for other parameters"));
        }
        if signer.sid != caller_sid {
            return Err(refused("the enrolled key is not the caller's"));
        }
        let public = signer.public_key_bytes()?;
        if !verify(&public, challenge.text.as_bytes(), &signature)? {
            return Err(refused(
                "the signature does not verify with the enrolled key of this account",
            ));
        }
        Ok(json!({
            "challenge_id": id,
            "algorithm": ALGORITHM,
            "key_id": signer.key_id,
            "text": challenge.text,
            "signature": crucible_core::b64::base64url_nopad(&signature),
        }))
    }
}

pub use cng::{check_public_key, verify, UserKey};

#[cfg(windows)]
mod cng {
    //! CNG: the person's key (NCrypt) and the host's verification (BCrypt).

    use super::{invalid, KEY_NAME};
    use crucible_core::error::{CrucibleError, ErrorCode, Result};
    use windows_sys::Win32::Foundation::NTE_BAD_KEYSET;
    use windows_sys::Win32::Security::Cryptography::{
        BCryptDestroyKey, BCryptHash, BCryptImportKeyPair, BCryptVerifySignature,
        NCryptCreatePersistedKey, NCryptExportKey, NCryptFinalizeKey, NCryptFreeObject,
        NCryptOpenKey, NCryptOpenStorageProvider, NCryptSignHash, BCRYPT_ECCPUBLIC_BLOB,
        BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_KEY_HANDLE,
        BCRYPT_SHA256_ALG_HANDLE, MS_KEY_STORAGE_PROVIDER, NCRYPT_ECDSA_P256_ALGORITHM,
        NCRYPT_KEY_HANDLE, NCRYPT_PROV_HANDLE,
    };

    /// `STATUS_INVALID_SIGNATURE`.
    const STATUS_INVALID_SIGNATURE: i32 = 0xC000_A000_u32 as i32;

    fn crypto(what: &str) -> CrucibleError {
        CrucibleError::new(ErrorCode::Crypto).with_address(format!("signer: {what}"))
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn sha256(message: &[u8]) -> Result<[u8; 32]> {
        let mut digest = [0u8; 32];
        let length = u32::try_from(message.len()).map_err(|_| crypto("the text is too long"))?;
        // SAFETY: the pseudo-handle needs no opening; the buffers are valid for
        // the lengths given.
        let status = unsafe {
            BCryptHash(
                BCRYPT_SHA256_ALG_HANDLE,
                std::ptr::null(),
                0,
                message.as_ptr(),
                length,
                digest.as_mut_ptr(),
                32,
            )
        };
        if status != 0 {
            return Err(crypto("SHA-256 failed"));
        }
        Ok(digest)
    }

    /// Checks an ECDSA P-256 signature (`r || s`, 64 bytes) of `message` under
    /// `public_key` (`X || Y`, 64 bytes). `Ok(false)` when it does not verify.
    pub fn verify(public_key: &[u8], message: &[u8], signature: &[u8]) -> Result<bool> {
        let key = import(public_key)?;
        if signature.len() != 64 {
            // SAFETY: destroys the handle imported above, once.
            unsafe {
                BCryptDestroyKey(key);
            }
            return Ok(false);
        }
        let digest = match sha256(message) {
            Ok(digest) => digest,
            Err(err) => {
                // SAFETY: destroys the handle imported above, once.
                unsafe {
                    BCryptDestroyKey(key);
                }
                return Err(err);
            }
        };
        // SAFETY: `key` is a valid key handle; the buffers are valid.
        let status = unsafe {
            BCryptVerifySignature(
                key,
                std::ptr::null(),
                digest.as_ptr(),
                32,
                signature.as_ptr(),
                64,
                0,
            )
        };
        // SAFETY: destroys the handle imported above, once.
        unsafe {
            BCryptDestroyKey(key);
        }
        match status {
            0 => Ok(true),
            STATUS_INVALID_SIGNATURE => Ok(false),
            _ => Err(crypto("the signature could not be checked")),
        }
    }

    /// Refuses a public key that is not a point of P-256.
    pub fn check_public_key(public_key: &[u8]) -> Result<()> {
        let key = import(public_key)?;
        // SAFETY: destroys the handle imported above, once.
        unsafe {
            BCryptDestroyKey(key);
        }
        Ok(())
    }

    fn import(public_key: &[u8]) -> Result<BCRYPT_KEY_HANDLE> {
        if public_key.len() != 64 {
            return Err(invalid("the public key is not a P-256 point"));
        }
        let mut blob = Vec::with_capacity(72);
        blob.extend_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
        blob.extend_from_slice(&32u32.to_le_bytes());
        blob.extend_from_slice(public_key);
        let mut key: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
        // SAFETY: the blob is a BCRYPT_ECCKEY_BLOB followed by X and Y; the
        // handle is written by the call and destroyed below.
        let status = unsafe {
            BCryptImportKeyPair(
                BCRYPT_ECDSA_P256_ALG_HANDLE,
                std::ptr::null_mut(),
                BCRYPT_ECCPUBLIC_BLOB,
                &mut key,
                blob.as_ptr(),
                72,
                0,
            )
        };
        if status != 0 {
            return Err(invalid("the public key is not a P-256 point"));
        }
        Ok(key)
    }

    /// A person's signing key in the Microsoft Software Key Storage Provider of
    /// their Windows profile. The private key is not exportable.
    pub struct UserKey {
        provider: NCRYPT_PROV_HANDLE,
        key: NCRYPT_KEY_HANDLE,
    }

    impl std::fmt::Debug for UserKey {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("UserKey").finish_non_exhaustive()
        }
    }

    impl Drop for UserKey {
        fn drop(&mut self) {
            // SAFETY: both handles were opened by this value and are freed once.
            unsafe {
                if self.key != 0 {
                    NCryptFreeObject(self.key);
                }
                if self.provider != 0 {
                    NCryptFreeObject(self.provider);
                }
            }
        }
    }

    impl UserKey {
        fn provider() -> Result<NCRYPT_PROV_HANDLE> {
            let mut provider: NCRYPT_PROV_HANDLE = 0;
            // SAFETY: the provider name is a static wide string.
            let status =
                unsafe { NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0) };
            if status != 0 {
                return Err(crypto("the software key storage provider cannot be opened"));
            }
            Ok(provider)
        }

        fn create(provider: NCRYPT_PROV_HANDLE, name: Option<&[u16]>) -> Result<UserKey> {
            let mut key: NCRYPT_KEY_HANDLE = 0;
            let name_ptr = name.map_or(std::ptr::null(), <[u16]>::as_ptr);
            // SAFETY: the algorithm id is static; the name, when given, is a
            // NUL-terminated wide string that outlives the call.
            let status = unsafe {
                NCryptCreatePersistedKey(
                    provider,
                    &mut key,
                    NCRYPT_ECDSA_P256_ALGORITHM,
                    name_ptr,
                    0,
                    0,
                )
            };
            if status != 0 {
                // SAFETY: frees the provider opened by the caller.
                unsafe {
                    NCryptFreeObject(provider);
                }
                return Err(crypto("the key cannot be created"));
            }
            let owned = UserKey { provider, key };
            // The default export policy of the provider is "not exportable":
            // no property is set that would allow it.
            // SAFETY: `key` is the handle just created.
            let status = unsafe { NCryptFinalizeKey(owned.key, 0) };
            if status != 0 {
                return Err(crypto("the key cannot be finalised"));
            }
            Ok(owned)
        }

        /// The person's key, created in their profile the first time.
        pub fn open_or_create() -> Result<UserKey> {
            let provider = Self::provider()?;
            let name = wide(KEY_NAME);
            let mut key: NCRYPT_KEY_HANDLE = 0;
            // SAFETY: `name` is NUL-terminated and outlives the call.
            let status = unsafe { NCryptOpenKey(provider, &mut key, name.as_ptr(), 0, 0) };
            if status == 0 {
                return Ok(UserKey { provider, key });
            }
            if status != NTE_BAD_KEYSET {
                // SAFETY: frees the provider opened above.
                unsafe {
                    NCryptFreeObject(provider);
                }
                return Err(crypto("the person's key cannot be opened"));
            }
            Self::create(provider, Some(&name))
        }

        /// A key that is never stored: the tests sign with it.
        pub fn ephemeral() -> Result<UserKey> {
            Self::create(Self::provider()?, None)
        }

        /// The public key: `X || Y` (64 bytes).
        pub fn public_key(&self) -> Result<Vec<u8>> {
            let mut blob = [0u8; 72];
            let mut written = 0u32;
            // SAFETY: the buffer holds a BCRYPT_ECCKEY_BLOB and two 32-byte
            // coordinates.
            let status = unsafe {
                NCryptExportKey(
                    self.key,
                    0,
                    BCRYPT_ECCPUBLIC_BLOB,
                    std::ptr::null(),
                    blob.as_mut_ptr(),
                    72,
                    &mut written,
                    0,
                )
            };
            if status != 0 || written != 72 {
                return Err(crypto("the public key cannot be read"));
            }
            Ok(blob[8..].to_vec())
        }

        /// Signs `message`: SHA-256, then ECDSA P-256 (`r || s`, 64 bytes).
        pub fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
            let digest = sha256(message)?;
            let mut signature = [0u8; 64];
            let mut written = 0u32;
            // SAFETY: the buffers are valid for the lengths given.
            let status = unsafe {
                NCryptSignHash(
                    self.key,
                    std::ptr::null(),
                    digest.as_ptr(),
                    32,
                    signature.as_mut_ptr(),
                    64,
                    &mut written,
                    0,
                )
            };
            if status != 0 || written != 64 {
                return Err(crypto("the text cannot be signed"));
            }
            Ok(signature.to_vec())
        }
    }
}

#[cfg(not(windows))]
mod cng {
    //! Only Windows holds the keys of this module.

    use crucible_core::error::{CrucibleError, ErrorCode, Result};

    fn absent() -> CrucibleError {
        CrucibleError::new(ErrorCode::Crypto).with_address("signer: not a Windows host")
    }

    /// Not available off Windows.
    pub fn verify(_public_key: &[u8], _message: &[u8], _signature: &[u8]) -> Result<bool> {
        Err(absent())
    }

    /// Not available off Windows.
    pub fn check_public_key(_public_key: &[u8]) -> Result<()> {
        Err(absent())
    }

    /// Not available off Windows.
    #[derive(Debug)]
    pub struct UserKey;

    impl UserKey {
        /// Not available off Windows.
        pub fn open_or_create() -> Result<UserKey> {
            Err(absent())
        }
        /// Not available off Windows.
        pub fn ephemeral() -> Result<UserKey> {
            Err(absent())
        }
        /// Not available off Windows.
        pub fn public_key(&self) -> Result<Vec<u8>> {
            Err(absent())
        }
        /// Not available off Windows.
        pub fn sign(&self, _message: &[u8]) -> Result<Vec<u8>> {
            Err(absent())
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn entry(sid: &str, key: &UserKey) -> SignerEntry {
        let public = key.public_key().expect("the public key");
        SignerEntry {
            sid: sid.to_string(),
            name: "DOM\\person".to_string(),
            public_key: crucible_core::b64::base64url_nopad(&public),
            key_id: key_id(&public),
            algorithm: ALGORITHM.to_string(),
            enrolled_by: "S-1-5-21-sup".to_string(),
            enrolled_at: 0,
        }
    }

    fn act() -> Value {
        json!({ "project_id": "prj_a", "run_id": "run_1", "plan_hash": "b3:x" })
    }

    fn signed(params: &Value, id: &str, signature: &[u8]) -> Value {
        let mut params = params.clone();
        params["personal_signature"] = json!({
            "challenge_id": id,
            "signature": crucible_core::b64::base64url_nopad(signature),
        });
        params
    }

    #[test]
    fn a_software_key_signs_and_only_its_text_verifies() {
        let key = UserKey::ephemeral().expect("an ephemeral key");
        let public = key.public_key().expect("the public key");
        assert_eq!(public.len(), 64);
        let signature = key.sign(b"the text").expect("a signature");
        assert!(verify(&public, b"the text", &signature).expect("checked"));
        assert!(!verify(&public, b"another text", &signature).expect("checked"));
        let mut altered = signature.clone();
        altered[10] ^= 1;
        assert!(!verify(&public, b"the text", &altered).expect("checked"));
        let other = UserKey::ephemeral().expect("another key");
        let other_public = other.public_key().expect("its public key");
        assert!(!verify(&other_public, b"the text", &signature).expect("checked"));
    }

    #[test]
    fn a_challenge_binds_the_caller_the_act_and_its_parameters_once() {
        let key = UserKey::ephemeral().expect("an ephemeral key");
        let person = entry("S-1-5-21-me", &key);
        let mut challenges = Challenges::default();
        let (id, text) = challenges
            .issue("S-1-5-21-me", "gate.signoff1", &act(), &[7u8; 32])
            .expect("issued");
        assert!(text.contains(meaning("gate.signoff1").expect("a meaning")));
        assert!(text.contains("run: run_1") && text.contains("signer: S-1-5-21-me"));
        let signature = key.sign(text.as_bytes()).expect("signed");
        let params = signed(&act(), &id, &signature);
        let stamp = challenges
            .consume("S-1-5-21-me", "gate.signoff1", &params, &person)
            .expect("verified");
        assert_eq!(stamp["key_id"], json!(person.key_id));
        assert_eq!(stamp["text"], json!(text));
        // Once only.
        let again = challenges
            .consume("S-1-5-21-me", "gate.signoff1", &params, &person)
            .expect_err("a replay is refused");
        assert!(
            again.to_string().contains("was used") || format!("{again:?}").contains("was used")
        );

        // Other parameters, another act, another account, another key.
        for (caller, method, params, signer, expected) in [
            (
                "S-1-5-21-me",
                "gate.signoff1",
                json!({ "project_id": "prj_a", "run_id": "run_2" }),
                person.clone(),
                "other parameters",
            ),
            (
                "S-1-5-21-me",
                "gate.signoff2",
                act(),
                person.clone(),
                "another act",
            ),
            (
                "S-1-5-21-other",
                "gate.signoff1",
                act(),
                person.clone(),
                "another account",
            ),
        ] {
            let (id, text) = challenges
                .issue("S-1-5-21-me", "gate.signoff1", &act(), &[9u8; 32])
                .expect("issued");
            let signature = key.sign(text.as_bytes()).expect("signed");
            let err = challenges
                .consume(caller, method, &signed(&params, &id, &signature), &signer)
                .expect_err("refused");
            assert!(format!("{err:?}").contains(expected), "{expected}: {err:?}");
        }
        let impostor = UserKey::ephemeral().expect("another key");
        let (id, text) = challenges
            .issue("S-1-5-21-me", "gate.signoff1", &act(), &[3u8; 32])
            .expect("issued");
        let signature = impostor.sign(text.as_bytes()).expect("signed");
        let err = challenges
            .consume(
                "S-1-5-21-me",
                "gate.signoff1",
                &signed(&act(), &id, &signature),
                &person,
            )
            .expect_err("another key is refused");
        assert!(format!("{err:?}").contains("does not verify"));
    }

    #[test]
    fn a_public_key_off_the_curve_is_refused() {
        let key = UserKey::ephemeral().expect("a key");
        let public = key.public_key().expect("its public key");
        check_public_key(&public).expect("a real point");
        let mut off = public.clone();
        off[63] ^= 1;
        assert!(check_public_key(&off).is_err());
        assert!(check_public_key(&public[..32]).is_err());
    }

    #[test]
    fn the_signers_file_round_trips_and_replaces_a_key() {
        let root = std::env::temp_dir().join(format!("crucible-signers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert!(read_signers(&root)
            .expect("absent is empty")
            .signer
            .is_empty());
        let first = UserKey::ephemeral().expect("a key");
        let second = UserKey::ephemeral().expect("another key");
        let mut file = SignersFile::default();
        assert!(file.enrol(entry("S-1-5-21-me", &first)).is_none());
        let replaced = file
            .enrol(entry("S-1-5-21-me", &second))
            .expect("the old key");
        assert_eq!(replaced.key_id, entry("S-1-5-21-me", &first).key_id);
        write_signers(&root, &file).expect("written");
        let back = read_signers(&root).expect("read");
        assert_eq!(back, file);
        assert_eq!(
            back.of("S-1-5-21-me").expect("enrolled").key_id,
            entry("S-1-5-21-me", &second).key_id
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
