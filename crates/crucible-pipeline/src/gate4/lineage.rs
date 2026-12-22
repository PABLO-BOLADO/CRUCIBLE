//! The B ↔ A lineage closure of docs/04 §4.9 and the `crucible.lineage.v1`
//! manifest of docs/20 §11.8 (test 113, H-251).
//!
//! The closure is computed over **100 % of the cells** of A and of B, in both
//! directions, and the engine and `verifier-py` compute the root
//! **independently**: the two must be equal.
//!
//! | Leaf | What it binds |
//! | --- | --- |
//! | a cell of A | its address, its outcome and the rule that produced it |
//! | a cell of B | its address, its origin and the cells of A it derives from |
//!
//! The tree is binary and left-complete; an odd leaf is promoted unchanged.
//! **`unexplained` must be 0**: a cell of B with no origin, a cell of A that is
//! consumed by nothing and has no outcome, an altered B cell and a wrong rule
//! reference are each detected and block sign-off 2.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

use crucible_core::canonical::RawValue;
use crucible_core::error::{CrucibleError, ErrorCode};
use crucible_core::hash::{Hash, PlainHasher};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::gate3::coverage::{ACellDisposition, Coverage};
use crate::gate3::transform::{BRow, Held, PairOutcome};

/// The outcomes of the rows of a pair, classified the way `coverage_of` does:
/// a cell of a consumed column is `consumed` only when its row reached B; a
/// held row keeps its hold, a row a signed decision keeps out of B takes the
/// disposition of the decision, and a dropped column is `dropped`.
struct RowOutcomes<'a> {
    held: BTreeMap<u64, Held>,
    skipped: BTreeMap<u64, &'a str>,
    loaded: BTreeSet<u64>,
}

impl<'a> RowOutcomes<'a> {
    fn of(outcome: &'a PairOutcome) -> Self {
        RowOutcomes {
            held: outcome
                .held
                .iter()
                .map(|row| (row.row_ordinal, row.held))
                .collect(),
            skipped: outcome
                .skipped
                .iter()
                .map(|row| (row.row_ordinal, row.outcome.as_str()))
                .collect(),
            loaded: outcome
                .rows
                .iter()
                .filter_map(|row| {
                    row.shadow
                        .get("__src_row")
                        .and_then(|text| text.parse::<u64>().ok())
                })
                .collect(),
        }
    }

    fn classify(
        &self,
        ordinal: u64,
        qualified: &str,
        consumed: &BTreeSet<String>,
    ) -> ACellDisposition {
        if !consumed.contains(qualified) {
            return ACellDisposition::Dropped;
        }
        if let Some(held) = self.held.get(&ordinal) {
            return match held {
                Held::PendingDecision => ACellDisposition::PendingDecision,
                Held::Rejected => ACellDisposition::Rejected,
                Held::Quarantined => ACellDisposition::Quarantined,
                Held::ExplodedEmpty => ACellDisposition::ExplodedEmpty,
            };
        }
        if let Some(skipped) = self.skipped.get(&ordinal) {
            return if *skipped == "LOADED_SUPPLEMENTAL" {
                ACellDisposition::Consumed
            } else if *skipped == "SPONSOR_DECLINED" {
                ACellDisposition::SponsorDeclined
            } else {
                ACellDisposition::NoInformation
            };
        }
        if self.loaded.contains(&ordinal) {
            return ACellDisposition::Consumed;
        }
        // A row the outcome does not list at all (a supplemental pair reads
        // only the rows a decision sends to it) is not a held or a skipped
        // row; its consumed cells keep the `consumed` outcome.
        ACellDisposition::Consumed
    }
}

/// Which closure was computed (docs/20 §11.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Closure {
    /// B ↔ A, before the load.
    Ab,
    /// A → B → V, after the readback.
    Abv,
}

/// One leaf of the tree: a cell of A or a cell of B, with what binds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaf {
    /// `A` or `B`.
    pub side: String,
    /// The address of the cell: `<object>!<letter><row>` or the identity of B.
    pub address: String,
    /// The digest of the value; never the value.
    pub value_digest: String,
    /// The outcome of a cell of A, or the origin of a cell of B.
    pub outcome: String,
    /// The rule or the mapping that produced it.
    pub rule: String,
}

impl Leaf {
    /// The digest of the leaf, over its canonical form.
    pub fn digest(&self) -> Hash {
        let value = crucible_core::jcs::to_value(self).unwrap_or_default();
        let bytes = crucible_core::jcs::jcs(&value).unwrap_or_default();
        Hash::of(&bytes)
    }
}

/// Why a closure is not acceptable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineageError {
    /// A cell of B has no origin (test 113).
    BCellWithoutOrigin {
        /// The identity of the row in B.
        b_id: String,
        /// The item.
        item: String,
    },
    /// A cell of A is consumed by nothing and has no outcome.
    ACellWithoutOutcome {
        /// The address of the cell.
        address: String,
    },
    /// A cell of B derives from a cell of A that does not exist.
    DanglingOrigin {
        /// The identity of the row in B.
        b_id: String,
        /// The item.
        item: String,
        /// The address of A it names.
        source: String,
    },
    /// A value of V that is neither equal nor a classified rule effect
    /// blocks the closure (docs/04 section 5.13).
    MismatchInV {
        /// The structural key of the row in V.
        key: String,
        /// The column of the extract.
        column: String,
    },
    /// The two roots differ.
    RootMismatch {
        /// The engine's root.
        engine: String,
        /// The verifier's root.
        verifier: String,
    },
}

impl LineageError {
    /// The host error this refusal maps to.
    pub fn to_crucible(&self) -> CrucibleError {
        let address = match self {
            LineageError::BCellWithoutOrigin { b_id, item } => {
                format!("gate4: lineage: B!{b_id}.{item} has no origin")
            }
            LineageError::ACellWithoutOutcome { address } => {
                format!("gate4: lineage: A!{address} has no outcome")
            }
            LineageError::DanglingOrigin { b_id, item, source } => format!(
                "gate4: lineage: B!{b_id}.{item} derives from {source}, which is not a cell of A"
            ),
            LineageError::MismatchInV { key, column } => {
                format!("gate4: lineage: V!{key}.{column} is neither equal nor a rule effect")
            }
            LineageError::RootMismatch { engine, verifier } => format!(
                "gate4: lineage: the engine root {engine} and the verifier root {verifier} differ"
            ),
        };
        CrucibleError::new(ErrorCode::InvariantBroken).with_address(address)
    }
}

/// The manifest of a closure (docs/20 §11.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageManifest {
    /// `crucible.lineage.v1`.
    pub schema: String,
    /// The project.
    pub project_id: String,
    /// The run.
    pub run_id: String,
    /// Which closure.
    pub closure: Closure,
    /// The signed-off plan.
    pub plan_hash: String,
    /// The contract.
    pub contract_hash: String,
    /// The readback, for the `abv` closure.
    pub readback: Option<serde_json::Value>,
    /// The cells of each side.
    pub cells: Cells,
    /// The outcomes of the cells of A.
    pub outcomes: Outcomes,
    /// The cells of V per class, for the `abv` closure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v_classes: Option<VClasses>,
    /// Always 0: a closure with an unexplained cell is refused.
    pub unexplained: u64,
    /// The root the engine computed.
    pub root_engine: String,
    /// The root `verifier-py` computed, or `null` when the engine has not run
    /// the independent verifier over this closure (Q-65, W0): it is never a
    /// copy of `root_engine`.
    #[serde(default)]
    pub root_verifier_py: Option<String>,
    /// The root that goes in the sign-off.
    pub root: String,
}

/// The cell counts of a closure.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cells {
    /// Cells of A.
    pub a: u64,
    /// Cells of B.
    pub b: u64,
    /// Cells of V, for the `abv` closure.
    pub v: u64,
}

/// The outcomes of the cells of A.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcomes {
    /// A cell a mapping consumed.
    #[serde(rename = "CONSUMED")]
    pub consumed: u64,
    /// A cell proven to carry no information.
    #[serde(rename = "NO_INFORMATION")]
    pub no_information: u64,
    /// A cell the sponsor declined.
    #[serde(rename = "SPONSOR_DECLINED")]
    pub sponsor_declined: u64,
}

/// The classes of the cells of V.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VClasses {
    /// The value read from V equals the expected one.
    #[serde(rename = "EQUAL")]
    pub equal: u64,
    /// The difference is the effect of a rule of the design.
    #[serde(rename = "RULE_EFFECT")]
    pub rule_effect: u64,
}

/// The schema tag.
pub const SCHEMA: &str = "crucible.lineage.v1";

/// The Merkle root over a list of leaf digests, in order (docs/20 §1.2.1).
pub fn merkle_root(leaves: &[Hash]) -> Hash {
    if leaves.is_empty() {
        // `root([]) = BLAKE3(0x02)`: the empty tree has its own root, so an
        // empty list and a list of one empty leaf never collide.
        return Hash::of(&[0x02u8]);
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
    level[0]
}

/// The leaves of A and of B, in order, with the outcomes of A.
///
/// `a_cells` are the addresses of the cells of A with their outcome, in
/// `(row, column)` order; `origins` maps `(b_id, item)` to the address of the
/// cell of A it derives from and the rule that produced it.
fn leaves_ab(
    outcome: &PairOutcome,
    a_cells: &BTreeMap<String, (String, ACellDisposition)>,
    origins: &BTreeMap<(String, String), (String, String)>,
) -> Result<(Vec<Leaf>, Outcomes, u64), LineageError> {
    let mut leaves: Vec<Leaf> = Vec::new();
    let mut outcomes = Outcomes::default();
    let mut b_cells = 0u64;

    // The cells of A, in address order.
    for (address, (value_digest, disposition)) in a_cells {
        let outcome_name = match disposition {
            ACellDisposition::Consumed => {
                outcomes.consumed += 1;
                "CONSUMED"
            }
            ACellDisposition::Dropped | ACellDisposition::NoInformation => {
                outcomes.no_information += 1;
                "NO_INFORMATION"
            }
            ACellDisposition::SponsorDeclined => {
                outcomes.sponsor_declined += 1;
                "SPONSOR_DECLINED"
            }
            ACellDisposition::PendingDecision
            | ACellDisposition::Rejected
            | ACellDisposition::Quarantined
            | ACellDisposition::ExplodedEmpty
            | ACellDisposition::Deferred => {
                // A cell that waits for a decision has no outcome yet: the
                // closure cannot be signed.
                return Err(LineageError::ACellWithoutOutcome {
                    address: address.clone(),
                });
            }
        };
        leaves.push(Leaf {
            side: "A".to_string(),
            address: address.clone(),
            value_digest: value_digest.clone(),
            outcome: outcome_name.to_string(),
            rule: String::new(),
        });
    }

    // The cells of B, in `(b_id, item)` order.
    let mut b_addresses: BTreeMap<(String, String), String> = BTreeMap::new();
    for row in &outcome.rows {
        for (item, value) in &row.items {
            b_addresses.insert((row.b_id.clone(), item.to_string()), digest_of_text(value));
        }
    }
    for ((b_id, item), value_digest) in &b_addresses {
        let Some((source, rule)) = origins.get(&(b_id.clone(), item.clone())) else {
            return Err(LineageError::BCellWithoutOrigin {
                b_id: b_id.clone(),
                item: item.clone(),
            });
        };
        // A constant derives from no cell of A (docs/03 section 2.2).
        let origin = if source.is_empty() {
            "constant"
        } else {
            if !a_cells.contains_key(source) {
                return Err(LineageError::DanglingOrigin {
                    b_id: b_id.clone(),
                    item: item.clone(),
                    source: source.clone(),
                });
            }
            "derived"
        };
        leaves.push(Leaf {
            side: "B".to_string(),
            address: format!("{b_id}.{item}"),
            value_digest: value_digest.clone(),
            outcome: origin.to_string(),
            rule: rule.clone(),
        });
        b_cells += 1;
    }

    Ok((leaves, outcomes, b_cells))
}

/// The Merkle tree of docs/20 §1.2.1, fed **one leaf at a time**.
///
/// It computes exactly what [`merkle_root`] computes — a node is
/// `BLAKE3(0x01 ‖ left ‖ right)` and an odd node moves up unchanged — while
/// holding one node per level instead of a whole level. A closure over tens of
/// millions of leaves is then computed in constant memory (block 20b).
#[derive(Debug, Default)]
pub struct MerkleStream {
    /// The node of each level that still waits for its sibling.
    levels: Vec<Option<Hash>>,
    /// The number of leaves pushed.
    count: u64,
}

impl MerkleStream {
    /// An empty tree.
    pub fn new() -> Self {
        MerkleStream {
            levels: Vec::new(),
            count: 0,
        }
    }

    /// One more leaf, in order.
    pub fn push(&mut self, leaf: Hash) {
        self.count += 1;
        let mut node = leaf;
        let mut level = 0usize;
        loop {
            if level == self.levels.len() {
                self.levels.push(None);
            }
            match self.levels[level].take() {
                None => {
                    self.levels[level] = Some(node);
                    return;
                }
                Some(left) => {
                    node = merge_nodes(left, node);
                    level += 1;
                }
            }
        }
    }

    /// The number of leaves pushed.
    pub fn len(&self) -> u64 {
        self.count
    }

    /// `true` when no leaf was pushed.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The root: the odd node of each level moves up unchanged, bottom-up
    /// (docs/20 §1.2.1).
    pub fn finish(self) -> Hash {
        if self.count == 0 {
            return Hash::of(&[0x02u8]);
        }
        let mut carry: Option<Hash> = None;
        for level in self.levels {
            let node = match (level, carry) {
                (Some(left), Some(right)) => Some(merge_nodes(left, right)),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            };
            carry = node;
        }
        carry.unwrap_or_else(|| Hash::of(&[0x02u8]))
    }
}

/// `BLAKE3(0x01 ‖ left ‖ right)`: a node of the tree (docs/20 §1.2.1).
fn merge_nodes(left: Hash, right: Hash) -> Hash {
    let mut hasher = PlainHasher::new();
    hasher.update(&[0x01u8]);
    hasher.update(left.as_bytes());
    hasher.update(right.as_bytes());
    hasher.finish()
}

/// The decimal text of `n` in `buffer`, without allocating.
fn decimal_bytes(mut n: u64, buffer: &mut [u8; 20]) -> &[u8] {
    if n == 0 {
        buffer[19] = b'0';
        return &buffer[19..];
    }
    let mut index = 20;
    while n > 0 {
        index -= 1;
        buffer[index] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    &buffer[index..]
}

/// The order of two addresses `<letter><ordinal>` by the bytes of the whole
/// text, without allocating.
fn cmp_address(
    left_letter: &str,
    left_ordinal: u64,
    right_letter: &str,
    right_ordinal: u64,
) -> std::cmp::Ordering {
    let mut left_buffer = [0u8; 20];
    let mut right_buffer = [0u8; 20];
    let left_digits = decimal_bytes(left_ordinal, &mut left_buffer);
    let right_digits = decimal_bytes(right_ordinal, &mut right_buffer);
    left_letter
        .as_bytes()
        .iter()
        .chain(left_digits.iter())
        .cmp(right_letter.as_bytes().iter().chain(right_digits.iter()))
}

/// The ordinals `0..rows` in the byte order of their decimal text.
///
/// `1, 10, 100, 1000, …, 2, 20, …`: a walk of the digit trie, which visits
/// every ordinal once without sorting anything.
#[derive(Debug)]
pub struct OrdinalsInTextOrder {
    rows: u64,
    stack: Vec<(u64, u8)>,
    first: bool,
}

impl OrdinalsInTextOrder {
    /// The ordinals below `rows`, in text order.
    pub fn new(rows: u64) -> Self {
        OrdinalsInTextOrder {
            rows,
            stack: vec![(0, 1)],
            first: true,
        }
    }
}

impl Iterator for OrdinalsInTextOrder {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.first {
            self.first = false;
            if self.rows > 0 {
                return Some(0);
            }
        }
        loop {
            let (prefix, digit) = self.stack.last_mut()?;
            if *digit > 9 {
                self.stack.pop();
                continue;
            }
            let next = *digit;
            *digit += 1;
            let child = *prefix * 10 + u64::from(next);
            if child == 0 || child >= self.rows {
                continue;
            }
            self.stack.push((child, 0));
            return Some(child);
        }
    }
}

/// The addresses of one column, in the byte order of `<letter><ordinal>`.
#[derive(Debug)]
struct AddressStream {
    /// The letter of the column.
    letter: String,
    /// The column.
    column: String,
    /// The ordinals left, in text order.
    ordinals: OrdinalsInTextOrder,
    /// The ordinal the stream is at.
    current: u64,
}

impl PartialEq for AddressStream {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

impl Eq for AddressStream {}

impl PartialOrd for AddressStream {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AddressStream {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        cmp_address(
            self.letter.as_str(),
            self.current,
            other.letter.as_str(),
            other.current,
        )
    }
}

/// The closure A → B → V of a pair, **streamed** (docs/04 §5.13, block 20b).
///
/// The leaves are the ones [`close_abv`] computes, in the same order — the
/// cells of A by the bytes of their address, the cells of B by `(b_id, item)`,
/// the cells of V as they come — and the root is the same root. Nothing is
/// materialized: the digests of the cells of A are read from `value_digests`
/// (per column, in `row_ordinal` order, `None` for a cell the extract does not
/// hold) and every leaf goes straight into the Merkle stream.
///
/// `rows` is the number of rows of the object, `columns` its columns in
/// `col_ordinal` order and `letters` the letter of each; `consumed` are the
/// qualified columns a mapping consumes and `sources_of` maps a target item to
/// the source columns that write it.
#[allow(clippy::too_many_arguments)]
pub fn close_abv_streamed<I>(
    project_id: &str,
    run_id: &str,
    plan_hash: &str,
    contract_hash: &str,
    object: &str,
    rows: u64,
    columns: &[String],
    letters: &BTreeMap<String, String>,
    consumed: &BTreeSet<String>,
    sources_of: &BTreeMap<String, Vec<String>>,
    value_digests: &BTreeMap<String, Vec<Option<Hash>>>,
    outcome: &PairOutcome,
    v_cells: I,
    readback: serde_json::Value,
) -> Result<LineageManifest, LineageError>
where
    I: IntoIterator<Item = crate::gate4::readback::VCell>,
{
    let mut stream = MerkleStream::new();
    let mut outcomes = Outcomes::default();

    push_cells_of_a(
        &mut stream,
        &mut outcomes,
        object,
        rows,
        columns,
        letters,
        consumed,
        value_digests,
        outcome,
    )?;
    let b_cells = push_cells_of_b(
        &mut stream,
        object,
        rows,
        columns,
        letters,
        sources_of,
        outcome,
    )?;

    // The cells of V, in the order they come.
    let mut classes = VClasses::default();
    let mut v_count = 0u64;
    for cell in v_cells {
        let class = match cell.outcome {
            crate::gate4::readback::Outcome::Equal => {
                classes.equal += 1;
                "EQUAL"
            }
            crate::gate4::readback::Outcome::RuleEffect => {
                classes.rule_effect += 1;
                "RULE_EFFECT"
            }
            crate::gate4::readback::Outcome::Mismatch => {
                return Err(LineageError::MismatchInV {
                    key: cell.key.clone(),
                    column: cell.column.clone(),
                });
            }
        };
        stream.push(leaf_digest(
            "V",
            &format!("{}.{}", cell.key, cell.column),
            &cell.read_digest(),
            class,
            &format!("{}.{}", cell.b_id, cell.item),
        ));
        v_count += 1;
    }

    let root = stream.finish().to_b3();
    Ok(LineageManifest {
        schema: SCHEMA.to_string(),
        project_id: project_id.to_string(),
        run_id: run_id.to_string(),
        closure: Closure::Abv,
        plan_hash: plan_hash.to_string(),
        contract_hash: contract_hash.to_string(),
        readback: Some(readback),
        cells: Cells {
            a: rows * columns.len() as u64,
            b: b_cells,
            v: v_count,
        },
        outcomes,
        v_classes: Some(classes),
        unexplained: 0,
        root_engine: root.clone(),
        root_verifier_py: None,
        root,
    })
}

/// The closure B ↔ A of a pair, **streamed** (docs/04 §4.9, H-251).
///
/// It is the pre-load closure: the same leaves of A and of B that
/// [`close_abv_streamed`] feeds, without the cells of V, so GATE 4 can compute it
/// before anything is loaded and sign-off 2 can sign its root. The leaves and
/// their order are shared with the ABV closure, so a cell added to one shows up
/// in both.
#[allow(clippy::too_many_arguments)]
pub fn close_ab_streamed(
    project_id: &str,
    run_id: &str,
    plan_hash: &str,
    contract_hash: &str,
    object: &str,
    rows: u64,
    columns: &[String],
    letters: &BTreeMap<String, String>,
    consumed: &BTreeSet<String>,
    sources_of: &BTreeMap<String, Vec<String>>,
    value_digests: &BTreeMap<String, Vec<Option<Hash>>>,
    outcome: &PairOutcome,
) -> Result<LineageManifest, LineageError> {
    let mut stream = MerkleStream::new();
    let mut outcomes = Outcomes::default();
    push_cells_of_a(
        &mut stream,
        &mut outcomes,
        object,
        rows,
        columns,
        letters,
        consumed,
        value_digests,
        outcome,
    )?;
    let b_cells = push_cells_of_b(
        &mut stream,
        object,
        rows,
        columns,
        letters,
        sources_of,
        outcome,
    )?;
    let root = stream.finish().to_b3();
    Ok(LineageManifest {
        schema: SCHEMA.to_string(),
        project_id: project_id.to_string(),
        run_id: run_id.to_string(),
        closure: Closure::Ab,
        plan_hash: plan_hash.to_string(),
        contract_hash: contract_hash.to_string(),
        readback: None,
        cells: Cells {
            a: rows * columns.len() as u64,
            b: b_cells,
            v: 0,
        },
        outcomes,
        v_classes: None,
        unexplained: 0,
        root_engine: root.clone(),
        root_verifier_py: None,
        root,
    })
}

/// Feeds the cells of A, by the bytes of their address, one leaf at a time.
///
/// The outcome of a cell is the disposition the row had in the transformation
/// (the same one `coverage_of` classifies): a held, skipped or declined row is
/// never represented as consumed, and a row that waits for a decision blocks
/// the closure, because a closure with cells without an outcome cannot be
/// signed (test 113).
#[allow(clippy::too_many_arguments)]
fn push_cells_of_a(
    stream: &mut MerkleStream,
    outcomes: &mut Outcomes,
    object: &str,
    rows: u64,
    columns: &[String],
    letters: &BTreeMap<String, String>,
    consumed: &BTreeSet<String>,
    value_digests: &BTreeMap<String, Vec<Option<Hash>>>,
    outcome: &PairOutcome,
) -> Result<(), LineageError> {
    let row_outcomes = RowOutcomes::of(outcome);
    // One text-ordered stream of ordinals per column, merged by the bytes of
    // `<letter><ordinal>`.
    let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<AddressStream>> = columns
        .iter()
        .filter_map(|column| {
            let letter = letters
                .get(column)
                .cloned()
                .unwrap_or_else(|| column.clone());
            let mut ordinals = OrdinalsInTextOrder::new(rows);
            let current = ordinals.next()?;
            Some(std::cmp::Reverse(AddressStream {
                letter,
                column: column.clone(),
                ordinals,
                current,
            }))
        })
        .collect();
    while let Some(std::cmp::Reverse(mut column)) = heap.pop() {
        let ordinal = column.current;
        let address = format!("{object}!{}{ordinal}", column.letter);
        let qualified = format!("{object}.{}", column.column);
        let digest = value_digests
            .get(&column.column)
            .and_then(|digests| digests.get(ordinal as usize))
            .and_then(|digest| *digest)
            .map(|digest| digest.to_b3())
            .unwrap_or_default();
        let outcome_name = match row_outcomes.classify(ordinal, &qualified, consumed) {
            ACellDisposition::Consumed => {
                outcomes.consumed += 1;
                "CONSUMED"
            }
            ACellDisposition::Dropped | ACellDisposition::NoInformation => {
                outcomes.no_information += 1;
                "NO_INFORMATION"
            }
            ACellDisposition::SponsorDeclined => {
                outcomes.sponsor_declined += 1;
                "SPONSOR_DECLINED"
            }
            ACellDisposition::PendingDecision
            | ACellDisposition::Rejected
            | ACellDisposition::Quarantined
            | ACellDisposition::ExplodedEmpty
            | ACellDisposition::Deferred => {
                return Err(LineageError::ACellWithoutOutcome { address });
            }
        };
        stream.push(leaf_digest("A", &address, &digest, outcome_name, ""));
        if let Some(next) = column.ordinals.next() {
            column.current = next;
            heap.push(std::cmp::Reverse(column));
        }
    }
    Ok(())
}

/// Feeds the cells of B, by `(b_id, item)`, one leaf at a time. Returns how many
/// there were.
fn push_cells_of_b(
    stream: &mut MerkleStream,
    object: &str,
    rows: u64,
    columns: &[String],
    letters: &BTreeMap<String, String>,
    sources_of: &BTreeMap<String, Vec<String>>,
    outcome: &PairOutcome,
) -> Result<u64, LineageError> {
    // The rows in the byte order of their identity, the items of a row in the
    // order of their names.
    let mut order: Vec<usize> = (0..outcome.rows.len()).collect();
    order.sort_by(|left, right| outcome.rows[*left].b_id.cmp(&outcome.rows[*right].b_id));
    let mut b_cells = 0u64;
    for index in order {
        let row = &outcome.rows[index];
        let ordinal: u64 = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or(0);
        let source_object = row
            .shadow
            .get("__src_object")
            .unwrap_or_default()
            .to_string();
        for (item, value) in &row.items {
            let target = item.strip_suffix(":unit").unwrap_or(item);
            let Some(sources) = sources_of.get(target) else {
                return Err(LineageError::BCellWithoutOrigin {
                    b_id: row.b_id.clone(),
                    item: item.to_string(),
                });
            };
            let source = sources
                .first()
                .and_then(|column| letters.get(column))
                .map(|letter| format!("{source_object}!{letter}{ordinal}"))
                .unwrap_or_default();
            let rule = if sources.is_empty() {
                format!("constant@{target}")
            } else {
                format!("{target}@{}", sources.join("+"))
            };
            // A constant derives from no cell of A (docs/03 section 2.2).
            let origin = if source.is_empty() {
                "constant".to_string()
            } else {
                if !address_is_a_cell_of_a(&source, object, rows, columns, letters) {
                    return Err(LineageError::DanglingOrigin {
                        b_id: row.b_id.clone(),
                        item: item.to_string(),
                        source: source.clone(),
                    });
                }
                "derived".to_string()
            };
            stream.push(leaf_digest(
                "B",
                &format!("{}.{}", row.b_id, item),
                &digest_of_text(value),
                &origin,
                &rule,
            ));
            b_cells += 1;
        }
    }
    Ok(b_cells)
}

/// The digest of a leaf, over the canonical form of its five fields — the
/// digest [`Leaf::digest`] computes.
fn leaf_digest(side: &str, address: &str, value_digest: &str, outcome: &str, rule: &str) -> Hash {
    Leaf {
        side: side.to_string(),
        address: address.to_string(),
        value_digest: value_digest.to_string(),
        outcome: outcome.to_string(),
        rule: rule.to_string(),
    }
    .digest()
}

/// `true` when `<object>!<letter><ordinal>` names a cell of A: the address a
/// cell of A has, built the way `a_cells_of` builds it, with a letter of one
/// of the object's columns and an ordinal below its rows.
fn address_is_a_cell_of_a(
    address: &str,
    object: &str,
    rows: u64,
    columns: &[String],
    letters: &BTreeMap<String, String>,
) -> bool {
    let Some((name, rest)) = address.split_once('!') else {
        return false;
    };
    if name != object {
        return false;
    }
    let split = rest
        .find(|ch: char| ch.is_ascii_digit())
        .unwrap_or(rest.len());
    let (letter, ordinal_text) = rest.split_at(split);
    let Ok(ordinal) = ordinal_text.parse::<u64>() else {
        return false;
    };
    if ordinal >= rows {
        return false;
    }
    columns.iter().any(|column| {
        let prefix = letters
            .get(column)
            .map(String::as_str)
            .unwrap_or(column.as_str());
        prefix == letter && format!("{object}!{prefix}{ordinal}") == address
    })
}

/// Computes the B ↔ A closure of a pair.
#[allow(clippy::too_many_arguments)]
pub fn close_ab(
    project_id: &str,
    run_id: &str,
    plan_hash: &str,
    contract_hash: &str,
    outcome: &PairOutcome,
    _coverage: &Coverage,
    a_cells: &BTreeMap<String, (String, ACellDisposition)>,
    origins: &BTreeMap<(String, String), (String, String)>,
) -> Result<LineageManifest, LineageError> {
    let (leaves, outcomes, b_cells) = leaves_ab(outcome, a_cells, origins)?;
    let digests: Vec<Hash> = leaves.iter().map(Leaf::digest).collect();
    let root = merkle_root(&digests).to_b3();

    Ok(LineageManifest {
        schema: SCHEMA.to_string(),
        project_id: project_id.to_string(),
        run_id: run_id.to_string(),
        closure: Closure::Ab,
        plan_hash: plan_hash.to_string(),
        contract_hash: contract_hash.to_string(),
        readback: None,
        cells: Cells {
            a: a_cells.len() as u64,
            b: b_cells,
            v: 0,
        },
        outcomes,
        v_classes: None,
        unexplained: 0,
        root_engine: root.clone(),
        root_verifier_py: None,
        root,
    })
}

/// Computes the A → B → V closure of a pair (docs/04 section 5.13).
///
/// The leaves of A and of B are those of the pre-load closure; every cell of
/// V the reconciliation compared adds a leaf that binds the structural key,
/// the column, the digest of the value read back, its class and the cell of B
/// it comes from. A value that is neither equal nor a classified rule effect
/// blocks the closure.
///
/// `v_cells` is an **iterator**, not a slice: C_massive compares 10.8 M cells
/// and a copy of the ones of one pair per call is gigabytes the run does not
/// have (IMPLEMENTATION_NOTES.md D-217).
#[allow(clippy::too_many_arguments)]
pub fn close_abv<'a, I>(
    project_id: &str,
    run_id: &str,
    plan_hash: &str,
    contract_hash: &str,
    outcome: &PairOutcome,
    a_cells: &BTreeMap<String, (String, ACellDisposition)>,
    origins: &BTreeMap<(String, String), (String, String)>,
    v_cells: I,
    readback: serde_json::Value,
) -> Result<LineageManifest, LineageError>
where
    I: IntoIterator<Item = &'a crate::gate4::readback::VCell>,
{
    let (mut leaves, outcomes, b_cells) = leaves_ab(outcome, a_cells, origins)?;
    let mut classes = VClasses::default();
    let mut v_count = 0u64;
    for cell in v_cells {
        let class = match cell.outcome {
            crate::gate4::readback::Outcome::Equal => {
                classes.equal += 1;
                "EQUAL"
            }
            crate::gate4::readback::Outcome::RuleEffect => {
                classes.rule_effect += 1;
                "RULE_EFFECT"
            }
            crate::gate4::readback::Outcome::Mismatch => {
                return Err(LineageError::MismatchInV {
                    key: cell.key.clone(),
                    column: cell.column.clone(),
                });
            }
        };
        leaves.push(Leaf {
            side: "V".to_string(),
            address: format!("{}.{}", cell.key, cell.column),
            value_digest: cell.read_digest(),
            outcome: class.to_string(),
            rule: format!("{}.{}", cell.b_id, cell.item),
        });
        v_count += 1;
    }

    let digests: Vec<Hash> = leaves.iter().map(Leaf::digest).collect();
    let root = merkle_root(&digests).to_b3();

    Ok(LineageManifest {
        schema: SCHEMA.to_string(),
        project_id: project_id.to_string(),
        run_id: run_id.to_string(),
        closure: Closure::Abv,
        plan_hash: plan_hash.to_string(),
        contract_hash: contract_hash.to_string(),
        readback: Some(readback),
        cells: Cells {
            a: a_cells.len() as u64,
            b: b_cells,
            v: v_count,
        },
        outcomes,
        v_classes: Some(classes),
        unexplained: 0,
        root_engine: root.clone(),
        root_verifier_py: None,
        root,
    })
}

/// The digest of a text, so that a leaf never carries the value.
pub fn digest_of_text(text: &str) -> String {
    Hash::of(text.as_bytes()).to_b3()
}

/// The origin of every cell of B of a pair: the first source column of the
/// mapping that wrote it, and the identifier of that mapping.
///
/// A cell with no mapping is a cell with no origin: the caller must see the
/// error, not a silent leaf.
pub fn origins_of(
    outcome: &PairOutcome,
    sources_of: &BTreeMap<String, Vec<String>>,
    letters: &BTreeMap<String, String>,
) -> BTreeMap<(String, String), (String, String)> {
    let mut out = BTreeMap::new();
    for row in &outcome.rows {
        let ordinal = row
            .shadow
            .get("__src_row")
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or(0);
        let object = row
            .shadow
            .get("__src_object")
            .unwrap_or_default()
            .to_string();
        for item in row.items.keys() {
            let target = item.strip_suffix(":unit").unwrap_or(item);
            // A target no mapping writes has **no** origin: the entry is left
            // out, so the closure reports a cell of B without origin. A target
            // a mapping writes with no source column is a plan `constant`
            // (docs/03 section 2.2): its origin is the plan, not a cell of A.
            let Some(sources) = sources_of.get(target) else {
                continue;
            };
            let source = sources
                .first()
                .and_then(|column| letters.get(column))
                .map(|letter| format!("{object}!{letter}{ordinal}"))
                .unwrap_or_default();
            let rule = if sources.is_empty() {
                format!("constant@{target}")
            } else {
                format!("{target}@{}", sources.join("+"))
            };
            out.insert((row.b_id.clone(), item.to_string()), (source, rule));
        }
    }
    out
}

/// The addresses of the cells of A of a pair, in `(row, column)` order, with
/// the digest of their RAW value and their disposition. The disposition is the
/// outcome of the row (consumed, held, skipped or declined), never a guess
/// from the column alone.
pub fn a_cells_of(
    object: &str,
    rows: u64,
    columns: &[String],
    letters: &BTreeMap<String, String>,
    value_digest: &BTreeMap<(u64, String), String>,
    outcome: &PairOutcome,
    consumed: &std::collections::BTreeSet<String>,
) -> BTreeMap<String, (String, ACellDisposition)> {
    let row_outcomes = RowOutcomes::of(outcome);
    let mut out = BTreeMap::new();
    for ordinal in 0..rows {
        for column in columns {
            let letter = letters
                .get(column)
                .cloned()
                .unwrap_or_else(|| column.clone());
            let address = format!("{object}!{letter}{ordinal}");
            let qualified = format!("{object}.{column}");
            let disposition = row_outcomes.classify(ordinal, &qualified, consumed);
            let digest = value_digest
                .get(&(ordinal, column.clone()))
                .cloned()
                .unwrap_or_default();
            out.insert(address, (digest, disposition));
        }
    }
    out
}

/// The schema of the evidence file `verifier-py` recomputes the closure from.
pub const EVIDENCE_SCHEMA: &str = "crucible.lineage_evidence.v1";

/// Everything the verifier needs to recompute the closure of one pair.
///
/// The evidence carries the **RAW cells of A**, the **rows of B** and the
/// **plan's source map**: exactly the inputs `close_ab` uses. The verifier
/// recomputes every digest, every leaf and the root; it never reads the root
/// the engine computed.
#[derive(Debug)]
pub struct EvidenceInput<'a> {
    /// The project.
    pub project_id: &'a str,
    /// The run.
    pub run_id: &'a str,
    /// The pair, `<table>-><target>`.
    pub pair: &'a str,
    /// The signed-off plan.
    pub plan_hash: &'a str,
    /// The contract.
    pub contract_hash: &'a str,
    /// The object of A.
    pub object: &'a str,
    /// The columns of the object, in `col_ordinal` order.
    pub columns: &'a [String],
    /// Column name -> letter.
    pub letters: &'a BTreeMap<String, String>,
    /// The qualified columns some mapping consumes.
    pub consumed: &'a BTreeSet<String>,
    /// Target item -> the source columns that write it.
    pub sources_of: &'a BTreeMap<String, Vec<String>>,
    /// The cells of A the closure covers: address -> (digest, disposition), as
    /// the engine computed them.
    pub a_cells: &'a BTreeMap<String, (String, ACellDisposition)>,
    /// The RAW cells of A: `(row_ordinal, column) -> value`.
    pub cells: &'a BTreeMap<(u64, String), RawValue>,
    /// The rows of B.
    pub b_rows: &'a [BRow],
    /// The cells of V the reconciliation compared; empty for the `ab`
    /// closure.
    pub v_cells: &'a [crate::gate4::readback::VCell],
}

/// Writes the evidence of every pair, one JSON object per line.
///
/// A cell of A that the closure covers and the evidence does not carry is an
/// error: the verifier would compute a different root and the refusal would
/// look like a tampering.
pub fn write_evidence(path: &Path, inputs: &[EvidenceInput]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut out = std::io::BufWriter::new(file);
    for input in inputs {
        let columns: Vec<serde_json::Value> = input
            .columns
            .iter()
            .map(|name| {
                json!({
                    "name": name,
                    "letter": input.letters.get(name).cloned().unwrap_or_else(|| name.clone()),
                })
            })
            .collect();
        let header = json!({
            "kind": "pair",
            "schema": EVIDENCE_SCHEMA,
            "project_id": input.project_id,
            "run_id": input.run_id,
            "pair": input.pair,
            "plan_hash": input.plan_hash,
            "contract_hash": input.contract_hash,
            "object": input.object,
            "columns": columns,
            "consumed": input.consumed.iter().cloned().collect::<Vec<_>>(),
            "sources_of": input.sources_of,
        });
        writeln!(out, "{header}").map_err(|err| format!("{}: {err}", path.display()))?;

        // The cells of A, in `(row_ordinal, column)` order.
        for ((ordinal, column), raw) in input.cells {
            let letter = input
                .letters
                .get(column)
                .cloned()
                .unwrap_or_else(|| column.clone());
            let address = format!("{}!{letter}{ordinal}", input.object);
            let Some((_, disposition)) = input.a_cells.get(&address) else {
                return Err(format!(
                    "{address} is covered by the closure and has no cell"
                ));
            };
            let line = json!({
                "kind": "a",
                "o": ordinal,
                "c": column,
                "d": disposition,
                "raw": raw_json(raw),
            });
            writeln!(out, "{line}").map_err(|err| format!("{}: {err}", path.display()))?;
        }

        // The rows of B.
        for row in input.b_rows {
            let src_row = row
                .shadow
                .get("__src_row")
                .and_then(|text| text.parse::<u64>().ok())
                .unwrap_or(0);
            let src_object = row
                .shadow
                .get("__src_object")
                .unwrap_or_default()
                .to_string();
            let line = json!({
                "kind": "b",
                "id": row.b_id,
                "src_row": src_row,
                "src_object": src_object,
                "items": row.items,
            });
            writeln!(out, "{line}").map_err(|err| format!("{}: {err}", path.display()))?;
        }

        // The cells of V, in `(key, column)` order.
        for cell in input.v_cells {
            let outcome = match cell.outcome {
                crate::gate4::readback::Outcome::Equal => "EQUAL",
                crate::gate4::readback::Outcome::RuleEffect => "RULE_EFFECT",
                crate::gate4::readback::Outcome::Mismatch => "MISMATCH",
            };
            let line = json!({
                "kind": "v",
                "key": cell.key,
                "column": cell.column,
                "b_id": cell.b_id,
                "item": cell.item,
                "o": outcome,
                "text": cell.read_text,
            });
            writeln!(out, "{line}").map_err(|err| format!("{}: {err}", path.display()))?;
        }
    }
    out.flush()
        .map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(())
}

/// The JSON form of a RAW cell, in the shape `tests/vectors/canonical.jsonl`
/// uses. A float travels as its **bits**, so that no decimal conversion can
/// change it; an exact decimal travels as text (IMPLEMENTATION_NOTES.md D-72).
fn raw_json(raw: &RawValue) -> serde_json::Value {
    match raw {
        RawValue::Null => json!({ "kind": "null" }),
        RawValue::Text(text) => json!({ "kind": "text", "v": text }),
        RawValue::Int(v) => json!({ "kind": "int", "v": v }),
        RawValue::Decimal { scale, value } => {
            json!({ "kind": "decimal", "scale": scale, "value": value.to_string() })
        }
        RawValue::Float(v) => {
            json!({ "kind": "float", "bits": hex_of(&v.to_bits().to_be_bytes()) })
        }
        RawValue::Date(days) => json!({ "kind": "date", "days": days }),
        RawValue::Timestamp {
            secs,
            nanos,
            offset_min,
        } => json!({ "kind": "timestamp", "secs": secs, "nanos": nanos, "offset_min": offset_min }),
        RawValue::Bool(v) => json!({ "kind": "bool", "v": v }),
        RawValue::Bytes(bytes) => json!({ "kind": "bytes", "hex": hex_of(bytes) }),
        RawValue::Error { code, bytes } => {
            json!({ "kind": "error", "code": code, "hex": hex_of(bytes) })
        }
        RawValue::Time(nanos) => json!({ "kind": "time", "nanos": nanos }),
        RawValue::BigDec(text) => json!({ "kind": "bigdec", "v": text }),
    }
}

/// Lowercase hexadecimal.
fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Compares the engine's root with the one `verifier-py` computed.
pub fn check_roots(manifest: &LineageManifest, verifier_root: &str) -> Result<(), LineageError> {
    if manifest.root_engine != verifier_root {
        return Err(LineageError::RootMismatch {
            engine: manifest.root_engine.clone(),
            verifier: verifier_root.to_string(),
        });
    }
    Ok(())
}

/// The rows of B, for the callers that need the identities.
pub fn b_rows(outcome: &PairOutcome) -> Vec<&BRow> {
    outcome.rows.iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate3::transform::{ControlTotals, Profile, StructuralKey};

    fn row(b_id: &str, items: &[(&str, &str)]) -> BRow {
        BRow {
            b_id: b_id.to_string(),
            key: StructuralKey::default(),
            items: items
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            profile: Profile::T1,
            multiplexed: false,
            shadow: [
                ("__src_object".to_string(), "DM".to_string()),
                ("__src_row".to_string(), "0".to_string()),
            ]
            .into_iter()
            .collect(),
            defects: Vec::new(),
        }
    }

    fn outcome() -> PairOutcome {
        PairOutcome {
            skipped: Vec::new(),
            pair: "DM\u{2192}DM".to_string(),
            rows: vec![row("DM#DM:0.0", &[("AGE", "42")])],
            held: Vec::new(),
            by_profile: BTreeMap::new(),
            totals: ControlTotals::default(),
            rows_digest: String::new(),
        }
    }

    fn coverage() -> Coverage {
        Coverage {
            pair: "DM\u{2192}DM".to_string(),
            a_by_disposition: BTreeMap::new(),
            b_by_origin: BTreeMap::new(),
            a_cells: 1,
            b_cells: 1,
            matrix_digest: Hash::of(b"m").to_b3(),
        }
    }

    fn a_cells() -> BTreeMap<String, (String, ACellDisposition)> {
        [(
            "DM!A0".to_string(),
            (digest_of_text("42"), ACellDisposition::Consumed),
        )]
        .into_iter()
        .collect()
    }

    fn origins() -> BTreeMap<(String, String), (String, String)> {
        [(
            ("DM#DM:0.0".to_string(), "AGE".to_string()),
            ("DM!A0".to_string(), "m_1".to_string()),
        )]
        .into_iter()
        .collect()
    }

    #[test]
    fn a_closure_over_every_cell_has_no_unexplained_cell() {
        let manifest = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome(),
            &coverage(),
            &a_cells(),
            &origins(),
        )
        .expect("the closure is computed");
        assert_eq!(manifest.unexplained, 0);
        assert_eq!(manifest.cells.a, 1);
        assert_eq!(manifest.cells.b, 1);
        assert_eq!(manifest.outcomes.consumed, 1);
        assert_eq!(manifest.root_engine, manifest.root);
        assert!(manifest.root.starts_with("b3:"));
    }

    #[test]
    fn a_cell_of_b_without_an_origin_is_detected() {
        let error = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome(),
            &coverage(),
            &a_cells(),
            &BTreeMap::new(),
        )
        .expect_err("a cell of B with no origin blocks the closure");
        assert!(matches!(error, LineageError::BCellWithoutOrigin { .. }));
        assert_eq!(error.to_crucible().code, ErrorCode::InvariantBroken);
    }

    #[test]
    fn an_altered_cell_of_b_changes_the_root() {
        let first = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome(),
            &coverage(),
            &a_cells(),
            &origins(),
        )
        .expect("the closure");
        let mut altered = outcome();
        altered.rows[0]
            .items
            .insert("AGE".to_string(), "43".to_string());
        let second = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &altered,
            &coverage(),
            &a_cells(),
            &origins(),
        )
        .expect("the closure");
        assert_ne!(
            first.root, second.root,
            "an altered cell of B changes the root"
        );
    }

    #[test]
    fn a_cell_of_a_that_waits_for_a_decision_has_no_outcome() {
        let mut cells = a_cells();
        cells.insert(
            "DM!B0".to_string(),
            (digest_of_text("x"), ACellDisposition::PendingDecision),
        );
        let error = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome(),
            &coverage(),
            &cells,
            &origins(),
        )
        .expect_err("a pending cell has no outcome");
        assert!(matches!(error, LineageError::ACellWithoutOutcome { .. }));
    }

    #[test]
    fn a_dangling_origin_is_detected() {
        let mut map = origins();
        map.insert(
            ("DM#DM:0.0".to_string(), "AGE".to_string()),
            ("DM!Z9".to_string(), "m_1".to_string()),
        );
        let error = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome(),
            &coverage(),
            &a_cells(),
            &map,
        )
        .expect_err("an origin that names no cell of A is detected");
        assert!(matches!(error, LineageError::DanglingOrigin { .. }));
    }

    #[test]
    fn the_two_roots_must_be_equal() {
        let manifest = close_ab(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome(),
            &coverage(),
            &a_cells(),
            &origins(),
        )
        .expect("the closure");
        check_roots(&manifest, &manifest.root_engine).expect("equal roots pass");
        let error = check_roots(&manifest, "b3:other").expect_err("different roots are refused");
        assert!(matches!(error, LineageError::RootMismatch { .. }));
    }

    #[test]
    fn the_merkle_root_is_order_sensitive() {
        let a = Hash::of(b"a");
        let b = Hash::of(b"b");
        assert_ne!(merkle_root(&[a, b]), merkle_root(&[b, a]));
        assert_eq!(merkle_root(&[a]), a);
    }

    /// The empty tree has the root docs/20 §1.2.1 defines. It is not the root
    /// of a tree whose only leaf hashes nothing — which is what the previous
    /// `Hash::of(&[])` returned.
    #[test]
    fn the_root_of_an_empty_list_is_the_documented_one() {
        let empty = merkle_root(&[]);
        assert_eq!(empty, Hash::of(&[0x02u8]));
        assert_ne!(empty, merkle_root(&[Hash::of(b"")]));
        // A single leaf is its own root, so a tree of one leaf that happens to
        // be `BLAKE3(0x02)` has the empty root: the specification defines the
        // empty root as a constant, not as a domain-separated value.
        assert_eq!(empty, merkle_root(&[Hash::of(&[0x02u8])]));
    }

    /// The streamed tree computes exactly what `merkle_root` computes, for
    /// every size up to 70 and for a few large ones (block 20b).
    #[test]
    fn the_streamed_tree_is_the_batch_tree() {
        for size in 0..=70u64 {
            let leaves: Vec<Hash> = (0..size)
                .map(|index| Hash::of(&index.to_be_bytes()))
                .collect();
            let mut stream = MerkleStream::new();
            for leaf in &leaves {
                stream.push(*leaf);
            }
            assert_eq!(stream.len(), size);
            assert_eq!(
                stream.finish(),
                merkle_root(&leaves),
                "the streamed root differs at {size} leaves"
            );
        }
        for size in [1_000u64, 4_095, 65_537] {
            let leaves: Vec<Hash> = (0..size)
                .map(|index| Hash::of(&index.to_be_bytes()))
                .collect();
            let mut stream = MerkleStream::new();
            for leaf in &leaves {
                stream.push(*leaf);
            }
            assert_eq!(stream.finish(), merkle_root(&leaves), "at {size} leaves");
        }
    }

    /// The ordinals come in the byte order of their decimal text, and every
    /// ordinal below `rows` comes exactly once.
    #[test]
    fn the_ordinals_come_in_the_byte_order_of_their_text() {
        for rows in [0u64, 1, 2, 10, 11, 100, 101, 1_000, 1_001] {
            let got: Vec<u64> = OrdinalsInTextOrder::new(rows).collect();
            let mut want: Vec<u64> = (0..rows).collect();
            want.sort_by_key(|ordinal| ordinal.to_string());
            assert_eq!(got, want, "the text order differs at {rows} rows");
        }
        // The first few, spelled out.
        let got: Vec<u64> = OrdinalsInTextOrder::new(12).collect();
        assert_eq!(got, vec![0, 1, 10, 11, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    /// Two addresses are ordered by the bytes of `<letter><ordinal>`, which is
    /// not the numeric order of the ordinal.
    #[test]
    fn the_addresses_are_ordered_by_their_bytes() {
        use std::cmp::Ordering;
        assert_eq!(cmp_address("A", 10, "A", 2), Ordering::Less);
        assert_eq!(cmp_address("A", 2, "A", 10), Ordering::Greater);
        assert_eq!(cmp_address("A", 2, "A", 2), Ordering::Equal);
        assert_eq!(cmp_address("A", 9, "AA", 1), Ordering::Less);
        assert_eq!(cmp_address("AB", 1, "A", 99), Ordering::Greater);
    }

    /// The streamed closure computes the manifest the map-based closure
    /// computes, leaf for leaf: same cells, same order, same root (block 20b).
    #[test]
    fn the_streamed_closure_is_the_closure() {
        let outcome = outcome();
        let letters: BTreeMap<String, String> =
            [("AGE".to_string(), "A".to_string())].into_iter().collect();
        let consumed: BTreeSet<String> = ["DM.AGE".to_string()].into_iter().collect();
        let sources_of: BTreeMap<String, Vec<String>> =
            [("AGE".to_string(), vec!["AGE".to_string()])]
                .into_iter()
                .collect();
        let columns = vec!["AGE".to_string()];
        // The map-based closure, built the way the engine built it before.
        let value_digest: BTreeMap<(u64, String), String> =
            [((0u64, "AGE".to_string()), Hash::of(b"42").to_b3())]
                .into_iter()
                .collect();
        let a_cells = a_cells_of(
            "DM",
            1,
            &columns,
            &letters,
            &value_digest,
            &outcome,
            &consumed,
        );
        let origins = origins_of(&outcome, &sources_of, &letters);
        let reference = close_abv(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome,
            &a_cells,
            &origins,
            std::iter::empty::<&crate::gate4::readback::VCell>(),
            json!({}),
        )
        .expect("the reference closure");
        let value_digests: BTreeMap<String, Vec<Option<Hash>>> =
            [("AGE".to_string(), vec![Some(Hash::of(b"42"))])]
                .into_iter()
                .collect();
        let streamed = close_abv_streamed(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            "DM",
            1,
            &columns,
            &letters,
            &consumed,
            &sources_of,
            &value_digests,
            &outcome,
            std::iter::empty::<crate::gate4::readback::VCell>(),
            json!({}),
        )
        .expect("the streamed closure");
        assert_eq!(streamed.cells, reference.cells);
        assert_eq!(streamed.outcomes, reference.outcomes);
        assert_eq!(streamed.v_classes, reference.v_classes);
        assert_eq!(
            streamed.root, reference.root,
            "the streamed closure must compute the same root"
        );
    }

    /// The same equivalence on a table with several columns, several rows and
    /// two rows of B: the leaves of A interleave by the bytes of
    /// `<letter><ordinal>` (A10 before A2, A9 before AA1), which is where a
    /// streamed walk can go wrong (block 20b).
    #[test]
    fn the_streamed_closure_is_the_closure_on_a_wider_table() {
        let columns: Vec<String> = ["AGE", "SEX", "WEIGHT"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        let letters: BTreeMap<String, String> = [
            ("AGE".to_string(), "A".to_string()),
            ("SEX".to_string(), "B".to_string()),
            ("WEIGHT".to_string(), "C".to_string()),
        ]
        .into_iter()
        .collect();
        let consumed: BTreeSet<String> = ["DM.AGE".to_string(), "DM.WEIGHT".to_string()]
            .into_iter()
            .collect();
        let sources_of: BTreeMap<String, Vec<String>> = [
            ("AGE".to_string(), vec!["AGE".to_string()]),
            ("WEIGHT".to_string(), vec!["WEIGHT".to_string()]),
        ]
        .into_iter()
        .collect();
        let rows = 12u64;
        let mut value_digest: BTreeMap<(u64, String), String> = BTreeMap::new();
        let mut value_digests: BTreeMap<String, Vec<Option<Hash>>> = BTreeMap::new();
        for column in &columns {
            value_digests.insert(column.clone(), vec![None; rows as usize]);
        }
        for ordinal in 0..rows {
            for column in &columns {
                let text = format!("{column}{ordinal}");
                value_digest.insert((ordinal, column.clone()), Hash::of(text.as_bytes()).to_b3());
                value_digests
                    .get_mut(column)
                    .expect("the column")
                    .insert(ordinal as usize, Some(Hash::of(text.as_bytes())));
            }
        }
        let outcome = PairOutcome {
            skipped: Vec::new(),
            pair: "DM\u{2192}DM".to_string(),
            rows: vec![
                row("DM#DM:2.0", &[("AGE", "42"), ("WEIGHT", "70")]),
                row("DM#DM:10.0", &[("AGE", "51"), ("WEIGHT", "80")]),
            ],
            held: Vec::new(),
            by_profile: BTreeMap::new(),
            totals: ControlTotals::default(),
            rows_digest: String::new(),
        };
        let a_cells = a_cells_of(
            "DM",
            rows,
            &columns,
            &letters,
            &value_digest,
            &outcome,
            &consumed,
        );
        let origins = origins_of(&outcome, &sources_of, &letters);
        let reference = close_abv(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            &outcome,
            &a_cells,
            &origins,
            std::iter::empty::<&crate::gate4::readback::VCell>(),
            json!({}),
        )
        .expect("the reference closure");
        let streamed = close_abv_streamed(
            "prj_xp-301",
            "run_1",
            &Hash::of(b"plan").to_b3(),
            &Hash::of(b"contract").to_b3(),
            "DM",
            rows,
            &columns,
            &letters,
            &consumed,
            &sources_of,
            &value_digests,
            &outcome,
            std::iter::empty::<crate::gate4::readback::VCell>(),
            json!({}),
        )
        .expect("the streamed closure");
        assert_eq!(streamed.cells, reference.cells);
        assert_eq!(streamed.outcomes, reference.outcomes);
        assert_eq!(
            streamed.root, reference.root,
            "the streamed closure must compute the same root on a wider table"
        );
        // The two rows of B carry the ordinal of their source row, which is
        // what their origin names.
        assert_eq!(streamed.cells.b, 4);
    }
}
