# CHECKPOINT 14 — the harness and the first complete run from the host (A_control)

> The owner's order, item 1: a harness that walks the whole cycle through the
> host methods (`gate.plan … gate.close`) for A_control, B_poor and C_massive,
> each on a fresh copy of V_vault, compared with the complete `EXPECTED.json`.
> This checkpoint covers the harness itself and **A_control**, which now matches
> its `EXPECTED.json` on every figure the run produces, the snapshot root
> included. B_poor, C_massive and the resident migration are the next blocks.

## 1. The harness

`crates/crucible-engine/tests/test_run_from_host.rs` plays the scripted human
of a set and calls **only** `Host::dispatch`:

```text
project.create → extract.start → run.create → site.register
  → gate.plan → design_change.apply (each approved change) → gate.plan
  → gate.signoff1 → gate.transform → gate.check → gate.rehearse
  → gate.signoff2 → gate.cutover → gate.load → gate.verify
  → gate.report → gate.close
```

`run_set` writes the `[study]` configuration of D-171 (template, rulepack or
its seed, bindings, design, site table, approved design changes, the target
double), copies `V_vault/vault.db` to a scratch target and returns what the
run's state machine recorded. `compare` prints `ok` / `FAIL` / `diff` per figure
against the set's `EXPECTED.json`; `assert_checks` fails the test on any
figure that must match. The three set tests are `#[ignore]`d because their
`source/` directories are regenerated (docs/25 §6.1); the four harness tests
that do not need a set (gate order, machine records, the comparison helper,
the `[study]` section) run by default.

`tools/oracle_diff.py <run scratch root> A_control` runs the test data's own
oracle (read-only) into a temporary directory and diffs the vault it loads
against the vault of a run, table by table. Every difference listed below was
found with it.

## 2. What A_control matches

| Figure | Run | `EXPECTED.json` |
| --- | --- | --- |
| item groups (rows of B) | 201 552 | 201 552 |
| rows held | 0 | 0 |
| events / event dates | 4 008 / 3 754 | 4 008 / 3 754 |
| values read back equal (GATE 4.5 and GATE 5.5) | 1 079 604 | 1 079 604 |
| `READBACK_MISMATCH` | 0 | 0 |
| values derived only in V | 254 | 254 |
| unexplained A→B→V | 0 | 0 |
| casebooks written / before / after | 306 / 20 / 326 | 306 / 20 / 326 |
| casebook version after | 2 | 2 |
| snapshot root before | `5ba37b3f…` | `5ba37b3f…` |
| snapshot root after | `e2ad0080…` | `e2ad0080…` |
| queries carried / not transferable | 388 / 12 | 388 / 12 |
| attribute rows | 1 913 | 1 913 |

The run takes 408 s with `CRUCIBLE_VAULTSIM_PYTHON` set.

## 3. What was implemented to get there

| Area | What it was | What it is now |
| --- | --- | --- |
| GATE 3.2 | `arbitrate(..).is_none()` read as a disagreement, so every run was refused | Agreement is `None`; the gate refuses on `Some(arbitration)` (D-172) |
| The machine | A pair name with an arrow (`AE→AE`) is not a JCS key, so the machine could not be written | `machine::ascii_key` records `AE->AE` (D-175) |
| The enum bindings | GATE 2 compiled the plan with the study-bound tables, GATE 3 without | `plan_bindings.json` next to the plan, merged by every gate that compiles it (D-177) |
| The design change | The double answers the new version as a JSON number; the run recorded an empty version | Read as a number or as a string (D-178) |
| GATE 4.5 | The rehearsal loaded into the production target, and "the casebooks written" were the keys that appeared | The rehearsal loads into a copy (`rehearsal/vault.db`); the written casebooks are the ones the package declares (D-173) |
| B after GATE 3 | Every later gate re-transformed A | `b/outcomes.json` and `b/events.json` are sealed when the auditors agree and read by the later gates; the event table is sealed through a tuple-keyed form (D-174) |
| Side streams | The extract carried counts only; no query, attribute or signature reached the package | `sidestreams/*.csv` in the extract (covered by `extract_hash`) and `sidestreams.rs` carries them onto B with the legacy identity every row holds in its shadow columns; form-level queries are `QUERY_NOT_TRANSFERABLE`, orphans are listed (D-176) |
| Sequences | A repeating level with no declared rule fell back to the natural key; `order_by` sorted by bytes; the event table sorted by the RAW text | One instance per partition for a level the pair does not declare (D-179, D-182); the INTERP type decides the comparison (D-180, D-185); the event date sorts chronologically |
| Provenance | `source_system` was the declared one and `source_id` the extract address | `legacy:<package study>` and the legacy record id; an event carries none (D-181, D-183) |
| Numeric wire text | Always the canonical form of docs/21 §3.1 (`1.000`) | The text as entered for a `cast → decimal`, the canonical integer for a `cast → int`; the format check accepts a number **within** the precision (D-184) |

## 4. Deviations

D-172 … D-185 are in `IMPLEMENTATION_NOTES.md` with their reason. Two of them
record a **conflict between the documentation and the test data** that the
owner has to resolve; the engine follows the test data, which cannot be
modified:

- **D-184** — docs/21 §3.1/§2 say "exactly `scale` decimals", docs/23 §4.1 says
  "within the item's precision" and the three oracles send the text as entered.
- **D-185** — docs/21 §0.6 rule 3 compares TEXT by UTF-8 bytes; the oracle of
  A_control orders `SV.VISITNUM` numerically, which changes the unscheduled
  event sequences of two subjects.

## 5. Verified

| Suite | Result |
| --- | --- |
| `cargo test --workspace` | **green**: core 196, pipeline 334, load 71, engine 74 + 39, ledger 69, xtask 4, harness 5 (3 ignored) |
| `cargo test -p crucible-engine --test test_run_from_host -- --ignored a_control_runs_from_the_host` | **green** in 408 s |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error; two pre-existing warnings in `crucible-core/src/portfolio.rs` |
| `python -m crucible_verifier vectors` | ok (tz 35, ops 155 checked / 59 skipped) |
| `python -m pytest testdata/tests -q` | 142 passed |

## 6. What is **not** done in this block

- **B_poor and C_massive** from the host: their runs need the policies, the
  amendments, the row decisions, `assign_unscheduled`, the load dependencies
  and the corrective child run of their `decisions.json`; none of that is
  implemented (`assign_unscheduled` is declared in docs/21 §0.7 and referenced
  by `events.rs`, but has no implementation).
- **The resident migration** (H-253).
- **Auditor 2** is still the engine's second execution: the artifacts say
  `auditor2_independent = false` (D-169).
- The cutover record and the close act still carry the decision, not the
  project-level evidence (D-170).
