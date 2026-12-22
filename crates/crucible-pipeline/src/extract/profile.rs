//! The profile of an object, with exact spillable counting (docs/04 §1.5,
//! §1.5.1).
//!
//! Per column: `n`, `n_null`, `null_rate`, the lattice of RAW types, `min` and
//! `max`, the length distribution, the character classes, the shape signature
//! with its exact distribution, the token profile, the quantiles and the
//! **exact table of distinct values**.
//!
//! > *"There is no cap that truncates it: per column, `(raw_digest_of_value,
//! > count, first_row_ordinal)` is emitted. In memory up to `profile_mem_bytes`;
//! > above that it spills to disk (in `tmp\`, encrypted) in runs sorted by
//! > digest and is merged at the end (external sort). It is exact and its
//! > memory is bounded."* (docs/04 §1.5.1)
//!
//! Every exact table here is a [`SpillMap`]: a sorted map that spills to
//! `tmp\` when it outgrows its budget and is merged at the end. The clear
//! value of a distinct value is **never** stored: only its keyed digest, its
//! count and the ordinal of the first row that carries it (docs/04 §1.5.1).
//!
//! **Extremes and quantiles are PHI** (H-59): they live in `profile/`, which
//! docs/04 §1.5 requires to be encrypted; in Phase 2 it is written
//! unencrypted behind the cipher abstraction (IMPLEMENTATION_NOTES.md Q-29),
//! and the manifest declares it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};
use std::io::{BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use crucible_core::canonical::{cmp_form, payload_len, raw_encode, RawValue, WHITE_SPACE};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{DigestKeys, Hash};
use serde::de::DeserializeOwned;
use serde::Serialize;

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken)
        .with_reason(crucible_core::taxonomy::ReasonCode::ExtractAborted)
        .with_address(format!("extract profile: {what}"))
}

fn write_len<W: Write>(writer: &mut W, bytes: &[u8]) -> Result<()> {
    writer
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .map_err(|_| broken("a spill cannot be written"))?;
    writer
        .write_all(bytes)
        .map_err(|_| broken("a spill cannot be written"))
}

fn read_len<R: Read>(reader: &mut R) -> Result<Vec<u8>> {
    let mut header = [0u8; 4];
    reader
        .read_exact(&mut header)
        .map_err(|_| broken("a spill ends inside a field"))?;
    let length = u32::from_le_bytes(header) as usize;
    let mut buffer = vec![0u8; length];
    reader
        .read_exact(&mut buffer)
        .map_err(|_| broken("a spill ends inside a field"))?;
    Ok(buffer)
}

fn jcs_of<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let value = crucible_core::jcs::to_value(value)
        .map_err(|_| broken("a spill entry cannot be serialised"))?;
    crucible_core::jcs::jcs(&value).map_err(|_| broken("a spill entry cannot be canonicalised"))
}

fn from_jcs<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| broken("a spill entry cannot be read"))
}

/// Joins what two chunks of a spill say of the same key.
pub trait Combine {
    /// Adds what a later chunk counted.
    fn combine(&mut self, later: Self);
}

impl Combine for u64 {
    fn combine(&mut self, later: u64) {
        *self += later;
    }
}

/// A count and the first row that holds the value.
impl Combine for (u64, u64) {
    fn combine(&mut self, later: (u64, u64)) {
        self.0 += later.0;
        self.1 = self.1.min(later.1);
    }
}

/// A sorted map that spills to disk when it outgrows its budget.
///
/// The entries are kept in a `BTreeMap` (so the order is the typed order, not
/// the order of the serialised bytes); a spill writes the whole map, sorted, to
/// a chunk file and starts again. [`SpillMap::finish`] merges every chunk with a
/// k-way merge, which yields the entries in key order with the memory of one
/// chunk plus the merge frontier.
#[derive(Debug)]
pub struct SpillMap<K, V> {
    entries: BTreeMap<K, V>,
    bytes: u64,
    budget: u64,
    directory: PathBuf,
    prefix: String,
    chunks: Vec<PathBuf>,
    entry_bytes: u64,
}

impl<K, V> SpillMap<K, V>
where
    K: Ord + Serialize + DeserializeOwned + Clone,
    V: Serialize + DeserializeOwned + Clone,
{
    /// A map that spills into `directory` under `prefix` once it holds more
    /// than `budget` bytes.
    pub fn new(directory: &Path, prefix: &str, budget: u64, entry_bytes: u64) -> SpillMap<K, V> {
        SpillMap {
            entries: BTreeMap::new(),
            bytes: 0,
            budget: budget.max(1),
            directory: directory.to_path_buf(),
            prefix: prefix.to_string(),
            chunks: Vec::new(),
            entry_bytes: entry_bytes.max(1),
        }
    }

    /// The entry of a key, inserting `default` when it is absent.
    pub fn entry_or_default(&mut self, key: K, default: V) -> &mut V {
        let existed = self.entries.contains_key(&key);
        let entry = self.entries.entry(key).or_insert(default);
        if !existed {
            self.bytes += self.entry_bytes;
        }
        entry
    }

    /// Number of entries in memory.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when nothing is in memory.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of chunks spilled so far.
    pub fn chunks(&self) -> usize {
        self.chunks.len()
    }

    /// Spills the map when it outgrew its budget.
    pub fn spill_if_needed(&mut self) -> Result<()> {
        if self.bytes < self.budget {
            return Ok(());
        }
        self.spill()
    }

    fn spill(&mut self) -> Result<()> {
        if self.entries.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.directory)
            .map_err(|_| broken("a spill directory cannot be created"))?;
        let path = self
            .directory
            .join(format!("{}-{:06}.spill", self.prefix, self.chunks.len()));
        let mut buffer: Vec<u8> = Vec::new();
        for (key, value) in &self.entries {
            write_len(&mut buffer, &jcs_of(key)?)?;
            write_len(&mut buffer, &jcs_of(value)?)?;
        }
        // A spill carries values of A: encrypted at rest when the data key is
        // registered for the `tmp\` directory (docs/14 §4.1, W6).
        crate::atrest::write_atrest_in_place(&path, &buffer)
            .map_err(|_| broken("a spill cannot be written"))?;
        self.chunks.push(path);
        self.entries.clear();
        self.bytes = 0;
        Ok(())
    }

    /// Spills what is left and merges every chunk in key order.
    pub fn finish(mut self) -> Result<SpillIter<K, V>> {
        self.spill()?;
        let mut cursors = Vec::with_capacity(self.chunks.len());
        for path in &self.chunks {
            cursors.push(SpillCursor::open(path)?);
        }
        Ok(SpillIter {
            heap: cursors.into_iter().collect(),
            chunks: self.chunks,
        })
    }
}

/// One chunk of a spill, positioned on its current entry.
#[derive(Debug)]
struct SpillCursor<K, V> {
    reader: BufReader<Cursor<Vec<u8>>>,
    current: Option<(K, V)>,
}

impl<K, V> SpillCursor<K, V>
where
    K: Ord + DeserializeOwned + Clone,
    V: DeserializeOwned + Clone,
{
    fn open(path: &Path) -> Result<SpillCursor<K, V>> {
        let bytes =
            crate::atrest::read_plain(path).map_err(|_| broken("a spill cannot be opened"))?;
        let mut cursor = SpillCursor {
            reader: BufReader::new(Cursor::new(bytes)),
            current: None,
        };
        cursor.advance()?;
        Ok(cursor)
    }

    fn advance(&mut self) -> Result<()> {
        let mut header = [0u8; 4];
        match self.reader.read_exact(&mut header) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                self.current = None;
                return Ok(());
            }
            Err(_) => return Err(broken("a spill cannot be read")),
        }
        let length = u32::from_le_bytes(header) as usize;
        let mut key_bytes = vec![0u8; length];
        self.reader
            .read_exact(&mut key_bytes)
            .map_err(|_| broken("a spill ends inside a key"))?;
        let value_bytes = read_len(&mut self.reader)?;
        self.current = Some((from_jcs(&key_bytes)?, from_jcs(&value_bytes)?));
        Ok(())
    }
}

impl<K: Ord, V> PartialEq for SpillCursor<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl<K: Ord, V> Eq for SpillCursor<K, V> {}

impl<K: Ord, V> PartialOrd for SpillCursor<K, V> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<K: Ord, V> Ord for SpillCursor<K, V> {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.current, &other.current) {
            (Some((left, _)), Some((right, _))) => right.cmp(left),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
}

/// The merged entries of a [`SpillMap`], in key order.
#[derive(Debug)]
pub struct SpillIter<K, V> {
    heap: BinaryHeap<SpillCursor<K, V>>,
    chunks: Vec<PathBuf>,
}

impl<K, V> SpillIter<K, V>
where
    K: Ord + DeserializeOwned + Clone,
    V: DeserializeOwned + Clone + Combine,
{
    /// The next entry, or `None` when every chunk is exhausted. A key that
    /// several chunks hold is **one** entry: a key seen once before a spill and
    /// once after it is a repeated key.
    pub fn next_entry(&mut self) -> Result<Option<(K, V)>> {
        let Some((key, mut value)) = self.pop()? else {
            return Ok(None);
        };
        while self
            .heap
            .peek()
            .and_then(|cursor| cursor.current.as_ref())
            .is_some_and(|(next, _)| *next == key)
        {
            if let Some((_, later)) = self.pop()? {
                value.combine(later);
            }
        }
        Ok(Some((key, value)))
    }

    /// The smallest entry of any chunk.
    fn pop(&mut self) -> Result<Option<(K, V)>> {
        let Some(mut cursor) = self.heap.pop() else {
            return Ok(None);
        };
        let entry = cursor.current.take();
        cursor.advance()?;
        if cursor.current.is_some() {
            self.heap.push(cursor);
        }
        Ok(entry)
    }

    /// Deletes the chunk files. The caller calls this when the table has been
    /// written; `tmp\` is deleted anyway when GATE 1 ends.
    pub fn cleanup(self) {
        for chunk in self.chunks {
            let _ = std::fs::remove_file(chunk);
        }
    }
}

/// The scalar statistics of one column.
#[derive(Debug, Clone, Default)]
pub struct ColumnStats {
    /// Cells.
    pub n: u64,
    /// Cells that are `RAW_NULL`.
    pub n_null: u64,
    /// Cells by RAW type.
    pub raw_types: BTreeMap<String, u64>,
    /// The smallest value, by comparison form.
    pub min: Option<RawValue>,
    /// The largest value, by comparison form.
    pub max: Option<RawValue>,
    /// Smallest payload length.
    pub len_min: u64,
    /// Largest payload length.
    pub len_max: u64,
    /// Payload length → count.
    pub len_hist: BTreeMap<u64, u64>,
    /// Character class → count, over the text cells.
    pub char_classes: BTreeMap<String, u64>,
    /// Total number of tokens of the text cells.
    pub tokens_total: u64,
    /// `false` when a value of the column has no comparison form, so no
    /// quantile can be computed (IMPLEMENTATION_NOTES.md Q-44).
    pub quantiles_possible: bool,
    /// The quantiles, once computed.
    pub quantiles: Vec<Option<String>>,
}

impl ColumnStats {
    /// The statistics of a column that has seen no cell yet.
    pub fn new() -> ColumnStats {
        ColumnStats {
            quantiles_possible: true,
            ..ColumnStats::default()
        }
    }

    fn observe(&mut self, value: &RawValue) {
        self.n += 1;
        if matches!(value, RawValue::Null) {
            self.n_null += 1;
        }
        *self
            .raw_types
            .entry(value.type_name().to_string())
            .or_insert(0) += 1;
        let length = payload_len(value);
        if self.n == 1 {
            self.len_min = length;
            self.len_max = length;
            self.min = Some(value.clone());
            self.max = Some(value.clone());
        } else {
            self.len_min = self.len_min.min(length);
            self.len_max = self.len_max.max(length);
            if let (Some(min), Some(max)) = (&self.min, &self.max) {
                if compare_values(value, min) == Ordering::Less {
                    self.min = Some(value.clone());
                }
                if compare_values(value, max) == Ordering::Greater {
                    self.max = Some(value.clone());
                }
            }
        }
        *self.len_hist.entry(length).or_insert(0) += 1;
        if let RawValue::Text(text) = value {
            for class in character_classes(text) {
                *self.char_classes.entry(class.to_string()).or_insert(0) += 1;
            }
        }
        if cmp_form(value).is_err() {
            self.quantiles_possible = false;
        }
    }
}

/// The order of two RAW values, for the extremes of a column.
///
/// `cmp_form` (docs/02 §A.9) gives the comparison form; a value it cannot give
/// one for (a float, binary) falls back to its canonical bytes, so the extremes
/// are always defined and deterministic.
fn compare_values(left: &RawValue, right: &RawValue) -> Ordering {
    match (cmp_form(left), cmp_form(right)) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        _ => raw_encode(left).cmp(&raw_encode(right)),
    }
}

/// The character classes of a text: digit, letter, space (the pinned
/// `White_Space` of docs/21 §0.3), punctuation, other.
fn character_classes(text: &str) -> Vec<&'static str> {
    let mut seen: BTreeMap<&'static str, u64> = BTreeMap::new();
    for ch in text.chars() {
        let class = if ch.is_ascii_digit() {
            "digit"
        } else if ch.is_alphabetic() {
            "letter"
        } else if WHITE_SPACE.contains(&ch) {
            "space"
        } else if ch.is_ascii_punctuation() {
            "punctuation"
        } else {
            "other"
        };
        *seen.entry(class).or_insert(0) += 1;
    }
    seen.into_keys().collect()
}

/// The shape of a value: one symbol per character, so that a rule can be
/// declared `shape_total` (docs/04 §1.5.1).
pub fn shape_of(value: &RawValue) -> String {
    match value {
        RawValue::Text(text) => {
            let mut shape = String::with_capacity(text.len());
            for ch in text.chars() {
                shape.push(match ch {
                    c if c.is_ascii_digit() => '9',
                    c if c.is_ascii_alphabetic() => 'A',
                    c if c.is_alphabetic() => 'L',
                    c if WHITE_SPACE.contains(&c) => 'S',
                    c if c.is_ascii_punctuation() => 'P',
                    _ => 'O',
                });
            }
            shape
        }
        other => other.type_name().to_string(),
    }
}

/// The tokens of a text: split on the pinned `White_Space` (docs/21 §0.3).
pub fn tokens_of(text: &str) -> Vec<&str> {
    text.split(|ch| WHITE_SPACE.contains(&ch))
        .filter(|token| !token.is_empty())
        .collect()
}

/// The exact tables of one object, keyed by column.
#[derive(Debug)]
pub struct ObjectProfile {
    /// Per column.
    pub stats: Vec<ColumnStats>,
    /// `(col, raw_digest hex) → (count, first_row_ordinal)`.
    pub distinct: SpillMap<(u32, String), (u64, u64)>,
    /// `(col, shape) → count`.
    pub shapes: SpillMap<(u32, String), u64>,
    /// `(col, token) → count`.
    pub tokens: SpillMap<(u32, String), u64>,
    /// `(col, comparison form) → count`.
    pub forms: SpillMap<(u32, String), u64>,
    /// `(col, token count) → count`.
    pub token_counts: BTreeMap<(u32, u64), u64>,
}

impl ObjectProfile {
    /// A profile for `columns` columns.
    pub fn new(columns: usize, directory: &Path, budget: u64) -> ObjectProfile {
        ObjectProfile {
            stats: (0..columns).map(|_| ColumnStats::new()).collect(),
            distinct: SpillMap::new(directory, "distinct", budget, 64),
            shapes: SpillMap::new(directory, "shapes", budget, 48),
            tokens: SpillMap::new(directory, "tokens", budget, 48),
            forms: SpillMap::new(directory, "forms", budget, 48),
            token_counts: BTreeMap::new(),
        }
    }

    /// Observes one cell.
    pub fn observe(
        &mut self,
        column: usize,
        value: &RawValue,
        row_ordinal: u64,
        keys: &DigestKeys,
    ) {
        let col = column as u32;
        self.stats[column].observe(value);
        let digest = keys.cell_digest_raw(&raw_encode(value));
        let entry = self
            .distinct
            .entry_or_default((col, digest.to_hex()), (0, row_ordinal));
        entry.0 += 1;
        *self.shapes.entry_or_default((col, shape_of(value)), 0) += 1;
        if let Ok(form) = cmp_form(value) {
            *self.forms.entry_or_default((col, form), 0) += 1;
        }
        if let RawValue::Text(text) = value {
            let tokens = tokens_of(text);
            self.stats[column].tokens_total += tokens.len() as u64;
            *self
                .token_counts
                .entry((col, tokens.len() as u64))
                .or_insert(0) += 1;
            for token in tokens {
                *self.tokens.entry_or_default((col, token.to_string()), 0) += 1;
            }
        }
    }

    /// Spills whatever outgrew the budget.
    pub fn spill_if_needed(&mut self) -> Result<()> {
        self.distinct.spill_if_needed()?;
        self.shapes.spill_if_needed()?;
        self.tokens.spill_if_needed()?;
        self.forms.spill_if_needed()?;
        Ok(())
    }
}

/// The basis points at which the quantiles are taken.
pub const QUANTILE_BP: [u64; 5] = [2500, 5000, 7500, 9500, 9900];

/// The exact quantiles of one column, accumulated while the comparison forms
/// stream in key order.
///
/// The rank of a quantile is `ceil(n · bp / 10000)` in integers, so no
/// floating point decides anything.
#[derive(Debug, Clone)]
pub struct QuantileAccumulator {
    targets: Vec<u64>,
    cumulative: u64,
    next: usize,
    out: Vec<Option<String>>,
    possible: bool,
}

impl QuantileAccumulator {
    /// An accumulator for a column of `n` cells.
    pub fn new(n: u64, possible: bool) -> QuantileAccumulator {
        QuantileAccumulator {
            targets: QUANTILE_BP
                .iter()
                .map(|bp| (n * bp).div_ceil(10_000))
                .collect(),
            cumulative: 0,
            next: 0,
            out: vec![None; QUANTILE_BP.len()],
            possible,
        }
    }

    /// Observes `count` cells whose comparison form is `form`.
    pub fn observe(&mut self, form: &str, count: u64) {
        self.cumulative += count;
        while self.next < self.targets.len() && self.cumulative >= self.targets[self.next] {
            self.out[self.next] = Some(form.to_string());
            self.next += 1;
        }
    }

    /// The quantiles; all `None` when the column has no comparison form.
    pub fn finish(self) -> Vec<Option<String>> {
        if self.possible {
            self.out
        } else {
            vec![None; QUANTILE_BP.len()]
        }
    }
}

/// Computes the quantiles of every column from the merged comparison forms.
pub fn quantiles_from_forms(
    columns: usize,
    stats: &mut [ColumnStats],
    forms: &mut SpillIter<(u32, String), u64>,
) -> Result<()> {
    let mut accumulators: Vec<QuantileAccumulator> = stats
        .iter()
        .map(|column| QuantileAccumulator::new(column.n, column.quantiles_possible))
        .collect();
    while let Some(((col, form), count)) = forms.next_entry()? {
        let column = col as usize;
        if column < columns {
            accumulators[column].observe(&form, count);
        }
    }
    for (column, accumulator) in accumulators.into_iter().enumerate() {
        if column < stats.len() {
            stats[column].quantiles = accumulator.finish();
        }
    }
    Ok(())
}

/// The digest of a spill chunk's bytes, for tests.
pub fn digest_of_file(path: &Path) -> Result<Hash> {
    let bytes = std::fs::read(path).map_err(|_| broken("a spill cannot be read"))?;
    Ok(Hash::of(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::hash::TEST_KEY;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crucible-pipeline-profile-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_spill_map_merges_its_chunks_in_key_order() {
        let dir = scratch("spill");
        let mut map: SpillMap<(u32, String), u64> = SpillMap::new(&dir, "t", 200, 50);
        for index in 0..100u32 {
            *map.entry_or_default((index % 5, format!("k{:03}", index)), 0) += 1;
            map.spill_if_needed().unwrap();
        }
        assert!(map.chunks() > 1, "the budget must have forced spills");
        let mut iter = map.finish().unwrap();
        let mut previous: Option<(u32, String)> = None;
        let mut entries = 0;
        while let Some((key, value)) = iter.next_entry().unwrap() {
            assert_eq!(value, 1);
            if let Some(before) = &previous {
                assert!(before <= &key, "the merge must be sorted");
            }
            previous = Some(key);
            entries += 1;
        }
        assert_eq!(entries, 100);
        iter.cleanup();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_that_two_chunks_hold_is_one_entry_with_both_counts() {
        let dir = scratch("spill-repeated");
        let mut map: SpillMap<String, (u64, u64)> = SpillMap::new(&dir, "t", 200, 50);
        for row in 0..40u64 {
            map.entry_or_default(format!("k{}", row % 10), (0, row)).0 += 1;
            map.spill_if_needed().unwrap();
        }
        assert!(map.chunks() > 1, "the budget must have forced spills");
        let mut iter = map.finish().unwrap();
        let mut seen = Vec::new();
        while let Some(entry) = iter.next_entry().unwrap() {
            seen.push(entry);
        }
        let expected: Vec<(String, (u64, u64))> =
            (0..10).map(|key| (format!("k{key}"), (4, key))).collect();
        assert_eq!(seen, expected);
        iter.cleanup();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_spill_map_that_never_spills_still_merges() {
        let dir = scratch("nospill");
        let mut map: SpillMap<u32, u64> = SpillMap::new(&dir, "t", 1_000_000, 16);
        for index in 0..10u32 {
            *map.entry_or_default(index, 0) += 1;
        }
        assert_eq!(map.chunks(), 0);
        let mut iter = map.finish().unwrap();
        let mut keys = Vec::new();
        while let Some((key, _)) = iter.next_entry().unwrap() {
            keys.push(key);
        }
        assert_eq!(keys, (0..10).collect::<Vec<u32>>());
        iter.cleanup();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_distinct_table_is_exact_and_keeps_the_first_row() {
        let dir = scratch("distinct");
        let keys = DigestKeys::from_project_key(&TEST_KEY);
        let mut profile = ObjectProfile::new(1, &dir, 1_000_000);
        let values = ["a", "b", "a", "c", "a", "b"];
        for (row, value) in values.iter().enumerate() {
            profile.observe(0, &RawValue::Text(value.to_string()), row as u64, &keys);
        }
        let mut iter = profile.distinct.finish().unwrap();
        let mut table = Vec::new();
        while let Some(((col, digest), (count, first))) = iter.next_entry().unwrap() {
            assert_eq!(col, 0);
            assert_eq!(digest.len(), 64);
            table.push((count, first));
        }
        table.sort();
        assert_eq!(table, vec![(1, 3), (2, 1), (3, 0)]);
        iter.cleanup();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shape_and_the_tokens_are_the_declared_ones() {
        assert_eq!(shape_of(&RawValue::Text("14/03/1987".into())), "99P99P9999");
        // J, o, s are ASCII letters; é is a non-ASCII letter.
        assert_eq!(shape_of(&RawValue::Text("José".into())), "AAAL");
        assert_eq!(shape_of(&RawValue::Int(1)), "RAW_INT");
        assert_eq!(shape_of(&RawValue::Null), "RAW_NULL");
        assert_eq!(tokens_of("a  b\tc"), vec!["a", "b", "c"]);
        assert_eq!(tokens_of("   "), Vec::<&str>::new());
    }

    #[test]
    fn the_quantiles_are_exact_integers() {
        let dir = scratch("quantiles");
        let mut stats = vec![ColumnStats::default()];
        let mut forms: SpillMap<(u32, String), u64> = SpillMap::new(&dir, "f", 1_000_000, 16);
        // Ten values "00".."09": the median rank is 5 → "04".
        for index in 0..10u64 {
            stats[0].n += 1;
            *forms.entry_or_default((0, format!("{index:02}")), 0) += 1;
        }
        stats[0].quantiles_possible = true;
        let mut iter = forms.finish().unwrap();
        quantiles_from_forms(1, &mut stats, &mut iter).unwrap();
        assert_eq!(stats[0].quantiles[0].as_deref(), Some("02"));
        assert_eq!(stats[0].quantiles[1].as_deref(), Some("04"));
        assert_eq!(stats[0].quantiles[2].as_deref(), Some("07"));
        assert_eq!(stats[0].quantiles[4].as_deref(), Some("09"));
        iter.cleanup();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_column_without_a_comparison_form_has_no_quantiles() {
        let dir = scratch("noquantiles");
        let keys = DigestKeys::from_project_key(&TEST_KEY);
        let mut profile = ObjectProfile::new(1, &dir, 1_000_000);
        profile.observe(0, &RawValue::Float(1.5), 0, &keys);
        assert!(!profile.stats[0].quantiles_possible);
        let mut forms = profile.forms.finish().unwrap();
        let mut stats = profile.stats.clone();
        quantiles_from_forms(1, &mut stats, &mut forms).unwrap();
        assert!(stats[0].quantiles.iter().all(Option::is_none));
        forms.cleanup();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_extremes_and_the_lengths_are_recorded() {
        let mut stats = ColumnStats::new();
        for value in ["b", "a", "cc"] {
            stats.observe(&RawValue::Text(value.to_string()));
        }
        assert_eq!(stats.n, 3);
        assert_eq!(stats.len_min, 1);
        assert_eq!(stats.len_max, 2);
        assert_eq!(stats.min, Some(RawValue::Text("a".to_string())));
        assert_eq!(stats.max, Some(RawValue::Text("cc".to_string())));
        assert_eq!(stats.len_hist.get(&1), Some(&2));
        assert_eq!(stats.len_hist.get(&2), Some(&1));
        assert!(stats.char_classes.contains_key("letter"));
    }
}
