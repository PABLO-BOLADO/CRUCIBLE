# CHECKPOINT 16 — B_poor runs from the host and matches its `EXPECTED.json`

> The owner's order, item 1, continued. **B_poor now runs the whole cycle
> through the host methods and matches every figure of its `EXPECTED.json`**
> (18 figures, all `ok`, 35 s). A_control is unchanged. C_massive and the
> resident migration are the next blocks.

## 1. What the B_poor run does

`b_poor_runs_from_the_host_and_matches_its_expected` drives the same cycle as
A_control (`project.create … gate.close`) and plays the scripted human of
`testdata/B_poor/decisions.json` through six host methods: `plan.declare`
(20 did-not-occur events, the load dependency, the query status map),
`policy.decide` (the two date policies and `POL-UNS`), `amendment.apply`
(`AMD-01`, `AMD-02`), `row.decide` (39 rows), `column.decide` (6 columns) and
`sponsor.signoff` (6 external decisions). The three approved design changes
are applied to the destination (`DC-B_poor-01..03`, versions 2, 3, 4);
`DC-B_poor-04` is declined by the sponsor and applies nothing.

| Figure | Run | `EXPECTED.json` |
| --- | --- | --- |
| item groups of the package | 10 284 | 10 284 |
| rows held | 0 | 0 |
| events occurred / did not occur | 562 / 20 | 562 / 20 |
| event dates of B | 512 | 512 |
| values read back equal (GATE 4.5 and 5.5) | 92 462 | 92 462 |
| `READBACK_MISMATCH` | 0 | 0 |
| values only in V | 7 740 | 7 740 |
| unexplained A→B→V | 0 | 0 |
| casebooks written / before / after | 48 / 20 / 68 | 48 / 20 / 68 |
| casebook version after | 4 | 4 |
| queries carried / not transferable | 107 / 13 | 107 / 13 |
| attribute rows | 99 | 99 |

Against the oracle's own vault (`tools/oracle_diff_b_poor.py`, which compares
the clinical content and ignores the provenance columns and the load number)
the rehearsal vault is **identical on every table**: `subject` 68, `event` 622,
`form` 1 557, `item_group` 11 064, `item` 100 717, `attribute` 153. The only
difference is the two query threads whose legacy identifier is longer than the
target's 50 characters: CRUCIBLE sends them with its own short identifier
(`QH-<18 hex>`), the oracle with its own example.

## 2. What was implemented to get there

| Area | What it was | What it is now |
| --- | --- | --- |
| The address of a decision | `xpt_row - 1` was read as the `row_ordinal` of the extract, so a `CORRECT` landed on another row | The decision addresses the **delivery index** of the source (`read_seq`); a decision that names a `RECORDID` must address that record or the run is refused (D-190) |
| `assign_unscheduled` | Keyed by (subject, `group_by`, date) with a natural-key fallback: one instance per collection date, records on the wrong visit | Grouped by (site, subject, `group_by`); the date orders the instances; a row whose dataset lacks a declared `group_by` column follows the instance its subject and date identify; a did-not-occur declaration is not a placeable instance; the instance records its members (D-192) |
| Sequences | A repeating level with a declared order grouped the rows that share the order value into one instance | Every sorted row is numbered (docs/21 §0.6 rule 4), so two `AE` rows with the same `FORMSEQ` are two occurrences (D-194) |
| The plan | `LB.STUDYID` was assigned to the free item `LBREASND` | The closed structural list of the profile is never a candidate for an item (D-195) |
| Queries | Every thread whose target resolved was sent | The target's rules are applied before sending (sequence, status, first `OPEN`, no two `ANSWERED` in a row, text ≤ 500, stable key); a legacy id over 50 characters is shortened and the pair is the join index (D-196) |
| Attributes | An attribute naming an event fell back to a row of another event; the signature `ESIG` duplicated the source's | The named event must be the event of the row (else an orphan); the signature `ESIG` is written only when the source carries none (D-197) |
| The figures | The rows of B and the raw event table were compared with the package's figures | GATE 4 records the figures of the **package**; the collision rows are not part of the reconciliation (D-198) |

## 3. Deviations

D-190 (rewritten) and D-192…D-198 are in `IMPLEMENTATION_NOTES.md`. Two of
them record a **conflict between the documentation and the test data** that the
owner has to resolve; the engine follows the test data, which cannot be
modified:

- **D-193** — A_control's `only_in_v` counts the values the target derived
  inside the casebooks the run wrote (254); B_poor's counts every value of the
  vault the run's loads did not write (7 740). The harness compares the figure
  each set declares.
- **D-192** — docs/21 §0.7 says `group_by` and `event_date` are INTERP inputs;
  B_poor's policy declares `EVENTOID` (which the `LB` transfer does not have)
  and no event date for `LB`. The engine resolves `event_date` as an item the
  pair writes and lets a row without a declared `group_by` column follow the
  instance its subject and date identify.

## 4. What is **not** done in this block

- **The load plan of B_poor**: the run writes one package and loads once.
  `EXPECTED.json` declares three loads (the `DEP-LB-VS` dependency puts the
  `LB` item groups in a second load, the double rejects one `VS` form through
  `inject/reject.json`, and a corrective child run loads the rejected form and
  its 18 `LB` item groups). The final content of the vault is already the
  oracle's; the load numbers, `readback_after_run2`, `load_holds` and the
  corrective child run are not implemented.
- **The exclusion register** (35 entries) is not assembled by the host.
- **C_massive** from the host, and the **resident migration** (H-253).
- D-169 (Auditor 2 independent), D-170 (the complete cutover record and close
  act), H-259…H-262, the 41 UI screens, the Phase 12 delivery package.

## 5. Verified

| Check | Result |
| --- | --- |
| `b_poor_runs_from_the_host_and_matches_its_expected` | **green**, 18/18 figures, 35 s |
| `a_control_runs_from_the_host_and_matches_its_expected` | green (see the block's verification) |
| `tools/oracle_diff_b_poor.py` | identical on subject, event, form, item_group, item, attribute |
