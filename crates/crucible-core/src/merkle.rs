//! Merkle tree (docs/20 §1.2.1, normative annex H-73).
//!
//! ```text
//! leaf(x)        = BLAKE3( 0x00 ‖ x )
//! node(l, r)     = BLAKE3( 0x01 ‖ l ‖ r )
//! root([])       = BLAKE3( 0x02 )
//! root([x])      = leaf(x)
//! root(x1..xn)   = pair left to right; an ODD node MOVES UP UNCHANGED
//! ```
//!
//! * Leaf/node separation by the first byte: a leaf can never pass for a node.
//! * The odd node is **not** duplicated: duplicating it would make `[a, b, c]`
//!   and `[a, b, c, c]` give the same root.
//! * **No key**: the root is verified without `K`.
//! * Leaf order is always by the bytes of an identifier, never by arrival
//!   (docs/20 §1.2.1 table); the caller sorts before building the tree.

use crate::hash::Hash;

/// Side of a proof step: where the sibling of the current node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The sibling is on the left: `node(sibling, current)`.
    Left,
    /// The sibling is on the right: `node(current, sibling)`.
    Right,
}

/// One step of an inclusion proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProofStep {
    /// Where the sibling sits.
    pub side: Side,
    /// Hash of the sibling.
    pub hash: Hash,
}

/// `leaf(x) = BLAKE3(0x00 ‖ x)`.
pub fn leaf(x: &[u8]) -> Hash {
    let mut buf = Vec::with_capacity(1 + x.len());
    buf.push(0x00);
    buf.extend_from_slice(x);
    Hash::of(&buf)
}

/// `node(l, r) = BLAKE3(0x01 ‖ l ‖ r)`.
pub fn node(left: &Hash, right: &Hash) -> Hash {
    let mut buf = Vec::with_capacity(1 + 64);
    buf.push(0x01);
    buf.extend_from_slice(left.as_bytes());
    buf.extend_from_slice(right.as_bytes());
    Hash::of(&buf)
}

/// `root([]) = BLAKE3(0x02)`.
pub fn empty_root() -> Hash {
    Hash::of(&[0x02])
}

/// Root of the tree over `leaves` (raw byte strings), in the given order.
pub fn root_of_bytes(leaves: &[Vec<u8>]) -> Hash {
    if leaves.is_empty() {
        return empty_root();
    }
    let mut level: Vec<Hash> = leaves.iter().map(|x| leaf(x)).collect();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let (pairs, remainder) = level.as_chunks::<2>();
        for pair in pairs {
            next.push(node(&pair[0], &pair[1]));
        }
        if let [odd] = remainder {
            // The odd node moves up unchanged; it is never duplicated.
            next.push(*odd);
        }
        level = next;
    }
    level[0]
}

/// Root of the tree over digests (the digests' raw bytes are the leaves).
pub fn root_of_hashes(leaves: &[Hash]) -> Hash {
    let owned: Vec<Vec<u8>> = leaves.iter().map(|h| h.as_bytes().to_vec()).collect();
    root_of_bytes(&owned)
}

/// Inclusion proof of `index` in the tree over `leaves`.
///
/// A level where the node moved up without a partner contributes no element.
pub fn proof_of_bytes(leaves: &[Vec<u8>], index: usize) -> Option<Vec<ProofStep>> {
    if index >= leaves.len() {
        return None;
    }
    let mut level: Vec<Hash> = leaves.iter().map(|x| leaf(x)).collect();
    let mut position = index;
    let mut steps = Vec::new();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let (pairs, remainder) = level.as_chunks::<2>();
        for pair in pairs {
            next.push(node(&pair[0], &pair[1]));
        }
        let odd_moved_up = if let [odd] = remainder {
            next.push(*odd);
            true
        } else {
            false
        };
        if position.is_multiple_of(2) && !(odd_moved_up && position == level.len() - 1) {
            // The sibling is on the right, unless this node is the odd one
            // that moves up unchanged.
            if position + 1 < level.len() {
                steps.push(ProofStep {
                    side: Side::Right,
                    hash: level[position + 1],
                });
            }
        } else if position % 2 == 1 {
            steps.push(ProofStep {
                side: Side::Left,
                hash: level[position - 1],
            });
        }
        position /= 2;
        level = next;
    }
    Some(steps)
}

/// Inclusion proof over digests.
pub fn proof_of_hashes(leaves: &[Hash], index: usize) -> Option<Vec<ProofStep>> {
    let owned: Vec<Vec<u8>> = leaves.iter().map(|h| h.as_bytes().to_vec()).collect();
    proof_of_bytes(&owned, index)
}

/// Verifies an inclusion proof against `root`.
///
/// The proof carries no index: the position is known to the verifier from the
/// artifact it is verifying, because leaf order is by identifier bytes
/// (docs/20 §1.2.1).
pub fn verify(root: &Hash, leaf_value: &[u8], steps: &[ProofStep]) -> bool {
    let mut current = leaf(leaf_value);
    for step in steps {
        current = match step.side {
            Side::Left => node(&step.hash, &current),
            Side::Right => node(&current, &step.hash),
        };
    }
    &current == root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaves(n: usize) -> Vec<Vec<u8>> {
        (0..n).map(|i| format!("leaf-{i}").into_bytes()).collect()
    }

    #[test]
    fn single_leaf_root_is_the_leaf() {
        let one = leaves(1);
        assert_eq!(root_of_bytes(&one), leaf(&one[0]));
    }

    #[test]
    fn empty_root_is_the_documented_constant() {
        assert_eq!(root_of_bytes(&[]), Hash::of(&[0x02]));
    }

    #[test]
    fn odd_node_is_not_duplicated() {
        let three = leaves(3);
        let four_with_duplicate = vec![
            three[0].clone(),
            three[1].clone(),
            three[2].clone(),
            three[2].clone(),
        ];
        assert_ne!(root_of_bytes(&three), root_of_bytes(&four_with_duplicate));
    }

    #[test]
    fn leaf_and_node_are_separated() {
        // A leaf can never pass for a node: the first byte differs.
        let a = leaf(b"x");
        let b = node(&a, &a);
        assert_ne!(a, b);
    }

    #[test]
    fn proofs_verify_for_every_position() {
        for n in 1..=9 {
            let items = leaves(n);
            let root = root_of_bytes(&items);
            for index in 0..n {
                let steps = proof_of_bytes(&items, index).expect("proof");
                assert!(verify(&root, &items[index], &steps), "n={n} index={index}");
            }
        }
    }

    #[test]
    fn a_wrong_leaf_does_not_verify() {
        let items = leaves(5);
        let root = root_of_bytes(&items);
        let steps = proof_of_bytes(&items, 2).expect("proof");
        assert!(!verify(&root, b"leaf-3", &steps));
    }

    #[test]
    fn tree_is_order_sensitive() {
        let mut items = leaves(4);
        let a = root_of_bytes(&items);
        items.swap(1, 2);
        assert_ne!(a, root_of_bytes(&items));
    }
}
