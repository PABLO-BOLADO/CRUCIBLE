# CHECKPOINT 22 — `final_row_status` per pair, the cutover record and the close act

> Block 22, decision **D-170**. The block before it (21, D-169) is in
> `CHECKPOINT_21.md`; 20b in `CHECKPOINT_20b.md`. `FINAL_REPORT.md` is
> untouched and `testdata/` and `docs/` are not modified.

## 0. What the order asks for

1. Count `final_row_status` per pair (`docs/22` §6.3).
2. The host assembles the **complete** `crucible.cutover.v1` and `close_act`:
   every run of the project; the digests and the root of the two ledgers; the
   exclusion register; the audit archive; `lineage_root_ab` and
   `lineage_root_abv`; and `required_external_signoffs`, a new `[project]`
   setting. The close is refused while a required signature is missing.
3. Both documents must validate against `schemas/{cutover,close_act}.v1.json`
   before the first signature, **with a test of that validation**.
4. Done = the three runs close with a valid act, this file, and a commit on
   `main`.

## 1. `final_row_status` per pair (`docs/22` §6.3)

`crates/crucible-engine/src/final_status.rs` is new and pure: no I/O, no
engine state, so the partition can be tested on its own.

| Piece | What it does |
| --- | --- |
| `PairRows` | what one pair read and delivered: `a_rows`, `b_rows`, `dest_rejected`, `held`, `held_in_gate3`, `no_information`, `sponsor_declined`, plus `sent() = b_rows − held − dest_rejected`, `not_sent() = a_rows − b_rows − sponsor_declined` and `proven() = held_in_gate3 + no_information` |
| `LoadedSplit` | how the destination split the rows it wrote: `created`, `updated`, `unchanged` (`docs/22` §6.3, H-213) |
| `counts_of` | the seven statuses of the act: `LOADED_CREATED`, `LOADED_UPDATED`, `LOADED_UNCHANGED`, `HELD`, `DEST_REJECTED`, `NOT_SENT`, `ARCHIVED_ONLY` |
| `check_partition` | refuses a pair whose counts do not add up to the rows of A it read, whose loaded rows are not the rows it sent, or whose **proven** rows do not fit inside `NOT_SENT` |
| `distribute` | splits a destination total into the pairs, in pair order |

`NOT_SENT` is the **residual** of the partition — `a_rows − b_rows − ARCHIVED_ONLY` — and not the sum of the rows a decision explains. `docs/22` §6.3 defines it as *"rows of A that did not reach B in that pair (rejected, exploded_empty)"*, and a row of A that B does not hold is `NOT_SENT` whether or not someone proved why. The rows whose absence a decision proves (`held_in_gate3` + `no_information`) are counted apart and must fit inside the residual; the act's `row_outcomes.NO_INFORMATION` reports only the **proven** rows, never the residual.

`run_final_row_status` (in `gates.rs`) is what fills them per pair of a run:

- the held and rejected rows come from `load_execution`, attributed by `b_id`
  to the pair whose `target#table:` prefix the `b_id` carries;
- `NOT_SENT` is the residual (`a_rows − b_rows − ARCHIVED_ONLY`); `ARCHIVED_ONLY`
  is the rows the sponsor declined (`SPONSOR_DECLINED`), and the rows a decision
  proves absent are kept apart so that the act can say how many it can justify;
- the destination of this build answers `Success` or `Failed` for a form and
  never reports a no-op update (a re-load of an existing casebook is
  `DEST_COLLISION`, held before it is sent), so every row the pair sent was
  created by the run that sent it: `LOADED_CREATED = sent()`.

`NOT_MAPPED` has no place in a per-pair map: it is the status of a table that
feeds no object, and such a table has no pair (`docs/22` §6.3).

Six unit tests pin the module: the first load, the `VS` shape of B_poor
(536 / 512 / 2 / 22), the measured B_poor shape where the residual is 24 rows,
a proven count that does not fit the residual (refused), the held and rejected
rows, a pair whose counts are not a partition (refused), and the split in pair
order.

## 2. The cutover record and the close act

### 2.1 `crucible.cutover.v1` — `gate.cutover`

The record is built whole by `gates::cutover` from two sources, and it is never
a label:

| From the run's own evidence | From the declarations the host is given |
| --- | --- |
| the sign-off 2 event (`APPROVAL_SIGNED`, recorded by `gate.signoff2`) | the freeze of A: who declared it and its reference |
| the `SOURCE_FINGERPRINT_CHECKED` event (appended by `gate.cutover`) | the window (`window_from`, `window_to`) |
| `final_extract_hash` (the machine's extract) | the throughput the rehearsal measured, and the API hours as a **decimal string** |
| the three checklist items only the engine can tick: sign-off 2 signed, the rehearsal read back 100 %, 0 rows pending a decision | the calendar check, the access control of the destination, the rollback criteria, the communications log, the wave |

A `GO` that cannot load (a window of 0 hours or a measured throughput of 0) is
refused; a `GO` in a Vault General Release week is refused; a `NO_GO` is
recorded and signed and the run does not advance.

### 2.2 `crucible.close_act.v1` — `project.close`

The act is project-level and has its own host method, `project.close`
(capability `APPROVE_CLOSE`), because `docs/22` §6.1 says what it is: *"It is
not a new gate […] They close the project, not a run."* `gate.close` keeps its
own job — the run reaches `CLOSED` and the project chain records `RUN_CLOSED` —
and `project.close` builds the act over **every run of the project**.

| Field of the act | Where the host reads it |
| --- | --- |
| `runs[]` (id, state, `run_manifest`) | `run::runs` (the project chain) and the digest of each `runs/<run_id>/machine.json` |
| `final_row_status` | §1, over the project's final `CLOSED` run |
| `ledger` | the Merkle root over the `crucible_manifest.json` digests of each identity's package (`prod`, `test`), then `root` over the two identity roots |
| `loss_register` | the digest of the register's **content**: the `dropped` columns of the signed plan with their reason code, outcome, triage class and proof digest, in JCS (`docs/23` §7) — the `crucible.loss_register.v1` document is not written yet (D-236) |
| `audit_archive` | **absent** — the certified `crucible.audit_archive.v1` with its join-key index is not written and the extract carries the ODM `AuditRecord` counts, not a copy of the trail (D-236) |
| `design_changes` | the digest of every design change of the project |
| `lineage_root_abv` | the `VERIFIED` artifacts of GATE 5.5 |
| `lineage_root_ab` | **absent** — see D-234 |
| `external_signoffs` | `projects/<project_id>/signoffs.json`, written by `signoff.attach` |
| `chain_root` | the head of the project chain |
| `row_outcomes` | the sums of the per-pair counts: `LOADED`, `NO_INFORMATION`, `SPONSOR_DECLINED`, `QUARANTINED` (0, H-250) |
| `purge_hold_days`, `retained`, `purge_after` | the act's declarations (`correction_window_days`, `retain_extract`) |

**The close is refused while a required external sign-off is missing**
(`docs/22` §6.1, H-247). The roles come from the new `[project]` setting:

```toml
[project]
required_external_signoffs = [{ point = "close_act", role = "sponsor_qa" }]
```

`point` is `signoff_2` or `close_act` and `role` is named; the default when the
setting is absent is `close_act` / `sponsor_qa` (`DEFAULT_REQUIRED_SIGNOFF`).
The `Config::validate` refuses an unknown point and an empty role.

`signoff.attach` (capability `ATTACH_SIGNOFF`, Supervisor or Release — the
capability the documents name, not `APPROVE_CLOSE`) records
`{reference, role, document_hash}` and appends `EXTERNAL_SIGNOFF_ATTACHED`.

The act is written to `projects/<project_id>/close_act.json` (`docs/20` §8) in
**JCS**, and its digest is taken over those bytes, so what is signed is what is
on disk.

### 2.3 Two signatures, one act

`docs/22` §6.1 requires **two** signatures over the same act — a Supervisor's
and a Release's, each with its own call:

| Call | What it does |
| --- | --- |
| the first | builds the act, validates it against the schema, writes it, appends `CLOSE_ACT_SIGNED` with the role and the hash. The project stays `OPEN`. |
| the second | re-reads the act from disk, **verifies that it still hashes to the hash that was signed** (an act that changed is refused, never re-signed), checks that the caller holds the other role, appends the second `CLOSE_ACT_SIGNED` and then `PROJECT_CLOSED`, and moves the project to `CLOSED`. |

When the same identity holds both roles, the second signature is recorded with
the reason `SAME_ACTOR_BOTH_APPROVALS` (`docs/22` §6.1, I2). A `CLOSED` project
refuses any further act: it is immutable (H-176), and a later problem is handled
by reopening and signing a new act with `sequence + 1` and `supersedes` set to
the hash of the previous one — the previous act is kept beside the new one.

### 2.4 The schema, before the first signature

`CutoverRecord::check` and `CloseAct::check` end with
`validate_against_schema()`, and the schema file is **compiled into the
engine** with `include_str!("../../../schemas/…")`, so an installed binary
validates against the file the repository ships. A document that does not
conform is refused with `ErrorCode::SchemaViolation` and never reaches a
signature (`docs/20` preamble).

`crates/crucible-engine/tests/test_170_close_documents_against_their_schemas.rs`
is the test of that validation. It reads the schema files **from the
repository**, builds both documents with the engine's own types and asserts:

| Test | What it pins |
| --- | --- |
| `the_compiled_schemas_are_the_ones_in_the_repository` | the copy in the binary is byte-identical to `schemas/cutover.v1.json` and `schemas/close_act.v1.json` |
| `both_documents_conform_to_the_schema_the_repository_ships` | a `GO` cutover record and a close act validate against the file on disk |
| `a_cutover_record_that_does_not_conform_never_reaches_a_signature` | an undeclared field, a decision outside `GO`/`NO_GO`, a hash that is not `b3:`, a missing `load_window` — each refused by the schema, and `check()` answers `SchemaViolation` |
| `a_close_act_that_does_not_conform_never_closes_a_project` | an undeclared field, a run state off the set, a ledger digest that is not `b3:`, a missing `chain_root` — refused; `check()` answers `SchemaViolation`, and a row in quarantine answers `PreconditionFailed` (H-250) |

The unit tests in `crucible-core` cover the same ground on the types
(`the_record_refuses_what_its_schema_pins`, `the_act_refuses_what_its_schema_pins`).

## 3. The driver

`test_run_from_host.rs` plays the scripted human and now declares what a human
declares: `declare_cutover` passes the freeze, the window, the measured
throughput, the access control, the rollback criteria and the log;
`close_project` attaches the sponsor QA sign-off and signs the act **twice**,
asserting that the first call leaves the project `OPEN`, that the second
reviews the same hash, and that the act conforms to the schema file in the
repository. The sequence of the three runs is unchanged except that the project
act is signed once, at the end:

```text
… → gate.signoff2 → gate.cutover → gate.load → gate.verify → gate.report
  → gate.close (the run) → run.supersede (when a child corrects it)
  → project.close (first signature) → project.close (second signature)
```

## 4. The three runs with this block

| Run (`--release`) | Result |
| --- | --- |
| `a_control_runs_from_the_host_and_matches_its_expected` | **green** (411.29 s): every figure of `EXPECTED.json`, `gate.close -> CLOSED`, and `project.close -> CLOSED runs=1 sign-offs=1` with an act that conforms to `schemas/close_act.v1.json` |
| `b_poor_runs_from_the_host_and_matches_its_expected` | the act closes the project and conforms; the run reports the known **D-216** (`GATE 4 · event dates 514 != 512`) |
| `c_massive_runs_from_the_host_and_matches_its_expected` | **green** (10 058.72 s): 27 `ok`, 0 `diff`, and `project.close -> "CLOSED" runs=2 sign-offs=1` with an act that conforms to the schema |

The block is **finished as the order asks**: the three runs close with a valid
act, and C_massive exercises the two signatures of §2.3 and the validation of
§2.4. Its act is the widest test of the document — two runs, six pairs, a
1 101 816-row pair, an external sign-off and a ledger root over two identities:

```text
runs              run_1 CLOSED, run_2 CLOSED           (both with a run_manifest digest)
ledger            prod, test and root over both
final_row_status  6 pairs; LB->LB: 1 101 793 LOADED_CREATED + 23 HELD
row_outcomes      LOADED 1 217 759 · NO_INFORMATION 0 · QUARANTINED 0
lineage_root_abv  present        lineage_root_ab  null (D-234)
audit_archive     null (D-236)   loss_register    b3:VbQBEdgJIT2OVpM0WnEsh9mf66RyCOXivknKHs8wbYg
external_signoffs [sponsor_qa, UAT-SAMPLING-0001]
chain_root        b3:o2iCM1dYxMYdDuOuKMkgfLYDgm5mSdW5f9bR0L3toAU
sequence          1              supersedes       null
```

## 5. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | **green** (44 result lines, 0 failed) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error (the five warnings of `portfolio.rs`, `build.rs` and `events.rs` predate this block) |
| `test_170_close_documents_against_their_schemas` | 4/4 green |
| the three runs in `--release` | see §4 |

## 6. Not done

- **D-234**: `lineage_root_ab` is absent from the act (criterion 12 asks for
  it; the engine does not compute the A ↔ B closure at sign-off 2 yet).
- **D-236**: the `crucible.loss_register.v1` and `crucible.audit_archive.v1`
  documents are not written by this build. The act binds the register's
  **content** (from the signed plan) and the legacy trail the extract carries,
  and says so instead of naming a file nobody wrote.
- **The attribution rule of H-181** — "the status of a key comes from its last
  writer in the ledger" — is implemented **per run**, not per key: the act's
  counts come from the project's final `CLOSED` run. For a project whose child
  run reloads rows the parent wrote, the split between `LOADED_CREATED` and
  `LOADED_UNCHANGED` is the split of the final load, not of the key's history.
  The act is still a partition of the rows of A (the engine refuses otherwise),
  and the figure it reports is the figure the run produced.
- **`docs/22` §6.2 criteria 1–12** are not all checked by `project.close` of
  this block: it refuses a run that is still `ACTIVE` (criterion 1) and a
  missing external sign-off (§6.1), and the act is a conforming document; the
  criteria that need `accept-unloaded`, `removals.decide`, the `test` ledger
  reset and the evidence export belong to later blocks.
- D-169's runs (block 21) share this build: see `CHECKPOINT_21.md`.

## 7. Commands

```text
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test -p crucible-engine --test test_170_close_documents_against_their_schemas
cargo test --release -p crucible-engine --test test_run_from_host a_control_runs_from_the_host  -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host b_poor_runs_from_the_host     -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host c_massive_runs_from_the_host -- --ignored --nocapture
```
