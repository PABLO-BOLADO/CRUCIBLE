# CHECKPOINT 17 — the streaming readback and the decisions of C_massive

> The owner's order, item 1, continued. This block makes the engine able to
> **hold** C_massive (10 818 150 item values) in memory and records every
> scripted decision of that set through the host methods. A_control and B_poor
> are unchanged and re-verified. **C_massive does not run to a passing state
> yet** and no figure of it is claimed: the three-load plan, the destination
> inject and the corrective child run `run_3` are not implemented (D-199).

## 1. What was implemented

| Area | What it was | What it is now |
| --- | --- | --- |
| The readback | `read_extract` loaded every CSV of the destination into a `BTreeMap<String, Vec<BTreeMap<String, String>>>` (about 20 GB for C_massive, on a machine with 13.7 GB free) and `reconcile` walked it | `readback::reconcile_rows` takes an **iterator of rows**; `readback::CsvRows` reads each CSV with a 64 KiB buffer, one record at a time; the differences are capped at 10 000 (the counters are complete); `reconcile` keeps its signature for the tests and delegates (D-201) |
| The rows of B | `load_and_read_back` cloned the carried rows and `sidestreams::Index` cloned every row of B | Both hold **references**: a run of ten million values must not hold two copies of B (D-201) |
| The event table | `fed_by_source` was not sealed, so the did-not-occur rule could not survive GATE 3 | `SealedEvents` carries it (seal and unseal) |
| The events that did not occur | Only the declarations listed row by row | `plan.declare` accepts `did_not_occur_rule`: every scheduled event of the design, in design order, that has no instance for the subject is declared `did_not_occur`, with reason `after_dropout` after the subject's last occurred event and `otherwise` before it |
| A policy that names several sites | `Scope` had one `site` | `Scope.sites` and `date_rule` accept either; `event_date` accepts one input or one per dataset |
| The decisions of C_massive | The harness read the `decisions.json` shape of B_poor (typed sections) | The harness reads the **array of decisions** of C_massive (`kind` per entry): the 9-site date policy, the `assign_unscheduled` amendment, the two corrected rows, the did-not-occur rule and the `DM.AGE` column decision |

## 2. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | green (core 196, pipeline 338 + 11 ignored, load 71, engine 74 + 39, ledger 69, xtask 4, harness 5 with 3 ignored) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error (the 11 pipeline warnings are the pre-existing `needless_borrow` of `assign_unscheduled`) |
| `python -m crucible_verifier vectors` | ok |
| `python -m pytest testdata/tests -q` | 142 passed |
| `a_control_runs_from_the_host_and_matches_its_expected` | see the verification of this block |
| `b_poor_runs_from_the_host_and_matches_its_expected` | **green, 19/19 figures, 35.8 s** |

## 3. The figures of B_poor (unchanged, one more check)

| Figure | Run | `EXPECTED.json` |
| --- | --- | --- |
| item groups of the package | 10 284 | 10 284 |
| rows held | 0 | 0 |
| events occurred / did not occur | 562 / 20 | 562 / 20 |
| event dates of B | 512 | 512 |
| values read back equal (GATE 4.5 and 5.5) | 92 462 | 92 462 |
| `READBACK_MISMATCH` | 0 | 0 |
| values only in V | 7 740 | 7 740 |
| `RULE_EFFECT` | 515 | 515 |
| unexplained A→B→V | 0 | 0 |
| casebooks written / before / after | 48 / 20 / 68 | 48 / 20 / 68 |
| casebook version after | 4 | 4 |
| queries carried / not transferable | 107 / 13 | 107 / 13 |
| attribute rows | 99 | 99 |

## 4. Deviations

D-199…D-202 are in `IMPLEMENTATION_NOTES.md`:

- **D-199** — what C_massive declares at load time that the engine does not
  have: three loads, a destination inject, `DEST_REJECTED`, `HELD`
  (`PARENT_NOT_LOADED`) and the corrective child run `run_3`. The harness test
  stays `#[ignore]` with that reason; `DEST_REJECTED` and `HELD` are **not**
  compared for any set, because the machine writes no such counter.
- **D-200** — what C_massive declares that the harness does not compare (the
  attribute figure is `null`, `only_in_v` is an object, `casebooks_before` is
  `casebooks_preexisting_unchanged`, the event dates are in the package).
- **D-201** — the streaming readback.
- **D-202** — **conflict to resolve by the owner:** A_control counts a value
  the target computed that B did not send as `only_in_v` (254, `RULE_EFFECT =
  0`); B_poor counts it as a `RULE_EFFECT` (515 = 3 changed + 512 computed).
  The engine reports both counters and the harness composes them the way each
  oracle does.

## 5. What is **not** done

- **C_massive from the host**: the load plan (L1/L2/L3), the destination
  inject, the load-time `DEST_REJECTED` / `PARENT_NOT_LOADED` counters and the
  corrective child run `run_3` (D-199). `readback_after_run_3` is not compared.
- The load plan and exclusion register of B_poor (`DEP-LB-VS`, the corrective
  child run), and the **resident migration** (H-253).
- D-169 (Auditor 2 independent), D-170 (the complete cutover record and the
  close act), H-259…H-262, the 41 UI screens, the rulepack draft, the template
  library, waves, batch session, signed test binaries, the Phase 12 delivery
  package, the merge into `main` and `FINAL_REPORT.md`.
