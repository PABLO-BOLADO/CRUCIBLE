# CHECKPOINT 20b — real hashes, the memory of GATE 5.5, and the provenance text

> The owner's order, block 20b (before 21 and 22; `testdata/` and `docs/`
> untouched):
>
> 0. commit block 20 when C_massive is green;
> 1. replace the literal hashes of production code with the hash of the real
>    content, review the rest of the code for fixed values presented as
>    evidence, declare absent what does not exist yet, and keep them from coming
>    back with a test;
> 2. measure the **private** memory peak per gate, find why C_massive reserved
>    29 GB in GATE 5.5 and bring it under 6 GB without relaxing a check;
> 3. correct the text of D-226: provenance is a gap of the engine too
>    (docs/23 §6.4), without implementing it.
>
> Done = the four runs in `--release` with no difference other than D-216 and
> D-226, `cargo test --workspace` green, this file with measured figures, and a
> commit on `main`.

## 0. Block 20 is committed

`b9b965a` — *block 20: the resident vault (H-253)*. The three standalone runs
of the **block 20** code were executed before the commit:

| Run (`--release`) | Result | Wall clock |
| --- | --- | --- |
| `a_control_runs_from_the_host_and_matches_its_expected` | **green**, 23/23 | 212.00 s |
| `c_massive_runs_from_the_host_and_matches_its_expected` | **green**, 27 `ok`, 0 `diff`, 0 `FAIL` | 8 204.98 s |
| `b_poor_runs_from_the_host_and_matches_its_expected` | 20/21 — the only difference is **D-216** (`GATE 4 · event dates 514 != 512`) | 21.82 s |
| `the_three_sets_migrate_into_one_resident_vault` | **green**, 74 `ok`, 4 `diff` (D-226), 0 `FAIL` | 10 444.90 s |

B_poor's standalone test **fails** on that one figure, and it did before block
20 as well: the engine counts 514 occurred instances with a date, B_poor's
`EXPECTED.json` declares 512 (D-216, `CHECKPOINT_19.md` §5). It is the known
divergence, not a regression; no check was relaxed and `testdata/` was not
touched.

## 1. No literal hash in production code

Seven `Hash::of(b"…")` in `crates/crucible-engine/src/gates.rs` and one in
`crates/crucible-pipeline/src/gate2/build.rs` were **labels presented as
evidence**: the plan, the package manifest and the lineage manifest each
declared a hash of a constant. Each is now the hash of what the run used.

| Field | What it hashes now | Where |
| --- | --- | --- |
| `contract_hash` | `BLAKE3(canonical CDE ‖ SDS hash or empty ‖ api_version)` of the **identity of the package** (`prod` or `test`) | `StudyDesign::contract_hash`, docs/23 §3.1 |
| `contract_full_hash` | `BLAKE3(JCS(design as read) ‖ SDS hash or empty ‖ api_version)`, `capabilities` included — the full contract read in GATE 2 | `StudyDesign::contract_full_hash`, docs/20 §2, H-123 |
| `rulepack_hash` | the files the rulepack loader read: `manifest.json`, every rule file in manifest order and the four declared files, each `name ‖ presence ‖ bytes` | `Rulepack::content_hash` |
| `config_hash` | the `[semantics]` section of the configuration the run uses — and the gates now **read** that section instead of `Semantics::default()` | `Config::config_hash`, docs/14 §2, H-107 |
| `policy_hash` (package) | the Merkle root of the pairs' `policy_hash`, in pair byte order | `gates::policy_root`, docs/20 §11.4 |
| `policy_hash` (pair) | `BLAKE3(JCS({pair, policies}))` over the policies **in force** for the pair's dataset, in the order they were decided | `BuildRequest.policies`, D-230 |
| `exec_hash` (tranche) | `BLAKE3(JCS({interventions: [hash of each row decision of the pair], parents: root of the parents its rows reference}))` | `gates::tranche_exec_hash`, docs/20 §3.1 |
| `exec_hash` (package) | the Merkle root of the `exec_hash` of the tranches the package includes, in tranche-id byte order | `gates::exec_root`, docs/20 §11.4 |
| `signoff2_root` | the Merkle root of the sealed tranche manifests sign-off 2 approved; **absent** before sign-off 2 | `gates::signoff2_root_of`, D-229 |
| `proof_hash` (dropped column) | the digest of the triage proof of the column itself; absent when the class asserts nothing | `gate2/build.rs` |

What the order asked for and what was found beyond it:

- **A value that does not exist yet is declared absent.** Before sign-off 2
  there is no approved tranche set, so the package of the rehearsal writes
  `signoff2_root: null`. The schema required a `b3-digest`, so this is recorded
  as **D-229** with the owner's decision (keep it required and nullable, or drop
  it from `required`).
- **The plan carried no policy**, so `policy_hash` was a function of the pair
  name alone although the run records its overrides and the transformation reads
  them: **D-230**.
- **GATE 3 sealed no tranche manifest**, so sign-off 2 approved nothing
  nameable: it now writes `b/tranches.json` and sign-off 2 records its root
  (**D-231**). The package reads that set back; it never recomputes it.
- **A rejection with no destination message** carried `BLAKE3("")`; it now
  carries no digest (`crucible-load`).
- **The root of an empty Merkle tree** was `BLAKE3("")`; docs/20 §1.2.1 defines
  it as `BLAKE3(0x02)`: **D-232**.

Tests:

| Test | What it pins |
| --- | --- |
| `test_no_literal_hashes.rs::no_production_code_hashes_a_literal` | walks `crates/*/src/**/*.rs`, skips `#[cfg(test)]` modules, and fails on any `Hash::of(b"…")` in production code |
| `the_walk_separates_production_code_from_test_modules` | the walk really reads production code and really skips test modules |
| `the_content_hash_of_a_rulepack_follows_its_files`, `an_absent_declared_file_is_part_of_the_content_hash` | changing a rule file, or removing a declared file, changes `rulepack_hash` |
| `contract_full_hash_covers_the_design_as_read` | the full hash covers what the binding hash leaves out |
| `a_manifest_that_matches_the_signed_artifacts_passes`, `…_is_refused` | the manifest of the package equals the signed plan, policy set, exec hash, contract and sign-off 2; a manifest that names another artifact is refused |
| `the_policy_root_follows_the_policies_of_the_pairs` | a changed policy of one pair changes the root; the order of the pairs does not |

## 2. The memory of GATE 5.5

### 2.1 What was measured

The probe samples `PrivateMemorySize64` (the commit charge the process
reserved) and `WorkingSet64` every 2 s and attributes each sample to the phase
the run's log is in.

**Before (the block 20 code), C_massive standalone:**

| Measure | Value |
| --- | --- |
| private peak of the run | **30 609 MB** |
| working-set peak of the run | 21 851 MB |

The first version of the probe could not tell the phases apart, so the "before"
figure is the peak of the whole run and not a per-gate table; the 29 GB the
order names is this peak, reserved while the corrective child's GATE 5.5 closed
the lineage. `CHECKPOINT_19.md` stated "≈4.5 GB RSS" for the same run: that was
the working set at one moment after D-217, **not** the peak of the run, and it
is corrected there.

**After (this block), C_massive standalone:** see §2.4.

### 2.2 The cause

GATE 5.5 closed the lineage A → B → V by materializing it:

1. `value_digest` was a `BTreeMap<(row_ordinal, column), String>` holding the
   digest of **every cell of A** of the pair — 16.3 M entries of a 44-byte
   `String` plus the map nodes;
2. `a_cells_of` built a second map of every cell of A with its disposition;
3. `origins_of` built a map of every cell of B;
4. `close_abv` built a `Vec<Leaf>` of **every leaf** — 16.3 M cells of A, 10.8 M
   cells of B and 10.8 M cells of V, each leaf five owned `String`s — and then a
   `Vec<Hash>` of their digests, before hashing anything;
5. the cells of V were kept as `Vec<VCell>` with four owned `String`s each,
   about 230 bytes per cell for 10.8 M cells.

D-217 (block 19) removed the *clone* of the cells of V per pair; the closure
itself still held everything.

**A second hog, in GATE 2.** With the closure streamed, the probe still measured
**37 307 MB** of private memory in `c_massive run_1`, in the window that holds
the tail of GATE 2, sign-off 1 and all of GATE 3 — not GATE 5.5.
`gate2/build.rs::triage_rows` built one `TriageRow` per **(row,
column)** of A — 16.3 M of them for C_massive — and **every** row carried a
*clone* of the map of all the other columns of the table, so the memory grew
with rows × columns × columns. On top of that, `ObjectFacts` kept the distinct
values of every column twice: once in `distinct` and once in `ColumnFacts.values`.

### 2.3 What changed

| Change | Effect |
| --- | --- |
| `lineage::MerkleStream` | the tree of docs/20 §1.2.1 fed one leaf at a time: one node per level instead of a whole level; proven equal to `merkle_root` for every size up to 70 and for 1 000, 4 095 and 65 537 leaves |
| `lineage::close_abv_streamed` | the same leaves in the same order, pushed straight into the tree: no `a_cells` map, no `origins` map, no `Vec<Leaf>`, no `Vec<Hash>` |
| `OrdinalsInTextOrder` | the ordinals of a column in the byte order of their decimal text, generated by a walk of the digit trie; a heap merges the columns, so the cells of A come out by the bytes of `<letter><ordinal>` without sorting anything |
| `readback::CellStore` | the cells of V stored row-major: the key and the identity of a row held once, the column names interned, the text as `Box<str>` — about 35 bytes per cell instead of 230 |
| `load_and_read_back(.., keep_cells)` | the rehearsal (GATE 4.5) compares the values and the counts and **does not keep** the cells of V: only GATE 5.5, which closes the lineage, keeps them |
| the digests of the cells of A | read into `Vec<Option<Hash>>` per column, 32 bytes per cell, in `row_ordinal` order |
| `triage_rows` builds a row only for the columns a triage reads | a mapped column and a structural column are never triaged, so they get no row; the row of a triaged column carries **only** the other columns **its own** declared function reads (`DeclaredFunction::columns_read_in`) instead of a copy of every column of the table — and not the union of the functions of the table either |
| `ObjectFacts` no longer keeps `distinct` | the distinct values are **moved** into `ColumnFacts.values`: one copy of A's distinct values instead of two |

Two unit tests prove the streamed closure is the closure — same cells, same
outcomes, **same root** — on a one-cell table and on a table of three columns,
twelve rows and two rows of B, where the letters interleave (`A10` before `A2`,
`A9` before `AA1`). A third pins `columns_read_in`: a `Copy`/`Decode` reads its
`of`, a `Rank` reads its `by`, the join columns of a `copy_joined` are
qualified with the dataset of the row (D-237), and a `Constant` and an
`Unsupported` read nothing.

The triage results are unchanged: the rows a triage reads are the same rows,
with the same values and the same `others` entries for the columns its function
reads, so the class and the proof of every column are the class and the proof
the engine computed before (the 12 unit tests of `gate2::triage` and the whole
`crucible-pipeline` suite pass, and the independent auditor of block 21
reproduces B_poor's `rows_digest` byte for byte from the pre-change oracle).

No check was relaxed: the closure still refuses a cell of B without origin, a
dangling origin, a cell of A without outcome and a value of V that is neither
equal nor a rule effect, and the root is the same root.

### 2.4 The measured peak per gate, after

The probe reads the engine's own `machine.json` (the stage it names is the stage
the process is working *from*, so the gate that follows it is the one running)
instead of the run's stdout, which lags behind the process.

**C_massive, `--release`, with this block's code, the Python auditor of block 21
and the close act of block 22** (`%TEMP%\mem_c23.txt`, the green run of
17:21 → 20:09, 10 058.72 s):

| Phase | private peak | working-set peak | samples |
| --- | --- | --- | --- |
| GATE 1 extract | 3 004 MB | 2 806 MB | 21 |
| `run_1` GATE 2 plan (and the design change) | **2 075 MB** | 1 968 MB | 6 |
| `run_1` sign-off 1 | 2 337 MB | 2 239 MB | 5 |
| `run_1` GATE 3 transform + the two auditors | **14 276 MB** | 11 066 MB | 1 315 |
| `run_1` GATE 4 check | 6 324 MB | 5 780 MB | 22 |
| `run_1` GATE 4.5 rehearsal | 5 372 MB | 4 911 MB | 340 |
| `run_1` GATE 5 load | 6 485 MB | 5 924 MB | 17 |
| `run_1` GATE 5.5 verify (the lineage closure) | 8 278 MB | 7 541 MB | 518 |
| `run_2` GATE 2 plan | 2 428 MB | 2 267 MB | 12 |
| `run_2` GATE 3 transform + the two auditors | **14 331 MB** | 13 093 MB | 1 582 |
| `run_2` GATE 4 check | 6 081 MB | 5 544 MB | 72 |
| `run_2` GATE 4.5 rehearsal | 5 601 MB | 5 128 MB | 503 |
| `run_2` GATE 5 load | 6 066 MB | 5 536 MB | 55 |
| `run_2` GATE 5.5 verify (the lineage closure) | 8 351 MB | 7 684 MB | 491 |

The probe prints GATE 3 as `stage SIGNED_OFF1`, the serialized form of the stage
the machine is in while GATE 3 runs. The Python auditor runs in its own process
and is **not** in these figures: it held 7 019–7 336 MB of private memory while
it worked (sampled by hand), so the two processes together reserve about 21 GB
during GATE 3.

The previous measurement, with the first version of the triage fix and **no**
Python auditor (`%TEMP%\mem_c20b2.txt`): that probe attributed each sample to
the **last line the run's log had printed**, and GATE 3 prints nothing until it
ends, so a window named by a log line holds the gate that *follows* it. Labelled
with the gate that was really running:

| Window (as the log named it) | The gate that was running | private peak | working-set peak | samples |
| --- | --- | --- | --- | --- |
| `c_massive run_1` | GATE 2, up to the design-change line | 1 923 MB | 1 835 MB | 5 |
| `run_1 design change` | the tail of GATE 2, sign-off 1 and **all of GATE 3** | **20 169 MB** | 17 879 MB | 295 |
| `run_1 gate.transform` | GATE 4 check | 6 364 MB | 5 806 MB | 26 |
| `run_1 gate.check` | GATE 4.5 rehearsal | 5 403 MB | 4 943 MB | 392 |
| `run_1 gate.signoff2` | GATE 5 load (that build had no cutover record) | 6 318 MB | 5 778 MB | 20 |
| `run_1 gate.load` | GATE 5.5 verify | 8 180 MB | 7 459 MB | 483 |
| `c_massive run_2` | `run_2`: GATE 2, sign-off 1 and **all of GATE 3** | 20 015 MB | 17 866 MB | 380 |
| `run_2 gate.transform` | GATE 4 check | 6 149 MB | 5 576 MB | 67 |
| `run_2 gate.check` | GATE 4.5 rehearsal | 5 647 MB | 5 164 MB | 494 |
| `run_2 gate.signoff2` | GATE 5 load | 1 373 MB | 1 337 MB | 62 |
| `run_2 gate.load` | GATE 5.5 verify | 8 164 MB | 7 490 MB | 454 |

The two tables agree wherever they measure the same gate: GATE 4 check
6 149–6 364 MB then, 6 081–6 324 MB now; GATE 4.5 5 403–5 647 MB then,
5 372–5 601 MB now; GATE 5.5 8 164–8 180 MB then, 8 278–8 351 MB now. The one
row that does not agree is the load of `run_2` (1 373 MB then, 6 066 MB now);
the difference is not explained here.

**What this says, without decoration:**

- **GATE 5.5 is no longer the hog**: 30 609 MB before this block, 8 278–8 351 MB
  now. It is still **over the 6 GB** the order asks for.
- **GATE 2 is met**: 2 075–2 428 MB, 12–24 s. The window that measured 37 307 MB
  before the triage fix and 20 169 MB with its first version also holds all of
  GATE 3 — which that build ran **twice** — so the log-based probe cannot split
  it. What can be said is that only `triage_rows` changed between those two
  measurements, so the 17 GB that fix removed was GATE 2's; the `machine.json`
  probe separates the two gates and GATE 2 is 2 GB.
- **GATE 3 is not under 6 GB**: 14 276–14 331 MB for the engine, with the Python
  auditor's own 7.0–7.3 GB beside it.
- GATE 4 check (6 081–6 324 MB) and GATE 5 load (6 066–6 485 MB) are just over
  the target; GATE 4.5 (5 372–5 601 MB) is under it.

## 3. D-226, corrected (not implemented)

docs/23 §6.4 lists Source System, Source ID, Source User, Source Type and Source
System Created Date as fields **set during migration**. The engine writes
`source_system` and `source_id` and leaves `source_user`, `source_type` and
`source_created` **empty on every row** (`gate4/package.rs`); almost every `LB`
row goes without `source_id` and the rows of `events.csv` carry none. The user
and the date **are** in the source: the `AuditRecord`s of `odm.xml` name the
legacy user of the last change and the creation time of the record.

The row of `IMPLEMENTATION_NOTES.md` now says so and states what has to be
decided before the engine can carry the five fields: which `AuditRecord` is "the
last one that set the value", what `source_type` is per project, and what the
created date is for a row that was never edited. **The owner of `testdata/` has
to state the rule and regenerate the data; the engine implements it then, not
before.** The rest of D-226 stands: the two set generators fill the provenance
with two different conventions, so a vault-wide casebook hash cannot be matched
by one engine rule, and the resident test prints those two fingerprints instead
of failing on them.

## 4. The four runs with this block

| Run (`--release`) | Result |
| --- | --- |
| `a_control_runs_from_the_host_and_matches_its_expected` | **green** (411.29 s) — with the block-21 auditor and the block-22 close act |
| `b_poor_runs_from_the_host_and_matches_its_expected` | 1 difference, the known **D-216** (`GATE 4 · event dates 514 != 512`), 40.59 s |
| `c_massive_runs_from_the_host_and_matches_its_expected` | **green** (10 058.72 s): 27 `ok`, 0 `diff`, `auditor2_independent = true` on both runs, `project.close -> "CLOSED" runs=2`. The 13:42 run of the 20b code alone (no Python auditor) was green too, in 5 438.40 s |
| `the_three_sets_migrate_into_one_resident_vault` | **not run** with this block |

The three standalone runs are green with no difference other than D-216. Two
things the order asks for are **not** met: the resident run was not executed
with this block, and the 6 GB private-memory target holds only for GATE 2
(2 075–2 428 MB) and GATE 4.5 (5 372–5 601 MB) — GATE 3 (14 276–14 331 MB, with
the auditor's own 7 GB beside it), GATE 4 check (6 081–6 324 MB), GATE 5 load
(6 066–6 485 MB) and GATE 5.5 (8 278–8 351 MB) are over it.

## 5. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | **green** (44 result lines, 0 failed) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error |
| the four runs in `--release` | see §4 |

## 6. Not done

- The **provenance rule of docs/23 §6.4** (§3): the engine does not write
  `source_user`, `source_type` or `source_created`, and `testdata/` must be
  regenerated first.
- **D-229**: whether a rehearsal package names `signoff2_root` as `null` or not
  at all.
- **D-216**: B_poor's `lineage.b_event_dates` (514 against 512).
- **D-226**: one provenance convention for the two generators.
- **The 6 GB private-memory target** of the order for GATE 3, GATE 4 check,
  GATE 5 load and GATE 5.5 (§2.4).
- The resident run (`the_three_sets_migrate_into_one_resident_vault`) with this
  block.
- H-259…H-261, the 41 UI screens and the Phase 12 delivery package.
  `FINAL_REPORT.md` is untouched.

## 7. Commands

```text
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --release -p crucible-engine --test test_run_from_host a_control_runs_from_the_host -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host b_poor_runs_from_the_host     -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host c_massive_runs_from_the_host  -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host the_three_sets_migrate       -- --ignored --nocapture
# the private-memory probe of a run:
pwsh -File memprobe.ps1 -Log <the run's log> -Out <json> -Interval 2
```
