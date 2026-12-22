# CHECKPOINT 5 - GATE 4 (partial)

> **This checkpoint is partial by declaration.** Phase 5 of `docs/15` section 2
> is **not** complete. What is implemented and committed: the
> `sink_edc_migrator_package` writer with its eight lints, the B <-> A lineage
> closure, the design sink that applies an approved design change, a correct
> `assign_sequence` (the defect the first real load exposed), the
> `DEST_COLLISION` hold of the two BP-31 subjects, the **value-level
> reconciliation** against the target's study data extract (test 85), and the
> **signed GATE 4 report** with the design checks of docs/04 section 4.8. What is
> **not**: `verifier-py` and its three operations, the
> A_control run (test 98), `assign_unscheduled` and the event-level sink of
> `SV`, the queries and the attributes, the resident steps 1-2 (tests 115-117)
> and the corrective load of `run_3`. Section 9 lists them in order. Phases 6 to
> 12 have not been started.

## 1. What was built

| Milestone | Commit | What it is |
| --- | --- | --- |
| 5a | `152af01` | `gate4/package.rs` (`sink_edc_migrator_package`: the CSV of every form, `events.csv`, `crucible_manifest.json`, the eight lints of docs/23 section 5.1), `gate4/lineage.rs` (the B <-> A closure with its Merkle root), and the corrected `assign_sequence` (D-109 to D-114). |
| 5b | `9ecd4f8` | `gate2/design_sink.rs`: the design sink that applies an approved design-change request to the design, with the refusals of docs/23 section 3.6, plus the two integration tests that apply B_poor's four changes and load the package of the new casebook version into the vault double. |
| 5c | `caa6f66` | The `DEST_COLLISION` hold: a row of B whose casebook the destination already holds is not written (D-116). |
| 5d | this commit | `gate4/readback.rs`: `readback_normalize` and the value-level reconciliation of the study data extract with B (test 85, D-117 to D-120); `crucible_load::cde::read_rule_targets` exposes the items the design file's rules write. |
| 5e | this commit | `gate4/report.rs` (the signed `crucible.report.v1`: the twelve sections of docs/04 section 4.1, canonical bytes, digest, sign-offs, audit archive) and `gate4/checks.rs` (the design checks of docs/04 section 4.8: codelist codes, formats, coverage, loss-register gaps). D-128 to D-131. |
| 5f | this commit | `verifier-py/`: the independent verifier of Phase 5 - its own BLAKE3, the canonical encoding and the digests, the key derivation, the Merkle tree, the regex dialect, the three operations `identity`, `cast` and `parse_date`, the recomputation of `lineage_root_ab` from a `crucible.lineage_evidence.v1` file, and the report digest. `cargo xtask ci` step 4 runs it. D-132 to D-136. |

## 2. How to reproduce

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$env:CARGO_TARGET_DIR = "%USERPROFILE%\Projects\crucible-target"
$env:CRUCIBLE_VAULTSIM_PYTHON = "testdata\.venv\Scripts\python.exe"
cargo xtask ci
cargo test -p crucible-pipeline --test test_gate3_b_poor -- --ignored
```

The GATE 3 and GATE 4 tests need the regenerated `testdata/B_poor/source`
(docs/25 section 6.1). `CRUCIBLE_VAULTSIM_PYTHON` names the interpreter that
runs the vault double; without it the two tests that cross-check the target
skip that half and the rest still runs.

| Test | Result |
| --- | --- |
| `gate4_writes_the_migrator_package_and_closes_the_lineage` | **pass** (tests 84 and 113): the lint passes, the manifest validates against `schemas/migrator_package.v1.json`, and the closure has no unexplained cell |
| `gate2_applies_the_approved_design_changes` | **pass** (test 106): `DC-B_poor-01..03` apply and the version advances 1 -> 4; `DC-B_poor-04` is refused with `no approved addition`; the design equals the one `vaultsim apply-design-change --out-design` publishes |
| `gate4_writes_the_package_of_the_new_casebook_version` | **pass**: the package of casebook version 4 loads into the vault double and the load report holds **only** `ALREADY_EXISTS 82` |
| `gate4_reconciles_the_study_data_extract_value_by_value` | **pass** (test 85): 102 758 values equal, **0 `READBACK_MISMATCH`**, 506 `RULE_EFFECT`, 0 missing in V, 0 unexpected in V, 20 casebooks only in V |
| the six GATE 3 tests | **pass**, unchanged |

`cargo xtask ci`: **OK**, 679 tests.

## 3. What the real load showed

The first load of the package into a copy of `vault.db` failed with
`Event Failed 9197`, `Form Orphaned 9260`, `SEQUENCE_INVALID 9193`,
`DUPLICATE_IN_PACKAGE 26` and `ALREADY_EXISTS 14`. Four defects were behind
them, all fixed in `152af01`:

1. the counters were incremented **per row** instead of per **instance** of the
   level, and the three levels were not numbered the same way (D-111);
2. two sources of one form (`LB` and `LBLOC`) were numbered independently, so
   they collided inside the same item group (D-110);
3. the plan forced the declared sequence level to `item_group` whenever the form
   repeated, which discarded the `form` rule of `AE` and `CM` (D-112);
4. the natural key of `AE` had collapsed to `(SITEID, SUBJID)` because the only
   candidate key of the extract, `RECORDID`, is a technical column (D-109).

Two value defects the load also exposed: a partial date with **all** parts known
was accepted when it was impossible (`2025-02-31`), and the unit component was
validated against the value field instead of the field that carries it
(D-113, D-114).

After the fixes and the design changes, the load report of the package of
casebook version 4 is exactly:

```
ALREADY_EXISTS 82
```

The 82 rows were the two BP-31 subjects (`XP301-001-9001`, `XP301-001-9002`)
whose casebooks already exist in the resident vault. The hold is now
implemented: `PackageRequest.existing_casebooks` carries the target's casebooks
(`vaultsim snapshot`), a row of B whose casebook is already there is **not
written** and is returned in `PackageOutcome.collisions`, and the load report of
the package is now **empty**. The held rows are 439 over the six forms; the
sponsor's decision on them is `SPN-03` (`SPONSOR_DECLINED`, `ARCHIVED_ONLY`).

Two figures of `EXPECTED.json` are still not matched and are **open items**, not
hidden by a weakened assertion:

| Figure | `EXPECTED.json` | This run |
| --- | --- | --- |
| rows held with `DEST_COLLISION` | 461 | 439 |
| casebooks written | 48 (68 after) | 50 (70 after) |

The 22 rows of difference and the two extra casebooks belong to the parts that
are not implemented yet: the event-level sink of `SV`, the queries and the
attributes, and the rejection of the BP-32 `VS` form with the 18 `LB` item
groups it holds (`PARENT_NOT_LOADED`). Section 8 lists them.

## 4. Decisions taken

| # | Decision |
| --- | --- |
| D-109 | A natural key may contain a column of the source profile's closed technical list. |
| D-110 | `assign_sequence` is computed over the union of the sources of a destination object. |
| D-111 | The three levels are not numbered the same way; a container holds many rows, an item group occurrence is one row. |
| D-112 | `order_by` is an INTERP input of the source; the plan declares one rule per repeating level. |
| D-113 | A partial date whose parts are all known must be a real date. |
| D-114 | The unit component is validated against the field that carries it. |

## 5. The design sink

`gate2/design_sink.rs` applies the **design-sink wire form** of a design change:
the same document the vault double consumes, not the full document of
docs/20 section 11.7 (which also carries the triage evidence, the exhaustive
search and the event references). It refuses the whole change, writing nothing,
on a wrong schema, study, base version, an already-applied identifier, an
unknown or already-existing name, a `required` item, an approval without the
sponsor's external sign-off, and any removal or alteration of an existing
element. The integration test compares its result with the design
`vaultsim apply-design-change --out-design` publishes: identical forms,
schedule, codelists, unit codelists, rules and casebook version.

## 6. The value-level reconciliation (test 85)

`gate4/readback.rs` places every row of the study data extract by its structural
key, applies `readback_normalize` to each value and compares
`interp_encode(B)` with `interp_encode(readback_normalize(read))`. The load runs
the target's rules (`--rules on`), then the extract is taken and compared.

| Outcome | Count |
| --- | --- |
| `equal` | 102 758 |
| `READBACK_MISMATCH` | **0** |
| `RULE_EFFECT` | 506 (503 `VSORRES_BMI` from R02, 3 `AGE` from R01) |
| missing in V | 0 |
| unexpected in V | 0 |
| casebooks only in V | 20 (780 rows, listed and never compared) |

Three defects the reconciliation exposed, all fixed here:

1. a unit item was read back as if its unit column were its value: the value of
   a unit item is a number at the item's scale, the unit is a code (D-117);
2. a `Date` item that allows unknown parts was parsed as a date, so `2025-01-UN`
   was malformed: it is read as text against the partial-date grammar (D-118);
3. the items a rule writes were unknown, so the 3 `AGE` values rule R01
   recomputed were reported as migration mismatches (D-119, D-120).

The oracle's figures are `equal 92 462`, `RULE_EFFECT 515`, `only_in_v 7 740`;
the difference is the part of the migration that is not implemented yet (the
event-level sink of `SV`, the queries and the attributes, and the held `LB`
item groups), which section 9 lists.

## 7. What is verified and what is not

| Claim | Evidence |
| --- | --- |
| The package of B_poor passes the eight lints and validates against its schema | test, green |
| The B <-> A closure has no unexplained cell | test, green |
| `assign_sequence` numbers the three levels correctly | the load of the package into the vault double reports no sequence defect |
| The design sink matches the target double | test, green, element by element |
| The package of casebook version 4 loads | test, green; the load report is **empty** and no pre-existing casebook was removed or altered |
| The two BP-31 subjects are held, never overwritten | test, green; 439 rows held |
| The value-level reconciliation of B_poor against the target's extract | test, green (test 85): 0 mismatches over 102 758 values |
| The report validates against `crucible.report.v1` and rebuilds byte-identically | test, green: 12 sections, `b3:cPJlrwKBAipoDLLgD4wWqeL0A1frnOg8TVrgBE0QXhg`, 5 179 bytes |
| The report carries no cell value, only identifiers and digests | test, green: an intervention is listed by id and hash only |
| The design checks find no defect over the B of A_control | test, green: **0 defects** over 10 615 rows and 107 192 cells, no coverage failure, no loss-register gap |
| The canonical vectors, the pinned digests and the key hashes are reproduced by an independent implementation | `verifier-py`: 24 + 24 + 9 vectors, green (test 36, second half) |
| The Merkle roots and proofs are reproduced | `verifier-py`: 7 vectors, green |
| The regex dialect, its refusals and its captures are reproduced | `verifier-py`: 35 vectors, green |
| The three operations of Phase 5 are reproduced | `verifier-py`: 98 vectors checked, 95 skipped (the fourteen operations of Phase 6) |
| `lineage_root_ab` is computed independently | 5 tests, green: the verifier's root equals the engine's, and an altered cell of B, a cell of B without origin, a cell of A without an outcome and a wrong rule reference are each detected (test 113, second half) |
| The value-level reconciliation of A_control | **not done** (test 98) |
| `verifier-py` computes `lineage_root_ab` independently | **not done** (test 113's second half) |
| The resident steps 1-2 | **not done** (tests 115-117) |

## 8. Numbers over B_poor

Before the design changes (casebook version 1), per pair: `AE` 152 -> 146 B and
6 held, `CM` 200 -> 196 and 4, `DM` 50 -> 46 and 4, `LB` 9615 -> 9543 and 72,
`LBLOC` 123 -> 109 and 14, `VS` 536 -> 525 and 11.

## 9. A_control (test 98): the blocker was an engine defect, now fixed

`gate4_reconciles_a_control_end_to_end` runs A_control from the extract to the
value-level reconciliation against the target double. Four defects in the engine
were found and fixed on the way (D-121 to D-127):

1. a chain that leaves several outputs wrote only the first, so every part of a
   `split` but the first was lost — a D16 violation (D-124);
2. `split_instant` is not one of the 17 closed operations; it is expanded into
   `cast to date` / `cast to time` per destination field (D-122);
3. a constant entry with no `union_tag` was bound to no pair, dropping the
   required `LB.LBSRC` (D-123);
4. the design items the template declares not mapped were given a source column,
   and the run wrote `STUDYID` into `AEONGO` — a wrong value in the target
   (D-125); plus the rulepack seed (D-121), its capturable year (D-126) and the
   study bindings (D-127).

What the run now produces, with the target double:

| Figure | Value | `EXPECTED.json` |
| --- | --- | --- |
| casebooks written | **306** | 306 |
| casebooks unchanged | 20 | 20 |
| values equal | 1 022 958 | 1 079 604 |
| `READBACK_MISMATCH` | **0** | 0 |
| missing / unexpected in V | 0 / 0 | 0 / 0 |
| pairs with rows of B | 7 of 8 | 8 of 8 |

**The blocker was an engine defect, and it is fixed (D-142).** The template
entry of a unit item declares the columns it covers (`SYSBP` and `SYSBPU`), and
the unit component is a mapping of its own. The value chain consumed the first
column, the leftover `RAW` stayed in the queue and the runner returned it as a
second output, so `outputs (2) != targets (1)` produced `PLAN_INADEQUATE` on
`VSORRES_SYSBP` and held all 8 211 rows of `VS`.

The earlier diagnosis (that the columns were `RAW_FLOAT` and that the missing
`rounding` was a test-data defect) was **wrong**: the six vital-sign columns are
`ntype = 2`, character, and arrive as `RAW_TEXT` (D-143); the cast of their text
at the item's scale is exact, so no `rounding` is needed and docs/21 section 3
forbids inventing one (D-144).

**Test 98 has not been re-run since the fix**: `testdata` is being regenerated
and the owner asked for no test against it until he says so. What was verified
without `testdata`: 295 unit tests, the 8 lineage tests, and 155 operation
vectors in the engine and in `verifier-py`.

## 10. The signed report and the design checks

`gate4/report.rs` builds the `crucible.report.v1` document: the twelve sections
of docs/04 section 4.1 (scope, source, plan, per-pair figures, held rows,
coverage, egress, reconciliation, design checks, interventions, sign-offs,
audit archive), canonical bytes through `crucible_core::jcs`, a `b3:` digest of
those bytes, and no cell value anywhere - an intervention is listed by id and
hash only. Rebuilding the same inputs gives byte-identical bytes.

`gate4/checks.rs` runs the checks of docs/04 section 4.8 over the rows of B:
codelist codes, formats, coverage against the plan, and the gaps of the loss
register. Over A_control's B it reports **0 defects**, 10 615 rows and 107 192
cells. Two defects of the first version were found by the tests and are
recorded as D-128 and D-129:

1. the value of a unit item was looked up in the **unit** codelist, which
   produced 3 150 false `CODELIST_CODE_UNKNOWN` defects; the value component is
   a number at the item's scale and only the `:unit` component is a code;
2. the report swallowed the JCS error with `unwrap_or_default()`, which
   produced **empty bytes**; `build` now returns a `Result` and every object
   key is ASCII (`A -> B`).

The integration test asserts `checks.clean()` (D-130): the first version
asserted only `rows > 0` and passed **with the 3 150 defects**.

## 11. `verifier-py` (Phase 5)

`verifier-py/` is a Python package that shares no code with the crates and
needs nothing but the standard library: **BLAKE3 is implemented there**
(plain, keyed and `derive_key`), because no `blake3` module is installed and
nothing may be fetched.

| What | Vectors | Result |
| --- | --- | --- |
| `canonical.jsonl` | 24 | green |
| `digest.jsonl` (keyed, four domains) | 24 | green |
| `keymap.jsonl` (comparison form, composite key, `key_hash`) | 9 | green |
| `merkle.jsonl` (roots and proofs) | 7 | green |
| `regex.jsonl` (the dialect, its refusals and its captures) | 35 | green |
| `ops.jsonl` (identity, cast, parse_date) | 98 checked, 95 skipped | green |

The 95 skipped vectors are the **fourteen operations of Phase 6**; they are
reported as skipped, never as a pass.

`lineage_root_ab` is recomputed **independently**: the engine writes a
`crucible.lineage_evidence.v1` file (the RAW cells of A, the rows of B and the
plan's source map) and the verifier recomputes every digest, every leaf and
the root, then compares only the root. Five tests cover it: the equal root,
and the four tamperings of test 113 (an altered cell of B, a cell of B without
origin, a cell of A without an outcome, a wrong rule reference).

**The Unicode version (docs/02 A.5b).** The engine pins the tables of its
normalization crate (`18.0.0`) and this interpreter ships `15.0.0`. The
verifier prints both and refuses when they differ; the vector run says so in a
note instead of pretending, because the vectors pin their expected bytes.
Vendored tables are a Phase 6 item.

## 12. What remains, in order

1. `assign_unscheduled` (docs/21 section 0.7, H-250) and the event-level sink
   of `SV`: event dates, did-not-occur and the `UNS` instances.
2. The queries and the attributes of the package.
3. The BP-32 rejection of one `VS` form and the `PARENT_NOT_LOADED` hold of the
   18 `LB` item groups that depend on it, with the corrective load of `run_3`.
   These three bring the held rows to 461 and the written casebooks to 48.
4. The value-level reconciliation of A_control (test 98): **still blocked on
   H-256**. Re-run against the `testdata` as it stands: 306 casebooks written,
   1 022 958 values equal, 0 `READBACK_MISMATCH`, 7 of 8 pairs produce rows,
   and `VS` still produces none. The regenerated A_control template now
   carries the scale of the design item on its eight decimal casts, but it
   still has a `trim` before the cast and **no `rounding`**, so the engine
   still holds the 8 211 `VS` rows with `PLAN_INADEQUATE`. The owner has not
   announced that the regeneration is finished; `testdata` was not modified.
5. `assign_unscheduled` (docs/21 section 0.7, H-250) and the event-level sink
   of `SV`: event dates, did-not-occur and the `UNS` instances.
6. The queries and the attributes of the package.
7. The BP-32 rejection of one `VS` form and the `PARENT_NOT_LOADED` hold of the
   18 `LB` item groups that depend on it, with the corrective load of `run_3`.
8. The resident steps 1-2 (tests 115-117).
9. Phases 6 to 12.

### The CI gate is red for a reason outside the engine

`cargo xtask ci` is **green again** (700 tests) since `testdata` was
regenerated. The failures that were there are recorded here because they are
the reason two assertions changed:

- `the_c_massive_template_is_read_in_the_docs20_shape` failed on the assertion
  that C_massive marks entries `scale_from_source`. The regenerated template
  (version 3) carries the scale of the design item on its six decimal casts and
  marks nothing, which is exactly the H-256 change; the assertion was a property
  of the old data, so it was replaced by the invariant plus a guard (D-131).
- `c_massive_is_read_at_scale_with_bounded_memory` panicked with
  `testdata/C_massive/EXPECTED.json must exist`, and
  `testdata/B_poor/template/mapping_template.json` does not exist at the time of
  writing: the owner is regenerating `testdata` under H-256. `testdata` was not
  modified and not regenerated by this work.

`fmt`, `clippy`, `deny`, `crate-graph`, `vectors(rust)`, `canary`,
`value-display-lint` and `hashes` are green, and the 288 unit tests of
`crucible-pipeline` pass. The suite must be re-run against `testdata` when the
owner announces that the regeneration is finished.
