# CHECKPOINT 19 — C_massive runs from the host

> The owner's order, block 19: make C_massive run from the host and match
> `testdata/C_massive/EXPECTED.json`, without touching `testdata/` and without
> relaxing a single check. **The test is green**: `run_2` matches all twenty of its
> figures and `run_3` all seven of its own (§5). The block implemented the load
> layer the set needs (a typed load plan, the destination inject, the
> `DEST_REJECTED`/`HELD` counters, a typed `LoadDependency`, the corrective child
> run and `run.supersede`) and fixed **eleven** defects the real run exposed (§2, D-207…D-222).
> `A_control` stays green (23/23). `B_poor` matches every figure but one, and the
> figure it misses is a disagreement between the sets themselves, recorded in
> §6 and in D-216 — nothing was bent to hide it.

## 1. What was implemented (steps 1–5 of the order)

| Step | What it is now |
| --- | --- |
| 1 · Load plan | `LoadPlan`/`LoadSpec` (typed, `crucible-pipeline::decisions`) declared through `plan.declare`. `PackageFilter` + `package::write_package_with_filter` restrict a package to a load's **forms**, its **events**, its **side streams** and the rows the load sends or excludes. `run_2` loads **L1** (events + DM + VS, with the inject), **L2** (LB + AE + CM) and **L3** (queries + attributes) |
| 2 · Destination inject | `load-package … --inject <file>` is passed to the production load of a run that declares one. The engine reads the inject's `reject` list and matches it to the **form key** of every row (`site \| subject \| event_group \| event_group_seq \| event \| form \| form_seq`) |
| 3 · Counters | `DEST_REJECTED` = the `Form → Failed` count of the loads; `HELD` = the rows a `LoadDependency` holds (`PARENT_NOT_LOADED`). Both are written to the GATE 4.5 and 5.5 artifacts and **compared for every set** (0/0 for `A_control` and `B_poor`). Pending rows are excluded from the reconciliation, so they are never `missing_in_v` |
| 4 · Typed `LOAD_DEPENDENCY` | `Decisions.load_dependencies` (`LoadDependency`/`Dependent`/`DependsOn`) with the selectors `item`, `value`, `exclude_event_group`. No prose: the dependency holds the post-baseline `LBTESTCD = CREAT` `LB` item groups of a rejected subject |
| 5 · Corrective child run | `run.create --parent-run` creates `run_3`; a corrective load (`LoadSpec.corrective`) sends exactly the rows the parent rejected or held and never passes the inject to the destination. `run.supersede` marks the parent `SUPERSEDED`. `readback` (run_2) and `readback_after_run_3` are compared separately |

## 2. The eleven defects the real run exposed

Ten of them are the engine's, and D-222 is the engine's too: it only surfaced
once `run_2` had closed and its corrective child began. D-221 is a defect of the
**tests**, found by running the workspace suite in an ordinary, unelevated shell.
None was worked around.

| Id | What was wrong | Effect on the run |
| --- | --- | --- |
| **D-207/D-210** | `normalize_unit` did not rewrite the **unit** of a converted item | `VS.WEIGHT` (`LB → kg`) could never reach B: all 61 212 `VS` rows held |
| **D-208** | `month_of` knew only the locale spellings of a month table, not the format token (`MON`) | every date of the `DM`/`AE`/`CM`/`VS` pairs failed: 103 443 rows held |
| **D-209** | a field a **rule of the design** writes was neither `derived` nor skipped, and a `NO_INFORMATION` column was still a mapping target | the automatic assignment **crossed** `DM.AGE`/`DM.ETHOTH`; 214 `DM` rows failed with `TYPE_MISMATCH` |
| **D-211** | a text operation was dropped when the **column** held no text, ignoring the **item's** type | `LBORRES` kept an empty chain and was never a candidate |
| **D-219** | a chain made only of `null_map` was refused ("a mapping without operations does not compile") | `LBORRES` was pruned: 1 101 787 `LB` values and 12 480 `LBLOC` values never reached B (readback 9 705 857 of 10 817 901) |
| **D-212** | a load that names only side streams also carried **every form** | `L3` reloaded 1 217 753 `ALREADY_EXISTS` rows **and the 6 `VS` forms the inject had rejected**, so the rehearsal never read back clean (`6 unexpected`) |
| **D-213** | `assign_unscheduled` asked only `fed_groups`, so a legacy visit code the design has no group for (`W14`, `W22`, …) was never a candidate, and a row already naming `UNS` never joined its instance | 25 + 25 `Orphaned EVENT_NOT_FOUND` per load; only 10 of the 35 `UNS` instances were created |
| **D-214** | "post-baseline" was an inequality with one name (`BL`), not a position in the design's order | the screening `CREAT` group was held too: `HELD` 29 instead of 23 |
| **D-215/D-218** | a query needed a **non-empty value** in B, and needed a row of B to place its target | 3 347 threads counted orphaned: `queries carried` 6 211 instead of 9 558 |
| **D-217** | GATE 5.5 **cloned** each pair's cells of V before closing the lineage | 10.8 M cells → 17 GB; the run died silently at `LOADED` twice. The clone is gone; the closure itself still materialized every cell (corrected in block 20b, `CHECKPOINT_20b.md` §3) |
| **D-222** | a corrective load was denied the casebooks its parent created, so `run_3`'s six corrected casebooks counted as "not written" and the hash guard refused the run | `run_3` failed at GATE 4.5 with `6 casebooks the run did not write changed their hash`, twice, only after both its loads had succeeded |

And one defect of the **tests**, not of the engine:

| Id | What was wrong | Effect |
| --- | --- | --- |
| **D-221** | three named-pipe tests created their server pipe with the production ACL `D:P(A;;GA;;;S-1-5-32-544)` | they pass only from an **elevated** shell; unelevated, the Administrators group is deny-only and the client reported `Io` where the test asserts `Crypto`. Pre-existing — it reproduces on the pristine commit. The tests now name the SID of the test process; the production ACL is untouched |

With all of them, the package carries exactly what the set declares. Measured on
the package of `run_2` (`package/prod`), load by load:

| Load | Files |
| --- | --- |
| `L1` | `events.csv` **69 586** rows (61 212 scheduled + 4 788 did-not-occur), `DM.csv` 6 000, `VS.csv` **61 212** |
| `L2` | `LB.csv` **1 114 273**, `AE.csv` 14 950, `CM.csv` 21 330 |
| `L3` | `attributes.csv` **149 961**, `queries.csv` **26 530** |

1 217 788 item groups in all; 61 247 of the 64 798 occurred instances carry a
date (the 3 551 `LOGS` instances do not), and 9 558 of the 26 530 query messages
are threads the parent run carries.

## 3. The rehearsal reads back clean

`gate.rehearse` (GATE 4.5) refuses the run when the rehearsal does not close.
It now closes: `0 mismatches, 0 missing, 0 unexpected`, with the six rejected
forms counted `DEST_REJECTED` and the 23 dependent `LB` item groups `HELD`, and
both excluded from the comparison until `run_3` sends them.

## 4. The corrective child run

`run_3` is created with `run.create --parent-run` and supersedes `run_2` with
`run.supersede`. Its load plan carries one corrective load (`L4`) that sends
exactly the rows the parent rejected or held — the 6 `VS` forms and the 23 `LB`
item groups — and it puts the parent's inject into the plan only to name them; the
file is never passed to the destination. `readback` (the state after `run_2`) and
`readback_after_run_3` are compared separately, which is what `EXPECTED.json`
asks for with its two `final_row_status` maps.

## 5. The real figures — `run_2` in `--release`

| Figure | Run | `EXPECTED.json` |
| --- | --- | --- |
| GATE 3 · rows held | **0** | 0 ✔ |
| GATE 4 · item groups of the package | **1 217 788** | 1 217 788 ✔ |
| GATE 4 · events occurred (total) | **64 798** | 64 798 (61 212 + 3 551 + 35) ✔ |
| GATE 4 · events of the log forms | **3 551** | 3 551 ✔ |
| GATE 4 · events of the unscheduled instances | **35** | 35 ✔ |
| GATE 4 · events did not occur | **4 788** | 4 788 ✔ |
| GATE 4 · event dates | **61 247** | 61 247 ✔ |
| GATE 4.5 · values read back equal | **10 817 901** | 10 817 901 ✔ |
| GATE 4.5 · `READBACK_MISMATCH` | **0** | 0 ✔ |
| GATE 5.5 · values read back equal | **10 817 901** | 10 817 901 ✔ |
| GATE 5.5 · `READBACK_MISMATCH` | **0** | 0 ✔ |
| GATE 5.5 · unexplained A→B→V | **0** | 0 ✔ |
| GATE 5.5 · `RULE_EFFECT` | **67 206** | 67 206 ✔ |
| GATE 5.5 · `DEST_REJECTED` | **6** | 6 ✔ |
| GATE 5.5 · `HELD` | **23** | 23 ✔ |
| casebooks written / before / version after | **6 000 / 20 / "2"** | 6 000 / 20 / "2" ✔ |
| queries carried | **9 558** | 9 558 ✔ |
| queries not transferable | **312** | 312 ✔ |

All twenty figures of `run_2` match; no check was relaxed and no expected value
was changed. `run_2` takes **68 minutes** wall clock (22:35 → 23:43).

> **Corrected in block 20b.** The "peaks at ≈4.5 GB RSS" this section used to
> state was **not the peak of the run**: it was the working set observed at one
> moment after D-217. Measured afterwards, GATE 5.5 of `run_2` reserved
> **≈29 GB of private memory** (the commit charge, not the RSS), because the
> closure materialized every cell of A, of B and of V in maps and in a vector of
> leaves before hashing them. Block 20b streams the closure and stores the
> cells of V compactly; the measured peak per gate is in `CHECKPOINT_20b.md`
> §3. The figure in the D-217 row of §3 has the same defect and is corrected
> there too.

## 5.1 The real figures — `run_3` in `--release`

The corrective child run, compared with `readback_after_run_3`.

| Figure | Run | `EXPECTED.json` |
| --- | --- | --- |
| GATE 4.5 · values read back equal | **10 818 150** | 10 818 150 ✔ |
| GATE 4.5 · `READBACK_MISMATCH` | **0** | 0 ✔ |
| GATE 5.5 · values read back equal | **10 818 150** | 10 818 150 ✔ |
| GATE 5.5 · `READBACK_MISMATCH` | **0** | 0 ✔ |
| GATE 5.5 · `RULE_EFFECT` | **67 212** | 67 212 ✔ |
| GATE 5.5 · `DEST_REJECTED` | **0** | 0 ✔ |
| GATE 5.5 · `HELD` | **0** | 0 ✔ |

The delta against `run_2` is exactly the 249 pending values: `10 817 901 + 249 =
10 818 150`, and `RULE_EFFECT` grows by the six the target computed
(`67 206 + 6 = 67 212`). No `DEST_REJECTED` and no `HELD` survives the corrective
load — the six `VS` forms and the 23 `LB` item groups are all in the destination
and the parent run is `SUPERSEDED`.

The whole test — extract, `run_2`, `run_3` — takes **9 790 s (2 h 43 min)** and
ends with `test result: ok. 1 passed`.

## 6. B_poor: one figure disagrees, and it is the sets that disagree

`B_poor` matches 20 of its 21 figures. The one that differs is `GATE 4 · event
dates`: the engine reports **514**, `EXPECTED.json` declares **512**.

The engine counts every **occurred instance the package writes that carries a
date** — scheduled events and the unscheduled instances `assign_unscheduled`
opened alike. That is exactly `docs/10` §0.3 for XP-301 ("event dates sent:
61 212 + 35 = 61 247") and exactly what C_massive's generator writes
(`"event_dates": M.N_OCCURRED + n_uns`). B_poor's generator writes
`sum(1 for r in st.rows["SV"] if r.outcome == "LOADED")` instead — a proxy over
its own `SV` rows, which cannot see an unscheduled instance whose only rows are
local-lab rows. B_poor has two of them (`XP301-002-8005`, `XP301-002-8009`), and
its own package's `events.csv` holds **514** occurred instances with a date.

**Not fixed, by design.** One of the two figures must be wrong, and the harness
compares all three sets against one counter. The engine follows the
specification and C_massive. The decision belongs to the owner of `testdata/`
(D-216): make `B_poor/EXPECTED.json`'s `lineage.b_event_dates` count occurred
instances with a date (514), as `A_control`'s and `C_massive`'s do.
`testdata/` was not touched, as the order requires.

## 7. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | **green, 0 failures** |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error |
| `a_control_runs_from_the_host_and_matches_its_expected` (**release**) | **23/23 green** |
| `b_poor_runs_from_the_host_and_matches_its_expected` (**release**) | **20/21**; the one difference is §6 |
| `c_massive_runs_from_the_host_and_matches_its_expected` (**release**) | **green**: `run_2` 20/20 (§5) and `run_3` 7/7 (§5.1), 9 790 s |
| `the_decisions_of_c_massive_are_the_typed_decisions_of_the_host` | green (ordinary suite) |

The three `*_runs_from_the_host` tests stay `#[ignore]`d: each needs
`testdata/<set>/source/`, which is regenerated by `cargo xtask fixtures` and is
not committed (`docs/25` §6.1).

## 8. Not done

- The **resident migration** (H-253), D-169 (independent Auditor 2), D-170 (the
  complete cutover and close act), H-259…H-261, the 41 UI screens and the Phase 12
  delivery package. `FINAL_REPORT.md` is untouched until those close.

## 9. Commands

```text
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --release -p crucible-engine --test test_run_from_host a_control_runs_from_the_host -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host b_poor_runs_from_the_host -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host c_massive_runs_from_the_host -- --ignored --nocapture
```
