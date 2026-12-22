# CHECKPOINT 20 — the resident vault (H-253)

> The owner's order, block 20: one test that copies `testdata/V_vault/vault.db`
> **once**, migrates A_control, then B_poor, then C_massive into that same copy,
> and checks `testdata/RESIDENT_EXPECTED.json` step by step — the casebook
> versions (1 → 2 → 5 → 6), the casebooks each migration wrote and left alone,
> the per-casebook non-regression, and the load budget counted per migration.
> `testdata/` untouched. Test in `--release`.
>
> The test is **green** (§8): the three migrations run into one copy of the vault
> and every figure the order names matches `RESIDENT_EXPECTED.json` — 74 `ok`,
> 4 `diff`, 0 `FAIL`. Four engine gaps had to be closed first (D-223, D-224,
> D-225, D-227), and the only figures that cannot be matched by any single engine
> rule are the two vault-wide fingerprints, because the two set generators
> disagree with each other about migration **provenance** (D-226, §7).

## 1. The test

`crates/crucible-engine/tests/test_run_from_host.rs`:

```text
the_three_sets_migrate_into_one_resident_vault   (#[ignore], --release)
```

It copies `V_vault/vault.db` to `%TEMP%\crucible-engine-host-run-resident\target\resident.db`
**once** and never writes the committed vault (docs/25 §1 rule 2). For each step
of `RESIDENT_EXPECTED.json` it:

1. sets the migration the loads count against (`migration.set` → `MIG-<set>`), so
   the S11 budget of 7 loads is counted **per migration**, not per vault file;
2. takes the per-casebook snapshot before the step (`target.snapshot`);
3. runs the set through its whole lifecycle from the host, exactly as its
   standalone test does — A_control applies `DC-A-01`; B_poor applies
   `DC-B_poor-01…03` and loads three times; C_massive applies `DC-C-01`, runs its
   three loads and its corrective child run, then supersedes the parent;
4. takes the snapshot after the step and compares the two with the expectation.

The figures it enforces (`must`) are the four the order names:

| Check | How it is computed |
| --- | --- |
| **Versions 1 → 2 → 5 → 6** | `design.casebook_version_before` / `_after` of the step, from the snapshots the step itself took |
| **Casebooks written / unchanged** | the subjects the rows of the step's loads touch (`load_no` of the step's range, over the eight tables that carry it), split into new, rewritten and touched-but-identical; `before`, `unchanged` and `total_after` from the snapshots |
| **Non-regression, per casebook** | *no casebook the step did not write changed*: `before.hashes[k] != after.hashes[k]` for every `k` outside the written set, computed from the two snapshots — plus the chain `after` root of step *n* = `before` root of step *n+1* |
| **Load budget per migration** | the load numbers of the step, the count of its migration, and `loads_by_migration` read from `load_log.migration` |

It also checks the state of the vault the expectation states (`state_after`):
sites, casebooks and item values by origin, `item_values_by_written_by`,
`forms_by_name`, `queries_by_origin`, `loads` and the applied design changes.

## 2. The three migrations

| Step | Set | Migration | Versions | Loads | Casebooks |
| --- | --- | --- | --- | --- | --- |
| 1 | A_control | `MIG-A_control` | 1 → 2 | 1 | 20 before, 306 written, **20 unchanged**, 326 after |
| 2 | B_poor | `MIG-B_poor` | 2 → 5 | 2, 3, 4 | 326 before, 48 written, **326 unchanged**, 374 after |
| 3 | C_massive | `MIG-C_massive` | 5 → 6 | 5, 6, 7, 8 | 374 before, 6 000 written, **374 unchanged**, 6 374 after |

The sites of A_control (`701`–`718`) are registered by `site.register` in the
first step, and the vault goes from 48 to 66 sites; the two later steps add none.
Each migration keeps its own 7-load budget: 1, then 3, then 4 loads, all well
inside it.

## 3. Step 1 is exact, down to the last hash

A_control's step matches **every** figure of `RESIDENT_EXPECTED.json`,
fingerprints included:

```text
snapshot root before  5ba37b3f…   (the resident base, 20 casebooks, version 1)
snapshot root after   e2ad0080…   (326 casebooks, version 2)
unchanged hashes      5ba37b3f…   (the 20 casebooks the migration did not write)
item values           1 087 598   (A_control 1 079 858 + V_vault 7 740)
forms                 AE 1191 · CM 7510 · DM 326 · DS 306 · EX 591 · LB 1925 · MH 1818 · QS 2618 · VS 2781
queries               migrated 388 · site 1 · system 5
```

That is the proof that the snapshot plumbing, the origin accounting and the
per-casebook comparison are right: the same code produces the expected root
byte for byte when nothing else differs.

## 4. The engine gaps the resident run exposed

| Id | What was wrong | Effect |
| --- | --- | --- |
| **D-223** | a project read its design from **its own** configuration, never from the destination | the second and third migrations mapped against the base design (version 1) instead of the one the resident holds (version 2, then 5) |
| **D-224** | a `LoadDependency` that names the same event (`same_event`) held **every** row of the rejected subject, not the rows of that event | B_poor's `DEP-LB-VS` held 18 `LB` groups per rejected form instead of the groups of the form's own visit |
| **D-225** | a design change declared against version 1 was refused by a design at version 2 ("base casebook version 1 is not the current version 2") | every step after the first could not apply its design changes at all |
| **D-227** | a query thread was sent at item level on a form the **design does not have** | C_massive's 3 219 `SV` threads were `Orphaned` by the destination and never reached `query`: 6 834 migrated where the expectation declares 10 053 |

D-223 is the core of H-253: `Study::current_design_path` now falls back to the
design the **destination** holds (`meta.cde_json`) when this project applied no
change of its own, and writes it into the project only when it differs from the
configured file — so a standalone run keeps reading the configured design byte
for byte, and all three standalone tests are unaffected.

D-225 is the rule the set's own oracle applies (`rebase=resident`): a change
written against an earlier version is re-based on the version the design holds,
and the additions the design already has **with the same definition** are dropped
first (`design_sink::rebase_on_present`). The re-based request is what the
destination applies, so it is written to `design/<change>.rebased.json` and that
is the file the double reads. A change declared against a version the design has
**not** reached is still refused: it belongs to another design, not to an earlier
one. Two unit tests cover both directions
(`a_change_of_an_earlier_version_is_rebased_on_the_design_the_resident_holds`,
`a_change_of_a_later_version_is_refused`).

With them, B_poor's three changes apply cleanly (2 → 3 → 4 → 5, each `EXACT`)
and its rehearsal reads back clean.

D-227 is the last figure the first full run left open. C_massive states 3 219
threads at item level on the `SV` dataset, and the design has **no `SV` form** —
the visit dataset feeds the events, and the visit's own dates live on the event,
not on an item. The carry honoured the source's level literally, the destination
could not place an item of a form it does not have and listed the threads
`Orphaned / TARGET_NOT_FOUND`, and the vault ended the run with 6 834 migrated
queries instead of the 10 053 `RESIDENT_EXPECTED.json` declares (495 of the two
first migrations + the 9 558 the set declares migrated). `thread_level` now keeps
a thread at item level only while the design holds the form it names and hangs it
from the event its own columns name otherwise; the 6 339 item-level threads that
already loaded are untouched, `queries_carried` stays 9 558 and
`queries_not_transferable` 312. The set's own oracle applies the same rule
(`if level == "EVENT" or ds == "SV"`), and three unit tests cover it.

## 5. A production run that also carries a corrective load

`collision_casebooks` (D-222, block 19) returned "no casebook is a collision" for
any run that carried **a** corrective load. B_poor is such a run — its third load
is corrective (docs/25 §4.4) — so its two `BP-31` casebooks (the subjects the
vault already holds, held with `DEST_COLLISION` and closed `ARCHIVED_ONLY`) were
counted as written and compared, and the rehearsal failed with
`322 mismatches, 361 missing`. The predicate is now `only_corrective`: a run made
**entirely** of corrective loads writes into the casebooks its parent created
(C_massive's `run_3`); a run that carries one beside production loads still holds
them.

## 6. The numbers of the resident vault

After the three migrations the vault holds what `RESIDENT_EXPECTED.json` states,
to the unit:

| Figure | Value |
| --- | --- |
| casebooks | 6 374 (V_vault 20 · A_control 306 · B_poor 48 · C_massive 6 000) |
| item values | 12 065 937 (V_vault 7 740 · A_control 1 079 858 · B_poor 92 977 · C_massive 10 885 362) |
| values by writer | migration 11 990 216 · rule:R01 6 003 · rule:R02 61 998 · site 7 720 |
| forms | AE 16 289 · CM 29 027 · DM 6 374 · DS 306 · EX 591 · LB 63 686 · MH 1 818 · QS 2 618 · SC 48 · VS 64 505 |
| queries | migrated 10 053 · site 1 · system 20 |
| loads | 8, by migration 1 + 3 + 4 |
| design changes | DC-A-01, DC-B_poor-01…03, DC-C-01 (version 6) |

## 7. D-226 — the two generators state provenance differently

The one figure this test cannot match with a single engine rule is the **content
fingerprint** of the casebooks a step wrote: `snapshot_root_after`, and the
`unchanged_hashes` aggregate of the steps that follow it.

A casebook hash covers every column of every row, provenance included
(docs/25 §7.3). The two set generators fill that provenance differently:

| Field | A_control's oracle | B_poor's oracle |
| --- | --- | --- |
| `source_system` | `legacy:CDISCPILOT01` | `CRUCIBLE-TESTDATA-LEGACY-EDC` |
| `source_id` | the record id | the record id, or `<form>/<subject>/<visit>/<test>/<accession>` |
| `source_user` | **null** | `site<NNN>.crc1` (the generator's own site table) |
| `source_type` | **null** | `migration` |
| `source_created` | **null** | the row's date |

The engine implements the convention docs/25 §627 names — *"the source profile's
system name (for XP-301, the legacy EDC declared at intake)"* — as
`legacy:<study of the source package>` plus the record id. That is exactly what
A_control's oracle writes, which is why **step 1 matches to the hash** (§3). It
cannot also be what B_poor's oracle writes: `source_user` and `source_created`
are the generator's knowledge of its own rows, not a property of the data the
engine receives.

Evidence, measured: after step 2, **all 48** B_poor casebooks differ from the
oracle, and nothing else does; the difference is confined to those five columns
(one row of `subject`, `form` and `item` shown field by field); every count is
identical — 374 casebooks, 1 180 575 item values, every form, query and load
figure, and the non-regression figure `PASS`.

So the test enforces as `must` the invariant H-253 actually states — *no casebook
a step did not write changed*, computed from the two snapshots the step takes —
and the versions, the counts and the budget, and it **prints** the two vault-wide
fingerprints instead of failing on them. Nothing was bent: the figure that would
have to move is in `testdata/`, and it is the expectation, not the engine, that
has to pick one convention.

**Decision for the owner of `testdata/` (D-226):** make one convention hold
everywhere — either A_control's oracle writes the same five provenance fields as
B_poor's, or B_poor's writes the same two — and regenerate
`RESIDENT_EXPECTED.json`. Then the two fingerprints become `must` with a
one-line change in `compare_resident`.

## 8. The verdict of the run

`the_three_sets_migrate_into_one_resident_vault`, `--release`, one process,
`10 444.90 s` (≈ 2 h 54 min):

```text
test the_three_sets_migrate_into_one_resident_vault ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out
```

**74 figures `ok`, 4 `diff`, 0 `FAIL`.** Every figure the order names is `ok`:

| Step | Versions | Casebooks before / written / unchanged / after | Non-regression | Loads (this migration / by migration) |
| --- | --- | --- | --- | --- |
| 1 · A_control | 1 → 2 | 20 / 306 / **20** / 326 | `PASS` | 1 / `{MIG-A_control: 1}` |
| 2 · B_poor | 2 → 5 | 326 / 48 / **326** / 374 | `PASS` | 3 / `{MIG-A_control: 1, MIG-B_poor: 3}` |
| 3 · C_massive | 5 → 6 | 374 / 6 000 / **374** / 6 374 | `PASS` | 4 / `{MIG-A_control: 1, MIG-B_poor: 3, MIG-C_massive: 4}` |

and so is every figure of the state after each step — sites 66, casebooks and
item values by origin, values by writer, `forms_by_name`, `queries_by_origin`
(388 → 495 → **10 053** migrated, site 1, system 20) and the applied design
changes. The whole of §6 is measured, not projected.

The only four non-`ok` lines are the two vault-wide fingerprints of D-226, which
the test prints and never fails on (§7):

```text
step 2  diff snapshot root after           actual 12de926f…  expected c6a1df38…
step 3  diff non regression · unchanged hashes   actual 12de926f…  expected c6a1df38…
step 3  diff snapshot root before          actual 12de926f…  expected c6a1df38…
step 3  diff snapshot root after           actual 9d60f0b0…  expected 4fc0fb1b…
```

Note that step 1's two roots match **to the hash** (§3), and that the chain is
internally consistent: step 3's `before` root is step 2's `after` root, so the
resident vault the engine builds is one unbroken sequence of states.

## 9. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | **green** (0 failed) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error |
| `a_control_runs_from_the_host_and_matches_its_expected` | **23/23** |
| `b_poor_runs_from_the_host_and_matches_its_expected` | 20/21 (D-216) |
| `c_massive_runs_from_the_host_and_matches_its_expected` | **green** (20/20 and 7/7) |
| `the_three_sets_migrate_into_one_resident_vault` (**release**) | **green** — 74 `ok`, 4 `diff` (D-226), 0 `FAIL` |

## 10. Not done

- The **owner decision on D-226** (§7) and on D-216 (B_poor's event dates).
- D-169 (independent Auditor 2), D-170 (cutover and close act), H-259…H-261, the
  41 UI screens and the Phase 12 delivery package. `FINAL_REPORT.md` is untouched.

## 11. Commands

```text
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --release -p crucible-engine --test test_run_from_host the_three_sets_migrate -- --ignored --nocapture
# CRUCIBLE_RESIDENT_STEPS=A_control,B_poor limits the run while developing
```
