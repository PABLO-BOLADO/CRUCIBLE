# CHECKPOINT 23 — block 23: N_nhanes end to end, the H-265 and H-266 rules, the final runs and the merge to `main`

> **Status: in progress (2026-12-15).** The merge of `wip/nhanes-design` into
> `wip/blocks-20b-22` is done (`ba34497`, no conflicts). The verification on the merged tree and the
> final runs have **not** been executed: the build slot is held by the session that implements H-266
> (`wip/h266-rows-to-vault`), and this block does not compile or run `cargo` until `COORDINATION.md`
> says "build slot free for the block-23 session". Every figure below says which run produced it;
> nothing is an expectation copied into prose.

## 0. What the order asks for, and where it stands

| Step | State |
| --- | --- |
| 1. C_massive both runs (`run_1` and the corrective child `run_2`) green against `EXPECTED.json` | **Done** on the build of 2026-12-14 13:03 (§2; recorded before the audit corrections and H-265; it is re-run in step 5) |
| 2. N_nhanes through the host, real package and `variants/seeded_defects`, with the H-265 settlement | **Done** (§1; test green on 2026-12-14; the settlement is merged) |
| 3. Wait for the audit session's "done" and bring its corrections (`wip/audit-corrections`) | **Merged** (`ba34497` brings `wip/nhanes-design`, which carries the audit corrections; §3) |
| 4. Verification on the corrected build: `cargo fmt --all --check`, clippy, `cargo test --workspace` and the `ui/` workspace | **Not yet run on the merged tree** (§4) |
| 5. The final runs on the corrected build, one at a time and without windows: A_control, B_poor, C_massive both runs, N_nhanes real and seeded, the resident run; each closing 0 differences against its `EXPECTED.json` | **Pending**; H-266 must land first (§5) |
| 6. `delivery/RESULTS.md` with the real figures and `delivery/statements/KNOWN_LIMITATIONS.md` checked | **In part**: sections 5 and 8 record the current measured figures; sections 1–4 and 6–7 wait for step 5 (§6) |
| 7. Clean tree, local merge `wip/blocks-20b-22` → `main` (no push), final note in `COORDINATION.md` | **Pending** (§8) |

## 1. N_nhanes through the host

Measured on 2026-12-14 through the host with `n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted`
(`crates/crucible-engine/tests/test_run_from_host.rs`; green in 147.97 s on the H-265 build):

* **Settlement (H-265, docs/23 §3.7).** `testdata/N_nhanes/TRIAGE.md` lists 157 source columns with no
  casebook item: 1 class `a`, 119 class `b`, 37 class `s — supplemental`. Four approved design changes:
  `DC-N_nhanes-01` (25 codelist extensions: 18 `LBTESTCD` codes, 15 of them CDISC C65047 terms with
  their NCI code, and 7 `LBUNIT` codes of C71620), `DC-N_nhanes-02` (new form `MHQ`, 69 items),
  `DC-N_nhanes-03` (50 items: 6 on `CM`, 25 on `DM`, 19 on `VS`) and `DC-N_nhanes-04` (37 items in five
  supplemental forms: `CMSUPP` 4, `DMSUPP` 17, `LBSUPP` 2, `SVSUPP` 1, `VSSUPP` 13). Template v3 maps
  every one of them; no column is declined; no `SPONSOR_DECLINED`.
* **Decisions.** `decisions.json` (real): four sponsor approvals `SPN-DC-NN-01..04`; 162 row decisions
  `SKIP` in the form `CM` (`REQUIRED_MISSING`, `NO_INFORMATION`: the participant takes no medicine;
  each of those rows has exactly one non-empty item column, `RXDUSE = 2`, loaded RAW-exact in
  `CMSUPP.RXDUSE`); three `CORRECT` of `CM.RXDDRUG = 99999` to `CMTRT = UNKNOWN`. Seeded adds: two
  date policies of site 144-1 (`DM.RFICDAT` 11 cells, `SV.SVSTDAT` 22 cells), amendment `AMD-NN-03`,
  rulepack rule `NN-05`, four `SKIP` `DUPLICATE_ROW` (NN-01), two `CORRECT` `ORPHAN_REFERENCE`
  (NN-04) and two `CORRECT` `KEY_CONFLICT` (NN-06). No column decision in either file.
* **Measured rows by pair.** Real: `DM→DM` 300, `DM→DMSUPP` 300, `SV→SVSUPP` 600, `VS→VS` 300,
  `VS→VSSUPP` 300, `LB→LB` 14 431, `LB→LBSUPP` 14 431, `CM→CM` 484, `CM→CMSUPP` 646, `MH→MHQ` 300.
  Seeded: the same with `VS→VS` 300 loaded of 302, `CM→CMSUPP` 648 of 650, `LB` 14 433, `CM→CM` 486.
* **Measured totals.** Real: `stage CLOSED`, `b_rows` 32 092, `b_cells` 160 620, 600 events with 600
  event dates, `held_rows` 0, `REHEARSED`/`VERIFIED` `equal` 160 620, 0 mismatches, 0 missing or
  unexpected values, 0 design-check defects, 300 casebooks written (20 before, 320 after); register
  58 entries (51 `data_item` `NOT_SENT` `NO_INFORMATION`, one `data_row` `NOT_SENT`, six non-data
  archival entries), no `data_item` `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`. Seeded: `b_rows` 32 100,
  `b_cells` 160 654, `equal` 160 654, the same 600 events and 300 casebooks, the four `DUPLICATE_ROW`
  rows added to the register as `NOT_SENT` `NO_INFORMATION`.
* **Seeded defects, measured:** NN-01 detected (`DUPLICATE_ROW`); NN-02 not reported (F-1, the date
  policy collapses the parse chain); NN-03 not expressed (F-2, the 22 seeded g/L results load as
  written under the extended code `LBUNIT.G_L`); NN-04 not reported (F-3, the two `CORRECT` rows load
  under the right subject); NN-05 trimmed by the template with `rule_effect` 0 (F-4); NN-06 not
  reported (F-5, the pairs load as two item-group instances each). Also F-6: `PLANNED.new_items`
  reports 99 because `gate2::build` counts a dataset that feeds two forms once per `structure` entry,
  while `plan.json` covers every source column and `undecided_columns.json` is 0.
* **Integration on `wip/nhanes-design`** (`29e3e8a`, `c579fa7`): CDISC laboratory codes (the
  percentages no longer share the code of the counts), `RACE` from `RIDRETH3`, `RXDUSE` in `CMSUPP`,
  three engine faults corrected (item order in a design change, a blank dataset in the loss register,
  a row decision in one form), plus the rule "a row without the required item is held
  `REQUIRED_MISSING`, never loaded empty" (`8f2955e`, `gate3::transform::loaded_by_another_form`).
  The text of the settlement is in `IMPLEMENTATION_NOTES.md`, Block 23; the figures in
  `delivery/RESULTS.md` §5 and §8; docs/25 §5A.6.

## 2. C_massive `run_2` against its expectation

Measured on the build of 2026-12-14 13:03 (recorded in `COORDINATION.md` 16:20; the run is repeated
on the corrected build in step 5):

* `test result: ok. 1 passed; 0 failed`, 11 627.90 s (03:14:56 elapsed), both runs and the close act
  compared against `EXPECTED.json` with 0 differences.
* `run_1`: `10 817 901` values read back equal, `READBACK_MISMATCH` 0, `RULE_EFFECT` 67 206,
  `DEST_REJECTED` 6, `HELD` 23, casebooks written 6 000, queries carried 9 558 of which 312 not
  transferable.
* `run_2` (the corrective child): `10 818 150` equal, `READBACK_MISMATCH` 0, `RULE_EFFECT` 67 212,
  `DEST_REJECTED` 0, `HELD` 0. Close act: `SV->events` 61 212, `VS->VS` 61 212, `LB->LB` 1 101 816,
  `LBLOC->LB` 12 480, `AE->AE` 14 950, `CM->CM` 21 330; rows accounted for 1 279 000 and confirmed
  1 279 000.
* **Memory peak** (private MB, probe by stage): GATE 3 / 3.2 (`SIGNED_OFF1`) 14 422 MB in `run_1`
  and 14 484 MB in `run_2`; GATE 4 8 251 / 7 364; GATE 4.5 5 843 / 5 476; GATE 5 6 533 / 6 146;
  GATE 5.5 7 989 / 8 197; close 10 371. **GATE 3 is above the 6 GB target and stays open.**
* The data root is kept at `%TEMP%\crucible-engine-host-run-c-massive`.

## 3. The audit corrections

The merge `ba34497` (`git merge --no-ff wip/nhanes-design`, no conflicts, 51 files) brings the audit
corrections and the N_nhanes integration:

| Commit | What it changed |
| --- | --- |
| `e0c32f5`, `ea67de3`, `1308eb8`, `b634c14` | The corrections of the second blind audit: the zone the extract declares; sign-off 2 waits for every open item; what is signed is what runs; impossible times and dates, repeated keys across a spill, cut fractions, negative order; GATE 0 of the plan; the Unicode hyphen |
| `261d4f0` | A refusal of GATE 0 says the cause with the name of the check |
| `8f2955e` | A row without the value of a required item is held `REQUIRED_MISSING`, never loaded empty |
| `29e3e8a` | N_nhanes end to end: items in the order of the document, a row decision in one form, the loss register names each column, CDISC codes of the laboratory |
| `c579fa7` | N_nhanes: the measured figures of the settlement, the row left out of one form, the corrections found on the set |
| `d8318d9` | Tests: the sign-off 2 variant holds the design the sponsor did not approve |
| `51ecacd`, `fdefb2c`, `a942d4b`, `8ba4e1f`, `4c292c9` | H-265 (supplemental forms in N_nhanes and B_poor) and H-266 (docs/00, docs/19, docs/23 §3.7) |

The work of this block that is on the branch before the merge: `a204360` (the H-266 rule note) and
`4c292c9` (docs H-266), plus the H-265 commits of N_nhanes and B_poor (`51ecacd`, `fdefb2c`,
`89190b0`, `f7c8529`, `46c14ea`). On 2026-12-14 20:58 the audit session recorded that both N_nhanes
runs close on `wip/nhanes-design` and that A_control and B_poor match their figures there.

## 4. Verification on the corrected build

**Not yet run on the merged tree** (no compilation is allowed while H-266 holds the build slot).
The last full verification recorded on this branch before the merge is in `CHECKPOINT_22b.md` §8;
the H-265 tests ran green on 2026-12-14 before the merge:

| Test | Result |
| --- | --- |
| `n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted` | **1 passed**, 147.97 s (real + seeded) |
| `b_poor_runs_from_the_host_and_matches_its_expected` | **1 passed**, 50.75 s (four design changes `EXACT`, version 5) |
| `testdata/tests/test_b_poor.py` | 21 passed |
| `test_gate3_b_poor` (`--ignored`, 12 tests) | 12 passed, 214.99 s |

`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace` and
the `ui/` workspace tests: **to be run on the merged build**; their results will be written here
with file and line for anything that belongs to another lane.

## 5. The final runs

**Pending** (the build slot is not free; H-266 lands first). All the figures of §1 and §2 are from
2026-12-14 builds, before the final runs; they are not the final-run figures.

To run on the corrected build, one at a time, without a visible window, with
`CRUCIBLE_KEEP_SCRATCH=1`: A_control, B_poor, C_massive (both runs), N_nhanes real and seeded, the
resident run; each must close with 0 differences against its `EXPECTED.json` (and
`RESIDENT_EXPECTED.json` for the resident). The 6 GB peak memory of each gate and the duration per
gate are to be measured in the final run and written in `delivery/RESULTS.md`.

## 6. What is not done or misses a target

- **H-266 (rows into the vault) is not in this tree yet.** `wip/h266-rows-to-vault` (worktree
  `crucible-wt-host`) implements it: a row the casebook cannot take is loaded whole into
  `<FORM>SUPP` with `SUPPREASON` and `SUPPSRCKEY`, collisions add supplemental form instances beside
  the site's casebooks, and B_poor gets the `LBSUPP` design change it needs. On the current tree
  B_poor's 462 rows still end `ARCHIVED_ONLY`: `BP-06` (1 `LB` row, `SPN-02`) and `BP-31` (461 rows
  of `XP301-001-9001/9002`, `DEST_COLLISION`, `SPN-03`). The final runs wait for it.
- **The read-only review of A_control, C_massive and N_nhanes under H-265/H-266** (COORDINATION
  2026-12-15 09:34): A_control and C_massive have **no** row or column ending `SPONSOR_DECLINED`,
  `ARCHIVED_ONLY`, held at close or `SKIP` with information. N_nhanes has 162 `SKIP` rows in `CM`
  (`REQUIRED_MISSING`, `NO_INFORMATION`) whose only non-empty column (`RXDUSE = 2`) loads in
  `CMSUPP`; they are `NOT_SENT` in the `CM` pair, not `ARCHIVED_ONLY`. No change is needed for them.
- **The 6 GB memory target for C_massive's GATE 3** is still open: measured 14 422 / 14 484 MB
  (private) on the 2026-12-14 build (§2). To be re-measured in the final run and written in
  `delivery/RESULTS.md` §7.
- **N_nhanes findings F-1…F-6** (`IMPLEMENTATION_NOTES.md`, Block 23): of the six seeded defects the
  engine reports only NN-01; the other five pass without a finding of their own (NN-03 has no
  conversion; NN-05 has no recorded rule effect). F-6 is the `PLANNED.new_items` counter of a dataset
  that feeds two forms. The 2,700 scheduled events of event groups that N_nhanes never feeds are not
  flagged by the did-not-occur rule.
- **Verification on the merged tree and the final runs** are pending (§4, §5), and the merge to
  `main` waits for them (§8).

## 7. Commands

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$env:CARGO_TARGET_DIR = "C:\Users\josep\Projects\hecate-target"
$env:CRUCIBLE_VAULTSIM_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"
$env:CRUCIBLE_VERIFIER_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"
$env:CRUCIBLE_KEEP_SCRATCH = "1"

cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace
# the ui/ workspace: its own workspace in ui/

# final runs, one at a time (each script launches cargo with a hidden console)
run_a.ps1     # A_control
run_b.ps1     # B_poor
run_c.ps1     # C_massive (both runs)
run_n.ps1     # N_nhanes real and variants/seeded_defects
run_res.ps1   # the resident run (A_control, B_poor, C_massive into one vault)
```

The commands above are the ones of the scripts in `%TEMP%` used on 2026-12-14; they are listed for
the final runs, not as a record of a run that happened on the merged tree.

## 8. Merge to `main`

**Pending.** `main` is on `b9b965a` (block 20). After the verification and the final runs close on
the corrected build, `wip/blocks-20b-22` is merged into `main` locally (`git merge --no-ff`, no push,
no force, no reset) and the hash is written here and in `COORDINATION.md` together with "build slot
free".
