//! The assignment of columns to fields (docs/04 §2.6).
//!
//! **Jonker–Volgenant over integers**, with the matrix **padded to square**
//! with dummy nodes: a column assigned to a dummy stays "without destination"
//! and a field assigned to a dummy stays "without source". The score of a
//! dummy is `S_min_assign` (config): below it, not assigning is better than
//! assigning badly.
//!
//! The square problem has `c + f` rows and columns: the `c` columns of A, then
//! one dummy row per field; the `f` fields, then one dummy column per column
//! of A. A column may take its own dummy (score `S_min_assign`), a dummy row
//! may take the field it stands for (score 0), and everything else is
//! impossible.
//!
//! **Canonical assignment (H-83).** A tie-break on *pairs* is not enough: two
//! implementations of Jonker–Volgenant can return either of two optimal
//! assignments. The canonical solution is:
//!
//! 1. the optimum `S*` (maximum sum) is computed;
//! 2. the columns of A are walked by ascending `col_ordinal`; for each one its
//!    candidate fields are tried in order (`S` descending, then the field name
//!    in byte order, then its own dummy) and the first one with which the
//!    remaining problem can still reach `S*` is **fixed**;
//! 3. the result is unique by construction.
//!
//! The margin of a column is `S_best − S_second` in basis points, where
//! `S_second` is the highest score of its other candidate fields
//! (IMPLEMENTATION_NOTES.md Q-62).

use serde::{Deserialize, Serialize};

/// The score of an impossible pair; it is never chosen.
const IMPOSSIBLE: i64 = -1_000_000_000;
/// The top of the scale, so that a cost is `MAX − score`.
const MAX: i64 = 10_000;

/// One candidate field of a column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// The field; the tie-break is its name in byte order.
    pub field: String,
    /// The score of the pair, in basis points.
    pub score_bp: u32,
}

/// One column with its candidates, in `col_ordinal` order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnCandidates {
    /// The column.
    pub column: String,
    /// Its candidate fields, in any order.
    pub candidates: Vec<Candidate>,
}

/// The assignment of one column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    /// The column.
    pub column: String,
    /// The field it is assigned to, or `None` when it stays without
    /// destination.
    pub field: Option<String>,
    /// The score of the assignment, in basis points; `0` without destination.
    pub score_bp: u32,
    /// `S_best − S_second`, in basis points.
    pub margin_bp: u32,
}

/// The result of one assignment problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignmentOutcome {
    /// One entry per column, in `col_ordinal` order.
    pub assignments: Vec<Assignment>,
    /// The optimum `S*` of the whole problem.
    pub optimum_bp: u64,
    /// The fields that stay without source, in byte order.
    pub unassigned_fields: Vec<String>,
}

/// Solves one assignment problem (docs/04 §2.6).
pub fn assign(columns: &[ColumnCandidates], s_min_assign_bp: u32) -> AssignmentOutcome {
    let mut fields: Vec<String> = Vec::new();
    for column in columns {
        for candidate in &column.candidates {
            if !fields.contains(&candidate.field) {
                fields.push(candidate.field.clone());
            }
        }
    }
    fields.sort();

    let c = columns.len();
    let f = fields.len();
    let size = c + f;
    let dummy_col = |row: usize| f + row;

    // The square problem.
    let mut score = vec![vec![IMPOSSIBLE; size]; size];
    for (row, column) in columns.iter().enumerate() {
        for candidate in &column.candidates {
            let col = fields
                .iter()
                .position(|field| field == &candidate.field)
                .expect("a candidate field is in the list");
            score[row][col] = i64::from(candidate.score_bp);
        }
        score[row][dummy_col(row)] = i64::from(s_min_assign_bp);
    }
    for index in 0..f {
        // A field with no source: its dummy row takes it for nothing.
        score[c + index][index] = 0;
    }
    for row in score.iter_mut().skip(c) {
        for cell in row.iter_mut().skip(f) {
            *cell = 0;
        }
    }

    let optimum = max_sum(&score, &[], &[]);

    // The canonical walk.
    let mut fixed: Vec<(usize, usize)> = Vec::new();
    let mut used: Vec<bool> = vec![false; size];
    let mut chosen: Vec<Option<usize>> = vec![None; c];
    for row in 0..c {
        let mut order: Vec<(u32, &str, usize)> = columns[row]
            .candidates
            .iter()
            .filter_map(|candidate| {
                let col = fields.iter().position(|field| field == &candidate.field)?;
                Some((candidate.score_bp, candidate.field.as_str(), col))
            })
            .collect();
        order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        order.push((s_min_assign_bp, "", dummy_col(row)));

        let mut pick = None;
        for (_, _, col) in order {
            if used[col] {
                continue;
            }
            let mut trial = fixed.clone();
            trial.push((row, col));
            if max_sum(&score, &trial, &used) == optimum {
                pick = Some(col);
                break;
            }
        }
        let col = pick.unwrap_or_else(|| dummy_col(row));
        used[col] = true;
        fixed.push((row, col));
        chosen[row] = Some(col);
    }

    let mut assignments = Vec::with_capacity(c);
    for (row, column) in columns.iter().enumerate() {
        let col = chosen[row].unwrap_or_else(|| dummy_col(row));
        let (field, score_bp) = if col >= f {
            (None, 0)
        } else {
            (Some(fields[col].clone()), score[row][col].max(0) as u32)
        };
        let mut second: Option<u32> = None;
        for candidate in &column.candidates {
            if Some(&candidate.field) == field.as_ref() {
                continue;
            }
            second = Some(second.map_or(candidate.score_bp, |current| {
                current.max(candidate.score_bp)
            }));
        }
        let margin_bp = match (field.is_some(), second) {
            (true, Some(other)) => score_bp.saturating_sub(other),
            _ => 0,
        };
        assignments.push(Assignment {
            column: column.column.clone(),
            field,
            score_bp,
            margin_bp,
        });
    }

    let unassigned_fields: Vec<String> = fields
        .iter()
        .enumerate()
        .filter(|(index, _)| !used[*index])
        .map(|(_, field)| field.clone())
        .collect();

    AssignmentOutcome {
        assignments,
        optimum_bp: optimum,
        unassigned_fields,
    }
}

/// The maximum sum of an assignment of the square matrix `score`, with the
/// pairs of `fixed` forced and the columns of `used` already taken.
///
/// Jonker–Volgenant: the shortest augmenting path form of the Hungarian
/// algorithm, over integers, `O(n³)`.
fn max_sum(score: &[Vec<i64>], fixed: &[(usize, usize)], used: &[bool]) -> u64 {
    let n = score.len();
    if n == 0 {
        return 0;
    }
    let mut cost = vec![vec![MAX; n]; n];
    for row in 0..n {
        let fixed_col = fixed.iter().find(|(r, _)| *r == row).map(|(_, col)| *col);
        for col in 0..n {
            let mut value = score[row][col];
            match fixed_col {
                // A fixed row may only take its own column, taken or not.
                Some(fixed_col) => {
                    if fixed_col != col {
                        value = IMPOSSIBLE;
                    }
                }
                None => {
                    if used.get(col).copied().unwrap_or(false) {
                        value = IMPOSSIBLE;
                    }
                }
            }
            cost[row][col] = MAX - value;
        }
    }

    let mut u = vec![0i64; n + 1];
    let mut v = vec![0i64; n + 1];
    let mut p = vec![0usize; n + 1];
    let mut way = vec![0usize; n + 1];
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0usize;
        let mut minv = vec![i64::MAX; n + 1];
        let mut seen = vec![false; n + 1];
        loop {
            seen[j0] = true;
            let i0 = p[j0];
            let mut delta = i64::MAX;
            let mut j1 = 0usize;
            for j in 1..=n {
                if seen[j] {
                    continue;
                }
                let cur = cost[i0 - 1][j - 1] - u[i0] - v[j];
                if cur < minv[j] {
                    minv[j] = cur;
                    way[j] = j0;
                }
                if minv[j] < delta {
                    delta = minv[j];
                    j1 = j;
                }
            }
            for j in 0..=n {
                if seen[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }

    let mut sum: i64 = 0;
    for j in 1..=n {
        let row = p[j];
        if row == 0 {
            continue;
        }
        let value = MAX - cost[row - 1][j - 1];
        if value > IMPOSSIBLE / 2 {
            sum += value;
        }
    }
    sum.max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, candidates: &[(&str, u32)]) -> ColumnCandidates {
        ColumnCandidates {
            column: name.to_string(),
            candidates: candidates
                .iter()
                .map(|(field, score)| Candidate {
                    field: field.to_string(),
                    score_bp: *score,
                })
                .collect(),
        }
    }

    #[test]
    fn the_optimum_is_the_sum_of_the_assigned_scores() {
        let outcome = assign(
            &[
                column("A.BRTHDAT", &[("BRTHDAT", 9000), ("VSDTC", 2000)]),
                column("A.VSDTC", &[("BRTHDAT", 1000), ("VSDTC", 9500)]),
            ],
            4000,
        );
        assert_eq!(outcome.optimum_bp, 18_500);
        assert_eq!(outcome.assignments[0].field.as_deref(), Some("BRTHDAT"));
        assert_eq!(outcome.assignments[1].field.as_deref(), Some("VSDTC"));
        assert_eq!(outcome.assignments[0].margin_bp, 7000);
        assert!(outcome.unassigned_fields.is_empty());
    }

    #[test]
    fn a_score_below_the_minimum_leaves_the_column_without_destination() {
        let outcome = assign(&[column("A.X", &[("F1", 3000)])], 4000);
        assert_eq!(outcome.optimum_bp, 4000);
        assert_eq!(outcome.assignments[0].field, None);
        assert_eq!(outcome.assignments[0].margin_bp, 0);
        assert_eq!(outcome.unassigned_fields, vec!["F1".to_string()]);
    }

    #[test]
    fn a_tie_is_broken_by_the_canonical_walk() {
        // Two columns and two fields with the same scores: the optimum is the
        // same for both assignments, and the canonical one takes, for the
        // first column, its best field by (score desc, name in byte order).
        let outcome = assign(
            &[
                column("A.C1", &[("F_B", 8000), ("F_A", 8000)]),
                column("A.C2", &[("F_A", 8000), ("F_B", 8000)]),
            ],
            4000,
        );
        assert_eq!(outcome.optimum_bp, 16_000);
        assert_eq!(outcome.assignments[0].field.as_deref(), Some("F_A"));
        assert_eq!(outcome.assignments[1].field.as_deref(), Some("F_B"));
        assert_eq!(outcome.assignments[0].margin_bp, 0);
    }

    #[test]
    fn the_canonical_walk_does_not_depend_on_the_order_of_the_candidates() {
        let a = assign(
            &[
                column("A.C1", &[("F_B", 8000), ("F_A", 8000)]),
                column("A.C2", &[("F_A", 8000), ("F_B", 8000)]),
            ],
            4000,
        );
        let b = assign(
            &[
                column("A.C1", &[("F_A", 8000), ("F_B", 8000)]),
                column("A.C2", &[("F_B", 8000), ("F_A", 8000)]),
            ],
            4000,
        );
        assert_eq!(a, b);
    }

    #[test]
    fn a_field_without_a_source_stays_unassigned() {
        let outcome = assign(
            &[
                column("A.C1", &[("F1", 9000)]),
                column("A.C2", &[("F1", 8500), ("F2", 5000)]),
            ],
            4000,
        );
        assert_eq!(outcome.assignments[0].field.as_deref(), Some("F1"));
        assert_eq!(outcome.assignments[1].field.as_deref(), Some("F2"));
        assert!(outcome.unassigned_fields.is_empty());
    }

    #[test]
    fn the_assignment_is_stable_across_runs() {
        let columns = vec![
            column("A.C1", &[("F1", 9000), ("F2", 9000), ("F3", 100)]),
            column("A.C2", &[("F1", 9000), ("F2", 9000), ("F3", 100)]),
            column("A.C3", &[("F3", 9000)]),
        ];
        let first = assign(&columns, 4000);
        let second = assign(&columns, 4000);
        assert_eq!(first, second);
        assert_eq!(first.optimum_bp, 27_000);
    }
}
