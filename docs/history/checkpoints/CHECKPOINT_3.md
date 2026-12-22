# CHECKPOINT 3 - GATE 2 (still partial)

> **This checkpoint is partial by declaration.** Phase 3 of `docs/15` section 2
> is **not** complete. What is implemented and committed: the extract reader,
> the operation-chain proposal, the mapping template, the plan builder with the
> triage, the dry run, and - since this milestone - a plan of `B_poor` that
> **compiles** and a dry run that produces the profile of every row. What is
> **not**: the exhaustive search and the design change of H-249, the engine
> methods and the CLI, sign-off 1, the SSPI re-authentication of test 75, and
> the automatic table-to-object proposal. Section 8 lists them in order.
> Phases 4 to 12 have not been started.

## 1. What was built

| Milestone | Commit | What it is |
| --- | --- | --- |
| 3a | `3969c7b`, `8ab1ba0` | The transformation engine: exact decimals, canonical texts, the closed regex dialect, the rulepack and the 17 operations with their vectors. |
| 3b-1 | `57f34a5` | The plan document with `plan_hash` and the per-pair `policy_hash`, the neutral contract view and every check of docs/04 section 2.8. |
| 3b-2 | `cf3b62b` | The score in basis points with the hard gates and the canonical assignment of H-83. |
| 3c | `709b7c5` | `gate2/read.rs` (the extract as GATE 2 reads it), `gate2/propose.rs` (the candidate chains, measured exactly over the distinct values), `gate2/template.rs` (the mapping template of docs/20 section 11.3 and docs/13 section 11.1). Test 97's reading half. |
| 3d | `2db2c00` | `plan/view.rs` (the contract view of a design), `gate2/triage.rs` (the four classes of docs/23 section 3.5), `gate2/build.rs` (the proposal in the order of H-227), `gate2/dryrun.rs` (the full dry run of docs/04 section 2.10). |
| 3e | `ffe47a1` | The plan of `B_poor` compiles and its dry run runs: `cast to date` and `cast to time` (D-98), the study-bound enum tables (D-99), the codelist extension instead of the prune (D-100), the `<item>:unit` mappings (D-101), the technical columns out of the scoring and the cell accounting of the dry run (D-102). |
| 3f | this commit | `gate2/search.rs` (the exhaustive search of docs/23 section 3.4 step 1) and `gate2/design_change.rs` (`crucible.design_change.v1`: the draft, the review one item at a time with segregation, and the verification of what the design sink applied). |

## 2. How to reproduce

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$env:CARGO_TARGET_DIR = "%USERPROFILE%\Projects\crucible-target"
cargo xtask ci
```

The last run in this workspace:

```text
PASS         fmt
PASS         clippy
PASS         deny
PASS         crate-graph
PASS         tests: 621 tests passed
PASS         vectors(rust)
SKIPPED (verifier-py is Phase 5 (docs/15 section 2); the Rust half is the Phase 0 half of test 36) vectors(verifier-py)
PASS         canary
SKIPPED (no PDF/A report exists before Phase 5 and veraPDF is not vendored (I10, docs/17)) pdfa
PASS         value-display-lint
SKIPPED (set CRUCIBLE_PYARROW_PYTHON to a Python with pyarrow) parquet-pyarrow
PASS         fixtures
PASS         hashes
cargo xtask ci: OK
```

The GATE 2 tests over `testdata/B_poor` need the regenerated `source/`
(docs/25 section 6.1):

```text
cargo test -p crucible-pipeline --test test_gate2_b_poor -- --ignored
```

| Test | Result |
| --- | --- |
| `gate2_proposes_a_plan_from_the_template_and_the_scoring` | **pass** |
| `gate2_triages_the_columns_of_b_poor` | **pass**: `CM.CMDOSTXT` `EMPTY`, `AE.AESERDEC` `REDUNDANT`, `VS.LSTCHGDT` `TECHNICAL`, each proven on 100 % of the rows |
| `gate2_compiles_the_plan_and_runs_the_dry_run` | **pass**: the plan compiles once the codelist extension of `LBLOC.LBORRESU` (`MMOL_L`, 3 cells) is applied to the design, and the dry run walks the 10 676 rows of the six pairs |
| `gate2_drafts_the_design_change_with_its_evidence` | **pass**: the drafted documents validate against `schemas/design_change.v1.json`, `DESIGN_GAP_TOO_LARGE` is refused before anything is written, the proposer cannot approve, a rejection without a destination is refused and an item is reviewed once |

What the dry run of `B_poor` reports (GATE 2, no policy yet):

| Measure | Value |
| --- | --- |
| rows | 10 676 (DM 50, VS 536, LB 9 615, LBLOC 123, AE 152, CM 200) |
| `by_profile` | `T1` 10 637, `T4` 5, `T5` 34 |
| `manual_review_count` | 34 |
| `coverage_ppm` | 999 804 |

`testdata/B_poor/EXPECTED.json` counts 45 rows to review **after** the
scripted decisions; the dry run of GATE 2 has no policy yet, so the 14
`AMBIGUOUS_FORMAT` rows of `LBLOC.LBDAT` are `T5` as well (docs/06 section 2),
and the structural defects of G-26 are not classified.

## 3. Tests of docs/15 section 4 that belong to Phase 3

| # | Test | State |
| --- | --- | --- |
| 11 | Precision: a rule that does not cover 5 % is rejected in GATE 2 | **Implemented.** `build` refuses a chain whose exact coverage over the distinct values is below `rule_coverage_min_bp` and keeps the mapping marked `NEEDS_REVIEW`. Over B_poor the refusal is `LBLOC.LBDAT` (8861 bp). |
| 12 | Declared coverage: a lossy op without a declaration is rejected at compile time | **Green** since 3b-1. |
| 31 | Format confirmation: two candidate formats are not auto-approved | **Partly.** `Proposal::rules_in_conflict` is the ambiguity census of docs/08 section 6.1 and `status_of` refuses `AUTO_APPROVED` to an ambiguous column; the `EVIDENCE_ACKNOWLEDGED` flow and the 20 examples of docs/04 section 8.5 are not implemented. |
| 40 | DST and zones | **Cannot run here** (G-20): no IANA tzdb offline. |
| 75 | Re-authentication on the host | **Not implemented.** |
| 79 (Phase 3 half) | A plan that maps onto an item, form, codelist code or unit that is not in the design does not compile; a mapping onto a derived item does not compile; `value_set_extension` is refused for an EDC target | **Green** for the item, the derived item, the codelist code, the unit code of `<item>:unit` and `value_set_extension`; the form half still has no test of its own. |
| 97 (Phase 3 half) | The template proposes first, scoring covers the rest, sign-off 1 shows the diff | **Implemented** for the proposal and the diff (`TemplateDiff`, the four groups of docs/13 section 11.2); the reading half runs over the three generated templates. The sign-off 1 half is not implemented. |
| 102 | Triage classes over 100 % of rows | **Implemented** and green over B_poor's three named columns. |
| 103 | Exhaustive search evidence | **Implemented** (`gate2/search.rs`): every item of every form of the design is scored against the column, every candidate chain is generated, and the evidence keeps the five closest items with the exact reason each was rejected from the closed list of docs/20 section 11.7. Green over B_poor. |
| 104 | `crucible.design_change.v1` | **Implemented** (`gate2/design_change.rs`): one document per source dataset, drafted from `new_items` and `codelist_extensions`, validated against `schemas/design_change.v1.json`. The events and the design sink are not implemented (G-27). |
| 105 | Segregation of duties and review | **Implemented** as a function: the proposer never approves (`CAPABILITY_DENIED`), a rejection must name a destination, an item is reviewed once, one item per call. The re-authentication of the host is not implemented. |
| 107 | `DESIGN_GAP_TOO_LARGE` | **Implemented**: over `max_new_items_per_study` the study is refused **before** any document is written. |

## 4. Self-review

| # | Check | Result |
| --- | --- | --- |
| (a) | Every requirement of the milestone implemented, with a written checklist | Yes for 3c, 3d and 3e; the rest of Phase 3 is listed in section 8 and is **not** claimed. |
| (b) | Determinism: two runs byte-identical | The proposal is a pure function of the extract, the design, the rulepack and the template: the candidate chains are generated in a fixed order, the measurement is integer, the assignment is canonical (H-83), the score is integer basis points and the enum binding keeps the order of the table. No clock, no RNG, no hash-map order and no float decides anything. |
| (c) | No cell value or PHI in logs, errors or panics | A `Refusal` carries a column, a target, a reason code and a sentence; `evidence_hash` is computed over counts, reason codes and rule ids, never over a value; the dry run's `RowReason` carries no value; the assignment artifact writes the reason codes only. The `canary` step (test 59) is green. |
| (d) | No code path creates or alters design items | Nothing writes to a design: the plan maps only onto fields the contract view exposes, a template entry whose target is not in the design is "not applicable" and goes to scoring, and a code the design does not have is listed as a codelist extension for a design change (D-100). |
| (e) | No data lost without a D16 outcome | Every source column ends in exactly one place: a mapping, the structural key, `dropped` with a proof, or `new_items`; a mapping the compile refuses for another reason sends its sources to `new_items` (D-100). The test asserts that no column is mapped in two pairs and that none is both mapped and dropped. |
| (f) | No network, no hidden TODO, no weakened test | No socket is opened; no `todo!`/`unimplemented!()`. The two assertions this milestone **tightened**: `coverage_ppm` must be at least 990 000 and `manual_review_count` must be below 120, so that a whole column failing again cannot pass. |

## 5. Deviations from the plan

- **`schemas/ops.v1.json` describes one operation object** (D-74).
- **The template reader accepts both wire shapes** (D-83) and normalises the
  operation spellings the generated templates use (D-84, D-85, D-87).
- **An entry whose chain leaves the closed vocabulary is not applicable**
  (D-86); CRUCIBLE never edits the template.
- **The rulepack loader and the regex dialect accept the spellings the
  generated rulepacks use** (D-88).
- **`cast` accepts `to = date` and `to = time`**, which docs/21 section 3 does
  not list (D-98). This is the one deviation from the operation vocabulary:
  the generated template of B_poor uses both and the golden `EXPECTED.json`
  cannot be reproduced without them.
- **A `map_enum` chain names a table bound to the study** (D-99), because a
  template table is shared by items whose codelists are disjoint.
- **A mapping refused with `PICKLIST_VALUE_ABSENT` is kept** and its codes are
  listed as a codelist extension (D-100).
- **A unit component is a mapping onto `<item>:unit`** (D-101).
- **`coverage_ppm` counts every cell of A that has an outcome** (D-102,
  supersedes D-91).
- **The exhaustive search decides the rejection reason in a fixed order**
  (D-103): `hard_gate`, `form`, `codelist`, `length`, `cardinality`,
  `score_below_min`.
- **`triage.proof_hash` is a digest for every class** (D-104) and `change_id`
  is `dc_<n>`, as `schemas/design_change.v1.json` declares; the example of
  docs/20 section 11.7 writes `DC-C-01`, which the schema does not accept.

## 6. Questions, decisions and gaps

`IMPLEMENTATION_NOTES.md` carries Q-01 to Q-62, D-01 to D-105, C-01 to C-07
and G-01 to G-27. The ones that matter most for the audit:

- **G-26** - the dry run does not classify the structural defects of a row
  (`HIERARCHY_INCOMPLETE`, `KEY_CONFLICT`, `ORPHAN_REFERENCE`,
  `DUPLICATE_ROW`); GATE 3 owns them.
- **G-27** - the events of the design change and the design sink are not
  implemented: `draft`, `review` and `verify` are pure functions over the
  document and the engine methods `design_change.*` do not exist yet.
- **G-28** - the automatic table-to-object proposal of docs/04 section 2.2 is
  not implemented; a dataset the template does not bind is triaged column by
  column, which loses nothing but produces no pair.
- **G-29** - the exhaustive search of docs/23 section 3.4 is not implemented.
- **G-30** - a dataset the template binds to a target that is not a form of
  the design (`SV` to `event`, `SC` to a form the resident design does not
  have) produces no pair; its columns are triaged.
- **G-20** - no IANA tzdb offline; a named zone is refused.
- **G-21** - the Unicode version of the simple case mapping is not pinned.
- **G-25** - the dependent-picklist check of docs/04 section 2.8 is not
  implemented.
- **Q-58** - the reason code of a GATE 2 refusal is `PLAN_INADEQUATE`, which
  docs/03 lists for the audit, not for GATE 2.

## 7. Known risks

- The proposal measures **every** candidate chain over **every** distinct
  value of the column. On `C_massive` (16.3 M cells) that is the dominant cost
  of GATE 2 and must be measured against the SLOs of docs/15 section 5.
- The dry run holds one block's rows in memory (the same limit as G-09).
- The study-bound enum tables (D-99) are returned by `build` and must be
  assembled by the engine next to the template's tables; a transformer that
  reads the plan without them would find no table.
- The `null_map` postlude is inserted for every destination that does not
  distinguish empty from null; a destination that *does* distinguish it needs
  a different chain and the template must say so.

## 8. What the rest of Phase 3 needs, in order

1. **The automatic table-to-object proposal** (docs/04 section 2.2, G-28) for
   a dataset the template does not bind.
2. **The structural defects in the dry run** (G-26): the structural key of the
   compiled plan and the parents of B, so that `HIERARCHY_INCOMPLETE`,
   `KEY_CONFLICT`, `ORPHAN_REFERENCE` and `DUPLICATE_ROW` form their profile.
3. **The events of the design change and the design sink** (G-27): the
   `DESIGN_CHANGE_PROPOSED`, `DESIGN_CHANGE_APPROVED` and
   `DESIGN_CHANGE_APPLIED` events, the re-authentication of the review and the
   `design_change_spec` sink.
4. **The frozen `v_lookup`** (docs/04 section 2.7) and the `resolve_ref`
   planning of object contracts.
5. **Auto-approval and format confirmation** (docs/04 sections 2.13, 2.16 and
   8.5, test 31): the stratified sample of 20 examples per date column, the
   `EVIDENCE_ACKNOWLEDGED` events and the check in `approve.gate2`.
6. **Engine and CLI** (docs/20 section 7.2): `plan.propose`, `plan.get`,
   `plan.diff`, `plan.edit_steps`, `plan.preview_column`, `plan.import_spec`,
   `evidence.ack`, `approve.gate2`, `decisions.*`, `design_change.*`; the
   checks of sign-off 1; the SSPI re-authentication of test 75.

## 9. State of the repository

- Branch `main`, the commits of Phase 3 on top of `8cf9e55` (Phase 2e).
- `cargo xtask ci` is green.
- `docs/` and `testdata/` carry the owner's uncommitted edits and were never
  staged.
- `dev_unsigned` is declared: there is no code-signing certificate, so no
  report produced here is deliverable (docs/15 section 2.1).
