# CHECKPOINT — Phase 2: project, run and GATE 1

> Checkpoint of docs/15 §2.3 for Phase 2: **"Project and run created; extract +
> index + profile + pre-classification + coverage of A with verified totality."**
> Verdict: **met**. Everything below was executed on this machine; nothing is
> reported that was not run.

---

## 1. What was built

| Milestone | Commit | What it delivers |
| --- | --- | --- |
| 2a | `f5fae7a` | The in-house Parquet subset writer and reader (`crucible.parquet_layout.v1`), its golden vector and the pyarrow cross-check |
| 2b | `6f0538b` | The source adapters of GATE 1: SAS XPORT v5, CDISC ODM 1.3.2, CSV, SQLite, Parquet; the `generic_odm` profile with its package declaration, side streams and record-set check; the source-type → RAW-type table with 25 vectors |
| 2c | `2b2ea39` | GATE 1 itself: two-phase extract (sorted runs, k-way merge), snapshot, cell index, keymaps, packed coverage, pre-classification, profile tables, extract manifest, verifier |
| 2d | `71c29ea` | The engine host's Phase 2 methods and the CLI: `project.create`, `project.get`, `extract.start`, `run.create`, `run.list`, `contract.snapshot`, `goto`, GATE 0 at project and run scope, `run.lock` |
| 2e | this file | The checkpoint report |

Phase 2 of docs/15 §2, requirement by requirement:

| Requirement (docs/15 §2, Phase 2) | Where | Status |
| --- | --- | --- |
| `project create`, project-level GATE 0 before the first `extract`, `run new` (docs/22 §1–§2, H-178) | `crates/crucible-engine/src/{project,run,host,preflight}.rs`, `crates/crucible-cli/src/main.rs` | Implemented |
| GATE 1 in two phases (encrypted sorted runs in `tmp\` + k-way merge) with a disk-space assertion (H-126) | `crates/crucible-pipeline/src/extract/{run,mod}.rs`, GATE 0 #14 | Implemented; the runs are **not** encrypted (Q-29, `age` is not available offline) and the manifest says so (`unencrypted = true`) |
| Sources Parquet, CSV and SQLite | `crates/crucible-pipeline/src/source/{parquet,csv_export,sqlite}.rs` | Implemented and unit-tested |
| Source adapters SAS XPT v5 and CDISC ODM 1.3.2, source profile `generic_odm` (docs/04 §1.8) | `crates/crucible-pipeline/src/source/{sas,odm,profile}.rs` | Implemented |
| Side streams of docs/04 §1.9 captured (counts only in the MVP) | `GenericOdmSource::side_streams`, `SideStreamManifest` | Implemented |
| Index, profile, pre-classification (not tranches, H-08), coverage of A | `crates/crucible-pipeline/src/extract/{blocks,profile,mod}.rs` | Implemented |
| Sources are **project-scoped** (H-177); runs are created on top of an extract | `extract.start`, `run.create` | Implemented |

---

## 2. How to reproduce

```text
cargo xtask ci
```

with `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc` and, for the pyarrow
cross-check, `CRUCIBLE_PYARROW_PYTHON` pointing at an interpreter with pyarrow.

Result of the last full run:

```text
[PASS] fmt: cargo fmt --check is clean
[PASS] clippy: cargo clippy -D warnings is clean
[PASS] deny: cargo-deny is not installed; the bans were checked in house: 98 packages checked against deny.toml
[PASS] crate-graph: 7 crates, every edge allowed by docs/01 section 2
[PASS] tests: 466 tests passed
[PASS] vectors(rust): tests/vectors/*.jsonl are green in Rust
[SKIP] vectors(verifier-py): verifier-py is Phase 5 (docs/15 section 2)
[PASS] canary: test 59: no canary in logs, events, errors or panics
[SKIP] pdfa: no PDF/A report exists before Phase 5 and veraPDF is not vendored (I10, docs/17)
[PASS] value-display-lint: the value types have no Display and no Serialize, and are absent from the log path
[PASS] parquet-pyarrow: pyarrow reads the in-house writer's files with the expected values
[PASS] fixtures: test 80, GATE 1 and the host's extract over the B_poor, A_control and C_massive sources are green
[PASS] hashes: Cargo.lock and rust-toolchain.toml match ci/toolchain.lock
cargo xtask ci: OK
```

The two SKIPs are declared, with their reason, by the step itself.

The `fixtures` step runs the tests that need a regenerated `source/` directory
(docs/25 §6.1):

```text
cargo test -p crucible-pipeline --test test_80_source_adapter --test test_gate1_b_poor --test test_80_pending_sets -- --ignored
cargo test -p crucible-engine --test test_extract_host -- --ignored
```

| Target | Tests | Time | Result |
| --- | --- | --- | --- |
| `test_80_source_adapter` (B_poor) | 14 | 0.4 s | ok |
| `test_80_pending_sets` (A_control ×2, C_massive ×1) | 3 | 102.6 s | ok |
| `test_gate1_b_poor` (GATE 1 over B_poor) | 4 | 3.9 s | ok |
| `test_extract_host` (GATE 1 through the host) | 3 | 3.8 s | ok |

---

## 3. Tests of docs/15 §4 that belong to Phase 2

| # | Test | Command | Result |
| --- | --- | --- | --- |
| 2 | Reproducibility of GATE 1 (GATE 3 half is Phase 4) | `cargo test -p crucible-pipeline --test test_gate1_extract` and `cargo test -p crucible-engine --test test_extract_host -- --ignored the_same_source` | **pass**: two extractions give byte-identical manifests and files, also with a different run size; through the host the second attempt gets `job_2` and the same `extract_hash` |
| 5 | Column totality | `cargo test -p crucible-pipeline --test test_gate1_extract` | **pass** |
| 26 | Packed coverage: 10⁹ cells → matrix < 150 MB | `cargo test -p crucible-pipeline --lib blocks` | **pass** (measured in the unit test) |
| 33 | Address stability within the extract | `cargo test -p crucible-pipeline --test test_gate1_extract` | **pass** |
| 35 | Rejection of a foreign extract | `cargo test -p crucible-engine --test test_35_foreign_extract` | **pass** (5 tests): the message of docs/02 §B.7 verbatim; a run cannot be pinned to another project's extract |
| 37 | Rulepack independence: changing the rulepack changes no digest of A | `cargo test -p crucible-pipeline --test test_gate1_extract` | **pass** (the digests of A are computed over the RAW layer only) |
| 39 | Order without a key and exact duplicates | `cargo test -p crucible-pipeline --test test_gate1_extract` | **pass** (`row_ordinal` stable, `DUPLICATE_ROW` groups) |
| 61 | Parquet golden file | `cargo test -p crucible-core --test vectors_parquet_golden` | **pass** (5 tests) with the deviation of §5.1 |
| 68 | Project-level GATE 0 (Phase 2 half) | `cargo test -p crucible-engine --test test_68_gate0_project_level` | **pass** (7 tests): `extract` refuses with exit 8 before any byte of A; the run-level checks run at run scope; a second active coordinator job is refused |
| 80 | `generic_odm` source adapter | the `fixtures` step | **pass** over B_poor (14), A_control (2) and C_massive (1) |

Also green and belonging to this phase: the unit tests of the engine
(`project`, `run`, `contract`, `goto`, `preflight`, `host`, `keys`,
`platform`) and the `crates/crucible-core` tests for the qualified address, the
configuration and the digest keys.

---

## 4. Self-review

| Criterion | Verdict | Evidence |
| --- | --- | --- |
| (a) Every requirement implemented, with a checklist | Yes | §1 above; the questions and decisions are in `IMPLEMENTATION_NOTES.md` |
| (b) Determinism: two runs give byte-identical artifacts | Yes | Test 2 at both levels; the preflight manifest is byte-identical across runs; no clock, RNG or hash-map order enters an artifact or a decision. `job_<n>` and `run_<n>` come from the chain, not from a counter in memory |
| (c) No cell value or PHI in logs, errors or panics | Yes | The `canary` step (test 59) is green; the value types have no `Display`/`Serialize`; every error carries an address or a reason, never a value |
| (d) No code path creates or alters design items | Yes | The only artifacts written are the extract, the project and run state, the contract snapshot and the GATE 0 manifests. `contract.snapshot` **reads** the vendor design and writes the normalised copy; the design-change path (H-249) is Phase 3 |
| (e) No data lost without a D16 outcome | Yes | GATE 1 aborts as a whole or publishes whole; a failed extract leaves no directory and records `EXTRACT_ABORTED`. The one declared loss is the encryption of the artifacts that carry values (Q-29, `unencrypted = true` in the manifest) |
| (f) No network at runtime, no hidden `TODO`/`unimplemented!()`, no weakened test | Yes | No socket is opened by any crate; the CI's `deny` step checks the dependency inventory; `grep -rn "todo!\|unimplemented!" crates` is empty; the two tests whose subject changed (`an_unknown_method_is_refused` and the end-to-end one) now name a method that still does not exist, keeping their assertion |

---

## 5. Deviations from the plan

1. **Test 61, the "N−1 reader" half.** docs/15 §4 asks for the reference file to
   be read "with version N and N−1". There is no previous version of
   `crucible.parquet_layout.v1` in the repository, so what is verified is that
   the **content digests do not depend on the bytes of the file** (same
   content, other bytes → same digests) and that a file of another layout is
   refused. Recorded as `IMPLEMENTATION_NOTES.md` G-19.
2. **`age` is not available offline** (Q-29): the artifacts that carry cell
   values (`snapshot`, `profile`) and the sorted runs of `tmp\` are written
   unencrypted, behind the cipher abstraction, and the extract manifest says
   `unencrypted = true`.
3. **The run-level GATE 0 runs at `run start`, not at `run new`** (D-51):
   docs/04 and docs/22 §2.1 name `run start (crucible run new …)`, while the
   end-to-end sequence of docs/22 §8.3 says the checks "run here" at
   `crucible run start`. `preflight --run <id>` exposes them now.
4. **The declarations of `project create` come from a new `[project]` section**
   of the configuration file (Q-45), and **the location of A from
   `[source].path`** (Q-46): neither is in docs/14 §2.
5. **`extract.start` is synchronous** (G-18): it answers with the `job_id` and
   the result; the job registry and the progress notifications of docs/20 §7.5
   belong to the long-running gates.
6. **The package reader accepts two keys the regenerated sets declare** and
   docs/25 §6.2 does not describe: `datasets[].label` (D-61) and the column
   role `lab` (D-62).

---

## 6. Open questions and decisions

All of them are in `IMPLEMENTATION_NOTES.md`, with the document and section
they come from. Summary:

| Kind | Ids | Subject |
| --- | --- | --- |
| Questions | Q-45 … Q-50 | the `[project]` section, the location of A, the run's pins before a plan, the scope of `goto`, the schema of `contract.json`, the package format's `label` and `lab` |
| Decisions | D-50 … D-64 | `run.lock` and the run-level GATE 0, `project.json` without a signature, the free-space rule, the sealed extract manifest, the event of a contract snapshot, the source profile declared once, the run budget, the exit codes of the refusals, `K_idem` per domain, the exit code of `preflight` |
| Gaps | G-12 … G-19 | the contract snapshot of the non-EDC sinks, `goto --remote-id`, `--previous` and `--scope delta`, the template library, the escrow of `K_idem`, `source.fingerprint`, the synchronous extract, test 61's N−1 reader |

The standing constraint **O-01** was lifted by the owner during this phase: the
three sets with a `source/` directory are available and read-only, and test 80
runs over all of them.

---

## 7. Known risks

1. **The extract is not encrypted at rest** (Q-29). On a machine without
   BitLocker this would be a finding; GATE 0 #2 refuses to start without it.
2. **The block writer materialises one block in memory** (G-09): a block of
   1 M rows × 50 text columns can exceed 1 GB; the test sets are far smaller.
3. **`tmp\` holds twice the sorted runs when a sort key is declared** (G-10,
   Q-44); GATE 0 #14 checks 4 × A plus the configured margin.
4. **The IBM float conversion is not compared with an independent SAS reader**
   (§5 of the notes).
5. **The CSV, SQLite and Parquet source adapters are unit-tested only**: no
   test set uses them as a source.
6. **The new methods are tested at the host's `dispatch`, not through a pipe
   client** (§5 of the notes).

---

## 8. What Phase 3 needs

Phase 3 is GATE 2 (docs/04 §2.0–§2.17): table→object and per-column mapping,
`object_split` / `object_union` as manual proposals, the full dry run,
`manual_review_count`, format confirmation with `EVIDENCE_ACKNOWLEDGED`,
sign-off 1, IR, and the triage of unmatched source data with the design-change
proposal (H-249).

What it can build on, already in place:

- the **extract**: `snapshot/`, `cellindex/`, `cellindex/keymap/`, `profile/`,
  `preclass/`, `coverage/` under `projects\<p>\extracts\<hex>\`, with its
  manifest and its verifier;
- the **cell address** (`DM!C3105`, qualified with the extract) and `goto`, so
  that a plan can cite an address and a key can be looked up;
- the **contract** of each identity, frozen per run by `contract.snapshot`
  (`cde.json`, `contract_hash`, the pinned API version), which GATE 2 §2.9
  verifies the plan against;
- the **run** (`run_<n>`, pinned to an extract and to an engine version) and
  the run-level GATE 0;
- the **rulepack seed** of the profile is *not* there yet: `rulepack.draft`
  (docs/13, docs/24 §4.2) is part of Phase 3's reading, and the mapping
  template library is Phase 11 (G-15).

What Phase 3 must add to the engine: `plan.propose`, `plan.get`, `plan.diff`,
`plan.edit_steps`, `plan.preview_column`, `plan.import_spec`, `evidence.ack`,
`approve.gate2`, `decisions.list`, `decisions.decide`, `decisions.revoke`, the
triage and `design_change.propose` / `.review` / `.export` / `.verify`
(docs/20 §7.2.3, docs/04 §2.17.5), and the artifacts `crucible.plan.v1`,
`crucible.override.v1`, `crucible.design_change.v1`.
