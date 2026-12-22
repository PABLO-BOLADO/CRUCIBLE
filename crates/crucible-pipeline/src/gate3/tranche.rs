//! The tranche and block manifests of GATE 3 (docs/04 §3.2, §3.4, §3.6).
//!
//! * **File unit = tranche:** `B/blocks/<form>/<source>/<block>/<profile>`, so
//!   a failure loses at most one tranche and an `object_union` never collides
//!   (`LB/LB/b0` and `LB/LBLOC/b0`).
//! * **Sealing unit = block:** the block manifest is written when all its
//!   tranches have a verdict from **both** auditors.
//! * **Three hashes per tranche** (docs/04 §3.6): `plan_hash` (the signed-off
//!   plan without the policies), `policy_hash` (the policies of the pair) and
//!   `exec_hash` (the interventions that affect the tranche and the digest of
//!   the dispositions of the parents its rows reference).
//! * **Control totals** (docs/04 §3.4): GATE 4 verifies them, it does not
//!   recompute them.

use std::collections::BTreeMap;

use crucible_core::hash::{Hash, PlainHasher};
use serde::{Deserialize, Serialize};

use super::transform::PairOutcome;

/// The manifest of one tranche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrancheManifest {
    /// `crucible.tranche_manifest.v1`.
    pub schema: String,
    /// `<form>/<source>/<block>/<profile>` (docs/06 §1).
    pub tranche_id: String,
    /// The pair.
    pub pair: String,
    /// The block, numbered **per source object**.
    pub block: u32,
    /// The profile of the tranche.
    pub profile: String,
    /// The hash of the signed-off plan without the policies.
    pub plan_hash: String,
    /// The hash of the policies of the pair.
    pub policy_hash: String,
    /// The hash of the interventions that affect the tranche.
    pub exec_hash: String,
    /// The control totals.
    pub totals: Totals,
    /// The digest of the rows of the tranche, in order.
    pub rows_digest: String,
    /// The digest of this manifest without this field.
    pub manifest_hash: String,
}

/// The control totals of a tranche.
///
/// `a_rows` and `a_cells` count the distinct source rows whose B rows fall in
/// this tranche and every cell of those rows; held rows and the manual-review
/// count are pair-level totals in `PairOutcome::totals` (they have no B
/// profile tranche) and are not written here as zeros (second audit item 8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    /// Rows of A read that produced rows of this tranche (distinct ordinals).
    pub a_rows: u64,
    /// Cells of A of those rows (rows × source columns).
    pub a_cells: u64,
    /// Rows of B written.
    pub b_rows: u64,
    /// Cells of B written.
    pub b_cells: u64,
}

/// The manifest of one block: the sealing unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockManifest {
    /// `crucible.block_manifest.v1`.
    pub schema: String,
    /// `<form>/<source>/<block>`.
    pub block_id: String,
    /// The pair.
    pub pair: String,
    /// The block.
    pub block: u32,
    /// The manifests of its tranches, in profile order.
    pub tranches: Vec<TrancheManifest>,
    /// The Merkle root over the tranche manifests (docs/20 §1.2.1).
    pub merkle_root: String,
    /// `true` when every tranche has a verdict from both auditors.
    pub sealed: bool,
    /// The digest of this manifest without this field.
    pub manifest_hash: String,
}

/// The schema tags.
pub const TRANCHE_SCHEMA: &str = "crucible.tranche_manifest.v1";
/// The schema tag of a block manifest.
pub const BLOCK_SCHEMA: &str = "crucible.block_manifest.v1";

/// Splits the outcome of a pair into tranches by profile and block.
///
/// The block is numbered per source object, from the `rows_per_block` of the
/// extract and the `row_ordinal` of the first row of each tranche.
pub fn tranches_of(
    outcome: &PairOutcome,
    rows_per_block: u64,
    plan_hash: &str,
    policy_hash: &str,
    exec_hash: &str,
    source_columns: u64,
) -> Vec<TrancheManifest> {
    let mut by_block_profile: BTreeMap<(u32, String), Vec<&super::transform::BRow>> =
        BTreeMap::new();
    for row in &outcome.rows {
        let ordinal: u64 = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        let block = (ordinal / rows_per_block.max(1)) as u32;
        by_block_profile
            .entry((block, row.profile.as_str().to_string()))
            .or_default()
            .push(row);
    }
    let table = outcome
        .pair
        .split('\u{2192}')
        .next()
        .unwrap_or_default()
        .to_string();
    let form = outcome
        .pair
        .split('\u{2192}')
        .nth(1)
        .unwrap_or_default()
        .to_string();

    let mut out = Vec::new();
    for ((block, profile), rows) in by_block_profile {
        let mut hasher = PlainHasher::new();
        for row in &rows {
            hasher.update(super::transform::b_row_digest(row).as_bytes());
        }
        let mut source_rows: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
        for row in &rows {
            if let Some(ordinal) = row
                .shadow
                .get("__src_row")
                .and_then(|text| text.parse::<u64>().ok())
            {
                source_rows.insert(ordinal);
            }
        }
        let a_rows = source_rows.len() as u64;
        let totals = Totals {
            a_rows,
            a_cells: a_rows * source_columns,
            b_rows: rows.len() as u64,
            b_cells: rows.iter().map(|row| row.items.len() as u64).sum(),
        };
        let mut manifest = TrancheManifest {
            schema: TRANCHE_SCHEMA.to_string(),
            tranche_id: format!("{form}/{table}/{block}/{profile}"),
            pair: outcome.pair.clone(),
            block,
            profile,
            plan_hash: plan_hash.to_string(),
            policy_hash: policy_hash.to_string(),
            exec_hash: exec_hash.to_string(),
            totals,
            rows_digest: hasher.finish().to_b3(),
            manifest_hash: String::new(),
        };
        manifest.manifest_hash = tranche_digest(&manifest);
        out.push(manifest);
    }
    out
}

/// The digest of a tranche manifest over its canonical form without the
/// digest field.
pub fn tranche_digest(manifest: &TrancheManifest) -> String {
    let mut copy = manifest.clone();
    copy.manifest_hash = String::new();
    let value = crucible_core::jcs::to_value(&copy).unwrap_or_default();
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes).to_b3()
}

/// Seals a block: the manifest is written only when every tranche has a
/// verdict from both auditors (docs/04 §3.2).
pub fn seal_block(
    pair: &str,
    form: &str,
    table: &str,
    block: u32,
    tranches: Vec<TrancheManifest>,
    both_verdicts: bool,
) -> BlockManifest {
    // The leaves are the digests of the tranche manifests, in profile order.
    let leaves: Vec<Hash> = tranches
        .iter()
        .map(|tranche| Hash::of(tranche.manifest_hash.as_bytes()))
        .collect();
    let root = merkle_root(&leaves);
    let mut manifest = BlockManifest {
        schema: BLOCK_SCHEMA.to_string(),
        block_id: format!("{form}/{table}/{block}"),
        pair: pair.to_string(),
        block,
        tranches,
        merkle_root: root,
        sealed: both_verdicts,
        manifest_hash: String::new(),
    };
    manifest.manifest_hash = block_digest(&manifest);
    manifest
}

/// The digest of a block manifest over its canonical form without the digest
/// field.
pub fn block_digest(manifest: &BlockManifest) -> String {
    let mut copy = manifest.clone();
    copy.manifest_hash = String::new();
    let value = crucible_core::jcs::to_value(&copy).unwrap_or_default();
    let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
    Hash::of(&bytes).to_b3()
}

/// The Merkle root over a list of leaf digests, in order (docs/20 §1.2.1).
///
/// The tree is binary and left-complete: at each level the leaves are paired in
/// order and an odd leaf is promoted unchanged.
pub fn merkle_root(leaves: &[Hash]) -> String {
    if leaves.is_empty() {
        // `root([]) = BLAKE3(0x02)` (docs/20 §1.2.1): the same root as
        // `crucible_core::merkle::empty_root` and the Python verifier.
        return Hash::of(&[0x02u8]).to_b3();
    }
    let mut level: Vec<Hash> = leaves.to_vec();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut index = 0;
        while index < level.len() {
            if index + 1 < level.len() {
                let mut hasher = PlainHasher::new();
                hasher.update(&[0x01u8]);
                hasher.update(level[index].as_bytes());
                hasher.update(level[index + 1].as_bytes());
                next.push(hasher.finish());
            } else {
                next.push(level[index]);
            }
            index += 2;
        }
        level = next;
    }
    level[0].to_b3()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tranche(block: u32, profile: &str) -> TrancheManifest {
        let mut manifest = TrancheManifest {
            schema: TRANCHE_SCHEMA.to_string(),
            tranche_id: format!("LB/LB/{block}/{profile}"),
            pair: "LB\u{2192}LB".to_string(),
            block,
            profile: profile.to_string(),
            plan_hash: "b3:plan".to_string(),
            policy_hash: "b3:policy".to_string(),
            exec_hash: "b3:exec".to_string(),
            totals: Totals::default(),
            rows_digest: "b3:rows".to_string(),
            manifest_hash: String::new(),
        };
        manifest.manifest_hash = tranche_digest(&manifest);
        manifest
    }

    #[test]
    fn the_totals_count_the_source_rows_and_cells_of_the_tranche() {
        let row = crate::gate3::transform::BRow {
            b_id: "LB#LB:0.0".to_string(),
            key: crate::gate3::transform::StructuralKey {
                form: "LB".to_string(),
                ..Default::default()
            },
            items: [
                ("A".to_string(), "1".to_string()),
                ("B".to_string(), "2".to_string()),
            ]
            .into_iter()
            .collect(),
            profile: crate::gate3::transform::Profile::T1,
            multiplexed: false,
            shadow: [("__src_row".to_string(), "0".to_string())]
                .into_iter()
                .collect(),
            defects: Vec::new(),
        };
        let outcome = PairOutcome {
            pair: "LB\u{2192}LB".to_string(),
            rows: vec![row],
            ..Default::default()
        };
        let manifests = tranches_of(&outcome, 100, "b3:p", "b3:pol", "b3:e", 7);
        assert_eq!(manifests.len(), 1);
        let totals = &manifests[0].totals;
        assert_eq!(totals.a_rows, 1);
        assert_eq!(totals.a_cells, 7);
        assert_eq!(totals.b_rows, 1);
        assert_eq!(totals.b_cells, 2);
    }

    #[test]
    fn the_tranche_id_names_the_form_the_source_the_block_and_the_profile() {
        let manifest = tranche(0, "T1");
        assert_eq!(manifest.tranche_id, "LB/LB/0/T1");
        // An `object_union` never collides: the source object is in the path.
        let other = TrancheManifest {
            tranche_id: "LB/LBLOC/0/T1".to_string(),
            ..manifest.clone()
        };
        assert_ne!(manifest.tranche_id, other.tranche_id);
    }

    #[test]
    fn the_manifest_hash_covers_every_field_but_itself() {
        let manifest = tranche(0, "T1");
        let mut altered = manifest.clone();
        altered.exec_hash = "b3:other".to_string();
        assert_ne!(tranche_digest(&altered), manifest.manifest_hash);
        // The field itself is not part of the digest.
        let mut again = manifest.clone();
        again.manifest_hash = "b3:whatever".to_string();
        assert_eq!(tranche_digest(&again), manifest.manifest_hash);
    }

    #[test]
    fn a_block_is_sealed_only_with_both_verdicts() {
        let tranches = vec![tranche(0, "T1"), tranche(0, "T5")];
        let open = seal_block("LB\u{2192}LB", "LB", "LB", 0, tranches.clone(), false);
        assert!(!open.sealed, "no verdict from both auditors: not sealed");
        let sealed = seal_block("LB\u{2192}LB", "LB", "LB", 0, tranches, true);
        assert!(sealed.sealed);
        assert_eq!(sealed.merkle_root, open.merkle_root);
        assert_eq!(sealed.tranches.len(), 2);
    }

    #[test]
    fn the_merkle_root_changes_with_the_tranches() {
        let one = seal_block("LB\u{2192}LB", "LB", "LB", 0, vec![tranche(0, "T1")], true);
        let two = seal_block(
            "LB\u{2192}LB",
            "LB",
            "LB",
            0,
            vec![tranche(0, "T1"), tranche(0, "T5")],
            true,
        );
        assert_ne!(one.merkle_root, two.merkle_root);
    }
}
