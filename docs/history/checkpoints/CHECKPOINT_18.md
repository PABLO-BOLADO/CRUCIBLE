# CHECKPOINT 18 — the C_massive plan build, the audit-apart invariant, and an honest map of what remains

> The owner's order, item 1 (the harness and the complete runs), continued. The
> three plan-build defects that stopped C_massive before its first gate (D-203,
> D-204, D-205) are fixed and committed with this block, the typed-decision
> mapping of C_massive is now a test of the ordinary suite, and H-262 (the
> interface audited apart from the engine) is enforced by a test instead of a
> comment. **C_massive still does not run to a passing state**: the four-load
> plan, the destination inject, the load-time `DEST_REJECTED` / `HELD` counters
> and the corrective child run `run_3` are not implemented (D-199). No figure of
> that set is claimed.

## 1. What this block changes

| Area | Before | Now |
| --- | --- | --- |
| The plan build of C_massive | Four `AE` codelist entries were pruned and GATE 2 failed on the required `AESER` (D-203); `DM.RFICDAT` was pruned for a `partial = un` the design forbids (D-204); a shared `VS` unit table was not narrowed and the compile refused `VSORRES_SYSBP` (D-205) | The builder completes a codelist text chain with an identity `map_enum` of the study (`close_codelist`), aligns `parse_date.partial` with the field (`adapt_to_field`), and narrows the **effective** `map_enum` for both the value and the unit component (`effective_map_enum`, `bind_enum_table`). GATE 2 accepts the C_massive template |
| The decisions of C_massive | The mapping to the host methods ran only inside the (ignored) full run | `c_decisions_before_plan` / `c_decisions_after_signoff1` are pure functions and `the_decisions_of_c_massive_are_the_typed_decisions_of_the_host` runs in the **ordinary** suite (it reads only the committed `decisions.json`, no `source/`) |
| H-262 (the interface audited apart) | `ui/deny.toml` existed and the split was "checked by inspection" | `crates/xtask/tests/test_262_ui_audited_apart.rs` asserts that the engine's `deny.toml` bans `tokio` (and the socket crates) and that `ui/deny.toml`, in its own workspace, allows `tokio` and bans the socket crates. The decision is now an invariant, not a comment |

## 2. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | **green, 0 failures** (core 344 + ignored long tests, pipeline 338 + 11 ignored, load 71, engine, ledger 69, xtask 4 + the new 2, harness 5 with 3 ignored) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error (the 11 pre-existing `needless_borrow` warnings of `assign_unscheduled` remain) |
| `the_decisions_of_c_massive_are_the_typed_decisions_of_the_host` | **green** in the ordinary suite |
| `the_engine_graph_bans_tokio`, `the_interface_is_a_separate_workspace_with_its_own_policy` | **green** |
| `a_control…`, `b_poor…` (harness) | unchanged and green from the last run; not re-run here because this block does not touch their code paths |

## 3. The C_massive host-run diagnostic (why it is still `#[ignore]`d)

A full run from the host was launched for a diagnostic, in a **debug** build, on
`prj_c-massive`:

- the extract alone did not finish after **about nine minutes of CPU** and one
  gigabyte of resident memory (the `--nocapture` log is at
  `%TEMP%\c_massive_run.log`, the scratch tree at
  `%TEMP%\crucible-engine-host-run-c-massive`); it was stopped before the plan
  build;
- this is a performance fact of an unoptimised build over 16.3 M cells, not a
  correctness finding. A full diagnostic and the long test must run in
  `--release` (or as a `/long` job), exactly as `cargo xtask fixtures` does for
  the slow sets.

The run cannot pass for a **structural** reason too, independent of speed: the
single-load path of the engine produces the package and loads it once, while
C_massive declares four loads, a destination inject, `DEST_REJECTED` = 6 and
`HELD` = 23 at load time, and a corrective child run `run_3` (D-199). That
machinery does not exist yet, so the test keeps its `#[ignore]` with that reason.

## 4. The explicit map of what remains (item by item)

| Item | State | The concrete next step |
| --- | --- | --- |
| **1 · Harness and the three runs** | A_control **21/21**, B_poor **19/19** green. C_massive: plan build fixed, decisions mapped and tested; the run is blocked by D-199 | Implement the load plan (`PackageRequest` filtered by form set + side streams), pass `--inject`, read `DEST_REJECTED`/`HELD` (or `Failed-Parent`) from the load answer, hold the 23 LB item groups from `testdata/C_massive/inject/reject.json`, add the corrective child `run_3`, and compare `readback` (run_2) and `readback_after_run_3` separately |
| **1 · Resident migration (H-253)** | The machinery exists (`migration.set`, `gate45`/`gate55` non-regression, snapshot roots) but no test drives A→B→C on one vault | After C_massive is green, a resident test that copies `V_vault/vault.db` **once**, sets `MIG-A_control` then `MIG-B_poor` then `MIG-C_massive`, and checks `testdata/RESIDENT_EXPECTED.json` step by step (versions 1→2→5→6, per-casebook non-regression hashes, loads counted per migration) |
| **2 · D-169, the independent Auditor 2** | Not started. `verifier-py` verifies lineage, report and vectors; it does **not** re-transform | Add a `crucible_verifier transform` mode that reads A and the plan, applies the operations (its `ops.py` already reproduces them), computes the per-block digests of B and joins the commitment protocol; the artifacts then carry `auditor2_independent = true`. Until then the artifacts say `auditor2_independent = false`, honestly |
| **3 · D-170, the complete cutover and the close act** | The run-level records are **minimal and not schema-valid** against `schemas/{cutover,close_act}.v1.json`; the per-pair `final_row_status`, the two ledgers, the loss/exclusion register and the audit archive are not assembled | Needs the per-pair row-status counters (docs/22 §6.3) that the engine does not track, the host's ledger digests and chain root, the loss register and audit archive of docs/23, and `required_external_signoffs` (a new `[project]` setting, refusing the close while one is missing). The close act must validate against the schema before the first signature |
| **4 · H-259** | Behind the `sqlcipher` feature; the materialization refuses without it; the encrypted path of H-211 was never executed | A scoped `deny.toml` `wrappers` entry for the materialization crate only, `crate-graph` proving no other crate reaches it, then run the encrypted path. Blocked by the build: `rusqlite/bundled-sqlcipher` needs OpenSSL, which the engine graph bans |
| **4 · H-260** | The worker side of the broker queue exists (`crucible-load/src/broker.rs`); there is **no WinHTTP transport** and **no loopback double test** | A `windows-sys` WinHTTP transport behind the broker, and a test-only Python `http.server` with a self-signed certificate under `tests/`, `127.0.0.1` only, serving the documented shapes |
| **4 · H-261** | Some `--dry-run` seams exist; the installer, the TPM KEK, the firewall rules and the ACLs are not implemented behind `KeyProvider`/`HostConfigurator` | Implement all four behind those interfaces with `--dry-run` by default; tests use a software key provider and a temporary directory |
| **4 · H-262** | **Done and tested** (this block) | — |
| **5 · The 41 screens and U1–U38** | The UI is its own workspace with an honest criteria inventory; many of U1–U38 are `NeedsEngineMethod` and several screens (grid, decision queue, sign-offs, load/readback, portfolio, design change) are not implemented | Each screen needs the host method its criterion names; the inventory already names them. The template library, the waves, the batch session, the signed **test** binaries (declared as such) and the Phase 12 delivery package follow the screens |
| **Final** | `main` and `FINAL_REPORT.md` are untouched | Merge this branch into `main` and rewrite `FINAL_REPORT.md` only when the items above are closed |

## 5. Deviations

D-203, D-204 and D-205 (the three plan-build rules of this block) are recorded in
`IMPLEMENTATION_NOTES.md` with their reason and their **conflict to resolve by the
owner**: the C_massive template should declare the `map_enum` tables, the
`partial` parts and one unit table per unit codelist itself, as A_control's does.
No new deviation is introduced by the audit-apart test or by un-ignoring the
typed-decision test.

## 6. Commands

```text
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test -p xtask --test test_262_ui_audited_apart
cargo test -p crucible-engine --test test_run_from_host \
  the_decisions_of_c_massive_are_the_typed_decisions_of_the_host
```
