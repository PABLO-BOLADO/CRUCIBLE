//! Audit chains: append, verify, head (docs/20 §1.2.2, docs/01 §6.1-§6.2).
//!
//! ```text
//! prev(event 1) = BLAKE3( "crucible chain v1" ‖ lp(project_id) ‖ lp(run_id) ‖ lp(chain) )
//! prev(event i) = hash(event i−1) = BLAKE3( JCS(event i−1) )
//! lp(x)         = u32 BE(length of x in bytes) ‖ x
//! ```
//!
//! * The first `prev` binds the chain to its project, run and name, so a chain
//!   cannot be transplanted to another run. In the `project` chain `run_id` is
//!   the empty string; in the `portfolio` chain both are empty.
//! * `seq` starts at 1 and has no gaps. A gap, or a `prev` that does not
//!   match, is a broken chain.
//! * The **head** of a chain is `(chain, seq of the last event, hash of the
//!   last event)`; "root of the chain" in the other documents means its head.
//!
//! Chains are **sharded** (docs/01 §6.1): `w00..wNN`, `coord` and `broker` per
//! run, `project` per project and `portfolio` per installation. Each chain is
//! verified separately; the global root is the Merkle tree of the heads.

use crate::event::{Event, EventDraft, EVENT_SCHEMA};
use crate::fsutil;
use crate::sign::{SigningKey, VerifyingKey};
use crucible_core::canonical::lp;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{Hash, CHAIN_BINDING};
use crucible_core::ids::event_id;
use crucible_core::taxonomy::{ChainName, EventKind};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The head of a chain: `(chain, seq of the last event, hash of the last event)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainHead {
    /// Chain name.
    pub chain: String,
    /// Sequence number of the last event.
    pub seq: u64,
    /// Hash of the last event.
    pub head: Hash,
}

/// A torn tail set aside on restart (docs/01 §6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TornTail {
    /// Last valid `seq` before the torn line.
    pub last_valid_seq: u64,
    /// Hash of the `.torn` file.
    pub torn_hash: Hash,
    /// Bytes moved aside.
    pub torn_bytes: u64,
}

/// Result of verifying one chain file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainReport {
    /// Head of the chain.
    pub head: Option<ChainHead>,
    /// Number of events.
    pub events: u64,
    /// Hash of every event, by sequence number: what an anchor is checked against.
    pub hashes: BTreeMap<u64, Hash>,
}

/// An append-only chain file.
#[derive(Debug)]
pub struct Chain {
    path: PathBuf,
    name: ChainName,
    project_id: String,
    run_id: String,
    head: Option<(u64, Hash)>,
}

impl Chain {
    /// Opens (or creates) a chain and validates what is already there.
    ///
    /// Returns the chain and, when the tail was torn, what was moved aside.
    pub fn open(
        path: &Path,
        name: ChainName,
        project_id: &str,
        run_id: &str,
    ) -> Result<(Chain, Option<TornTail>)> {
        let mut chain = Chain {
            path: path.to_path_buf(),
            name,
            project_id: project_id.to_string(),
            run_id: run_id.to_string(),
            head: None,
        };
        let torn = chain.recover()?;
        Ok((chain, torn))
    }

    /// The chain's binding: the `prev` of its first event (docs/20 §1.2.2).
    pub fn binding(&self) -> Hash {
        first_prev(&self.project_id, &self.run_id, &self.name.as_string())
    }

    /// The path of the chain file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The current head, if the chain has events.
    pub fn head(&self) -> Option<ChainHead> {
        self.head.map(|(seq, head)| ChainHead {
            chain: self.name.as_string(),
            seq,
            head,
        })
    }

    /// Appends an event: one complete line ending in `\n`, flushed before the
    /// step counts as done (docs/01 §6.2). The event carries no signature: the
    /// engine writes with [`append_signed`](Self::append_signed).
    pub fn append(&mut self, draft: EventDraft) -> Result<Event> {
        self.write(draft, None)
    }

    /// Appends an event signed with the key of the installation. The hash the
    /// next event points to covers the signature.
    pub fn append_signed(&mut self, draft: EventDraft, key: &SigningKey) -> Result<Event> {
        self.write(draft, Some(key))
    }

    fn write(&mut self, draft: EventDraft, key: Option<&SigningKey>) -> Result<Event> {
        let seq = self.head.map(|(seq, _)| seq + 1).unwrap_or(1);
        let prev = self
            .head
            .map(|(_, hash)| hash)
            .unwrap_or_else(|| self.binding());
        let chain = self.name.as_string();
        let mut event = Event {
            schema: EVENT_SCHEMA.to_string(),
            event_id: event_id(&chain, seq),
            chain: chain.clone(),
            seq,
            prev,
            caused_by: draft.caused_by,
            ts_unix_ms: draft.ts_unix_ms,
            project_id: if self.project_id.is_empty() {
                None
            } else {
                Some(self.project_id.clone())
            },
            run_id: if self.run_id.is_empty() {
                None
            } else {
                Some(self.run_id.clone())
            },
            gate: draft.gate,
            kind: draft.kind,
            actor: draft.actor,
            subject: draft.subject,
            data: draft.data,
            reason_code: draft.reason_code,
            signature: None,
        };
        event.check_shape()?;
        if let Some(key) = key {
            event.signature = Some(key.sign(&event.signed_payload()?).to_text());
        }
        let hash = event.hash()?;
        let line = event.to_line()?;
        fsutil::append_line(&self.path, &line)?;
        self.head = Some((seq, hash));
        Ok(event)
    }

    /// Reads and validates the whole file; sets the head.
    fn recover(&mut self) -> Result<Option<TornTail>> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                    .with_reason(crucible_core::taxonomy::ReasonCode::HashMismatch)
                    .with_address("chain: the file cannot be read"))
            }
        };
        if bytes.is_empty() {
            return Ok(None);
        }
        let name = self.name.as_string();
        let expected = ExpectedChain {
            chain: &name,
            project_id: Some(&self.project_id),
            run_id: Some(&self.run_id),
        };
        let report = verify_bytes(&bytes, &self.binding(), None, Some(&expected))?;
        let mut torn = None;
        if let Some((valid_len, last_valid_seq, torn_bytes)) = report.torn {
            // Move the torn tail aside; the step that was writing it is repeated.
            let tail = &bytes[valid_len..];
            let torn_file = fsutil::torn_path(&self.path);
            fsutil::atomic_write(&torn_file, tail)?;
            fsutil::atomic_write(&self.path, &bytes[..valid_len])?;
            torn = Some(TornTail {
                last_valid_seq,
                torn_hash: Hash::of(tail),
                torn_bytes: torn_bytes as u64,
            });
        }
        self.head = report.head.map(|head| (head.seq, head.head));
        Ok(torn)
    }
}

/// `prev(event 1)` of a chain (docs/20 §1.2.2).
pub fn first_prev(project_id: &str, run_id: &str, chain: &str) -> Hash {
    let mut buf = Vec::new();
    buf.extend_from_slice(CHAIN_BINDING.as_bytes());
    buf.extend_from_slice(&lp(project_id));
    buf.extend_from_slice(&lp(run_id));
    buf.extend_from_slice(&lp(chain));
    Hash::of(&buf)
}

struct ByteReport {
    head: Option<ChainHead>,
    events: u64,
    hashes: BTreeMap<u64, Hash>,
    torn: Option<(usize, u64, usize)>,
}

/// What the events of a chain file must say about themselves: the chain name,
/// and, when known, the project and run the file belongs to. A chain file
/// transplanted from another project or run, or with events relabelled to
/// another chain, is refused.
struct ExpectedChain<'a> {
    chain: &'a str,
    project_id: Option<&'a str>,
    run_id: Option<&'a str>,
}

fn check_expected(event: &Event, expected: &ExpectedChain<'_>) -> Result<()> {
    let refuse = |what: &str| -> Result<()> {
        Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(crucible_core::taxonomy::ReasonCode::HashMismatch)
            .with_address(format!("chain seq {}: {what}", event.seq)))
    };
    if event.chain != expected.chain {
        return refuse("an event names another chain");
    }
    if let Some(project_id) = expected.project_id {
        if event.project_id.as_deref().unwrap_or("") != project_id {
            return refuse("an event names another project");
        }
    }
    if let Some(run_id) = expected.run_id {
        if event.run_id.as_deref().unwrap_or("") != run_id {
            return refuse("an event names another run");
        }
    }
    Ok(())
}

fn verify_bytes(
    bytes: &[u8],
    binding: &Hash,
    key: Option<&VerifyingKey>,
    expected: Option<&ExpectedChain<'_>>,
) -> Result<ByteReport> {
    let mut hashes = BTreeMap::new();
    let mut prev = *binding;
    let mut seq_expected = 1u64;
    let mut offset = 0usize;
    let mut head = None;
    let mut torn = None;

    while offset < bytes.len() {
        let rest = &bytes[offset..];
        let Some(end) = rest.iter().position(|b| *b == b'\n') else {
            // No terminating newline: the tail is torn.
            torn = Some((offset, seq_expected - 1, rest.len()));
            break;
        };
        let line = &rest[..end];
        let next_offset = offset + end + 1;
        let event = match Event::from_line(line) {
            Ok(event) => event,
            Err(_) => {
                // Only the last line can be a write that was cut. An unreadable
                // line with events after it was altered, and setting it aside
                // would set those events aside too.
                if next_offset < bytes.len() {
                    return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                        .with_address(format!("chain seq {seq_expected} cannot be read")));
                }
                torn = Some((offset, seq_expected - 1, bytes.len() - offset));
                break;
            }
        };
        if event.seq != seq_expected || event.prev != prev {
            // A gap or a wrong `prev`: this is not a torn tail but a broken
            // chain, unless it is the last line and does not parse as a
            // complete event. Fail closed: a broken chain is an invariant
            // violation, never something to repair silently.
            return Err(CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address(format!("chain seq {}", event.seq)));
        }
        if let Some(key) = key {
            event.verify_signature(key)?;
        }
        if let Some(expected) = expected {
            check_expected(&event, expected)?;
        }
        let hash = event.hash()?;
        hashes.insert(event.seq, hash);
        prev = hash;
        head = Some(ChainHead {
            chain: event.chain.clone(),
            seq: event.seq,
            head: hash,
        });
        seq_expected += 1;
        offset = next_offset;
    }

    Ok(ByteReport {
        events: hashes.len() as u64,
        head,
        hashes,
        torn,
    })
}

/// Verifies a chain file completely: sequence continuity, `prev` linkage and
/// the hash of every event.
pub fn verify_file(path: &Path, binding: &Hash) -> Result<ChainReport> {
    verify(path, binding, None)
}

/// [`verify_file`], and the signature of every event. An event that carries no
/// signature fails: a chain written again without them is not an older one.
pub fn verify_signed_file(path: &Path, binding: &Hash, key: &VerifyingKey) -> Result<ChainReport> {
    verify(path, binding, Some(key))
}

/// [`verify_file`], and every event must name this chain (and this project or
/// run, when given), so events of another chain cannot be relabelled into it.
pub fn verify_file_bound(
    path: &Path,
    binding: &Hash,
    chain_name: &str,
    project_id: Option<&str>,
    run_id: Option<&str>,
) -> Result<ChainReport> {
    verify_with(
        path,
        binding,
        None,
        Some(&ExpectedChain {
            chain: chain_name,
            project_id,
            run_id,
        }),
    )
}

/// [`verify_signed_file`], and every event must name this chain (and this
/// project or run, when given).
pub fn verify_signed_file_bound(
    path: &Path,
    binding: &Hash,
    chain_name: &str,
    project_id: Option<&str>,
    run_id: Option<&str>,
    key: &VerifyingKey,
) -> Result<ChainReport> {
    verify_with(
        path,
        binding,
        Some(key),
        Some(&ExpectedChain {
            chain: chain_name,
            project_id,
            run_id,
        }),
    )
}

fn verify(path: &Path, binding: &Hash, key: Option<&VerifyingKey>) -> Result<ChainReport> {
    verify_with(path, binding, key, None)
}

fn verify_with(
    path: &Path,
    binding: &Hash,
    key: Option<&VerifyingKey>,
    expected: Option<&ExpectedChain<'_>>,
) -> Result<ChainReport> {
    let bytes = fs::read(path).map_err(|_| {
        CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(crucible_core::taxonomy::ReasonCode::HashMismatch)
            .with_address("chain: the file cannot be read")
    })?;
    let report = verify_bytes(&bytes, binding, key, expected)?;
    if let Some((_, _, _)) = report.torn {
        // Verification refuses a torn chain: it is repaired by `Chain::open`.
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(crucible_core::taxonomy::ReasonCode::ChainTailTorn)
            .with_address("chain tail is torn"));
    }
    Ok(ChainReport {
        head: report.head,
        events: report.events,
        hashes: report.hashes,
    })
}

/// The `CHAIN_TAIL_TORN` draft for a recovered chain (docs/01 §6.2, docs/20 §1.1).
pub fn torn_tail_draft(torn: &TornTail, chain: &str, ts_unix_ms: i64) -> EventDraft {
    EventDraft::new(
        EventKind::ChainTailTorn,
        serde_json::json!({ "chain": chain }),
        serde_json::json!({
            "chain": chain,
            "last_valid_seq": torn.last_valid_seq,
            "torn_hash": torn.torn_hash.to_b3(),
            "torn_bytes": torn.torn_bytes,
        }),
        ts_unix_ms,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("crucible-chain-{name}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn draft(seq: u64) -> EventDraft {
        EventDraft::new(
            EventKind::PreconditionChecked,
            json!({ "n": seq }),
            json!({ "assertions": 5 }),
            1_765_010_040_123 + seq as i64,
        )
    }

    #[test]
    fn every_event_of_a_signed_chain_is_verified() {
        let dir = scratch("signed");
        let path = dir.join("project.jsonl");
        let key = SigningKey::from_material("crucible test signing key", b"events");
        let other = SigningKey::from_material("crucible test signing key", b"other");
        let binding = first_prev("prj_xp-301", "", "project");
        let write = |signers: [Option<&SigningKey>; 3]| {
            let _ = fs::remove_file(&path);
            let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
            for (index, signer) in signers.into_iter().enumerate() {
                match signer {
                    Some(signer) => chain.append_signed(draft(index as u64), signer).unwrap(),
                    None => chain.append(draft(index as u64)).unwrap(),
                };
            }
        };
        write([Some(&key); 3]);
        let report = verify_signed_file(&path, &binding, &key.verifying_key()).unwrap();
        assert_eq!(report.events, 3);
        // The chain of hashes of both is correct: only the signature tells.
        for signers in [
            [Some(&key), Some(&other), Some(&key)],
            [Some(&key), None, Some(&key)],
            [None; 3],
        ] {
            write(signers);
            assert!(verify_file(&path, &binding).is_ok());
            let refused = verify_signed_file(&path, &binding, &key.verifying_key()).unwrap_err();
            assert!(refused.address.unwrap().contains("the signature"));
        }
    }

    #[test]
    fn the_first_prev_binds_project_run_and_chain() {
        let a = first_prev("prj_xp-301", "", "project");
        let b = first_prev("prj_xp-301", "", "coord");
        let c = first_prev("prj_other", "", "project");
        let d = first_prev("prj_xp-301", "run_1", "project");
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        // The portfolio chain has both empty.
        let e = first_prev("", "", "portfolio");
        assert_ne!(a, e);
    }

    #[test]
    fn append_and_verify() {
        let dir = scratch("append");
        let path = dir.join("project.jsonl");
        let (mut chain, torn) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        assert!(torn.is_none());
        assert!(chain.head().is_none());

        let first = chain.append(draft(1)).unwrap();
        assert_eq!(first.seq, 1);
        assert_eq!(first.prev, chain.binding());
        assert_eq!(first.event_id, "evt_project-1");
        assert_eq!(first.run_id, None);

        let second = chain.append(draft(2)).unwrap();
        assert_eq!(second.seq, 2);
        assert_eq!(second.prev, first.hash().unwrap());

        let report = verify_file(&path, &chain.binding()).unwrap();
        assert_eq!(report.events, 2);
        assert_eq!(report.head.as_ref().unwrap().seq, 2);
        assert_eq!(report.head.as_ref().unwrap().head, second.hash().unwrap());
        assert_eq!(report.hashes.len(), 2);
    }

    #[test]
    fn reopening_continues_the_chain() {
        let dir = scratch("reopen");
        let path = dir.join("project.jsonl");
        {
            let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
            chain.append(draft(1)).unwrap();
        }
        let (mut chain, torn) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        assert!(torn.is_none());
        assert_eq!(chain.head().unwrap().seq, 1);
        let event = chain.append(draft(2)).unwrap();
        assert_eq!(event.seq, 2);
    }

    #[test]
    fn a_chain_cannot_be_transplanted() {
        let dir = scratch("transplant");
        let path = dir.join("project.jsonl");
        {
            let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
            chain.append(draft(1)).unwrap();
        }
        // Same file, another project: the first `prev` no longer matches.
        let binding = first_prev("prj_other", "", "project");
        assert!(verify_file(&path, &binding).is_err());
    }

    #[test]
    fn a_gap_is_a_broken_chain() {
        let dir = scratch("gap");
        let path = dir.join("project.jsonl");
        let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        chain.append(draft(1)).unwrap();
        chain.append(draft(2)).unwrap();
        // Drop the first line: seq 2 is now the first event of the file.
        let bytes = fs::read(&path).unwrap();
        let first_newline = bytes.iter().position(|b| *b == b'\n').unwrap();
        fs::write(&path, &bytes[first_newline + 1..]).unwrap();
        let err = verify_file(&path, &chain.binding()).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvariantBroken);
    }

    #[test]
    fn a_torn_tail_is_moved_aside_and_recorded() {
        let dir = scratch("torn");
        let path = dir.join("project.jsonl");
        let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        chain.append(draft(1)).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"{\"schema\":\"crucible.event.v1\",\"seq\":2");
        fs::write(&path, &bytes).unwrap();

        // Verification refuses the torn chain.
        assert!(verify_file(&path, &chain.binding()).is_err());

        // Opening it repairs it and reports the torn tail.
        let (chain, torn) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        let torn = torn.expect("a torn tail was expected");
        assert_eq!(torn.last_valid_seq, 1);
        assert!(fsutil::torn_path(&path).exists());
        assert_eq!(chain.head().unwrap().seq, 1);

        let draft = torn_tail_draft(&torn, "project", 1_765_010_040_999);
        assert_eq!(draft.kind, EventKind::ChainTailTorn);
        assert_eq!(draft.data["last_valid_seq"], json!(1));
    }

    #[test]
    fn an_unreadable_line_in_the_middle_is_a_broken_chain_and_loses_no_event() {
        let dir = scratch("middle");
        let path = dir.join("project.jsonl");
        let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        for number in 1..=3 {
            chain.append(draft(number)).unwrap();
        }
        let mut bytes = fs::read(&path).unwrap();
        let second = bytes.iter().position(|b| *b == b'\n').unwrap() + 1;
        bytes[second] = b'#';
        fs::write(&path, &bytes).unwrap();

        assert!(verify_file(&path, &chain.binding()).is_err());
        let err = Chain::open(&path, ChainName::Project, "prj_xp-301", "")
            .expect_err("an altered line is not a torn tail");
        assert_eq!(err.code, ErrorCode::InvariantBroken);
        assert_eq!(fs::read(&path).unwrap(), bytes, "nothing is rewritten");
        assert!(!fsutil::torn_path(&path).exists());
    }

    #[test]
    fn an_unterminated_complete_line_is_treated_as_torn() {
        let dir = scratch("unterminated");
        let path = dir.join("project.jsonl");
        let (mut chain, _) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        let event = chain.append(draft(1)).unwrap();
        let line = event.to_line().unwrap();
        // Write the line without its newline.
        fs::write(&path, &line[..line.len() - 1]).unwrap();
        assert!(verify_file(&path, &chain.binding()).is_err());
        let (_, torn) = Chain::open(&path, ChainName::Project, "prj_xp-301", "").unwrap();
        assert!(torn.is_some());
    }
}
