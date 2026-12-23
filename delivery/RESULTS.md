# Measured results

This file holds the figures of the runs that closed on this build. Every figure comes from a run
that was executed and kept; none is copied from an expectation file. `delivery/EXECUTIVE_SUMMARY.md`
points here for the measured runs, the time each gate took, the peak memory of C_massive and the
state of N_nhanes.

> **Draft of the unified version (2026-12-17):** the measured figures of the unified build are in
> [§10 Unified version, 2026-12-17](#10-unified-version-2026-12-17-draft). Sections 1–9 below are
> the earlier record and are left as they were.
>
> **Release package and resident run (2026-12-18):** [§12](#12-release-package-and-resident-run-2026-12-18)
> has the portable ZIP and the per-user MSI built from `main` (hashes, verification) and the outcome
> of the resident run.

> **Status: final runs executed (2026-12-21).** [§14](#14-final-runs-signed-release-and-validation-records-2026-12-21)
> holds the final measured record: the ignored end-to-end host runs on the corrected tree, the C_massive
> memory measurement against the 6 GB target, the signed release package, the IQ of the portable folder
> and the per-user MSI (install, first start, uninstall) and the OQ and PQ records of 2026-12-22. Sections
> 1–4 and 6–7 keep their place as the summary of those runs; section 5 records what is known of N_nhanes,
> section 8 the H-265 settlement of N_nhanes and B_poor (2026-12-14) and section 9 the W2 injection
> detection results (2026-12-15).

## 1. What was run

The final runs were executed on the corrected tree (Windows 11 10.0.26300, 16 logical CPUs, 31.5 GiB
RAM, MSVC toolchain stable 1.99.1, release profile). A_control, B_poor, C_massive, N_nhanes (real
and `variants/seeded_defects`), the four injected variants and the R_ist host run closed through the
host; the three-set resident run migrated A_control, B_poor and C_massive into one resident vault.
The exact durations, commits and figures are in §14; the expectations of each set are its
`EXPECTED.json` and `testdata/RESIDENT_EXPECTED.json`.

## 2. A_control

Closed through the host: 205,111 source rows in 10 objects, 1,079,604 values read back equal
(`READBACK_MISMATCH` 0, `HELD` 0, `DEST_REJECTED` 0, `ARCHIVED_ONLY` 0), 306 casebooks written
(20 before, 326 after), 50 package and readback files encrypted at rest, 623.89 s (§14.1).

## 3. B_poor

Closed through the host: 11,260 source rows in 8 objects, 99,335 values read back equal (515
`RULE_EFFECT`, `READBACK_MISMATCH` 0, `HELD` 0, `DEST_REJECTED` 0, `ARCHIVED_ONLY` 0), 50 casebooks
written (20 before, 68 after), 72 package and readback files encrypted at rest, 60.96 s (§14.1).

## 4. C_massive

Closed through the host in two runs: 1,279,000 source rows in 7 objects, 6,000 casebooks written,
10,817,901 values read back equal after `run_2` and 10,818,150 after the corrective `run_3`
(`READBACK_MISMATCH` 0; the 6 `DEST_REJECTED` and 23 `HELD` rows of `run_2` were loaded by `run_3`),
1,279,000 rows accounted for and confirmed by the destination, 10,571.53 s. The GATE 3 peak memory is
still above the 6 GB target of the plan: peak working set 11,243.1 MiB and peak private commit
14,046.0 MB in the resident run of 2026-12-21 on `de70354` (§7, §14.2); the 2026-12-15 standalone
measurement was 14,276–14,331 MB.

## 5. N_nhanes

Figures measured through the host on 2026-12-14 for the H-265 settlement (the build of that day).
The final run on the corrected build is recorded in §14.1; the figures below are kept as the record
of the settlement day. The full settlement is in §8; the findings are in `IMPLEMENTATION_NOTES.md`,
Block 23.

- **Real package and `variants/seeded_defects`**: both close (`stage CLOSED`), 10 pairs, every
  row with information loaded, `held_rows` 0, `READBACK_MISMATCH` / `missing_in_v` /
  `unexpected_in_v` 0, `design_check_defects` 0, 600 events with 600 event dates, 300 casebooks
  written (20 before, 320 after).
  - real: `b_rows` 32 092, `b_cells` 160 620, `REHEARSED`/`VERIFIED` `equal` 160 620; pairs
    `DM→DM` 300, `DM→DMSUPP` 300, `SV→SVSUPP` 600, `VS→VS` 300, `VS→VSSUPP` 300, `LB→LB` 14 431,
    `LB→LBSUPP` 14 431, `CM→CM` 484, `CM→CMSUPP` 646, `MH→MHQ` 300. Loss and exclusion register:
    58 entries (51 `data_item` `NOT_SENT` `NO_INFORMATION`, one `data_row` `NOT_SENT`, six
    non-data archival entries); no `data_item` `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`.
  - seeded: `b_rows` 32 100, `b_cells` 160 654, `equal` 160 654; `VS→VS` 300 loaded of 302 and
    `CM→CMSUPP` 648 of 650 (the skipped duplicates), `LB→LB` and `LB→LBSUPP` 14 433; the register
    adds the 4 `DUPLICATE_ROW` rows `NOT_SENT` `NO_INFORMATION`; still no `data_item`
    `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`.
- **State of each seeded defect** (measured; details in §8 and `IMPLEMENTATION_NOTES.md`):
  NN-01 `DUPLICATE_ROW` **detected** (4 rows `SKIP` → `NOT_SENT`); NN-02 `AMBIGUOUS_FORMAT` **not
  reported** (per-site date policy collapses the parse chain, F-1); NN-03 `normalize_unit`
  **not expressed** (the 22 seeded g/L results load as written under the extended codelist code
  `LBUNIT.G_L`, F-2); NN-04 `ORPHAN_REFERENCE` **not reported** (rows loaded under the corrected
  subject by `CORRECT`, F-3); NN-05 whitespace trimmed by the template `trim` step with
  `rule_effect` 0 (F-4); NN-06 `KEY_CONFLICT` **not reported** (the two pairs load as two
  item-group instances each, F-5).
- **What the real data does where the XP-301 design has no item**: every column reaches the vault.
  `TRIAGE.md` lists 157 source columns (1 `a`, 119 `b`, 37 `s — supplemental`); four approved
  design changes (`DC-N_nhanes-01` 25 codelist extensions, `DC-N_nhanes-02` form `MHQ` with 69
  items, `DC-N_nhanes-03` 50 items on `CM`/`DM`/`VS`, `DC-N_nhanes-04` 37 items in the five
  supplemental forms `CMSUPP`/`DMSUPP`/`LBSUPP`/`SVSUPP`/`VSSUPP`); no column declined. 162 `CM`
  rows with empty `RXDDRUG` (participant takes no medicine) are left out of `CM` only (their
  `RXDUSE = 2` loads in `CMSUPP.RXDUSE`); 3 drug names `99999` are `CORRECT` to `UNKNOWN`.
- `PLANNED.new_items` is 0 on the re-plan, real and seeded (F-6 corrected 2026-12-15: it was 99,
  the build counted the columns a sibling form or the visit event reads once per `structure` entry);
  `plan.json` covers every source column and `undecided_columns.json` is 0. The seeded-defect figures and the H-265 tests are described in §8.
- The final run on the corrected build (2026-12-18, real and seeded through the host to `CLOSED`,
  16,577 and 16,585 source rows, 200.53 s) is recorded in §14.1; the per-gate durations and the
  memory peak of that run are not logged by the harness.

## 6. The resident run

The three migrations into one resident vault closed on 2026-12-22 on `de70354` (§14.3): A_control,
then B_poor, then C_massive into one `resident.db` that holds the 20 casebooks of V_vault plus every
earlier migration's casebooks; the test passed with every one of its 78 checks `ok` and each step
matched `testdata/RESIDENT_EXPECTED.json` (`snapshot root after` `3619e707…`, `b9a1685e…`,
`436e3404…`).

## 7. What misses a target

The memory of GATE 3 on C_massive is **above the 6 GB target of the plan**: in the resident run of
2026-12-21 on `de70354` the engine process reached a peak working set of 11,243.1 MiB (first reached
at 17:41:32 during the transform/check of `run_1`) and a peak private commit of 14,046.0 MB; the
earlier standalone measurement was 14,276–14,331 MB. This is an open gap, recorded also in
`delivery/statements/KNOWN_LIMITATIONS.md` §6; it is not mitigated by this release.

## 8. H-265 — every column reaches the vault (record of the settlement)

Recorded on 2026-12-14 under the owner's rule H-265 (docs/23 §3.7, docs commit `c58bbfa`): a source
column with data that has no casebook item is carried RAW-exact in its dataset's supplemental form
`<FORM>SUPP` (form description "Supplemental data: source columns with no casebook item (H-265); no
edit checks"); no source column stays in the legacy archive alone.

**State of the main sets: zero source columns archive-only, zero `SPONSOR_DECLINED` column
decisions.**

### N_nhanes (through the host; real package and `variants/seeded_defects`)

* Settlement: `testdata/N_nhanes/TRIAGE.md` (157 columns: 1 `a`, 119 `b`, 37 `s — supplemental`);
  `DC-N_nhanes-01` (25 codelist extensions: 18 `LBTESTCD` codes, 7 `LBUNIT` codes; 22 are CDISC terms), `DC-N_nhanes-02`
  (new form `MHQ`, 69 items), `DC-N_nhanes-03` (50 items on `CM`, `DM`, `VS`), `DC-N_nhanes-04`
  (five supplemental forms: `CMSUPP` 4 items, `DMSUPP` 17, `LBSUPP` 2, `SVSUPP` 1, `VSSUPP` 13;
  37 items). Template v3 maps every one of them (36 entries `identity`, `LBSUPP.LBTESTCD` the
  natural key item of the LB pair). Decisions: the four sponsor approvals `SPN-DC-NN-01..04`
  (simulated), 162 rows left out of `CM` (no medicine taken; the answer is in `CMSUPP`) and three drug names
  coded 99999 loaded as `UNKNOWN`; no column decision, no `SPONSOR_DECLINED`, no declined design change.
* Measured, real package (`n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted`,
  2026-12-14): `stage CLOSED`, 10 pairs, every row loaded — `DM→DM` 300, `DM→DMSUPP` 300,
  `SV→SVSUPP` 600, `VS→VS` 300, `VS→VSSUPP` 300, `LB→LB` 14 431, `LB→LBSUPP` 14 431, `CM→CM` 484,
  `CM→CMSUPP` 646, `MH→MHQ` 300; `b_rows` 32 092, `b_cells` 160 620, `held_rows` 0, 600 events with
  600 event dates, `REHEARSED`/`VERIFIED` `equal` 160 620, `readback_mismatch = missing_in_v =
  unexpected_in_v = 0`, `design_check_defects = 0`, casebooks 300 written (20 before, 320 after).
  Loss and exclusion register: 58 entries — 51 `data_item` `NOT_SENT` (proved no information:
  structural, technical, empty), one `data_row` `NOT_SENT` (the 162 rows above), 6 archival entries (three
  `query` on a whole form, `query_authorship`, `audit_trail`, `signature`); no `data_item` `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`.
* Measured, `variants/seeded_defects`: `stage CLOSED`, the same 10 pairs with the seeded rows (`VS`
  300 loaded of 302 with 2 skipped `DUPLICATE_ROW`, `CM→CMSUPP` 648 of 650 with 2 skipped, `CM→CM` 486, `LB→LB` and
  `LB→LBSUPP` 14 433); `b_rows` 32 100, `b_cells` 160 654, `equal` 160 654, `held_rows` 0, 0
  mismatches; the register adds the 4 `DUPLICATE_ROW` rows `NOT_SENT` `NO_INFORMATION`; still no
  `data_item` `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`.
* Checked without the engine: a script read the XPT files and the target database and compared every mapped
  value. Every value of the source is in the target: the 14 431 laboratory results with their test, value,
  unit, date and time, and no difference other than the three `UNKNOWN`.
* The seeded defects NN-01…NN-06 and finding F-6 are described in `IMPLEMENTATION_NOTES.md`
  (Block 23). `PLANNED.new_items` is 0 on the re-plan (F-6, corrected 2026-12-15; it was 99);
  `plan.json` maps, triages or consumes as structural key every source column and
  `undecided_columns.json` is 0.

### B_poor (main set) — 2026-12-14 record under H-265

> **Superseded in part by H-266 (2026-12-15).** The figures in this 2026-12-14 record are kept as
> the H-265 history. Current expectations are in `testdata/B_poor/EXPECTED.json`: five design
> changes `DC-B_poor-01..05`, casebook version 6, 50 casebooks written (48 new, 2 topped up),
> 31 register entries with `SPONSOR_DECLINED` 0, readback `equal` 99,335, `RULE_EFFECT` 515,
> `HELD` 0, `DEST_REJECTED` 0. The final measured figures for the corrected build are **to be
> measured in the final run**.

* Settlement: `DC-B_poor-04` is approved (`SPN-DC-04`) and adds the supplemental form `DMSUPP`
  (one text item `ETHOTH`, form description "Supplemental data: source columns with no casebook
  item (H-265); no edit checks", event group `SCR`, not repeating); `DM` feeds `DM` and `DMSUPP`
  in the template (`identity`, one `DMSUPP` row per `DM` row with the same site, subject, event
  and repeat keys); `SPN-01` and the `SPONSOR_DECLINED` column decision of `DM.ETHOTH` are gone.
  Casebook version 1 → 5. Variant `no_sponsor_signoff` keeps the pre-H-265 declined change and
  template without the sponsor sign-off `SPN-01`: sign-off 2 is refused.
* Source outcomes (`EXPECTED.json`, generator oracle): `MAPPED` 67, `NO_INFORMATION` 11,
  `NEW_ITEM` 4 (`AE.AECONTRT`, `SC.SCEDU`, `SC.SCHAND`, `DM.ETHOTH`), `SPONSOR_DECLINED` **0**
  columns. Loss and exclusion register by reason: `INTENTIONAL_DROP` 11, `DUPLICATE_ROW` 2,
  `SPONSOR_DECLINED` 3 (the row-level declines BP-06 `SPN-02` and BP-31 `SPN-03`, docs/25 §4.1 /
  H-250 — rows the target cannot accept, not columns), `QUERY_NOT_TRANSFERABLE` 13,
  `ORPHAN_REFERENCE` 2; no `data_item` `ARCHIVED_ONLY`.
* Pairs (rows): `DM→DM` 50, `DM→DMSUPP` 50, `SV→events` 534, `VS→VS` 536, `LB→LB` 9 615,
  `LBLOC→LB` 123, `AE→AE` 152, `CM→CM` 200, `SC→SC` 50. Package: 48 subjects, 562 occurred events,
  20 did-not-occur, 1 505 forms, 10 332 item groups, 92 471 item values; readback `equal` 92 468,
  `RULE_EFFECT` 515, `READBACK_MISMATCH` 0, `DEST_REJECTED` 0, `HELD` 0; casebooks 48 written, 20
  unchanged; lineage `unexplained_ab` 0 (92 471 values = 83 127 source cells + 9 341 constants +
  3 signed corrections).
* Host run (`b_poor_runs_from_the_host_and_matches_its_expected`, 2026-12-14): green, the four
  design changes apply `EXACT` (version 5), every check of `EXPECTED.json` and of the close act
  ok, including the `DM->DMSUPP` pair (`LOADED_CREATED` 48, `ARCHIVED_ONLY` 2 for the BP-31
  collision rows) and `rows accounted for` 11 310.

## 9. W2 — detection of randomly injected defects

Measured on 2026-12-15 through the host (`injected_variant_runs_from_the_host`, release build), with
`python -m crucible_testdata.inject --seed <7|11> --rate 0.01` into `%TEMP%\w2-inject` and
`python -m crucible_testdata.inject.score` against the run artifacts (`SCORE.json`/`SCORE.md` kept with each
injected set). `n` is the injected cells; cells are `detected_expected / detected_other / not_detected /
loaded_silently_with_altered_value`; `before` is the engine as it was at the start of W2 (seed 7).

| Set / seed | expected | other | not detected | loaded silently altered |
| --- | ---: | ---: | ---: | ---: |
| A_control seed 7 **before** | 122 | 490 | 788 | 984 |
| A_control seed 7 **after** | 1243 | 883 | 1 | 257 |
| A_control seed 11 **after** | 1245 | 878 | 2 | 259 |
| N_nhanes seed 7 **before** | 21 | 17 | 22 | 97 |
| N_nhanes seed 7 **after** | 108 | 24 | 4 | 21 |
| N_nhanes seed 11 **after** | 105 | 24 | 3 | 25 |

Per kind (detected expected / other / not detected / loaded silently altered, before seed 7 → after seed 7 →
after seed 11) is in docs/25 §11.3. In A_control every date, range, decimal-comma, duplicate, key-conflict,
orphan and subject-format cell is detected; `out_of_range`, `decimal_shift`, `partial_date`, `future_date`
and `impossible_date` are 113/113 with the expected code both seeds. In N_nhanes all date defects except the
three unambiguous `date_format_site` cells (expected T1 after a site order, per the catalogue), all ranges,
units, decimal comma, duplicates, key conflicts and orphans are detected. The remaining loaded-silently cells
are the declared undetectable classes of docs/25 §11.3 and KNOWN_LIMITATIONS §2c (timezone shift, truncated
free text, censor markers in text results, optional columns that already have real missings, and exact unit
conversions where both units are allowed). Both auditors (Rust GATE 3 and `verifier-py`) agreed on every run:
`gate.transform` sealed the same B and event table from both implementations.

Regression on the final tree: `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`;
`cargo test -p crucible-pipeline --lib` (384 passed); `cargo test -p crucible-engine --lib` (122 passed);
`verifier-py vectors` (ops 215/215, canonical 24, digest 24, keymap 13, merkle 7, regex 35, tz 53, age 7);
`b_poor_runs_from_the_host_and_matches_its_expected --ignored`; `test_gate3_b_poor --ignored`;
`pytest test_b_poor.py test_inject.py`; N_nhanes and A_control host tests (--ignored).

## 10. Unified version, 2026-12-17 (draft)

Draft record of the figures measured on the unified line before its final build. Every figure below
was read from one of three logs kept in `%TEMP%`; the `Log` column gives the file's path relative to
`%TEMP%`. Where a log holds no figure for a point, the cell says *not measured*.

### 10.1 Tests and runs of the unified run

| Test | Commit | Result | Key figure | Log |
| --- | --- | --- | --- | --- |
| e2e through the real interface (A_control walk and `check.py`) | `a0fe167` | 89 PASS, 0 FAIL, 1 INFO; `check.py` exit code 0 | duration 1,790.5 s; 32 screenshots; host peak working set 1,840.1 MiB (1,929,498,624 bytes, 6,998 samples) | `crucible-unified-run.log` |
| Step editor: `the_steps_of_a_mapping_are_previewed_and_edited_before_sign_off_1` | `a0fe167` | ok — 1 passed, 0 failed, 15 filtered out | 18.03 s | `crucible-unified-run.log` |
| B_poor host run: `b_poor_runs_from_the_host_and_matches_its_expected` | `a0fe167` | ok — 1 passed, 0 failed, 15 filtered out | 163.70 s; values read back equal 99,335; RULE_EFFECT 515; HELD 0; DEST_REJECTED 0; item groups 10,794; events occurred 586; event dates 536; casebooks written 50 (20 before, 68 after), version 6; rows accounted for 11,770; rows the destination confirmed 11,768 | `crucible-unified-run.log` |
| A_control host run: `a_control_runs_from_the_host_and_matches_its_expected` | `a0fe167` | ok — 1 passed, 0 failed, 15 filtered out | 1,845.87 s; values read back equal 1,079,604; RULE_EFFECT 0; HELD 0; DEST_REJECTED 0; item groups 201,552; events occurred 4,008; event dates 3,754; casebooks written 306 (20 before, 326 after), version 2; rows accounted for 205,111 | `crucible-unified-run.log` |
| N_nhanes host runs (real package and `variants/seeded_defects`): `n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted` | `a0fe167` | ok — 1 passed, 0 failed, 15 filtered out | 562.28 s; real: 10 pairs, every row loaded, no column archived only; seeded: VS rows 300 skipped 2, CM rows 486 skipped 164, DM rows 300, LB rows 14,433, MHQ rows 300 | `crucible-unified-run.log` |
| Resident vault in the unified run: `the_three_sets_migrate_into_one_resident_vault` | `a0fe167` | FAILED — 0 passed, 1 failed, 15 filtered out; exit code 101 | 1,291.28 s; the A_control step answered every check of `RESIDENT_EXPECTED.json` with `ok` (26 lines); B_poor passed every gate and `gate.close` (374 casebooks, version 7), then `project.close` was refused with `PRECONDITION_FAILED`: "close: criterion 5 — a row is DEST_REJECTED or HELD and is not accepted with its own reason". Corrected in `b31e78d`; the resident is being repeated | `crucible-unified-run.log` |

### 10.2 Verifier, GATE 3 and the injected-defect score (`1d8637b` plus the fixes of that run)

| Test | Commit | Result | Key figure | Log |
| --- | --- | --- | --- | --- |
| Verifier lineage: `test_113_verifier_lineage` (8 tests) | `1d8637b` + fixes | ok — 8 passed, 0 failed | 0.24 s | `crucible-honesty-after.log` |
| verifier-py vectors | `1d8637b` + fixes | `vectors: ok` — every group ok, skipped 0; exit code 0 | canonical 24, digest 24, keymap 13, merkle 7, regex 35, tz 53, age 7, ops 215; the log notes that the NFC tables of this interpreter are not the declared ones and that the vectors are checked against their pinned bytes | `crucible-honesty-after.log` |
| B_poor GATE 3 and GATE 4: `test_gate3_b_poor` (16 tests) | `1d8637b` + fixes | ok — 16 passed, 0 failed | 579.93 s; A_control end to end: events 4,008 with a date 3,754, defects 0; design checks: rows 10,658, cells 97,476, defects {}, coverage_failures [], loss_gaps [] | `crucible-honesty-after.log` |
| Sign-off 2 waits for the sponsor and every row: `sign_off_2_waits_for_the_sponsor_and_for_every_row` | `1d8637b` + fixes | ok — 1 passed, 0 failed, 14 filtered out | 178.96 s; the log shows three `PRECONDITION_FAILED` answers with `PENDING_DECISION` (exit code 2): "signoff2: declined with no recorded decision of the sponsor: DM.ETHOTH" twice and "signoff2: 1 rows are in quarantine" | `crucible-honesty-after.log` |
| Injected variant through the host: `injected_variant_runs_from_the_host` (A_control seed 7, `a7`) | `1d8637b` + fixes | ok — 1 passed, 0 failed, 14 filtered out | 896.58 s; extract rows 205,428; `gate.rehearse` refused with `INVARIANT_BROKEN`: "gate45: the rehearsal does not read back clean: 0 mismatches, 21 missing, 0 unexpected, 0 side mismatches" | `crucible-honesty-after.log` |
| `inject.score` of `a7` | `1d8637b` + fixes | scored | totals: injected 2,384; detected_expected 1,243; detected_other 883; not_detected 1; loaded_silently_with_altered_value 257 | `crucible-honesty-after.log` |

### 10.3 Detection of the injected defects by kind (A_control seed 7, `a7`)

Counts of injected cells per class, copied from the `inject.score` block of
`crucible-honesty-after.log` (commit `1d8637b` + fixes). `detected_other` is the fourth column of
the score and is kept so the total adds up.

| Kind | injected | detected_expected | detected_other | not_detected | loaded_silently_with_altered_value |
| --- | ---: | ---: | ---: | ---: | ---: |
| `subject_id_format` | 57 | 0 | 57 | 0 | 0 |
| `date_format_site` | 447 | 0 | 447 | 0 | 0 |
| `partial_date` | 113 | 113 | 0 | 0 | 0 |
| `impossible_date` | 113 | 113 | 0 | 0 | 0 |
| `future_date` | 113 | 113 | 0 | 0 | 0 |
| `unit_swap` | 113 | 0 | 82 | 1 | 30 |
| `decimal_shift` | 113 | 113 | 0 | 0 | 0 |
| `decimal_comma` | 113 | 113 | 0 | 0 | 0 |
| `out_of_range` | 113 | 113 | 0 | 0 | 0 |
| `codelist_typo` | 113 | 87 | 26 | 0 | 0 |
| `whitespace` | 91 | 0 | 91 | 0 | 0 |
| `mojibake` | 91 | 0 | 91 | 0 | 0 |
| `truncated_text` | 91 | 0 | 89 | 0 | 2 |
| `missing_required` | 113 | 70 | 0 | 0 | 43 |
| `visit_mislabel` | 91 | 91 | 0 | 0 | 0 |
| `censored_lab` | 91 | 0 | 0 | 0 | 91 |
| `timezone_shift` | 91 | 0 | 0 | 0 | 91 |
| `exact_duplicate` | 113 | 113 | 0 | 0 | 0 |
| `key_conflict` | 91 | 91 | 0 | 0 | 0 |
| `orphan_record` | 113 | 113 | 0 | 0 | 0 |
| **total** | **2,384** | **1,243** | **883** | **1** | **257** |

### 10.4 Resident of the release run (`3f0690c`)

| Test | Commit | Result | Key figure | Log |
| --- | --- | --- | --- | --- |
| Resident step 1 — A_control (`MIG-A_control`) | `3f0690c` | every check line `ok` (26 lines; the ten `state` lines are listed below); `project.close` CLOSED, 1 run, 1 sign-off | 306 casebooks written, 326 after, version 2; non regression PASS | `crucible-release-run.log` |
| Resident step 2 — B_poor (`MIG-B_poor`) | `3f0690c` | one check line `FAIL` (`snapshot root after`: actual `b9a1685edb06df09b0103910b0873dcf6ed8e2be4c917d4cf7cf3b761348a027`, expected `caa6d84a5e2f433123c072688d449002f41a860b44ba284f403272f720ead92b`), every other line `ok`; reached `project.close` CLOSED | 50 casebooks written (48 new, 2 existing), 374 after, version 7; item values 1,187,448 | `crucible-release-run.log` |
| Resident step 3 — C_massive (`MIG-C_massive`), run_1 then run_2 (child of run_1) | `3f0690c` | FAILED — 0 passed, 1 failed, 14 filtered out; exit code 101 | 21,234.54 s; run_1 closed (all gates, `DC-C-01` applied EXACT, casebook version 8); run_2 reached `gate.check`, then `gate.rehearse` refused with `INVARIANT_BROKEN`: "gate45: the rehearsal does not read back clean: 0 mismatches, 1217788 missing, 0 unexpected, 0 side mismatches". Corrected in `d1b4732` | `crucible-release-run.log` |

The ten `ok` `state` lines of the A_control resident step, in the order of `crucible-release-run.log`
(commit `3f0690c`); actual equals expected in every line:

| Check | Actual | Expected |
| --- | --- | --- |
| `state · sites` | 66 | 66 |
| `state · casebooks by origin` | `{"A_control":306,"V_vault":20}` | `{"A_control":306,"V_vault":20}` |
| `state · design changes` | `["DC-A-01"]` | `["DC-A-01"]` |
| `state · casebook_version` | "2" | "2" |
| `state · casebooks` | 326 | 326 |
| `state · item_values` | 1087598 | 1087598 |
| `state · item_values_by_origin` | `{"A_control":1079858,"V_vault":7740}` | `{"A_control":1079858,"V_vault":7740}` |
| `state · item_values_by_written_by` | `{"migration":1079604,"rule:R02":274,"site":7720}` | `{"migration":1079604,"rule:R02":274,"site":7720}` |
| `state · forms_by_name` | `{"AE":1191,"CM":7510,"DM":326,"DS":306,"EX":591,"LB":1925,"MH":1818,"QS":2618,"VS":2781}` | `{"AE":1191,"CM":7510,"DM":326,"DS":306,"EX":591,"LB":1925,"MH":1818,"QS":2618,"VS":2781}` |
| `state · queries_by_origin` | `{"migrated":388,"site":1,"system":5}` | `{"migrated":388,"site":1,"system":5}` |

### 10.5 Not yet measured on the final build

- **Complete resident run:** not measured. The unified run (`a0fe167`) failed at `project.close` on
  B_poor (criterion 5, corrected in `b31e78d`) and its repeat was still running when this draft was
  written; the release run (`3f0690c`) stopped in C_massive run_2 (corrected in `d1b4732`); the
  `1d8637b` + fixes log ends inside B_poor with no `test result` line.
- **C_massive from zero:** not measured on the unified build; no log records a standalone C_massive
  host run or its GATE 3 memory peak.
- **ZIP and MSI:** not measured; no log records a portable ZIP or MSI build or verification.
- **IQ/OQ/PQ:** not measured; no log records a validation run.

### 10.6 Other outcomes visible in the same logs

- `crucible-release-run.log` (`3f0690c`): the e2e block ended with exit code 1 (duration 2,424.6 s,
  27 screenshots); it is not counted as a pass.
- `crucible-honesty-after.log` (`1d8637b` + fixes): the e2e block ended with exit code 1 (duration
  3,478.3 s, 28 screenshots); `clippy` and `workspace` ended with exit code 101 on `error[E0063]`:
  missing field `data_key` in the initializer of `ExtractRequest` at
  `crates/crucible-pipeline/tests/test_gate2_r_ist.rs:64`.

## 11. Consolidated line, 2026-12-18

All the work that lived in `wip/*` branches is on `main` alone (`f0c8410`, `9e2785e`); the other
branches were deleted. Every check below was run on `9e2785e` on this machine (MSVC toolchain, one
dedicated target directory).

| Check | Commit | Result | Key figure | Log |
| --- | --- | --- | --- | --- |
| Rust test suite: `cargo test --workspace --no-fail-fast` | `9e2785e` | ok — 1,068 passed, 0 failed, 65 ignored | 1,133 tests run in 61 `test result` lines; 912 s wall clock | `p9-main-tests.log` |
| `cargo clippy --workspace --all-targets -- -D warnings` | `9e2785e` | exit code 0 | finished in 7.42 s with the cached check artifacts | terminal |
| `cargo fmt --check` (engine workspace and `ui`) | `9e2785e` | exit code 0 | — | terminal |
| Document figures: `python tools/check_document_figures.py` | `9e2785e` | exit code 0 | 0 discrepancies; 459 numeric occurrences across 57 text parts; 700 authoritative source values | terminal |
| Run tools screen (Playwright, front end with a live host) | `f0c8410` | no console errors | 8 act cards (`preflight.run`, `audit.verify`, `goto`, `contract.snapshot`, `migration.set`, `target.snapshot`, `run.supersede`, `log.rotate`); `audit.verify` asked "Verify the audit trail of this study?" and answered every chain and anchor OK; `goto` to `DM` `A1` returned row 1, column 1 | `p9_tools.js` |
| Test inventory: `python delivery/validation/build_test_inventory.py` | `f0c8410` | regenerated | 1,151 cargo tests, 199 pytest tests; `REQ-ENG-3` is the only requirement without a mapped test | `delivery/validation/INVENTORY_SUMMARY.json` |

The repeat of the resident run (`b31e78d`) was still in progress when this section was written
(C_massive run_2 after `gate.transform`); its outcome is not in the table above.

## 12. Release package and resident run, 2026-12-18

### 12.1 Portable ZIP and per-user MSI built from `main`

`delivery/release/make-release.ps1` was run on the working tree of `6bd54f7` (clean `git status` at
start, log `%TEMP%\p9-make-release7.log`, report `make-release-report.txt` in the output folder),
with `-CargoTargetDir C:\Users\josep\Projects\crucible-wt-target-consolidate`,
`-UiCargoTargetDir C:\Users\josep\Projects\crucible-wt-target-ui`,
`-PythonRuntime C:\Users\josep\Projects\crucible-build\runtime-python`,
`-OutDir C:\Users\josep\Projects\crucible-release-out -Version 0.1.0 -Jobs 3 -Force`, and WiX 5.0.2
(`wix.exe`, extracted from the `wix` NuGet package) on `PATH`.

| Artefact | Bytes | SHA-256 |
| --- | --- | --- |
| `CRUCIBLE-portable-0.1.0.zip` | 46,951,068 | `43715897d02491d29b29a036ca1e2cd8da4130f831a5e8d8187233474c4bc3da` |
| `CRUCIBLE-0.1.0-x64.msi` | 36,455,384 | `4f5e0a53d22e2379c17ad5020b318faa1fec465cb3fcf1138619c28fca53dc40` |
| `SHA256SUMS.txt` (2 lines) | 183 | `d0db9fbc57694e989811a32dae080255e4edc4b6f93d3bf7b76fdee4d639b77f` |

| Step | Result | Key figure |
| --- | --- | --- |
| (a) release executables | PASS | `crucible-engine`, `crucible-cli`, `crucible-ui` built in series with `-C target-feature=+crt-static` (MSVC) |
| (e1) executable signing | SKIP | no `-Pfx`/`-Password`: unsigned build |
| (b) portable folder and ZIP | PASS | 753 files inside the ZIP (754 with the inner `SHA256SUMS.txt`); demo study regenerated from `testdata` (A_control + V_vault) |
| (c) `verify-release.ps1` (no MSI yet) | PASS | 9 checks passed |
| (d) per-user MSI | PASS | harvested 754 files in 42 folders; MSI added to `SHA256SUMS.txt` (2 lines) |
| (c) `verify-release.ps1` (with MSI) | PASS | 10 checks passed |
| (e2) MSI signing | SKIP | no `-Pfx`/`-Password` |
| (f) `RELEASE_NOTES.md` copy | PASS | hashes table filled (17,016 bytes); template unchanged |
| (g) final report | PASS | `make-release-report.txt` |

The commits after `6bd54f7` touch only the resident fixture, the C_massive test harness and
documentation; no crate source, interface source or packaging script changed, so the artefacts are
the HEAD sources.

Not measured: the MSI is **not installed** and the Windows Sandbox clean-room install/uninstall is
not run; the binaries are **not code-signed**.

### 12.2 Suite on the final tree

| Check | Commit | Result | Key figure | Log |
| --- | --- | --- | --- | --- |
| Rust test suite: `cargo test --workspace --no-fail-fast -j 2` | `6bd54f7` | exit code 0 — 1,072 passed, 0 failed, 65 ignored | 61 `test result` lines | `p9-main-tests4.log` |
| `cargo clippy --workspace --all-targets -- -D warnings` | tree of `6bd54f7` + harness fix | exit code 0 | finished clean | `p9-clippy-final.log` |
| `cargo fmt --all -- --check` (engine workspace) | tree of `6bd54f7` + harness fix | exit code 0 | — | terminal |
| Testdata pytest suite: `pytest testdata/tests` | `fc2631f` | exit code 0 — 225 passed, 25 skipped, 0 failed | 250 items collected | `p9-pytest-final3.log` |
| `crucible_testdata verify B_poor` | `7c15e4b` | ok — 64 files identical | regenerates into a temporary folder and compares with `MANIFEST.json` | terminal |
| Document figures: `tools/check_document_figures.py` | `6bd54f7` | exit code 0 | 0 discrepancies | terminal |

### 12.3 Resident run, engine against the oracle

The unified resident run (`the_three_sets_migrate_into_one_resident_vault`, log
`%TEMP%\crucible-resident-run.log`, scratch
`%TEMP%\crucible-engine-host-run-resident\target\resident.db`, 3,998,105,600 bytes) ended **FAILED**
after 64,194.32 s. Step 1 (A_control): every check line `ok`. Step 2 (B_poor): one line `FAIL`
(`snapshot root after` actual `b9a1685edb06df09b0103910b0873dcf6ed8e2be4c917d4cf7cf3b761348a027`,
expected `caa6d84a5e2f433123c072688d449002f41a860b44ba284f403272f720ead92b`), every other line `ok`.
Step 3 (C_massive): run_1 and its corrective child run_2 went through every gate to `CLOSED`, and the
test then panicked on `run.supersede` being refused: `run run_1: a run at CLOSED cannot be SUPERSEDED`.

Three findings, two in the oracle and one in the test harness:

| Finding | Correction | Effect |
| --- | --- | --- |
| The B_poor oracle sent a set flag as the legacy `Y`; the engine, V_vault and A_control write `true` | Oracle maps `Y` to `true` (`b03883b`, D-249) | Removed the attribute mismatch across the B_poor casebooks |
| The oracle gave a long legacy query id an illustrative `QH-` id (SHA-256, 20 uppercase digits); the engine uses `QH-` + the first 18 hex digits of the **BLAKE3** digest, lowercase | Oracle `short_query_id` uses the engine rule; `blake3` pinned in the generator lock (`3b2021f`, `7c15e4b`, D-250) | Casebooks `002|XP301-002-8006` and `002|XP301-002-8013` now hash as the engine hashes them |
| The C_massive harness closed the parent run (`gate.close`) and only then called `run.supersede`; the engine (fourth blind audit, `8bfefb2`) and docs/22 §2.2 say a run that ends `SUPERSEDED` must not have closed, and the supersede act is refused on a terminal run | `drive_c_run` takes `close`: the parent stops at `gate.report` (`REPORT_SIGNED`), the child closes, then `run.supersede` moves the parent to `SUPERSEDED` (`test_run_from_host.rs`, both the standalone C_massive test and the resident step) | The harness order now follows docs/22 §2.2; the parent's stage is not one of the `compare` figures, so no expectation changed |

After the two oracle corrections `testdata/RESIDENT_EXPECTED.json` (`827cbf2`) records for B_poor
`snapshot_root_after = b9a1685edb06df09b0103910b0873dcf6ed8e2be4c917d4cf7cf3b761348a027`, the value
the engine run measured, and for C_massive `snapshot_root_before = b9a1685e…`, `snapshot_root_after
= b6bd397c7f132eb4bc638f3cd3b2358607962677b75a287912c7650403edfc57`.

The slow runs were **not repeated** after these corrections: the resident run and the standalone
C_massive host run are `#[ignore]` tests of several hours (the resident one above took 64,194 s).
What was checked on the corrected tree: the test harness compiles, `cargo fmt --check` and
`cargo clippy --workspace --all-targets -- -D warnings` are clean, the run-machine unit tests pass,
and the workspace suite passes (§12.2). The outcome of the resident run on `827cbf2` is to be measured.

## 13. Single-branch repository, IQ, OQ and PQ executed records, 2026-12-18

### 13.1 Repository state

The working copy `Escritorio\CRUCIBLE` is the only worktree, checked out on `main`; the `crucible-wt-*`
worktrees, the ten stashes, the reflog and every other ref were removed only after their content had
been copied outside the repository. `git for-each-ref` lists `refs/heads/main` alone (packed, no loose
ref, no tag, no remote), `git worktree list` lists one entry, `git stash list` is empty and
`git fsck --unreachable --dangling` reports nothing. The history is kept as written: of its 335 commits
14 are merges of the old `wip/*` branches and 20 subjects name them; rewriting it would change every
hash and leave the executed records of §13.4 pointing at a commit that no longer exists.

| Preserved item | Where |
| --- | --- |
| Full repository bundle before the cleanup (51,045,154 bytes: `main` at `5ea58bb`, `refs/stash`, `ce38dcc`, every worktree HEAD) | `C:\Users\josep\Projects\crucible-preserved-drafts-20261218\crucible-full-before-cleanup.bundle` |
| 18 patches of the old coordination line (`b7b895d`..`ce38dcc`) | `C:\Users\josep\Projects\crucible-preserved-drafts-20261218\detached\coordination-line\` |
| 10 stashes, exported with `--include-untracked --binary`, SHA-256 in their README | `C:\Users\josep\Projects\crucible-preserved-drafts-20261218\stashes\` |
| Uncommitted drafts of the detached worktrees and of the `Escritorio\CRUCIBLE` checkout at `ce38dcc` (verified byte-identical before it was discarded) | `C:\Users\josep\Projects\crucible-preserved-drafts-20261218\crucible-wt-*`, `escritorio-checkout\` |

### 13.2 IQ, portable layout

`iq_verify.ps1 -Layout portable -Root C:\Users\josep\Projects\crucible-release-out\CRUCIBLE-portable
-ExpectedVersion 0.1.0 -ReportPath C:\Users\josep\Projects\crucible-release-out\iq-report-portable.txt`
(2026-12-18T14:00:01+01:00, report 2,530 bytes): **8 checks passed, 0 failed, 1 information**.

| Check | Result |
| --- | --- |
| `sums:inner` | SHA-256 of the inner `SHA256SUMS.txt`: 753 lines, 753 files, every hash matches |
| `sums:coverage` | every file of the folder is listed (753 files) |
| `layout:portable` | 19 required files and folders present |
| `config:data_root_marker` | `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'` |
| `msi_checks` | information: shortcut and Add/Remove Programs entry do not apply to the portable layout |
| `machine:no_service`, `machine:no_firewall_rule`, `machine:no_hklm_key`, `machine:no_hklm_uninstall_entry` | none of them exists |

The portable folder was produced by the `6bd54f7` build of §12.1; between `6bd54f7` and `a616c48` no
crate, interface or packaging source changed (the diff is the harness, the C_massive fixture, the
validation runners, the inventory and documentation), so the folder is the HEAD sources.

Not executed on 2026-12-18 (superseded by §14.4, which records the signed MSI, its IQ and the IQ of
the portable folder): the IQ of the per-user MSI (`-Layout msi`; the MSI was never installed), the
clean-room run in Windows Sandbox, and the signing row (the binaries were unsigned then).

### 13.3 OQ and PQ runners: corrections made to get a clean run

| Commit | Correction |
| --- | --- |
| `4f1e40a` | the runners write their captured stdout/stderr to the system temp folder; writing them under `delivery\validation\executed\` broke `test_118_delivery_package.rs`, which walks `delivery\` |
| `aee9892` | stderr merged into stdout in arrival order through `cmd.exe` (`2>&1`), so each cargo `Running <target>` line stays next to the results of the binary it names; `crucible-broker` added to the cargo targets; the SQLCipher-feature test added as a suite of `crucible-pipeline`; the inventory line numbers refreshed |
| `b311e18` | `-OpensslDir` (or `CRUCIBLE_OPENSSL_DIR`) sets `OPENSSL_NO_VENDOR=1` and `OPENSSL_DIR` for the SQLCipher-feature test: the vendored OpenSSL needs a full Perl and fails to build here, a prebuilt OpenSSL compiles the test |
| `fd7d695` | formatting only: the cargo target tables of both runners |
| `a616c48` | `Invoke-CapturedProcess` waits on `System.Diagnostics.Process.WaitForExit()` instead of `Start-Process -Wait`: the cmdlet had been seen to stay blocked after the child had already exited, which left a PQ run idle after `crucible-ui` |

The C_massive fixture needed one correction for the PQ `verify` suite (`1591bcc`): the committed
`testdata/C_massive/decisions.json` still had the resident casebook version base 5 / applied 6, while
the generator (`RESIDENT_BASE_VERSION = 7`), `testdata/RESIDENT_EXPECTED.json` and a fresh generation
give base 7 / applied 8. `decisions.json` now says 7 / 8 and `MANIFEST.json` carries the new digest;
`python -m crucible_testdata verify` reports every set identical.

### 13.4 Executed records

Both records were produced on a clean tree of `a616c48`, without `-IncludeLong`, with
rustc 1.99.1 (58cf8f9c3 2026-10-13), cargo 1.99.1 (5f94df478 2026-08-27), mapping W11-1, and record
their commit as `a616c4820dd6bfed895ddff651f0a1479f37e58b` (branch main, dirty: False).

| Qualification | Record | Location | Suites | Tests | Requirements | Deviations |
| --- | --- | --- | ---: | --- | --- | ---: |
| OQ | `OQ_2026-12-18.json` (630,338 bytes), `OQ_2026-12-18.md` (175,225 bytes), `OQ_2026-12-18_logs\` (1,017,556 bytes in the folder) | `C:\Users\josep\Projects\crucible-validation-out` | 13 | 1,289 passed, 0 failed, 65 ignored, 0 skipped, 0 not run, 0 unmapped (1,354 in the inventory) | 82 passed, 0 failed, 1 without a mapped test (`REQ-ENG-3`) | 0 |
| PQ | `PQ_2026-12-18.json` (630,818 bytes), `PQ_2026-12-18.md` (175,320 bytes), `PQ_2026-12-18_logs\` (1,019,282 bytes in the folder) | `C:\Users\josep\Projects\crucible-validation-pq-out` | 14 | 1,289 passed, 0 failed, 65 ignored, 0 skipped, 0 not run, 0 unmapped (1,354 in the inventory) | 82 passed, 0 failed, 1 without a mapped test (`REQ-ENG-3`) | 0 |

The PQ adds the `python -m crucible_testdata verify` suite (every generated set compared with its
`MANIFEST.json`) to the OQ suite list. Per suite: crucible-core 236 passed / 1 ignored, crucible-ledger
45 / 1, crucible-load 83 / 0, crucible-pipeline 462 / 46 plus the SQLCipher-feature test 1 / 0,
crucible-engine 226 / 16, crucible-cli 0 / 0, crucible-broker 4 / 1, xtask 16 / 0, crucible-ui-core
17 / 0, crucible-ui 0 / 0, pytest 250 passed, verifier-py vectors ok. The 65 ignored tests are the
`#[ignore]` end-to-end host runs, reported as ignored with their reason because `-IncludeLong` was not
passed.

The records stay outside the repository, next to the release artefacts; the JSON is the machine-readable
executed record and the `capture.txt` of each record replays it with the runner's `-ParseOnly`.

### 13.5 What these records do not cover

No long `#[ignore]` host run was repeated for them: the resident run and the standalone C_massive host
run were not executed on `a616c48` (§12.3), the C_massive GATE 3 peak memory is still not measured, the
R_rave and I_inform PQ runs do not exist (no reader), the MSI was not installed, nothing was code-signed
and no run on real clinical data was made. The records are executed evidence from the authoring
machine, not a signed validation: the independent reviewer's sign-off of `OQ_PROTOCOL.md` / `PQ_PROTOCOL.md`
is still to be made, and `TEST_INVENTORY.csv` / `TRACEABILITY_MATRIX.csv` keep their static
`to be executed` status until then.

## 14. Final runs, signed release and validation records, 2026-12-21

The record of the closing session, run on the final `main` of 2026-12-21: the ignored end-to-end host
tests, the GATE 3 memory of C_massive, the three-set resident run, the release signed with a test
certificate and its IQ, and the OQ and PQ records. Logs are in `%TEMP%\p13-*.log` on the machine that
ran them; the records and the release artefacts are outside the repository, under
`C:\Users\josep\Projects\`.

### 14.1 Ignored end-to-end host runs

The 65 `#[ignore]` tests of the workspace were executed one by one with
`cargo test --release ... -- --ignored --nocapture --test-threads=1` on 2026-12-18 (driver
`%TEMP%\p13-run-ignored.ps1`, status `%TEMP%\p13-ignored-status.txt`). Two of the `#[ignore]` tests
are not runs: the vector regeneration helpers of `crucible-core` and `crucible-ledger` rewrite the
committed `tests/vectors/` files and were left ignored. Of the rest, two failed on the 2026-12-18
tree: `r_ist_runs_from_the_host_to_the_close_act` (exit 101 within the second) and
`test_gate3_b_poor` (exit 101 after 221 s, the `gate4_writes_the_migrator_package_and_closes_the_lineage`
test). Both were corrected in `888e3a0` (rulepacks may declare subject shapes; the GATE 3 lineage
test) and repeated on 2026-12-21 on the final product code. The other runs were not repeated: the
corrected rulepack and GATE 3 code is also exercised on the final tree by the A_control and B_poor
steps of the resident run (§14.3).

Runs of 2026-12-18 (tree of `85b9e25`; the two failures excluded):

| Test | Duration | Result and figures |
| --- | ---: | --- |
| `test_run_from_host::a_control_runs_from_the_host_and_matches_its_expected` | 623.89 s | CLOSED: extract `b3:cYEQrqmH8QAzvmmjv0UByqmn8w_f6TzdD3h6Osd48tM`, 10 objects, 205,111 rows; 1,079,604 values read back equal (GATE 4.5 and 5.5); `RULE_EFFECT` 0; 306 casebooks written (20 before, 326 after) |
| `test_run_from_host::b_poor_runs_from_the_host_and_matches_its_expected` | 60.96 s | CLOSED: extract `b3:8s0c1l2ofpkGpkMYE1dn-TYIwZQojTaZ7idXDnBXEfE`, 8 objects, 11,260 rows; 99,335 equal; `RULE_EFFECT` 515; 50 casebooks written (20 before, 68 after) |
| `test_run_from_host::n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted` | 200.53 s | CLOSED twice: real extract `b3:52xU1sq_54uULWlBar8HI4AVS57RAnhPR0OOLaAVa20`, 16,577 rows; seeded extract `b3:2mi4DSeE80zP8NBcsyTA19hX9ZRE7FoiKV2iKL2E1zY`, 16,585 rows |
| `test_run_from_host::c_massive_runs_from_the_host_and_matches_its_expected` | 10,571.53 s | CLOSED: extract `b3:87Cptnd6E6wVDh7-lkB0fVRoauHfXoYTkjuNL7ErbBk`, 7 objects, 1,279,000 rows; run_2: 10,817,901 equal, `RULE_EFFECT` 67,206; run_3: 10,818,150 equal, `RULE_EFFECT` 67,212; 6,000 casebooks written |
| `injected_variant_runs_from_the_host`, A_control seed 7 / seed 11 | 360 s / 314 s | passed |
| `injected_variant_runs_from_the_host`, N_nhanes seed 7 / seed 11 | 50 s / 58 s | passed |
| `a_difference_in_one_value_makes_gate_3_2_refuse_the_run` | 59 s | passed |
| `a_verification_interrupted_after_the_load_compares_the_same_rows_again` | 79 s | passed |
| `sign_off_2_waits_for_the_sponsor_and_for_every_row` | 71 s | passed |
| `the_steps_of_a_mapping_are_previewed_and_edited_before_sign_off_1` | 4 s | passed |
| `test_n_nhanes_extract` (1 ignored test) | 2 s | passed |
| `test_extract_host` (3 ignored tests) | 4 s | passed |
| `test_80_source_adapter` (14 ignored tests) | 4 s | passed |
| `test_gate1_b_poor` (4 ignored tests) | 9 s | passed |
| `test_gate2_b_poor` (4 ignored tests) | 12 s | passed |
| `test_80_pending_sets` (3 ignored tests) | 25 s | passed |
| `test_broker_with_vaultsim` (1 ignored test) | 48 s | passed |
| `source::odbc::tests::a_declared_odbc_source_is_read_end_to_end` | 124 s | passed |

Runs repeated on 2026-12-21 on the corrected tree:

| Test | Duration | Result and figures |
| --- | ---: | --- |
| `test_r_ist_from_host::r_ist_runs_from_the_host_to_the_close_act` | 89.34 s | CLOSED: extract 9 objects, 6,831 rows; 9 pairs; 70,656 cells read back equal; 3,036 events read with 0 readback mismatches; 759 casebooks written (0 before); `readback_mismatch` 0, `held` 0, `dest_rejected` 0, `missing_in_v` 0, `unexpected_in_v` 0 |
| `test_gate3_b_poor`, all 20 ignored tests | 238.16 s | 20 passed, 0 failed (includes `gate4_writes_the_migrator_package_and_closes_the_lineage`) |
| `test_run_from_host::the_three_sets_migrate_into_one_resident_vault` (first attempt, tree `20a35b5`) | 13,394.98 s | FAILED: all three migrations closed and every check was `ok` except one — `snapshot root after` of step 3: `7e29ea62…` against the expected `b6bd397c…`. Two divergences were found between the engine and the oracle vault (§14.3) and corrected in `de70354` (D-261, D-262) |
| `test_run_from_host::the_three_sets_migrate_into_one_resident_vault` (repeated on `de70354`) | 64,532.93 s | **ok — 1 passed, 0 failed**, 78 checks `ok`, 0 `FAIL`, 0 `diff`; every step matched `RESIDENT_EXPECTED.json` (§14.3). The host was suspended overnight for about 51,000 s of that wall clock (sampling gaps up to 22,411 s) |

The extract digests are the first 44 characters of the BLAKE3 digest of the extracted source, as the
harness prints them. The extract of R_ist through the host in §10 and §12 is the same 6,831 rows.

### 14.2 GATE 3 memory on C_massive, 2026-12-21

A sampler polled every 5 s the working set, peak working set and private commit of the
`test_run_from_host` process (the engine host runs in that process) during the resident run of
`de70354` (2026-12-21 16:03 to 2026-12-22 09:58; 2,630 samples in `%TEMP%\p14-mem-samples.csv`).
The maximum values fall in the C_massive step, GATE 3 transform/check of `run_1`, on the evening of
2026-12-21, before the host was suspended overnight:

| Measure | Value |
| --- | ---: |
| Peak working set (`PeakWorkingSet64`) | 11,243.1 MiB, first seen at 17:41:32 |
| Largest sampled working set | 9,781.9 MiB |
| Peak private commit | 14,046.0 MB, at 18:52:22 |

The 6 GB target of the plan is **missed**; the earlier standalone measurement of 2026-12-15 was
14,276–14,331 MB, and the failed attempt of 2026-12-21 (`20a35b5`, before the two corrections) reached
11,225.6 MiB of peak working set and 14,320.2 MB of peak private commit. The gap is recorded in
`delivery/statements/KNOWN_LIMITATIONS.md` §6 and is not mitigated by this release.

### 14.3 Three-set resident run

A_control, B_poor and C_massive into one `resident.db` (20 casebooks of V_vault at the start) through
the host, every step compared with `testdata/RESIDENT_EXPECTED.json`.

| Attempt | Tree | Time | Result |
| --- | --- | ---: | --- |
| 1 | `20a35b5` (2026-12-21 11:08) | 13,394.98 s | FAILED on one figure of step 3: `snapshot root after` `7e29ea62a2d2a8c5791593988459f1e73e067607ce2f90de581df20caed512a7` against `b6bd397c7f132eb4bc638f3cd3b2358607962677b75a287912c7650403edfc57`; the 78 other checks were `ok` |
| 2 | `de70354` (2026-12-21 15:59:58 to 2026-12-22 09:58:48) | 64,532.93 s of wall clock, ~51,000 s of it suspended overnight | **PASSED**: 1 passed, 0 failed, 78 checks `ok`, 0 `FAIL`, 0 `diff` |

Between the two attempts the vault of the engine and the vault built by the oracle (`python -m
crucible_testdata resident` into a scratch folder) were compared casebook by casebook and column by
column. Every column of every table was identical except two:

- `item.value` on the 1,101,816 rows with `LBSRC` — `LOCAL` in the engine, `CENTRAL` in the oracle.
  Cause in the engine: the C_massive template writes `"union_tag"` beside `target` on the
  `LB.LBSRC`/`LBLOC.LBSRC` constants (b_poor writes it inside `target`) and `parse_entry` ignored it,
  so both constants bound to both union sides and the later one (`LOCAL`) overwrote the first
  (D-261, fixed with regression tests).
- `event.dno_reason` on 1,803 events of 1,146 casebooks — `MISSED` in the engine, `DISC` in the
  oracle. Cause in the oracle: it used the generator's dropout draw instead of the declared rule
  (`DISC` after the subject's last occurred visit, else `MISSED`, `docs/04` §2.17.3), which the
  migration computes from the `SV` rows (D-262, fixed; `RESIDENT_EXPECTED.json` regenerated with
  only `snapshot_root_after` of step 3 changed, `b6bd397c…` → `436e3404…`).

With the union-constant values of the oracle applied to the vault of the failed engine run, its
snapshot root is exactly `436e34047086d81ae469e67b0462e773e77b01daf5268e44451b6f67466574a0`, the new
expectation: the two divergences account for every difference. The repeated run on `de70354`
confirmed it from scratch: extract of C_massive `b3:HRQbX6FsUzc0ZtejyfRB-6opG4zdaRrY2XBzIj75PEI`,
`run_1` to `REPORTED`, its child `run_2` to `CLOSED`, `run.supersede` and
`project.close` `CLOSED`, 78 checks `ok`, and the vault left at 66 sites, 6,374 casebooks (A_control
306, B_poor 48, C_massive 6,000, V_vault 20), 12,072,810 item values, 8 loads (MIG-A_control 1,
MIG-B_poor 3, MIG-C_massive 4), design changes `DC-A-01`, `DC-B_poor-01`…`05`, `DC-C-01`, casebook
version 8. Step roots: `3619e707…` (A_control), `b9a1685e…` (B_poor), `436e3404…` (C_massive).

### 14.4 Release signed with a test certificate, IQ of the portable folder and the per-user MSI

`delivery\release\make-release.ps1` was run on the clean tree of `3026a860ae23` (17:11:57–17:18:27,
390 s, report `make-release-report.txt`, log `%TEMP%\p16-make-release.log`) with the WiX 5.0.2 MSI,
the `-Pfx` of the test certificate `CN=CRUCIBLE Test Code Signing` (thumbprint
`A7A10EF6C07D90AE33511A38030171AF58B1D423`, self-signed, valid until 2027-12-22, private key in
`C:\Users\josep\Projects\crucible-build\test-cert\`) and `-AllowUntrustedTestCertificate`.
`make-release: PASS`; every step PASS, report commit clean (no `dirty` marker):

| Artefact | Bytes | SHA-256 |
| --- | ---: | --- |
| `CRUCIBLE-portable-0.1.0.zip` | 46,958,873 | `dbc97107e849a9b1a6691b6bd61f0dd69b30d8f5c15ce32edb4b7c5d8f7712a6` |
| `CRUCIBLE-0.1.0-x64.msi` | 36,478,976 | `545936690e2de49971ec8f43cbd99af2f11ff02b3e7eea2db8e29de652728597` |
| `SHA256SUMS.txt` (2 lines) | 183 | `042d48359eadb1243b0622e22335d58e5eabc36784b02fa46fd62195c18873ab` |

| Step | Result | Key figure |
| --- | --- | --- |
| (a) release executables | PASS | `crucible-engine`, `crucible-cli`, `crucible-ui` built in series with `-C target-feature=+crt-static` |
| (e1) executables signed before packaging | PASS | `sign-test.ps1`: the three binaries carry a signature made by `A7A10EF6C07D90AE33511A38030171AF58B1D423`; chain not trusted on this machine |
| (b) portable folder and ZIP | PASS | 753 files inside the ZIP (754 with the inner `SHA256SUMS.txt`) |
| (c) `verify-release.ps1` (no MSI yet) | PASS | 9 checks: outer/inner sums, layout, data_root marker, leak scan (108 text files, clean), no secret file |
| (d) per-user MSI | PASS | 754 files in 42 folders (36,475,864 bytes before signing) |
| (e2) MSI signed | PASS | `sign-test.ps1` on `CRUCIBLE-0.1.0-x64.msi`; its line in `SHA256SUMS.txt` refreshed; `verify-release.ps1` again 10 checks |
| (f) and (g) notes copy and final report | PASS | hashes filled, `make-release-report.txt` |

IQ, run with `delivery\validation\iq_verify.ps1` on the signed artefacts (`-AllowUntrustedTestCertificate`,
`-ExpectedSignerThumbprint A7A10EF6C07D90AE33511A38030171AF58B1D423`):

| Run | Time | Result |
| --- | --- | --- |
| `-Layout portable -Root C:\Users\josep\Projects\crucible-release-out\CRUCIBLE-portable` | 17:18:45 | **11 passed, 0 failed, 1 information** (the `msi_checks` line does not apply to the portable layout): sums, layout, data_root marker, the three `signature:` checks, no service, firewall rule, HKLM key or HKLM uninstall entry; report `iq-report-portable.txt` |
| `-Layout msi` after installing `CRUCIBLE-0.1.0-x64.msi` (per-user, no administrator; `msiexec /i ... /qn`, exit 0, product code `{C84C2209-8ECD-4F5C-B294-6851F8C63D15}`) | 17:18:58 | **17 passed, 0 failed**: the 11 above plus `msi:per_user_context`, `msi:arp_entry`, `msi:arp_version`, `msi:hkcu_registry`, `msi:start_menu_shortcut`, `msi:shortcut_target`; report `iq-report-msi-signed.txt` |
| first start of the installed `crucible-engine.exe` | 17:19:05 | `--version` printed `crucible-engine 0.1.0`; the run created `%LOCALAPPDATA%\CRUCIBLE\data`: `config\roles.toml`, `keys\` (project key, signing key, idempotency key), `state\host.db`, `projects\prj_demo\project.json` and its audit chain, `logs\app\engine.log` (`HOST_STARTED`, `ARTIFACT_WRITTEN projects/prj_demo/project.json`) |
| `-Layout msi -Mode after-uninstall` after uninstalling (`msiexec /x {C84C2209-…} /qn`, exit 0, 17:19:18) | 17:19:19 | **11 passed, 0 failed**: product gone from `%LOCALAPPDATA%\Programs\CRUCIBLE` and the Start Menu, no service, firewall rule, HKLM key or HKLM uninstall entry; `%LOCALAPPDATA%\CRUCIBLE\data` preserved; report `iq-report-msi-uninstall-signed.txt` |

The temporary test-signing certificate and the private key stay in
`C:\Users\josep\Projects\crucible-build\test-cert\`; nothing was imported into the Windows
certificate stores. Not run: the Windows Sandbox clean-room install/uninstall (Windows Sandbox is
not available on this machine) and any check of the signature as a trusted chain (the certificate is
self-signed). Earlier releases of the day were archived in
`C:\Users\josep\Projects\crucible-release-out-20261222-326f8da` and
`C:\Users\josep\Projects\crucible-release-out-20261222-8c38b61` (superseded), and the releases of
2026-12-21 and 2026-12-18 in `crucible-release-out-20261221` and `crucible-release-out-20261218`.

### 14.5 OQ and PQ executed records, 2026-12-22

Both on the same clean tree (`commit_dirty: false`), without `-IncludeLong`, same machine and toolchain
as §13.4 (rustc 1.99.1, cargo 1.99.1, 16 CPUs, 31.5 GiB RAM, mapping W11-1). They ran on `349a124`,
whose product code is the code of the release build `3026a86` (§14.4): the two commits differ only
in `delivery/RESULTS.md`.

| Qualification | Record | Location | Commit | Suites | Tests | Requirements | Deviations |
| --- | --- | --- | --- | ---: | --- | --- | ---: |
| OQ | `OQ_2026-12-22.json` (632,352 bytes), `OQ_2026-12-22.md` (175,966 bytes), `OQ_2026-12-22_logs\` (13 files, 214,947 bytes) | `C:\Users\josep\Projects\crucible-validation-out` | `349a1242bd297b03f1346a93cfbbc49d28e2b30c` | 13 | 1,294 passed, 0 failed, 65 ignored, 0 skipped, 0 not run, 0 unmapped (1,359 in the inventory) | 82 passed, 0 failed, 1 without a mapped test (`REQ-ENG-3`) | 0 |
| PQ | `PQ_2026-12-22.json` (632,832 bytes), `PQ_2026-12-22.md` (176,061 bytes), `PQ_2026-12-22_logs\` (14 files, 214,096 bytes) | `C:\Users\josep\Projects\crucible-validation-pq-out` | `349a1242bd297b03f1346a93cfbbc49d28e2b30c` | 14 | 1,294 passed, 0 failed, 65 ignored, 0 skipped, 0 not run, 0 unmapped (1,359 in the inventory) | 82 passed, 0 failed, 1 without a mapped test (`REQ-ENG-3`) | 0 |

Per suite: crucible-core 236 passed / 1 ignored, crucible-ledger 45 / 1, crucible-load 83 / 0,
crucible-pipeline 464 / 46 plus its SQLCipher-feature suite 1 / 0,
crucible-engine 229 / 16, crucible-cli 0 / 0, crucible-broker 4 / 1, xtask 16 / 0, crucible-ui-core
17 / 0, crucible-ui 0 / 0, pytest 250 passed, verifier-py vectors ok; the PQ adds the
`python -m crucible_testdata verify` suite. One test more than the record of 2026-12-21 (1,294 against
1,293) and one more in the inventory (1,359 against 1,358): the template test added with D-261
(`a_constant_entry_names_its_union_side_on_the_entry_or_in_the_target`).

An earlier attempt of this same day produced a PQ record with `commit_dirty: true`: the editor's
formatter rewrote `testdata/gen/crucible_testdata/sets/c_massive/target.py` and
`tools/guide/build_guide.py` while the run was in progress (AST-identical formatting, committed in
`326f8da`). The records of that commit (byte-for-byte the same tests) were superseded after the
publication review of §14.6 changed comments and documentation only; they are kept as
`OQ_2026-12-22_326f8da.json` and `PQ_2026-12-22_326f8da.json` beside the current records.

**Note on commit identifiers.** Later on 2026-12-22 the history of `main` was consolidated into
fifteen signed commits, one per logical area (`a8daa6d` carries that tree); the 349 commits of the
development history (14 merges, 2026-12-07 to 2026-12-22) are not part of the delivered repository
and are kept outside it in the preserved bundle
`C:\Users\josep\Projects\crucible-preserved-20261222\crucible-main-full.bundle`. The hashes cited in
this file and inside the validation records (`cdaa53c`, `20a35b5`, `9d53bed`, `de70354`, `f064919`,
`326f8da`) name the pre-consolidation trees on which the runs were taken and resolve in that bundle;
the hashes of the consolidated commits (`8c38b61`, `3026a86`) resolve in this repository. The
release copy `RELEASE_NOTES.md` and the OQ/PQ records keep the hashes they were executed on.

What these records still do not cover: an independent reviewer's sign-off (`OQ_PROTOCOL.md` /
`PQ_PROTOCOL.md`), the clean-room run, the signing of the validation records, the R_rave and
I_inform PQ runs (no reader) and any run on real clinical data. `TEST_INVENTORY.csv` and
`TRACEABILITY_MATRIX.csv` keep their static `to be executed` status by design.

### 14.6 Publication review, 2026-12-22

A read of the package as an outside reviewer would open it found no product defect and ten
presentation defects, all corrected in `8c38b61` (comments, documentation and two removed working
files; no change to behaviour, confirmed by the OQ and PQ records of §14.5 running on the same
product code):

- the internal coordination file and the build checkpoint diary named working sessions and machine
  paths; removed, with every reference to them rewritten (`INSTALL.md`, `delivery/install/wix/`,
  `docs/20`, `docs/19`, source comments);
- `FINAL_REPORT.md` still carried 2026-12-15 figures (1,037 cargo tests, "no MSI has been built");
  rewritten as an accurate pointer to the delivery documents;
- four statements contradicted the delivered system: "the executables are unsigned" (they are
  signed with a test certificate), "until the data-root change lands" (the first start creates the
  data root, qualified by IQ), "there is no installer... no IQ" (`INSTALL.md`, `TRANSPARENCY.md`)
  and "Rave and InForm are profile names only" (`INSTALL.md` §4; the host reads four profiles);
- `RESULTS.md` §5 and §13.2 kept interim wording ("to be measured in the final run", "never
  installed", "unsigned") without saying that §14 supersedes it; both now say so;
- the presentation deck dated the release 2026-12-21 on two slides; corrected to 2026-12-22 and
  the video re-exported;
- `LICENSE` added (copyright notice; no vendor data, no vendor trademarks beyond the product names
  the public documentation uses);
- README: status block, thousands separators, and pointers to the executive summary, the
  interactive guide and the presentation video; version-control text no longer promises a remote;
- `delivery/README.md` and `docs/README.md` added as entry points;
- `IMPLEMENTATION_NOTES.md` keeps the engineering record; two lines that named an assistant session
  were reworded.

The documents outside `docs/` were checked afterwards: 61 markdown files, 48 relative links, none
broken; `tools/check_document_figures.py` reports 0 discrepancies; `cargo fmt --all --check` clean.
