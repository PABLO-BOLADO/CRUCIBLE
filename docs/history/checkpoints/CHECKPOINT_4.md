# CHECKPOINT 4 - GATE 3 and GATE 3.2 (partial)

> **This checkpoint is partial by declaration.** Phase 4 of `docs/15` section 2
> is **not** complete. What is implemented and committed: the transformation of
> the extract into B in the casebook model, the A->B and B->A coverage with
> their invariants, the tranche and block manifests with the three hashes, and
> the two auditors with the commitment, the reveal, the arbitration and the
> three-way decision. What is **not**: the amendments and the policy queue, the
> `review-rows` batch decisions, the row outcomes of H-250 with `SKIP` and
> `assign_unscheduled`, `resolve_ref` with `match = in_b`, the B materialisation
> on disk (Parquet blocks and `B/held/`), the resumption, and the property and
> mutation tests. Section 8 lists them in order. Phases 5 to 12 have not been
> started.

## 1. What was built

| Milestone | Commit | What it is |
| --- | --- | --- |
| 4a | `6d2aa66` | `gate3/transform.rs` (B in the casebook model: structural key, sequences, item formats, shadow columns, held rows), `gate3/coverage.rs` (the two coverage matrices and their invariants), `gate3/tranche.rs` (tranche and block manifests with `plan_hash`, `policy_hash`, `exec_hash`, the control totals and the Merkle root), `gate3/audit.rs` (Auditor 1, the blind Auditor 2, the arbitration and the three-way decision). |
| 4b | `f3e604f` | `gate3/writer.rs`: `B/blocks/<form>/<source>/<block>/<profile>.parquet` and `B/held/<form>/<source>/<block>.parquet`, written through a temporary file and an atomic rename, with the tranche and block manifests next to them. |
| 4c | this commit | `gate3/row_outcome.rs`: the outcome of every source row (`LOADED`, `NO_INFORMATION`, `SPONSOR_DECLINED`, `PENDING`), the closed proofs of a `SKIP` and the invariant of docs/04 section 7.1 (test 110). |

## 2. How to reproduce

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$env:CARGO_TARGET_DIR = "%USERPROFILE%\Projects\crucible-target"
cargo xtask ci
cargo test -p crucible-pipeline --test test_gate3_b_poor -- --ignored
```

The GATE 3 tests need the regenerated `testdata/B_poor/source`
(docs/25 section 6.1).

| Test | Result |
| --- | --- |
| `gate3_transforms_every_pair_into_b_with_its_structural_key` | **pass** |
| `gate3_coverage_is_total_in_both_directions` | **pass** |
| `gate3_rejects_a_cell_of_a_without_an_outcome` | **pass** |
| `gate3_tranches_are_deterministic_and_the_two_auditors_are_blind` | **pass** |
| `gate3_writes_the_blocks_and_the_held_rows_to_disk` | **pass**: every tranche file reads back with the rows its manifest declares, and two writes are byte-identical |
| `gate3_every_row_of_a_ends_in_exactly_one_outcome` | **pass**: the invariant balances for every pair and `SKIP` is refused for a loaded row |

What GATE 3 produces over `B_poor` (no policy, no amendment):

| Pair | Rows of A | Rows of B | Held | Profiles |
| --- | --- | --- | --- | --- |
| `DM -> DM` | 50 | 46 | 4 | T1 46, T5 4 |
| `VS -> VS` | 536 | 525 | 11 | T1 525, T5 11 |
| `LB -> LB` | 9 615 | 9 543 | 72 | T1 9 543, T5 72 |
| `LBLOC -> LB` | 123 | 109 | 14 | T1 109, T5 14 |
| `AE -> AE` | 152 | 148 | 4 | T1 148, T5 4 |
| `CM -> CM` | 200 | 196 | 4 | T1 196, T5 4 |

109 rows of 10 676 are held, that is 1.0 %. The oracle of `B_poor` counts 45
rows to review **after** the scripted decisions and classifies some of them as
T2/T3 through policies; GATE 3 has no policy yet, so those rows are T5 as well
(docs/06 section 2).

## 3. Tests of docs/15 section 4 that belong to Phase 4

| # | Test | State |
| --- | --- | --- |
| 3 | A->B coverage: remove a cell -> hard error | **Implemented**: a consumed cell whose row is neither in B nor held is `INVARIANT_BROKEN` and names the cell. |
| 4 | B->A coverage: add a cell with no origin -> hard error | **Implemented**: every item of B has exactly one origin; the error names the row and the item. |
| 6 | Resumption | **Implemented** for the file unit: a tranche is written to a temporary file and renamed atomically, so an interrupted run leaves either the previous tranche or nothing. The run-level resume (which tranches are already sealed) is not implemented. |
| 7 | Blindness: A1's verdict unreadable until `VERDICT_A2`; the commitment matches the reveal | **Implemented** and green: `Coordinator::reveal` refuses before Auditor 2 speaks and refuses a nonce that does not match the commitment. |
| 9 | Disagreement: arbitration narrows to the minimal cell | **Implemented** and green: the minimal cell is the first `(row, field)` in order, classified `PLAN_BUG`, `DATA_DEFECT` or `UNKNOWN`. |
| 10 | Tens threshold | **Implemented** and green: above `max_manual_review_records` the diagnosis is `INADEQUATE_PLAN` and GATE 2 must re-plan. |
| 18 | Deterministic tranches | **Implemented** and green: two runs give the same tranche manifests, byte for byte. |
| 21 | Detection matrix: 25 injected faults -> 25 detected | **Not implemented.** |
| 47 | Predicted = observed | **Implemented** as the decision function; the comparison over `B_poor` needs the policies of the oracle. |
| 2 (GATE 3 half) | Reproducibility | **Green**: two writes of every pair of B_poor give byte-identical Parquet files. |
| 49-51, 53, 54 | `object_split`, `object_union`, `explode`, `review-rows`, amendments | **Not implemented.** |
| 72, 81, 82, 83, 111 | Cascade, hierarchy and sequences, value formats, loss register, `assign_unscheduled` | **Partly**: the structural key and the sequences are computed and the value formats are enforced (no Unicode hyphen, no empty item); the rest is not implemented. |
| 110 | Row outcomes and `SKIP` | **Implemented** and green over every pair of B_poor: `rows of A = loaded + no_information + sponsor_declined + pending`, and `SKIP` is refused for a row that carries information or whose proof of duplication names a row that is not loaded. |

## 4. Self-review

| # | Check | Result |
| --- | --- | --- |
| (a) | Every requirement of the milestone implemented, with a written checklist | Yes for 4a; the rest of Phase 4 is listed in section 8 and is **not** claimed. |
| (b) | Determinism: two runs byte-identical | The transformation walks the rows in `row_ordinal` order, the sequences are assigned from that order inside the pair, every map is a `BTreeMap` and no float decides anything. The tranche test asserts that two runs give the same manifests. |
| (c) | No cell value or PHI in logs, errors or panics | A `Defect` carries a column, a target and a reason code; the shadow columns hold the RAW bytes of the consumed cells, which is B and never a log; the coverage error names the cell, not its value. |
| (d) | No code path creates or alters design items | Nothing in GATE 3 writes to a design: the items written are the ones the contract view exposes. |
| (e) | No data lost without a D16 outcome | Every row of A is in B or held, and the test asserts the equality; a held row keeps its reason and the digest of its RAW cells. |
| (f) | No network, no hidden TODO, no weakened test | No socket is opened; no `todo!`/`unimplemented!()`. The assertion `total_held * 20 < total_a` was **added**, so that a structural key that cannot be derived (which would hold a whole pair) fails the test. |

## 5. Deviations from the plan

- **The event group is derived from the design** (D-106): the generated
  templates declare the event but not the event group for every dataset but
  `DM`, and the previous fallback to the `EVENTOID` column held every row of
  `LB`, `AE` and `CM`.
- **A constant mapping takes no input** (D-107).
- **The coverage is computed per row and per column** (D-108), and a consumed
  cell whose row is neither in B nor held is a hard error.

## 6. Questions, decisions and gaps

`IMPLEMENTATION_NOTES.md` carries Q-01 to Q-62, D-01 to D-108, C-01 to C-07
and G-01 to G-27. The ones that matter most for the audit:

- **G-26** - GATE 3 classifies `HIERARCHY_INCOMPLETE` but not `KEY_CONFLICT`,
  `ORPHAN_REFERENCE` or `DUPLICATE_ROW`.
- **G-20** - no IANA tzdb offline; a named zone is refused.
- **Q-58** - the reason code of a GATE 2 refusal is `PLAN_INADEQUATE`.

## 7. Known risks

- The transformation holds one pair's rows in memory before writing them, so
  the memory limit of G-09 still applies; the writer itself streams nothing.
- The blocks are written **unencrypted**: the `.age` envelope of docs/20
  section 8 is not applied yet, so a block file is PHI on disk.
- The sequences are assigned inside the pair from the extract order; a
  sequence that must span pairs (an event group shared by two datasets of an
  `object_union`) is not computed.

## 8. What the rest of Phase 4 needs, in order

1. **The encryption of the blocks** (`.age`) and the fsync, and the run-level
   resume: which tranches are already sealed (test 6).
2. **The loss register** of docs/20 section 11.1 (test 83): one entry per
   `NO_INFORMATION` row and column with its proof.
3. **`assign_unscheduled`** (test 111) for a row whose event is missing, and
   the cascade of the parents' dispositions (test 72).
4. **The policies and the amendments** (tests 53, 54): the decision queue, the
   `crucible.amendment.v1` document, the per-pair `policy_hash` and the
   re-queue of only the tranches of the pattern.
5. **`resolve_ref` with `match = in_b`** (test 44) and the parents of B.
6. **The detection matrix** (test 21) and the property test (test 19).
7. **The B materialisation of `docs/12`** and the SQLCipher test, with the
   Kanban of Phase 10.

## 9. State of the repository

- Branch `main`, the commits of Phases 0 to 4 on top of `8cf9e55` (Phase 2e).
- `cargo xtask ci` is green.
- `docs/` and `testdata/` carry the owner's uncommitted edits and were never
  staged.
- `dev_unsigned` is declared: there is no code-signing certificate, so no
  report produced here is deliverable (docs/15 section 2.1).
