//! The transformed rows of a run (`b/outcomes.json`), read for the views that
//! show them (`grid.page`, `decisions.list`): one pair at a time, never the
//! whole of B parsed in memory.
//!
//! The file is one JSON array with one object per pair, and the rows of a pair
//! are most of its bytes (164 MB encrypted for A_control). The array is split
//! into the byte range of each pair without copying ([`split_pairs`]); a view then
//! parses only the pair it shows ([`Split::pair`]) or only the held rows of every
//! pair ([`Split::held_only`]). The answers are cached by the file's path, length and
//! time of change, so a board that refreshes does not read B again.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_pipeline::gate3::transform::{HeldRow, PairOutcome, SkippedRow};
use serde::Deserialize;

/// Identifies one version of a B file: a new GATE 3 changes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKey {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

/// The key of the outcomes file of a `b/` directory, encrypted or not; `None`
/// when GATE 3 has not written it.
pub fn outcomes_key(b_dir: &Path) -> Option<FileKey> {
    ["outcomes.json.age", "outcomes.json"]
        .iter()
        .map(|name| b_dir.join(name))
        .find(|path| path.is_file())
        .and_then(|path| {
            let meta = std::fs::metadata(&path).ok()?;
            Some(FileKey {
                len: meta.len(),
                modified: meta.modified().ok(),
                path,
            })
        })
}

/// The plaintext of the outcomes file with the byte range of each pair.
#[derive(Debug)]
pub struct Split {
    bytes: Vec<u8>,
    pairs: Vec<(String, Range<usize>)>,
}

fn broken(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::InvariantBroken).with_address(format!("b/outcomes.json: {what}"))
}

#[derive(Deserialize)]
struct PairName {
    pair: String,
}

/// Splits the plaintext of `b/outcomes.json` into its pairs.
pub fn split_pairs(bytes: Vec<u8>) -> Result<Split> {
    let pairs = {
        let elements: Vec<&serde_json::value::RawValue> =
            serde_json::from_slice(&bytes).map_err(|_| broken("not an array of pairs"))?;
        let base = bytes.as_ptr() as usize;
        let mut pairs = Vec::with_capacity(elements.len());
        for element in elements {
            let text = element.get();
            let start = text.as_ptr() as usize - base;
            let name: PairName =
                serde_json::from_str(text).map_err(|_| broken("a pair has no name"))?;
            pairs.push((name.pair, start..start + text.len()));
        }
        pairs
    };
    Ok(Split { bytes, pairs })
}

impl Split {
    /// The names of the pairs, in file order.
    pub fn names(&self) -> Vec<String> {
        self.pairs.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Parses one pair whole: the first one when no name is given. A name may
    /// use `->` for the arrow.
    pub fn pair(&self, name: Option<&str>) -> Result<Option<PairOutcome>> {
        let wanted = name.map(|name| name.replace("->", "→"));
        let found = match &wanted {
            None => self.pairs.first(),
            Some(name) => self.pairs.iter().find(|(pair, _)| pair == name),
        };
        let Some((_, range)) = found else {
            return Ok(None);
        };
        serde_json::from_slice(&self.bytes[range.clone()])
            .map(Some)
            .map_err(|_| broken("a pair is not a pair outcome"))
    }

    /// Every pair with its held and skipped rows and without its rows of B:
    /// what the open decisions are made of.
    pub fn held_only(&self) -> Result<Vec<PairOutcome>> {
        #[derive(Deserialize)]
        struct Held {
            pair: String,
            #[serde(default)]
            held: Vec<HeldRow>,
            #[serde(default)]
            skipped: Vec<SkippedRow>,
        }
        self.pairs
            .iter()
            .map(|(_, range)| {
                let held: Held = serde_json::from_slice(&self.bytes[range.clone()])
                    .map_err(|_| broken("a pair is not a pair outcome"))?;
                Ok(PairOutcome {
                    pair: held.pair,
                    held: held.held,
                    skipped: held.skipped,
                    ..PairOutcome::default()
                })
            })
            .collect()
    }
}

/// The answers of the views kept by the host, at most one parsed pair.
#[derive(Debug, Default)]
pub struct Cache {
    /// `decisions.list` answers by `project|run`, with the file they came from.
    pub decisions: std::collections::BTreeMap<String, (FileKey, serde_json::Value)>,
    /// The pair the grid showed last: its file, the names of every pair and
    /// the pair parsed.
    pub grid: Option<(FileKey, Vec<String>, std::sync::Arc<PairOutcome>)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(name: &str, rows: usize, held: u64) -> PairOutcome {
        PairOutcome {
            pair: name.to_string(),
            rows: (0..rows)
                .map(|n| crucible_pipeline::gate3::transform::BRow {
                    b_id: format!("{name}#{n}"),
                    key: Default::default(),
                    items: Default::default(),
                    profile: crucible_pipeline::gate3::transform::Profile::T1,
                    multiplexed: false,
                    shadow: Default::default(),
                    defects: Vec::new(),
                })
                .collect(),
            held: (0..held)
                .map(|n| HeldRow {
                    row_ordinal: n,
                    held: crucible_pipeline::gate3::transform::Held::PendingDecision,
                    defects: Vec::new(),
                    raw_digest: "b3:00".to_string(),
                })
                .collect(),
            ..PairOutcome::default()
        }
    }

    #[test]
    fn one_pair_is_parsed_without_the_others() {
        let all = vec![outcome("DM→DM", 3, 1), outcome("VS→VS", 5, 0)];
        let split = split_pairs(serde_json::to_vec(&all).unwrap()).unwrap();
        assert_eq!(split.names(), vec!["DM→DM", "VS→VS"]);
        assert_eq!(split.pair(Some("VS->VS")).unwrap().unwrap(), all[1]);
        assert_eq!(split.pair(None).unwrap().unwrap(), all[0]);
        assert!(split.pair(Some("AE→AE")).unwrap().is_none());
        let held = split.held_only().unwrap();
        assert_eq!(held[0].held.len(), 1);
        assert!(held[0].rows.is_empty());
        assert_eq!(held[1].pair, "VS→VS");
    }

    #[test]
    fn a_file_that_is_not_an_array_of_pairs_is_refused() {
        assert!(split_pairs(b"{}".to_vec()).is_err());
        assert!(split_pairs(br#"[{"rows":[]}]"#.to_vec()).is_err());
    }
}
