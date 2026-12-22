//! age/X25519 for the files that hold PHI (docs/14 §4.2, §10; H-136).
//!
//! * A file copied off the volume stays unreadable: every file with PHI is
//!   encrypted with the project's data key.
//! * **One age stream per Parquet row group** (H-200): the reader decrypts the
//!   footer and then only the row groups it needs, **to memory**, never to
//!   disk in plaintext. [`RowGroupIndex`] is the sidecar that makes that
//!   possible: per row group, its offset, its length and the hash of its
//!   plaintext (`crucible.parquet_layout.v1`, docs/20 §10).
//! * Integrity hashes are computed over the **plaintext** (docs/20 §0).
//!
//! The implementation is the reference `age` crate: the interoperability
//! vectors of `tests/vectors/age.jsonl` are written by this module and read by
//! `verifier-py`, which has its own pure-Python decryptor.

// The crate deprecates the classic X25519 recipient in favour of its
// post-quantum recipients; docs/14 section 4.2 pins X25519, so CRUCIBLE keeps
// it and silences the warning here rather than in the workspace.
#![allow(deprecated)]

use age::secrecy::ExposeSecret;

use crate::error::{CrucibleError, ErrorCode, Result};
use crate::hash::Hash;

/// An age X25519 recipient (`age1…`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient(age::x25519::Recipient);

/// An age X25519 identity (`AGE-SECRET-KEY-1…`).
#[derive(Clone)]
pub struct Identity(age::x25519::Identity);

impl std::fmt::Debug for Identity {
    /// Never prints key material (docs/14 §5).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Identity(<redacted>)")
    }
}

impl Recipient {
    /// Parses an `age1…` recipient.
    pub fn parse(text: &str) -> Result<Recipient> {
        text.trim()
            .parse::<age::x25519::Recipient>()
            .map(Recipient)
            .map_err(|_| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("age: the recipient is not an age1 address")
            })
    }

    /// The textual form.
    pub fn to_text(&self) -> String {
        self.0.to_string()
    }
}

impl Identity {
    /// A fresh identity, from the platform CSPRNG.
    ///
    /// The crate deprecates the classic X25519 identity in favour of its
    /// post-quantum recipients; docs/14 section 4.2 pins X25519, so CRUCIBLE
    /// keeps it.
    #[allow(deprecated)]
    pub fn generate() -> Identity {
        Identity(age::x25519::Identity::generate())
    }

    /// Parses an `AGE-SECRET-KEY-1…` identity.
    pub fn parse(text: &str) -> Result<Identity> {
        text.trim()
            .parse::<age::x25519::Identity>()
            .map(Identity)
            .map_err(|_| {
                CrucibleError::new(ErrorCode::InvalidArgument)
                    .with_address("age: the identity is not an AGE-SECRET-KEY-1 string")
            })
    }

    /// The textual form; it is a secret and never logged.
    pub fn to_text(&self) -> String {
        self.0.to_string().expose_secret().to_string()
    }

    /// The recipient of this identity.
    pub fn recipient(&self) -> Recipient {
        Recipient(self.0.to_public())
    }
}

/// Encrypts one stream to one recipient.
pub fn encrypt(recipient: &Recipient, plaintext: &[u8]) -> Result<Vec<u8>> {
    age::encrypt(&recipient.0, plaintext).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("age: the stream cannot be encrypted")
    })
}

/// Encrypts one stream to one recipient **as it is written**: the returned
/// writer emits the same age v1 stream as [`encrypt`], chunk by chunk, without
/// holding the plaintext or the whole ciphertext in memory.
///
/// The caller writes the plaintext through the [`std::io::Write`] interface
/// and calls [`EncryptStream::finish`] to complete the stream (the age
/// footer). Dropping it unfinished leaves a truncated stream that no key opens.
pub fn encrypt_stream<W: std::io::Write>(
    recipient: &Recipient,
    output: W,
) -> Result<EncryptStream<W>> {
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient.0 as &dyn age::Recipient))
            .map_err(|_| {
                CrucibleError::new(ErrorCode::Io)
                    .with_address("age: the stream cannot be encrypted")
            })?;
    let inner = encryptor.wrap_output(output).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("age: the stream cannot be encrypted")
    })?;
    Ok(EncryptStream { inner })
}

/// The writer of [`encrypt_stream`]: an age v1 stream produced as it receives
/// the plaintext.
pub struct EncryptStream<W: std::io::Write> {
    inner: age::stream::StreamWriter<W>,
}

impl<W: std::io::Write> EncryptStream<W> {
    /// Writes the end of the stream (the age footer) and flushes the output,
    /// and hands back the writer it was given.
    pub fn finish(self) -> Result<W> {
        self.inner.finish().map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("age: the stream cannot be completed")
        })
    }
}

impl<W: std::io::Write> std::fmt::Debug for EncryptStream<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EncryptStream(age v1)")
    }
}

impl<W: std::io::Write> std::io::Write for EncryptStream<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Decrypts one stream with one identity.
pub fn decrypt(identity: &Identity, ciphertext: &[u8]) -> Result<Vec<u8>> {
    age::decrypt(&identity.0, ciphertext).map_err(|_| {
        CrucibleError::new(ErrorCode::Io)
            .with_address("age: the stream does not open with this key")
    })
}

/// One row group of an encrypted file (docs/14 §4.2, H-200).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowGroupEntry {
    /// Offset of the age stream inside the encrypted file.
    pub offset: u64,
    /// Length of the age stream.
    pub length: u64,
    /// Plain BLAKE3 of the **plaintext** of the row group (docs/20 §0).
    pub plaintext_digest: String,
}

/// The sidecar index of an encrypted file: the footer stream and one entry per
/// row group (`crucible.parquet_layout.v1`, docs/20 §10).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RowGroupIndex {
    /// The footer, encrypted as its own stream.
    pub footer: Option<RowGroupEntry>,
    /// The row groups, in file order.
    pub groups: Vec<RowGroupEntry>,
}

impl RowGroupIndex {
    /// The bytes of the index, as they are written next to the file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut push = |entry: &RowGroupEntry, kind: u8| {
            out.push(kind);
            out.extend_from_slice(&entry.offset.to_be_bytes());
            out.extend_from_slice(&entry.length.to_be_bytes());
            let digest = entry.plaintext_digest.as_bytes();
            out.extend_from_slice(&(digest.len() as u32).to_be_bytes());
            out.extend_from_slice(digest);
        };
        if let Some(footer) = &self.footer {
            push(footer, 0x01);
        }
        for group in &self.groups {
            push(group, 0x02);
        }
        out
    }

    /// Reads an index back.
    pub fn from_bytes(bytes: &[u8]) -> Result<RowGroupIndex> {
        let mut index = RowGroupIndex::default();
        let mut position = 0usize;
        while position < bytes.len() {
            let kind = *bytes.get(position).ok_or_else(|| {
                CrucibleError::new(ErrorCode::SchemaViolation).with_address("age: the index ends")
            })?;
            position += 1;
            let read_u64 = |position: &mut usize| -> Result<u64> {
                let slice = bytes.get(*position..*position + 8).ok_or_else(|| {
                    CrucibleError::new(ErrorCode::SchemaViolation)
                        .with_address("age: a truncated index entry")
                })?;
                *position += 8;
                Ok(u64::from_be_bytes(slice.try_into().expect("eight bytes")))
            };
            let offset = read_u64(&mut position)?;
            let length = read_u64(&mut position)?;
            let digest_len = {
                let slice = bytes.get(position..position + 4).ok_or_else(|| {
                    CrucibleError::new(ErrorCode::SchemaViolation)
                        .with_address("age: a truncated index entry")
                })?;
                position += 4;
                u32::from_be_bytes(slice.try_into().expect("four bytes")) as usize
            };
            let digest = bytes
                .get(position..position + digest_len)
                .ok_or_else(|| {
                    CrucibleError::new(ErrorCode::SchemaViolation)
                        .with_address("age: a truncated index entry")
                })?
                .to_vec();
            position += digest_len;
            let entry = RowGroupEntry {
                offset,
                length,
                plaintext_digest: String::from_utf8(digest).map_err(|_| {
                    CrucibleError::new(ErrorCode::SchemaViolation)
                        .with_address("age: the digest of an index entry is not text")
                })?,
            };
            match kind {
                0x01 => index.footer = Some(entry),
                0x02 => index.groups.push(entry),
                _ => {
                    return Err(CrucibleError::new(ErrorCode::SchemaViolation)
                        .with_address("age: an unknown index entry kind"))
                }
            }
        }
        Ok(index)
    }
}

/// Encrypts the row groups and the footer of a file, one age stream each, and
/// returns the encrypted file with its sidecar index (docs/14 §4.2, H-200).
///
/// `groups` are the plaintext byte ranges of the row groups, in file order, and
/// `footer` is the plaintext of the footer.
pub fn encrypt_row_groups(
    recipient: &Recipient,
    groups: &[Vec<u8>],
    footer: &[u8],
) -> Result<(Vec<u8>, RowGroupIndex)> {
    let mut file = Vec::new();
    let mut index = RowGroupIndex::default();
    for group in groups {
        let stream = encrypt(recipient, group)?;
        index.groups.push(RowGroupEntry {
            offset: file.len() as u64,
            length: stream.len() as u64,
            plaintext_digest: Hash::of(group).to_b3(),
        });
        file.extend_from_slice(&stream);
    }
    let stream = encrypt(recipient, footer)?;
    index.footer = Some(RowGroupEntry {
        offset: file.len() as u64,
        length: stream.len() as u64,
        plaintext_digest: Hash::of(footer).to_b3(),
    });
    file.extend_from_slice(&stream);
    Ok((file, index))
}

/// Reads one stream of an encrypted file **to memory** (docs/14 §4.2: never to
/// disk in plaintext) and checks the digest of its plaintext.
pub fn read_stream(identity: &Identity, file: &[u8], entry: &RowGroupEntry) -> Result<Vec<u8>> {
    let start = entry.offset as usize;
    let end = start + entry.length as usize;
    let stream = file.get(start..end).ok_or_else(|| {
        CrucibleError::new(ErrorCode::Io).with_address("age: the stream is outside the file")
    })?;
    let plaintext = decrypt(identity, stream)?;
    if Hash::of(&plaintext).to_b3() != entry.plaintext_digest {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("age: the plaintext of a row group does not match its digest"));
    }
    Ok(plaintext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_round_trips_and_a_wrong_key_is_refused() {
        let identity = Identity::generate();
        let recipient = identity.recipient();
        let plaintext = b"one row group of a snapshot".to_vec();
        let ciphertext = encrypt(&recipient, &plaintext).expect("the stream encrypts");
        assert_ne!(ciphertext, plaintext);
        assert_eq!(
            decrypt(&identity, &ciphertext).expect("the stream opens"),
            plaintext
        );
        let other = Identity::generate();
        assert!(decrypt(&other, &ciphertext).is_err());
    }

    #[test]
    fn the_identity_and_the_recipient_round_trip_through_text() {
        let identity = Identity::generate();
        let text = identity.to_text();
        assert!(text.starts_with("AGE-SECRET-KEY-1"), "{text}");
        let parsed = Identity::parse(&text).expect("the identity parses");
        assert_eq!(parsed.recipient().to_text(), identity.recipient().to_text());
        let recipient = identity.recipient().to_text();
        assert!(recipient.starts_with("age1"), "{recipient}");
        assert_eq!(
            Recipient::parse(&recipient)
                .expect("the recipient parses")
                .to_text(),
            recipient
        );
        assert!(Identity::parse("not-a-key").is_err());
    }

    #[test]
    fn a_tampered_stream_is_refused() {
        let identity = Identity::generate();
        let mut ciphertext =
            encrypt(&identity.recipient(), b"payload").expect("the stream encrypts");
        let last = ciphertext.len() - 1;
        ciphertext[last] ^= 1;
        assert!(decrypt(&identity, &ciphertext).is_err());
    }

    #[test]
    fn every_row_group_is_its_own_stream_with_its_plaintext_digest() {
        let identity = Identity::generate();
        let groups = vec![b"group one".to_vec(), b"group two".to_vec()];
        let footer = b"the footer".to_vec();
        let (file, index) =
            encrypt_row_groups(&identity.recipient(), &groups, &footer).expect("the file encrypts");
        assert_eq!(index.groups.len(), 2);
        assert!(index.footer.is_some());
        // Every stream is read on its own, to memory, and its plaintext digest
        // is checked (docs/14 section 4.2).
        for (entry, group) in index.groups.iter().zip(&groups) {
            assert_eq!(
                read_stream(&identity, &file, entry).expect("the group opens"),
                *group
            );
        }
        let footer_entry = index.footer.as_ref().expect("the footer");
        assert_eq!(
            read_stream(&identity, &file, footer_entry).expect("the footer opens"),
            footer
        );
        // The index round-trips through its bytes.
        let bytes = index.to_bytes();
        assert_eq!(
            RowGroupIndex::from_bytes(&bytes).expect("the index parses"),
            index
        );
        // A digest that does not match the plaintext is refused.
        let mut broken = index.clone();
        broken.groups[0].plaintext_digest = Hash::of(b"something else").to_b3();
        assert!(read_stream(&identity, &file, &broken.groups[0]).is_err());
    }
}
