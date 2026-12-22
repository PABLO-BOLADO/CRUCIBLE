//! The global root and the external anchor (docs/20 §1.2.3, §1.2.4).
//!
//! ```text
//! global root = root([JCS({"chain": c, "seq": s, "head": h}) for each chain,
//!                     in byte order of c])
//! ```
//!
//! * At each sign-off (and at the close act) the coordinator emits
//!   `CHAIN_ANCHORED` with the global root and the head of each chain. The
//!   screen shows 64 hexadecimal characters and the 12-character short code,
//!   and the signer notes it **off the machine**.
//! * **Verification:** each anchor `(chain, seq, head)` must be a **prefix** of
//!   the final chain: event `seq` of that chain must have exactly that hash.
//!   Without an external anchor, whoever controls the machine can rebuild the
//!   whole chain before sealing; with it, they can only rebuild what came
//!   after the last anchor.

use crate::chain::ChainHead;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::jcs;
use crucible_core::merkle;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// An external anchor: the global root and the head of each chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    /// Global root at the time of the anchor.
    pub global_root: Hash,
    /// Head of each chain, in byte order of the chain name.
    pub heads: Vec<ChainHeadRef>,
}

/// One head inside an anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainHeadRef {
    /// Chain name.
    pub chain: String,
    /// Sequence number of the last event at the time of the anchor.
    pub seq: u64,
    /// Hash of that event.
    pub head: Hash,
}

impl From<&ChainHead> for ChainHeadRef {
    fn from(head: &ChainHead) -> Self {
        ChainHeadRef {
            chain: head.chain.clone(),
            seq: head.seq,
            head: head.head,
        }
    }
}

/// The leaf of the global tree: `JCS({"chain": c, "seq": s, "head": h})`.
pub fn head_leaf(chain: &str, seq: u64, head: &Hash) -> Result<Vec<u8>> {
    jcs::jcs(&json!({ "chain": chain, "seq": seq, "head": head.to_b3() }))
        .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("global root leaf"))
}

/// `global root` over the heads, in byte order of the chain name.
pub fn global_root(heads: &[ChainHead]) -> Result<Hash> {
    let mut ordered: Vec<&ChainHead> = heads.iter().collect();
    ordered.sort_by(|a, b| a.chain.as_bytes().cmp(b.chain.as_bytes()));
    let mut leaves = Vec::with_capacity(ordered.len());
    for head in ordered {
        leaves.push(head_leaf(&head.chain, head.seq, &head.head)?);
    }
    Ok(merkle::root_of_bytes(&leaves))
}

/// Builds an anchor from the current heads.
pub fn anchor(heads: &[ChainHead]) -> Result<Anchor> {
    let global = global_root(heads)?;
    let mut ordered: Vec<ChainHeadRef> = heads.iter().map(ChainHeadRef::from).collect();
    ordered.sort_by(|a, b| a.chain.as_bytes().cmp(b.chain.as_bytes()));
    Ok(Anchor {
        global_root: global,
        heads: ordered,
    })
}

/// The 12-character short code of the global root (docs/10 §0).
pub fn short_code(root: &Hash) -> String {
    root.short_code()
}

/// Verifies an anchor against the current state of the chains.
///
/// `hashes` maps `chain -> (seq -> hash)`; it comes from verifying every chain
/// file. Each anchored head must be a **prefix** of the final chain.
pub fn verify_anchor(
    anchor: &Anchor,
    hashes: &BTreeMap<String, BTreeMap<u64, Hash>>,
) -> Result<()> {
    for head in &anchor.heads {
        let chain = hashes.get(&head.chain).ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvariantBroken)
                .with_address(format!("anchored chain {} is missing", head.chain))
        })?;
        let actual = chain.get(&head.seq).ok_or_else(|| {
            CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                "anchored seq {} of {} is missing: the chain was truncated",
                head.seq, head.chain
            ))
        })?;
        if actual != &head.head {
            return Err(
                CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!(
                    "anchored head of {} at seq {} does not match: the chain was rebuilt",
                    head.chain, head.seq
                )),
            );
        }
    }
    // The global root must also match the heads it was computed from.
    let heads: Vec<ChainHead> = anchor
        .heads
        .iter()
        .map(|h| ChainHead {
            chain: h.chain.clone(),
            seq: h.seq,
            head: h.head,
        })
        .collect();
    if global_root(&heads)? != anchor.global_root {
        return Err(CrucibleError::new(ErrorCode::InvariantBroken)
            .with_address("anchor global root does not match its heads"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heads() -> Vec<ChainHead> {
        vec![
            ChainHead {
                chain: "coord".to_string(),
                seq: 12,
                head: Hash::of(b"coord-12"),
            },
            ChainHead {
                chain: "w00".to_string(),
                seq: 3,
                head: Hash::of(b"w00-3"),
            },
            ChainHead {
                chain: "broker".to_string(),
                seq: 1,
                head: Hash::of(b"broker-1"),
            },
        ]
    }

    #[test]
    fn the_global_root_is_order_independent_but_name_ordered() {
        let a = global_root(&heads()).unwrap();
        let mut shuffled = heads();
        shuffled.reverse();
        let b = global_root(&shuffled).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn a_different_head_changes_the_root() {
        let a = global_root(&heads()).unwrap();
        let mut changed = heads();
        changed[0].head = Hash::of(b"coord-13");
        assert_ne!(a, global_root(&changed).unwrap());
    }

    #[test]
    fn an_empty_set_has_the_empty_root() {
        assert_eq!(global_root(&[]).unwrap(), merkle::empty_root());
    }

    #[test]
    fn the_leaf_is_canonical_json() {
        let leaf = head_leaf("coord", 12, &Hash::of(b"x")).unwrap();
        let text = String::from_utf8(leaf).unwrap();
        assert!(text.starts_with("{\"chain\":\"coord\",\"head\":\"b3:"));
        assert!(text.ends_with("\"seq\":12}"));
    }

    #[test]
    fn an_anchor_verifies_as_a_prefix() {
        let anchor = anchor(&heads()).unwrap();
        let mut hashes: BTreeMap<String, BTreeMap<u64, Hash>> = BTreeMap::new();
        hashes.insert(
            "coord".to_string(),
            [(12u64, Hash::of(b"coord-12"))].into_iter().collect(),
        );
        hashes.insert(
            "w00".to_string(),
            [(3u64, Hash::of(b"w00-3"))].into_iter().collect(),
        );
        hashes.insert(
            "broker".to_string(),
            [(1u64, Hash::of(b"broker-1"))].into_iter().collect(),
        );
        assert!(verify_anchor(&anchor, &hashes).is_ok());
    }

    #[test]
    fn a_truncated_chain_is_detected() {
        let anchor = anchor(&heads()).unwrap();
        let mut hashes: BTreeMap<String, BTreeMap<u64, Hash>> = BTreeMap::new();
        hashes.insert(
            "coord".to_string(),
            [(11u64, Hash::of(b"coord-11"))].into_iter().collect(),
        );
        hashes.insert(
            "w00".to_string(),
            [(3u64, Hash::of(b"w00-3"))].into_iter().collect(),
        );
        hashes.insert(
            "broker".to_string(),
            [(1u64, Hash::of(b"broker-1"))].into_iter().collect(),
        );
        let err = verify_anchor(&anchor, &hashes).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvariantBroken);
    }

    #[test]
    fn a_rebuilt_chain_is_detected() {
        let anchor = anchor(&heads()).unwrap();
        let mut hashes: BTreeMap<String, BTreeMap<u64, Hash>> = BTreeMap::new();
        hashes.insert(
            "coord".to_string(),
            [(12u64, Hash::of(b"rebuilt"))].into_iter().collect(),
        );
        hashes.insert(
            "w00".to_string(),
            [(3u64, Hash::of(b"w00-3"))].into_iter().collect(),
        );
        hashes.insert(
            "broker".to_string(),
            [(1u64, Hash::of(b"broker-1"))].into_iter().collect(),
        );
        assert!(verify_anchor(&anchor, &hashes).is_err());
    }

    #[test]
    fn the_short_code_is_twelve_hex_characters() {
        let root = global_root(&heads()).unwrap();
        assert_eq!(short_code(&root).len(), 12);
    }
}
