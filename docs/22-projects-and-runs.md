# 22 — Projects and runs (NORMATIVE SPECIFICATION)

> **Origin (H-101).** The documents talked about a "project" and a "run" without saying what they were, what
> created them, what closed them or what happened between two runs. The CLI sequence could not be run from
> start to end. This document fixes the two entities, their lifecycle, the record of what was written to V
> between runs (H-108), re-extraction (H-106), the impact of a change after a sign-off (H-107), the project
> close (H-109) and the rollback actions (H-166).
>
> States are those of `docs/03` §11.6 (`run_state`, `project_state`) and §6.3 (`final_row_status`). Events,
> those of `docs/20` §1.1. Paths, those of `docs/20` §8. JSON-RPC methods, those of `docs/20` §7.2. CLI
> commands, those of the single CLI table in `docs/14` §1 (H-179): this document shows them in examples and
> never defines a signature of its own.
>
> **Round 4 (H-174–H-220).** The engine host is the only writer of project-level state (H-174); extraction
> is project-scoped (H-177); the close act is immutable and a problem after it reopens the project (H-176);
> new terminal state `SUPERSEDED` (H-180); delta loads and the cutover runbook (H-186, H-189, new §9).
>
> **Round 5 (H-222–H-240).** A project is **one study inside the portfolio** (`docs/24`, H-232); the target
> is Vault EDC casebook data (H-222, `docs/23`); `project.json` records the source profile and the mapping
> template (H-224, H-227); the cutover of §9 is per study inside a portfolio wave, with a site data-entry
> freeze (H-231); the close act carries the loss and exclusion register and the legacy audit archive
> (H-228); the reference case of §8 is study XP-301 (`docs/10` §0.3).

---

## 1. Project

**A project is one complete migration from a source A to a destination V**, with everything that has to
survive between attempts. It is created by `crucible project create` (method `project.create`, capability
`RUN`, event `PROJECT_CREATED`).

**A project is one study inside the portfolio (H-232).** In the migration factory each clinical study is
one project; the portfolio (`docs/24`) queues the projects, schedules their automatic work in parallel
under the capacity scheduler of the engine host (`docs/24` §3) and tracks each one with the study state
machine (`docs/24` §2). Everything in this document still applies per project: the portfolio never merges
the state, keys, runs or evidence of two studies (`docs/24` §11). A project enters the portfolio with
`crucible portfolio add` (`docs/14` §1).

**One writer (H-174).** All project-level state — `project.json`, the project ledger (§3), the ID counters
(`run_<n>`, …) and the project lock — is owned by the **engine host**, the single long-lived process behind
the pipe `\\.\pipe\crucible` (`docs/01` §6, `docs/14` §1). The host is their **only writer**. Each active run
is a coordinator job running as a task inside the host, not a separate process; no coordinator, worker or UI
writes `project.json` or the ledger directly.

### 1.1 What it contains

| Piece | What it is | Why it belongs to the project and not to the run |
| --- | --- | --- |
| **K** | Key for the keyed digests, the `key_hash` and the idempotency key (`docs/02` §A.7). **One per project** (H-175). One age data key per project as well, so a purge can crypto-shred one project and escrow is per project | Two extracts of the same project have to be comparable by key (§4), and the idempotency key of a record has to be the same in every run |
| **`idempotency_domain`** (H-175) | The (study × target vault) pair the project loads into, recorded in `project.json`. **`K_idem`** (derived with `derive_key("crucible idempotency v1", …)`) belongs to the **domain**, not to the project: a later project or wave of the same domain **imports** it from escrow (`docs/14` §4.3) instead of generating a new one | A second wave or a re-done project must upsert the same records in V, not duplicate them. K cannot be rotated (the external IDs already live in Vault); a re-key means a new domain and a full reload |
| **`target_application`** and **sink** (H-222, H-223; replaces H-219) | What the project loads into and through which sink, declared at creation. The primary target is **Vault EDC casebook data** of a study whose design was built in the vendor's study designer, through `sink_edc_migrator_package` (default), `sink_edc_api` or `sink_edc_internal` (interface only); `sink_vault_objects` is the secondary sink for non-casebook Vault objects (`docs/23` §5, H-240). *(H-222: round 4 targeted Vault object records through `/vobjects` and declared casebook data out of scope; that is superseded.)* | It fixes the load path for every run of the project |
| **`source_profile`** (H-224) | The source-system profile of the study: `rave`, `inform`, `generic_odm` or `generic_csv` (`docs/24` §4.2), with its version | It fixes the adapter, the rulepack seed and the default mapping template for every extract and run |
| **`mapping_template`** (H-227) | The pinned mapping template `<profile>/<name>@<version>` (`crucible.mapping_template.v1`, `docs/24` §4.3). GATE 2 proposes from it first and sign-off 1 reviews the diff against it (`docs/24` §4.4) | A newer template version never changes a pinned project silently; adopting it follows the impact matrix (§5, `docs/24` §4.6) |
| **Identities** | `identity_test` and `identity_prod` of the destination (`docs/05` §1.1), with their `remote_id` read | What is written to an identity accumulates across runs (§3) |
| **Contracts per identity** | The history of accepted `contract_hash` values per identity (initial snapshot and each signed re-baseline, `docs/04` §2.14) | A re-baseline holds for the following runs. Each run freezes its copy in `runs\<run_id>\contract\<identity>\` |
| **Rulepacks** | Promoted versions and drafts, encrypted (`docs/13`, H-59), under `projects\<p>\rulepacks\` (H-179) | They are reused across runs; each plan pins the hash of the version it uses |
| **Extracts** | One or more, each immutable and identified by its `extract_hash` (`docs/04` §1.0). Extraction is **project-scoped** (H-177, §4) | Several runs may share an extract; a re-extraction adds another (§4) |
| **Ledger** | `ledger\<identity>\`: append-only, hash-chained segments with everything CRUCIBLE has written to each identity (§3, H-201) | It is the memory of V between runs |
| **Runs** | The migration attempts (§2) | — |
| **Close acts** | `crucible.close_act.v1` (§6, `docs/20` §3.6). Immutable; a reopened project gets a new act with `sequence` and `supersedes` (H-176). Its evidence includes the loss and exclusion register and the legacy audit archive (§6.2, H-228) | They close the project, not a run |
| **Loss register and audit archive** (H-228) | `crucible.loss_register.v1` (what is not carried: `NO_INFORMATION` columns with their proof, `SPONSOR_DECLINED` data, `QUERY_NOT_TRANSFERABLE`…, signed at sign-off 2, `LOSS_REGISTER_SIGNED`; H-249) and `crucible.audit_archive.v1` (the legacy audit trail as ODM 1.3.2 with a join-key index, `AUDIT_ARCHIVED`) (`docs/23` §6, §7) | They describe the study's legacy data as a whole, across every extract and run |
| **Design changes** (H-249) | `crucible.design_change.v1` per source dataset that needed a new item, form or code (`docs/20` §11.7; events `DESIGN_CHANGE_PROPOSED`, `DESIGN_CHANGE_APPROVED`, `DESIGN_CHANGE_APPLIED` in the `project` chain) | A design change spans runs: it re-baselines the contract of the project's later runs |
| **Cutover records** | `crucible.cutover.v1` (§9, H-189) | The go/no-go concerns the production load window, which the project owns |

### 1.2 States

| `project_state` | What it allows | How it is entered |
| --- | --- | --- |
| `OPEN` | Extracts, new runs, loads | `project create`, or `PROJECT_REOPENED` from `CLOSED` (H-176) |
| `CLOSED` | Read-only: query, verification, evidence export and, after the purge hold, purge (§6) | Second `APPROVE_CLOSE` signature of the act (`CLOSE_ACT_SIGNED`, `PROJECT_CLOSED`) |

**The signed close act is immutable (H-176).** Withdrawing a signature (`APPROVAL_WITHDRAWN`) is allowed only
**before both signatures exist**; while only one signature exists the project has not left `OPEN`. The
`CLOSED → OPEN` transition by withdrawal is removed. A `CLOSED` project returns to `OPEN` **only** through
`PROJECT_REOPENED` (§6.4, §7): a corrective child run follows, and a **new** act is signed. The original act
stays valid as a historical record.

### 1.3 Where it lives

Under the data root, never in the repository folder (`docs/04` GATE 0 #1). The complete, normative
structure is in `docs/20` §8:

```text
C:\CRUCIBLE-data\
  keys\                          ← KEK and wrapped keys, among them each project's K (docs/14 §4.3)
  projects\<project_id>\
    project.json                 ← identities, idempotency_domain, target_application, sink, source_profile,
                                   mapping_template, accepted contracts, state; no PHI
    close_act.json               ← close act (§6); earlier acts of a reopened project are kept (H-176)
    rulepacks\…                  ← encrypted
    ledger\<identity>\           ← §3 (H-201)
      seg-<n>.parquet.age        ← append-only segments, hash-chained
      manifest.json              ← segment manifest
    extracts\<extract_hash>\…    ← §4
    runs\<run_id>\…              ← §2
```

In the rest of the documents, `project/` abbreviates `projects\<project_id>\` (for example,
`project/ledger/<identity>/seg-<n>.parquet.age`).

---

## 2. Run

**A run is one effective plan applied to one extract**: a fixed extract, a plan (with its amendments and
re-plans) and the execution of gates 2 to 5.5 on them, with their sign-offs.

### 2.1 What creates it

```text
crucible run new --project <project_id> --extract <extract_hash> [--parent-run <run_id>] [--scope full|delta]
```

Method `run.create`, capability `RUN`, event `RUN_CREATED`. The run is born `ACTIVE`, **pinned to one
extract** and to the engine version that creates it (`engine_version`, `docs/14` §11). Its id `run_<n>` is
**assigned by the engine host** from the project counter (H-174); the client never proposes it. From then on,
every run command carries `--project` and `--run`.

- `--parent-run` names the run whose plan and human decisions the new run starts from (§2.3, §4.3).
- `--scope` (H-186) is the load scope: `full` (default) sends every row of B; `delta` sends only the keys
  that the extract diff marks `ADDED` or `CHANGED` (§4.5).
- Run-level GATE 0 checks (#6, #9, #10, #15, #16) run at `run start`; `run.lock` means **one active coordinator job
  per project** (H-178, `docs/04` GATE 0).

### 2.2 States

| `run_state` | What it means | Transition |
| --- | --- | --- |
| `ACTIVE` | It can advance through the gates | `run new` |
| `ABANDONED` | Terminal. It advances no further; its artifacts are kept until the purge | `run abandon` (§7) |
| `CLOSED` | Terminal. Its GATE 5.5 on `identity_prod` closed without open discrepancies and its final report is signed (`REPORT_SIGNED`). It is a run that **delivers** migration | Automatic when the final report is signed; event **`RUN_CLOSED`** (H-180) |
| `SUPERSEDED` (H-180) | Terminal. A run that wrote to `identity_prod` with discrepancies, all of which a corrective child run has covered | Automatic when a child run's GATE 5.5 covers all of this run's keys with discrepancies; event **`RUN_SUPERSEDED`** |

A run that never wrote to `identity_prod` cannot end `CLOSED` or `SUPERSEDED`: it either loads or is
abandoned. A run that wrote to `identity_prod` cannot be abandoned (§7.2): it ends `CLOSED` or, if its
discrepancies are fixed by a child run, `SUPERSEDED`.

### 2.3 What stays in the same run and what opens a new one

| Change | Same run? | Why |
| --- | --- | --- |
| Targeted **re-plan** (`docs/04` §3.2.6) | **Yes** | Same extract; the plan changes with a sign-off 1 of the diff, and tranches are kept with proof (`crucible.rebaseline.v1`) or regenerated |
| Policy **amendment** (`docs/04` §8.3, `crucible.amendment.v1`) | **Yes** | Same extract and same mappings. Applied mechanically (`amend apply`, `AMENDMENT_APPLIED`), with no separate signature; sign-off 2 shows it item by item (H-210b) |
| Contract re-baseline (`docs/04` §2.14) | **Yes** | The contract changes; the run continues with the signed diff |
| Intervention (`docs/11`) | **Yes** | It changes the `exec_hash` of a tranche |
| **Corrective reload** (`docs/04` §5.8) | **No: new run with `--parent-run`** | What the parent run loaded is already closed evidence. The child inherits the parent's plan as its starting point (not the sign-offs), reuses with re-baseline proof the tranches that do not change, and loads only what is affected, with `upsert` and `CORRECTIVE_RELOAD`. It **carries** the parent's interventions and `ROWS_REVIEWED` decisions with the `CARRIED_FORWARD` / `STALE_EVIDENCE` verdicts, by the same rule as a new extract (§4.3) (H-182). Sign-off 1 of the diff is needed only if the plan changes (`docs/04` §5.8) |
| Release a quarantine after the load (H-100) | No: it is a corrective reload | Same as the row above; the child run records intervention action **`RELEASE_QUARANTINE`** (`docs/03` §10, H-182) |
| **New extract** (§4) | **No: new run** | A run is pinned to its extract; the addresses of another extract are not valid (`docs/02` §B.7) |
| Incompatible engine version (`docs/14` §11) | No: new run, or finish the run with its version installed side by side | Exit code 9, `ENGINE_VERSION_MISMATCH` |

### 2.4 Which run is "the delivered migration"

- **The delivered migration is the content of the `identity_prod` ledger at the time of the close act**
  (§3, §6), together with the `CLOSED` and `SUPERSEDED` runs that wrote it (H-180).
- Without reloads, it is a single run. With reloads, it is the **chain of runs**: the original run and its
  corrective children. For each record in V the ledger says which run wrote it last (`run_id`) and which run
  had written it before (`previous_writer_run`, H-201). The last writer is its **reference run**, and that
  run's report and sign-off 2 are the ones that justify it.
- **Load invariant of a run (H-181):**

  ```text
  |B rows| = sent + held + not_resent
  ```

  where *not_resent* counts the keys that are already in the ledger with the same `b_row_digest` and are
  therefore not sent again (a child run that resends 6 rows of 3.1 M has 3.1 M − 6 − held rows
  *not_resent*). With `--scope delta`, `UNCHANGED` keys are counted here too (§4.5).
- An `ABANDONED` run never delivers migration. An `ABANDONED` run **cannot have written to
  `identity_prod`** (§7.2).

---

## 3. Ledger per identity (H-108)

### 3.1 What it is

`project/ledger/<identity>/`, one per identity (`test`, `prod`). It records **everything CRUCIBLE has
written to that identity of V, in every run of the project**. Without it, each run knew only its own keys:
a record loaded by an earlier run (or by one abandoned after the rehearsal) that a later run no longer sends
dropped out of the counts.

It carries no cell values and no PHI (`docs/20` §8): only idempotency keys (keyed hash), V ids, hashes and
states. It is retained after the purge (§6.5). Vault has no recycle bin for object records: a deletion by
`purge-dest` or `reset-test` is **irreversible**, and the ledger is **the only record** of what was deleted
(H-218).

> **Round 5 (H-222, H-225, H-240).** With the EDC sinks the ledger's unit is a casebook record identified by
> its structural key `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group,
> item_group_seq, item)`, and what `remote_id` and the ledger columns hold for each sink is defined in
> `docs/23` §5. The object-record wording of this section (and its notes on `/vobjects` and VQL) applies
> as written to `sink_vault_objects` only.

### 3.2 Columns

| Column | Content |
| --- | --- |
| `idempotency_key` | The stable key `cr1-…` (`docs/04` §5.3). **Unique key of the ledger** |
| `object`, `union_tag` | Destination object and source table |
| `remote_id` | Id of the record in V, read from the destination response |
| `run_id` | Last run that wrote it (its **reference run**) |
| `previous_writer_run` | The run that had written it before, if any (renamed from `parent_run`, H-201) |
| `extract_hash`, `plan_hash`, `exec_hash`, `policy_hash` | What produced what was written. `policy_hash` says which policies and amendment produced the record (H-196) |
| `final_row_status` | `LOADED_CREATED`, `LOADED_UPDATED` or `LOADED_UNCHANGED` (`docs/03` §6.3, H-213) |
| `b_row_digest` | Keyed digest of the B row as it was sent |
| `written_event` | `event_id` of the `DEST_RESPONSE` that confirmed the write |
| `readback_event` | `event_id` of the GATE 5.5 `READBACK_COMPARED`, or null if not yet read back |
| `purged_event` | `event_id` of the `PURGE_EXECUTED` that deleted it from V (`purge-dest` or `reset-test`), or null |

### 3.3 How it is written (H-201)

- **Append-only segments.** The ledger of an identity is a sequence of segments
  `project/ledger/<identity>/seg-<n>.parquet.age`, **one per `DEST_RESPONSE` batch**, plus a segment
  manifest `manifest.json`. Each segment is hash-chained to the previous one, and its hash is recorded in an
  event; truncating, reordering or rewriting a segment is detected by `audit verify`. Each file is written
  with temporary file + `FlushFileBuffers` + `MoveFileExW` (`docs/01` §6.2). The current state of a key is
  its last entry across the segments. (This replaces round 3's "each update writes a complete new file",
  which was O(n²): about 31 k rewrites of a growing file for 15.8 M rows in batches of 500.)
- **Only the engine host writes it** (H-174), on behalf of the run's coordinator job.
- **GATE 4.5** appends to the `test` ledger and **GATE 5** to the `prod` ledger, each entry as soon as the
  broker records the destination's response (`docs/20` §9): a cut between the load and its readback leaves
  no unrecorded writes.
- **GATE 5.5** fills `readback_event` and re-closes the invariants against the ledger (§3.4).
- **`purge-dest`** and **`reset-test`** fill `purged_event`; ledger rows are never deleted.
- **Compaction.** At GATE 5.5, `purge-dest` and `reset-test` the segments are compacted into a single
  version; the compacted version's hash, chained to the last segment's, is recorded in the event of that
  step.

### 3.4 GATE 5.5 closes against it

GATE 5.5 (`docs/04` GATE 5.5) checks two equations on the ledger (H-190). The identity equation is computed
over the ledger of the identity, not only over the run's keys:

```text
|records in V with prefix cr1- in the plan's objects|
    = |ledger rows of the identity without purged_event|
```

The per-run equation counts what this run wrote:

```text
|ledger rows written by this run| = created + updated + unchanged
```

The old wording "pre-existing untouched" is removed (H-190).

- A record in V with prefix `cr1-` that is **not** in the ledger is a write that CRUCIBLE did not record (or
  one from another installation): `READBACK_MISMATCH`, stop.
- A ledger row without `purged_event` that is **not** in V is a record deleted outside CRUCIBLE:
  `READBACK_MISMATCH`, stop.
- In Veeva, counting by prefix depends on the VQL filter (`docs/09` §5.1.1, ⚠️ spike). If the destination
  does not allow it, or if the plan uses a readable `external_id` without prefix (I11, `docs/17`), the
  readback is done by the ledger's keys and the first check cannot be made; the report declares it.

### 3.5 `reset-test`: rehearse again from scratch

```text
crucible reset-test --project <project_id> [--run <run_id>]
```

- Method `reset_test`, capability **`PURGE_TEST`** (Operator, Release), event `PURGE_EXECUTED` with the
  identity in `subject`.
- It deletes in **`identity_test`** every record of the `test` ledger without `purged_event`, in reverse
  topological order (children before parents), and sets their `purged_event`.
- **Scoped form `--run` (H-185).** It deletes only the test records whose reference run is the given run.
  Each re-rehearsal of a run starts with it automatically (§8.3), so a second rehearsal with `create_only`
  does not collide with the first one's records.
- **It exists only for `identity_test`.** There is no option to name another identity: `identity_prod` is
  touched only by `purge-dest` (`PURGE_DEST`, irreversible, `docs/04` §5.8), executed by Release and
  confirmed by a Supervisor (`purge-dest confirm`, `PURGE_CONFIRMED`, `docs/03` §12, H-194).
- It needs no sign-off: the GATE 4.5 rehearsal does not need one either. It does leave an event with actor
  and reason.
- If the destination refuses to delete a record (referenced by another that CRUCIBLE did not write, ⚠️
  spike), that record is listed and stays without `purged_event`.

### 3.6 `ledger reset`: after a sandbox refresh (H-220)

A sandbox refreshed from prod copies configuration but not users, and its record ids change (`docs/09`).
After a refresh, the `test` ledger no longer describes `identity_test`: it is **stale**.

```text
crucible ledger reset --project <project_id> --identity test --reason sandbox-refresh
```

- Method `ledger.reset`, event **`LEDGER_RESET`**. It re-checks the `remote_id` of `identity_test` and
  starts a new, empty `test` ledger; the stale segments are kept as history and are not used again.
- Only `--identity test` exists. The `prod` ledger is never reset.

---

## 4. Extraction and re-extraction (H-106, H-177)

### 4.1 Project-scoped and always complete

Extraction belongs to the **project**, not to a run (H-177): an extract exists before any run that uses it.

```text
crucible extract --project <project_id> --config <cfg> [--previous <extract_hash>]
```

Method `extract.start`, capability `EXTRACT`, event `EXTRACT_WRITTEN`. The project-level GATE 0 checks
(#1–5, 7, 8, 11–14, including the firewall/egress check) run **before** the first extract, so no PHI is read
from A before egress is verified (H-178, `docs/04` GATE 0). There is no separate `reextract` verb: a
re-extraction is `extract` with `--previous`.

Re-extracting means reading **all** of A again and producing a new extract, with its own `extract_hash`.
There is no partial or incremental re-extraction: the snapshot of A is one, and an extract mixed from two
reads would have no reference instant (`docs/04` §1.0, H-115). Typical reasons: A changed, the source
declaration was wrong (another encoding, time zone or dialect), or the final extract at cutover (§9).

The previous extract **is not touched** (it is immutable); the runs that use it stay pinned to it. Using the
new one needs a **new run** (`run new --extract <new>`). What the new run sends can be limited to the
differences with `--scope delta` (§4.5).

### 4.2 Extract diff by key

With `--previous`, GATE 1 compares the two extracts **by natural key**, using the keymap's `key_hash`
(`docs/02` §B.8). This is possible because both extracts use the same project K. Per source object:

| Class | Condition |
| --- | --- |
| **`ADDED`** | The `key_hash` is in the new extract and not in the previous one |
| **`REMOVED`** | The `key_hash` is in the previous extract and not in the new one |
| **`CHANGED`** | It is in both and the RAW digest of the row differs |
| **`UNCHANGED`** | It is in both with the same RAW digest |

- Tables **without a natural key**: the identity is the complete RAW row (`docs/04` §1.0.2), so a change
  appears as one `REMOVED` plus one `ADDED`. The report says so.
- The diff carries no values: hashed keys, counts and digests. It goes to the new run's evidence and the
  Supervisor sees it before sign-off 1.

### 4.3 What happens to human decisions

| Decision of the previous run | In the new run |
| --- | --- |
| Approved mappings and overrides | Carried with the verdict of `docs/04` §3.2.7 (`CARRIED_FORWARD`, `STALE_EVIDENCE`, `STALE_MAPPING`): the profile of the new extract is new evidence |
| Pattern policies | The same: if the pattern still exists with the same evidence, it is carried; if not, it goes back to the queue |
| **Interventions** and **`ROWS_REVIEWED` decisions** (H-182) | **Re-targeted by `key_hash`**: `CORRECT` points to (destination object, key, field) and `SKIP` / `QUARANTINE` / `RELEASE_QUARANTINE` to (destination object, key) (`docs/11` §3.1), not to an address. If the key exists in the new extract **and** the row is **`UNCHANGED`**, the decision applies (`CARRIED_FORWARD`). If the row is **`CHANGED`** or **`REMOVED`**, the decision becomes **`STALE`** (`STALE_EVIDENCE`) and goes back to the queue: nobody decided about the new data |
| Sign-offs | **None** is carried. The new run goes through sign-off 1 and sign-off 2 |

The same rule applies to a corrective child run on the same extract (§2.3): there every row is `UNCHANGED`,
so its decisions carry unless the plan change touches them.

### 4.4 Removed rows that are already in V

A **`REMOVED`** key whose idempotency key is in the `prod` ledger without `purged_event` is a record **"in
V, absent from A"**: CRUCIBLE loaded it and it is no longer in the source. **It is never deleted silently.**

- They are listed in the new run's evidence and on a decision card (per object, in batch).
- The Supervisor decides them with their own method **`removals.decide`** (capability `DECIDE`, event
  **`REMOVALS_DECIDED`**, H-194), not with a pattern policy (`decide`). The CLI form is in `docs/14` §1.
  For each batch:
  - **Delete in V** → executed by Release with `purge-dest` and confirmed by a Supervisor
    (`purge-dest confirm`, `PURGE_CONFIRMED`; two-person rule, `docs/03` §12, H-194). Irreversible: Vault
    has no recycle bin, and the ledger is the only record of the deletion (H-218);
  - **Keep** → the record stays in V, the ledger keeps it, and the close act declares it as "in V, absent
    from the last extract".
- Removed rows that are only in `test` are resolved with `reset-test`.
- The project close requires none left undecided (§6.2).

### 4.5 Delta load scope (H-186)

A new extract with `--scope full` re-sends every row (for study XP-301, every item value of `docs/10` §0.3,
each leaving a Vault audit entry and, with the Migrator package, using one of the study's limited loads,
`docs/24` §3.4; with `create_only`, all of them held as `DEST_COLLISION`). The vendor's own practice is a
bulk load early plus a **delta at cutover** (`docs/09`; §9). *(H-222: the round-4 text quoted the retired
reference volume of 15.8 M rows.)*

`run new --extract <new> --scope delta` sends **only the keys that the extract diff (§4.2) marks `ADDED` or
`CHANGED`**:

| Diff class | With `--scope delta` |
| --- | --- |
| `ADDED`, `CHANGED` | Transformed, audited, rehearsed and sent as usual |
| `UNCHANGED` | Not sent; counted as *not_resent* in the load invariant (§2.4, H-181) |
| `REMOVED` | Not sent; handled by §4.4 |

- The snapshot semantics do not change: the run is still pinned to one complete extract, and every row of
  the extract still gets its `final_row_status` (`docs/03` §6.3) — through its reference run for the
  `UNCHANGED` ones (§6.3).
- A delta run needs `--previous` on its extract, so the diff exists.

### 4.6 Source freeze and fingerprint (H-187)

Weeks can pass between GATE 1 and GATE 5. Nothing would detect that legacy A changed in between.

- The extract manifest records the declared freeze **`source_freeze_ref`**: who declared it, when, and the
  reference (for example, the change ticket that put A in read-only mode).
- GATE 5.1 re-checks a cheap **source fingerprint**: row counts per table and, where the source allows it, a
  maximum update stamp or a checksum query. It goes through the read-only method `source.fingerprint`
  (event `SOURCE_FINGERPRINT_CHECKED`, `docs/04` GATE 5.1).
- On a mismatch, GATE 5 stops with **`EXTRACT_MISMATCH`** and points to a new extract plus a delta run
  (§4.5).

---

## 5. Impact matrix of changes after a sign-off (H-107)

### 5.1 The configuration splits in two

`config/crucible.toml` is split (`docs/14` §2):

- **`[semantics]`**: everything that can change a result or a decision (GATE 2 thresholds such as
  `tau_auto_bp` and `s_min_assign_bp`, `max_manual_review_records`, `v_sample_rows`, `rows_per_block`…). Its
  hash **goes into the plan**.
- **`[runtime]`**: what only changes how it runs (`n_workers`, `batch_rows`, `profile_mem_bytes`, paths).
  Its hash goes into the run manifest, **outside** the plan. (`max_rss_bytes` is removed, H-196.)

The source declaration (`[source]`: encoding, time zone, dialect) **is not plan configuration**: it belongs
to the **extract** (H-196). Changing it means re-extracting (§4).

### 5.2 The matrix

Moments: **M1** before sign-off 1 · **M2** after sign-off 1 (GATE 3–4.5) · **M3** after sign-off 2, before
loading · **M4** during or after the load.

| Change | What becomes `STALE` | Gates repeated | M1 | M2 | M3 | M4 |
| --- | --- | --- | --- | --- | --- | --- |
| **Rulepack** (new promoted version) | Plan proposal and dry run; the tranches of the pairs whose operations use a changed rule | GATE 2 (re-proposal, see §5.3) → GATE 3–4.5 of those pairs | Nothing to re-sign | Sign-off 1 of the diff | Sign-off 1 of the diff **and** sign-off 2 | Corrective reload child run (§2.3) |
| **Config `[semantics]`** | What depends on the parameter: with `rows_per_block`, every tranche (idempotency keys do not change, `docs/04` §5.3); with a GATE 2 threshold, the proposal and the dry run | GATE 2 → GATE 3–4.5 of what is affected | Nothing | Sign-off 1 of the diff | Sign-off 1 of the diff and sign-off 2 | Child run |
| **Config `[runtime]`** | Nothing | None | Nothing | Nothing | Nothing | Nothing; only `CONFIG_CHANGED` and the run manifest |
| **Binary / engine version** | Nothing if `compat.toml` declares the version compatible; otherwise the run cannot continue (code 9) | GATE 0 | Nothing | Nothing if compatible | Nothing if compatible | If incompatible: finish with the run's version (side-by-side install, `docs/14` §11) or a new run |
| **Contract** (drift or re-baseline, `docs/04` §2.14) | If the diff touches a mapping: the plan and the tranches of those pairs. If it touches none: nothing | `contract rebaseline` (`CONTRACT_REBASELINE`); if it touches a mapping, GATE 2 → GATE 3–4.5 of those pairs | Nothing (the contract is not signed yet) | Signed diff; if it touches a mapping, sign-off 1 of the diff | Signed diff and sign-off 2 (the contract hash is in it) | GATE 5 stops with `CONTRACT_DRIFT`; re-baseline and, if it touches a mapping, child run |
| **Extract** (re-extraction) | The whole run: it is another extract | All of them, in a **new run** (§4) | New run | New run | New run | New run (`--scope delta` if appropriate, §4.5); removed rows per §4.4 |
| **Policy** (decided in the queue) | The tranches with rows of the pattern (`policy_hash` per pair, bitmap of `docs/04` §2.10) | GATE 3–4.5 of those tranches | Goes into the plan before signing | **Amendment**: N policies applied mechanically in one amendment (`amend apply`, `AMENDMENT_APPLIED`), with no separate signature; shown item by item at sign-off 2 (H-210b) | Amendment and sign-off 2 | Child run |
| **Intervention** (`docs/11`) | The tranche that contains it (`exec_hash`) | GATE 3–4.5 of that tranche | Nothing | Does **not** invalidate sign-off 1: it is reported at sign-off 2 (H-100) | **Invalidates sign-off 2** (`APPROVAL_INVALIDATED`) | Child run |

Reading rules:

- "Sign-off 1 of the diff" is a sign-off 1 limited to what changed (`docs/04` §3.2.6); what did not change is
  not signed again.
- A re-signed sign-off again requires its `EVIDENCE_ACKNOWLEDGED` items (`docs/04` §2.16, §4.5.1).
- In M4, if the load is in progress, it is paused first (`load.pause`, which finishes the batch in flight).
  What was already written stays in the ledger and is fixed by the child run.
- SPC configuration (`spc.toml`) is no longer a row of this matrix: SPC and the statistical discriminator
  were removed from scope (H-210e, H-196).

### 5.3 New rulepack: re-propose without undoing what was approved

Changing the rulepack cannot turn a sign-off 1 into a proposal from scratch. When re-proposing:

1. Each **approved** mapping of the current plan enters the assignment as a **"claimed" gate**: its
   (column, field) pair is fixed before the assignment is solved (`docs/04` §2.6), the same way successive
   pinning fixes pairs. The rest is assigned around it.
2. A claimed mapping whose rules changed gets `STALE_EVIDENCE` (`docs/04` §3.2.7) and goes back to the queue
   **without losing its target**: the Supervisor reviews the new evidence, and does not reassign.
3. Only mappings that were not approved (or that the Supervisor releases) are proposed again.

This way a change in a date rule does not move a column that was already correctly assigned.

---

## 6. Project close (H-109)

### 6.1 The act

The project is closed with an **act** (`crucible.close_act.v1`, `docs/20` §3.6) in `close_act.json`. It is
not a new gate: it is the human acceptance of the result of all the runs (`docs/04` §9.2).

```text
crucible close --project <project_id> [--correction-window-days <n>] [--retain-extract]
```

- Method `project.close`, capability **`APPROVE_CLOSE`**, which requires **two signatures**: one from a
  **Supervisor** and one from a **Release**, each with its own call and re-authentication (`docs/03` §12).
- The first call builds the act and signs; the second reviews the same act (same hash) and signs. Each
  signature emits `CLOSE_ACT_SIGNED`; with the second, **`PROJECT_CLOSED`** is emitted with the act's hash,
  and the project moves to `CLOSED`.
- Each signature shows the chain root so it can be written down off the machine (external anchor,
  `docs/04` §4.5.1) and leaves `CHAIN_ANCHORED`.
- If the same person holds both roles, `SAME_ACTOR_BOTH_APPROVALS` is recorded (I2).
- **The signed act is immutable (H-176).** Between the first and the second signature, the first signer may
  withdraw (`APPROVAL_WITHDRAWN`, §7). Once both signatures exist, nothing in the act changes; a later
  problem is handled by reopening (§6.4) and a **new** act.
- **Act sequence (H-176).** The act carries `sequence` (1 for the first act) and, from the second act on,
  `supersedes: <hash of the previous act>`. The previous act stays valid as a historical record.
- **External sign-offs (H-202).** QA and the clinical data owner are not tool roles. Their sign-offs (for
  example, the UAT sampling plan and its result, H-209, or the Vault Compare XLSX showing sandbox
  configuration = prod, H-217) are recorded as **`external_signoffs[]`**: reference, role, and hash of the
  attached document. They are attached with `crucible signoff attach` (method `signoff.attach`, capability
  **`ATTACH_SIGNOFF`**, Supervisor or Release, event **`EXTERNAL_SIGNOFF_ATTACHED`**) and appear in the
  sign-off 2 evidence and in the close act.
- **Required external sign-offs (H-247).** The project setting `required_external_signoffs` lists, per
  point (`signoff_2`, `close_act`), the roles whose external sign-off must be attached before that point
  can be signed, for example `{ point = "close_act", role = "sponsor_qa" }`. The host refuses the
  sign-off with exit code 2 while one is missing. Default: `close_act` requires `sponsor_qa`; a project
  can add more, and can remove it only with a reason recorded in the project's configuration event. This
  is the supported path for signatures with regulatory weight in the MVP (`docs/14` §1.3.1).
- **Legacy evidence in the act (H-228).** The act's evidence includes the loss and exclusion register and
  the legacy audit archive (criteria 10 and 11 of §6.2). The archive is the certified copy of the legacy
  audit trail, kept with join keys so audit trail and Vault data can be re-joined; it is not replayed into
  Vault (`docs/23` §6). Both are retained for the regulatory retention period, the archive encrypted
  because it holds legacy values, per the single retention table (`docs/14` §4.1).
- **Within the portfolio (H-232).** The act closes one study. It is never signed in a batch session
  (`docs/24` §6.3); `PROJECT_CLOSED` moves the study to `CLOSED` in the study state machine (`docs/24` §2).

### 6.2 Explicit criteria

The engine checks all of them before accepting the first signature. If one is missing, it rejects with code
2 and says which.

| # | Criterion |
| --- | --- |
| 1 | No `ACTIVE` run: all are `CLOSED`, `SUPERSEDED` or `ABANDONED` (H-180) |
| 2 | At least one `CLOSED` run, and each `CLOSED` run has GATE 5.5 on `identity_prod` closed and its final report signed |
| 3 | The `prod` ledger matches V (§3.4) at the last GATE 5.5, with no open `READBACK_MISMATCH` |
| 4 | Every row of each extract that a delivering run used has a `final_row_status` **per pair** (`docs/03` §6.3, H-193): from its reference run (§6.3), or `NOT_MAPPED` for tables that feed no object. No `pending_decision`, no `UNRESOLVED_FLAGGED` pattern, no open arbitration. **No row loss (H-250):** no row is in quarantine, and every row of A that did not reach V has row outcome `NO_INFORMATION` (proven) or `SPONSOR_DECLINED` (`docs/03` §2.5) |
| 5 | `DEST_REJECTED` and `HELD` are **zero**, or every row in those states is **accepted** with its own reason through `crucible accept-unloaded` (method `rows.accept_unloaded`, event **`UNLOADED_ACCEPTED`**, capability **`ACCEPT_UNLOADED`**, which requires **both** a Supervisor and a Release, H-184). **H-250:** an accepted row is `SPONSOR_DECLINED` and requires the sponsor's external sign-off (role `sponsor_data_owner`, `ATTACH_SIGNOFF`) referenced in the `UNLOADED_ACCEPTED` event; without it the acceptance is refused. The default path stays "fix through a child run" (§2.3); XP-301 fixes the 6 `VS` + 23 `LB` in `run_3` |
| 6 | No "in V, absent from A" removal left undecided (§4.4, `REMOVALS_DECIDED`) |
| 7 | The `test` ledger has no live records (`reset-test`), or the remaining ones are declared with their reason |
| 8 | Evidence package exported for each `CLOSED` and `SUPERSEDED` run (`EVIDENCE_EXPORTED`) |
| 9 | Extract retention decision taken (§6.5): `--retain-extract`, or a declaration of what is verifiable without it |
| 10 | **Loss and exclusion register** (`crucible.loss_register.v1`, `docs/23` §7) signed at the sign-off 2 of every delivering run (`LOSS_REGISTER_SIGNED`), with no item left without a decision; the act carries its hash and its item counts per reason code and per source outcome (`NO_INFORMATION`, `SPONSOR_DECLINED`, `QUERY_NOT_TRANSFERABLE`, …) and the number of `ARCHIVED_ONLY` rows (H-228, H-249) |
| 10b | **Design changes (H-249).** Every `crucible.design_change.v1` of the project is complete (every item decided, sponsor's sign-off attached) and applied with verification `EXACT`, or its rejected items are `SPONSOR_DECLINED` with the sponsor's sign-off; no source column is `NEW_ITEM` without `DESIGN_CHANGE_APPLIED`. The act carries their hashes (`design_changes`, `docs/20` §3.6) |
| 11 | **Legacy audit archive** (`crucible.audit_archive.v1`, `docs/23` §6) written (`AUDIT_ARCHIVED`) from the final extract, with its join-key index verified against the `prod` ledger; the act carries its hash and its record count (H-228) |
| 12 | **End-to-end lineage A → B → V (H-251).** The final closure of `docs/04` §5.13 is complete on 100 % of cells: for every cell of A the expected value in V equals the value read back at the structural key its lineage names, and every value CRUCIBLE wrote to V traces back to cells of A; differences are only classified `RULE_EFFECT`s. The engine and `verifier-py` computed it independently with equal results; the act carries `lineage_root_abv` (`docs/20` §3.6) and the `lineage_root_ab` signed at sign-off 2 |

### 6.3 Final state per row

The act carries the `final_row_status` counts **per pair `table→object`** (H-193), and per destination
object as a sum of its pairs. Per-table sums are not used: with `object_split` a row has one status per
pair, and a table that feeds no object has no pair.

**Which run gives each status (H-181).** For each (pair, key), the act takes the `final_row_status` from the
key's **reference run**: its last writer in the ledger (§3.2). For keys that are not in the ledger (never
sent: rejected, quarantined, held…), it takes the status from the newest `CLOSED` run. A row is therefore
never counted twice when a child run reloaded it.

The counts have to match the load invariants (`docs/04` GATE 5.5, `docs/04` §7.1):

```text
LOADED_CREATED + LOADED_UPDATED + LOADED_UNCHANGED + DEST_REJECTED = sent
HELD = held (load_hold)
NOT_SENT = rows of A that did not reach B in that pair (rejected, exploded_empty); 0 quarantined at close (H-250)
NOT_MAPPED = rows of tables that feed no destination object
```

`LOADED_UNCHANGED` is the per-record WARNING no-op of the bulk API (H-213). Per run,
`|B rows| = sent + held + not_resent` (§2.4).

The row-by-row detail stays, without values, in the ledger (loaded rows) and in `load\holds\` (held rows);
the `NOT_SENT` rows are derived from the coverage matrix (`docs/04` §7).

### 6.4 Purge hold and reopening (H-176)

- The act declares a **correction window** in days (`correction_window_days`, default 30). It starts with
  `PROJECT_CLOSED`. Since H-176 it survives **only as a purge hold**: it does not allow changing the act.
- **During the purge hold nothing with PHI is purged**: `purge` refuses (code 2). This way, if the business
  finds a problem in V, the extract and B are still there to fix it (hypercare, §6.7).
- **If a problem appears after the close**, the project is **reopened**:
  1. `crucible project reopen` (method `project.reopen`, capability **`REOPEN_PROJECT`**, Supervisor or
     Release), with a reason and re-authentication; event **`PROJECT_REOPENED`**. Both signers of the act
     are notified. The project returns to `OPEN`.
  2. The problem is fixed with a corrective **child run** (§2.3).
  3. A **new** act is built and signed again by both roles: `sequence: 2` (or the next number) and
     `supersedes: <hash of the previous act>`. The new act starts a new purge hold.
- The original act **stays valid** as a historical record; it is not withdrawn or edited.
- **After the purge hold**, reopening is allowed only if the extract was retained (`--retain-extract`):
  without it, B cannot be regenerated for a child run. Whatever was purged and can no longer be verified is
  declared in the new act (§6.6).

### 6.5 What is retained and what is purged

```text
crucible purge --project <project_id>          (Release, PURGE; only after the purge hold)
```

**The retention table is the one in `docs/14` §4.1** (H-205); this document does not restate it. In
summary of its effect here: the evidence without PHI (chains, anchors, manifests, plans, reports, acts,
the ledger of each identity) is retained; the extract is retained only with `--retain-extract`; B and the
other artifacts with PHI or with values sent to the destination are purged; K and the data key stay in
escrow (`docs/14` §4.3). If the extract is retained, B can be **regenerated** from extract + plan + engine
version.

The purge emits `PURGE_EXECUTED` with the list of deleted paths and their hashes. The event and the list
are retained.

### 6.6 What remains verifiable after the purge (H-97)

| Can be verified | Without K | With K (escrow) | With K and retained extract |
| --- | --- | --- | --- |
| Signatures, chains, Merkle roots, external anchors | ✅ | ✅ | ✅ |
| Coverage and counts (manifests, act) | ✅ | ✅ | ✅ |
| Which V records CRUCIBLE wrote and with which key (ledger) | ✅ | ✅ | ✅ |
| That a specific natural key is in the keymap or in the ledger | — | ✅ | ✅ |
| Data digests of A | — | — | ✅ |
| Re-derive B and compare its digests with the manifests | — | — | ✅ (with the run version's `verifier-py`) |

The act says which of the three columns applies. **Without a retained extract, data verification ends at
the purge**, and what is kept proves that the process was intact, not that each value was. The earlier
version said "the RAW is still in A"; A is a legacy system that goes away, so that was no guarantee.

### 6.7 Hypercare (H-209, H-188)

During the purge hold the business uses V and reports problems. The **Hypercare** screen (`docs/10`) is the
intake: issue → `remote_id` → triage → corrective child run.

1. **Intake.** The issue gives a V record (`remote_id`). `crucible goto --remote-id` (`docs/02` §B.8) finds
   the key, the reference run, the tranche and the decisions behind it.
2. **Triage.** Data defect in the migration → child run (reopening the project first if it is `CLOSED`,
   §6.4). Business edit or configuration issue in V → outside CRUCIBLE, recorded on the issue.
3. **Corrective reload with read-back (H-188).** Before a corrective reload, the child run reads back the
   target keys from V. If V differs from the ledger's `b_row_digest` (after `readback_normalize`), the row
   is held with **`load_hold = DEST_MODIFIED_SINCE_LOAD`** (also a reason code): a business user edited it
   after the load, and an `upsert` would overwrite that edit silently. The field-by-field diff at the
   correction's sign-off 2 shows the **current V value**, not only what CRUCIBLE wrote.
4. **UAT.** The business UAT sampling plan (sample size, sign-off) is attached as an `external_signoff`
   (§6.1) for sign-off 2.

---

## 7. Rollback actions (H-166)

### 7.1 Table

| Action | Command (method) | Capability | Event | What it invalidates | When it is not possible |
| --- | --- | --- | --- | --- | --- |
| **Withdraw sign-off 1** | `crucible approve withdraw --project … --run … --approval <sign-off 1 event>` (`approval.withdraw`) | `APPROVE_GATE2`; only the signer | `APPROVAL_WITHDRAWN` | The run can no longer transform with that plan; if sign-off 2 existed, it is invalidated too (`APPROVAL_INVALIDATED`). Finished tranches do not become `STALE` (the plan did not change): if the same plan is signed again, they still hold | Once the load on `identity_prod` has started: what was loaded is already justified by that sign-off. It is fixed with a child run |
| **Withdraw sign-off 2** | `crucible approve withdraw --project … --run … --approval <sign-off 2 event>` (`approval.withdraw`) | `APPROVE_GATE4`; only the signer | `APPROVAL_WITHDRAWN` | GATE 5 does not start; nothing else | From the first batch sent to `identity_prod` |
| **Withdraw a close-act signature** | `crucible approve withdraw --project … --approval <act signature event>` (`approval.withdraw`) | `APPROVE_CLOSE`; only the signer | `APPROVAL_WITHDRAWN` | The act is not signed; the project stays `OPEN` | **Once both signatures exist** (H-176): the act is immutable; use reopen |
| **Reopen project** (H-176) | `crucible project reopen --project … --reason "<text>"` (`project.reopen`) | `REOPEN_PROJECT` (Supervisor or Release) | `PROJECT_REOPENED` | The project returns to `OPEN`; the signed act stays valid as history; a child run and a new act (`sequence`, `supersedes`) follow (§6.4) | After the purge hold if the extract was not retained (§6.4) |
| **Abandon run** | `crucible run abandon --project … --run … --reason "<text>"` (`run.abandon`) | `RUN` | `RUN_ABANDONED` | The run moves to `ABANDONED` (terminal); its jobs are cancelled; its sign-offs no longer serve. Its artifacts are kept until the purge. What it wrote to `identity_test` stays in the `test` ledger | If the run wrote to `identity_prod` (§7.2) |
| **Cancel job** | `job.cancel`; in the CLI, `Ctrl+C` on the command that launched the job, or `crucible job cancel --project … [--run …] --job <job_id>` | That of the method that launched the job | `JOB_CANCELLED` | Nothing sealed. The partial work is discarded: the tranche in progress (redone on resume); in GATE 1, the partial extract (`EXTRACT_ABORTED`, complete re-extraction); in GATE 5, the batch in flight is finished and no more are sent (resume of `docs/04` §5.5) | — |
| **Re-extract** (H-177) | `crucible extract --project … --config … --previous <extract_hash>` (`extract.start`) | `EXTRACT` | `EXTRACT_WRITTEN` | Nothing of the previous extract or its runs. A new run (`run new --extract`) is needed to use it, and it inherits no sign-offs; interventions and row decisions are re-targeted or `STALE` (§4.3) | With the project `CLOSED` |
| **Reset the test ledger** (H-220) | `crucible ledger reset --project … --identity test --reason sandbox-refresh` (`ledger.reset`) | As in `docs/14` §1 | `LEDGER_RESET` | The stale `test` ledger is no longer used; the next rehearsal starts from an empty one (§3.6) | For `prod`: it does not exist |

All of them require a **reason** and, those that withdraw a signature or reopen the project,
**re-authentication** (`docs/14` §1.3; the single list is the "reauth" column of `docs/03` §12). In the
interface they are on the "Sign-off 1", "Sign-off 2", "Run history", "Load and readback" and "Close act"
screens (`docs/10`), with the text of what they invalidate before confirming.

### 7.2 Why a run that wrote to production is not abandoned

What a run wrote to `identity_prod` is part of the delivered migration (§2.4) and is in the ledger.
Abandoning that run would leave records in V with no reference run to justify them. Therefore:

- it is finished with its GATE 5.5 (and ends `CLOSED`), even if the result is bad;
- what is wrong is fixed with a corrective **child run**, after which the run ends `SUPERSEDED` if the
  child covers all its keys with discrepancies (H-180), or deleted with `purge-dest` (Release executes,
  Supervisor confirms; irreversible, H-194, H-218).

---

## 8. End-to-end sequence with the CLI

> **Origin (H-222).** Until round 4 this section used the earlier synthetic reference case (history in
> `docs/19`). That case is retired: the target is now a
> Vault EDC casebook and one study never has hundreds of thousands of subjects. The reference case is study
> **XP-301**. Its numbers are stated only in `docs/10` §0.3; this section cites them.

Reference case: study **XP-301** (synthetic phase III, produced by the C_massive generator, `docs/25` §5).
The source is a legacy EDC export package read with source profile **`generic_odm`** (ODM 1.3.2 with audit
records, SAS XPT datasets, `queries.csv`): datasets `DM`, `SV`, `VS`, `LB` (central lab), `LBLOC` (local
lab CRF), `AE`, `CM`. The target is the Vault EDC study design of the **V_vault** set (`docs/25` §2),
snapshotted as its Casebook Design Export (`cde.json`, `docs/23` §3): forms `DM`, `VS`, `LB` (repeating
item group per test; `LB` and `LBLOC` are unioned into it with `union_tag`), `AE` and `CM` (log forms);
`SV` gives the events, their dates and the did-not-occur events. The sink is `sink_edc_migrator_package`
(`docs/23` §5.1). Mapping template `generic_odm/cdash-core@3` (`docs/24` §4.3). Project `prj_xp-301`;
config `config\xp-301.toml`. The study runs inside the portfolio (`docs/24`), in wave `W2`. The exact
signature of every command is in `docs/14` §1 (H-179).

Each line states the role that runs it. The actor is the Windows account of whoever launches the command
(identified by the engine host through the pipe, `docs/20` §7.1, H-174); there is no `--actor`. Run ids
(`run_1`, `run_2`, …) are assigned by the host (H-174). This example follows XP-301 (`docs/10` §0.3.5,
H-243): `run_1` rehearsed on a pre-freeze extract and was abandoned (re-extraction note at the end of §8);
the commands below are those of the **production run `run_2`**, created on the final extract taken after
the sites' data-entry freeze; the corrective child run is **`run_3`** (§8.5). Steps
marked **(scheduler)** are started by the portfolio scheduler after `portfolio run`, on behalf of the
Operator (`docs/24` §3.3); the Operator may also run them by hand with the same command.

### 8.1 Project, portfolio, extract and rulepack

```bat
:: Operator — creates the project: its K (or imports K_idem of its idempotency_domain from escrow),
::   its identities, target_application and sink, source_profile generic_odm and the pinned mapping
::   template generic_odm/cdash-core@3, all recorded in project.json (PROJECT_CREATED; H-175, H-222–H-227)
crucible project create --project prj_xp-301 --config config\xp-301.toml

:: Operator — enqueues the study in the portfolio, wave W2 (STUDY_ENQUEUED; study state INTAKE, docs/24 §2)
crucible portfolio add --project prj_xp-301 --priority 3 --wave W2

:: Operator — project-level GATE 0 (#1–5, 7, 8, 11–14, including firewall/egress) must pass
::   before the first extract (H-178); extract re-runs it and refuses to start if it fails
crucible preflight --project prj_xp-301

:: Operator (scheduler) — GATE 1: the generic_odm adapter reads the ODM file, the SAS datasets and
::   queries.csv; extract + index + profile + pre-classification of the seven datasets
crucible extract --project prj_xp-301 --config config\xp-301.toml
::   → extract_hash b3:9f2a…

:: Operator — rulepack draft from the profile, seeded by the profile's PHI-free rulepack seed
::   (docs/24 §4.2; stored encrypted under projects\prj_xp-301\rulepacks\)
crucible rulepack draft --project prj_xp-301 --from-profile b3:9f2a…
:: Supervisor — promotes the reviewed rules
crucible rulepack promote --project prj_xp-301 --draft rpd_1 --rules all
```

### 8.2 Run and GATE 2

```bat
:: Operator (scheduler) — creates the run on the extract (RUN_CREATED; ACTIVE)
crucible run new --project prj_xp-301 --extract b3:9f2a…

:: Operator (scheduler) — snapshots the contract of identity_test and identity_prod: the study design
::   as cde.json at its casebook version (contract only; H-178, H-226). Study state PROFILED
crucible contract snapshot --project prj_xp-301 --run run_2

:: Operator (scheduler) — GATE 2, template first (H-227, docs/24 §4.4): the pairs of
::   generic_odm/cdash-core@3 are claimed (DM, VS, LB, AE, CM items; SV → events and did-not-occur);
::   scoring covers what the template does not; structural keys and sequence numbers are derived
::   deterministically (H-225). The LB/LBLOC union with union_tag comes from the template (H-118
::   still holds: a union is never proposed by the assignment, here it is declared by the template).
::   Study state MAPPED
crucible plan propose --project prj_xp-301 --run run_2
crucible plan review --project prj_xp-301 --run run_2
::   → diff against the template: the uncovered column DM.ETHNIC_OTHER_TEXT has no target item in
::     casebook version 1 (NO_TARGET_ITEM); the triage classifies it CLINICAL and DM.AGE REDUNDANT
::     (H-249); pattern P-017 (LBLOC collection dates ambiguous dd/mm vs mm/dd, T3) is in the
::     queue before sign-off 1. Counts: docs/10 §0.3

:: Operator — submits the design change drafted by CRUCIBLE (one new item ETHOTH on form DM,
::   with the search evidence; DESIGN_CHANGE_PROPOSED). Supervisor — reviews the item alone, with
::   re-authentication (DESIGN_CHANGE_APPROVED). Supervisor — attaches the sponsor's external sign-off.
::   Operator — exports the specification for the study designer (design_change_spec, H-249)
crucible design-change propose --project prj_xp-301 --run run_2 --dataset DM
crucible design-change review --project prj_xp-301 --change DC-C-01 --item 1 --decision approve
crucible signoff attach --project prj_xp-301 --change DC-C-01 --role sponsor_data_owner --reference DM-XP301-04-DC1 --file <signed pdf>
crucible design-change export --project prj_xp-301 --change DC-C-01
:: The study designer applies it in the vendor's tool (test sets: vaultsim apply-design-change) as
::   casebook version 2 in both environments. Operator — reads the new design and verifies it
::   (EXACT: only DM.ETHOTH added; DESIGN_CHANGE_APPLIED), then re-baselines and re-runs GATE 2
crucible contract snapshot --project prj_xp-301 --run run_2
crucible design-change verify --project prj_xp-301 --change DC-C-01
crucible contract rebaseline --project prj_xp-301 --run run_2
crucible plan propose --project prj_xp-301 --run run_2

:: Supervisor — decides P-017 with a date policy (T3; the decision and its counts: docs/10 §0.3)
crucible decide --project prj_xp-301 --run run_2 --pattern P-017 --action … --reason "…"

:: No silent extension: CRUCIBLE never changes the study design by itself (H-226). A legacy value with
::   no code in the design's codelist is CODELIST_CODE_UNKNOWN and is resolved by a map_enum to an
::   existing code or by a codelist extension through the same design change path (H-249)

:: Supervisor — reviews the diff against the template, confirms each evidence item and signs sign-off 1
::   (not green lane: the diff is not empty and P-017 was open, docs/24 §6.2). Study state SIGNED_OFF_1
crucible ack --project prj_xp-301 --run run_2 --item <id>   # once per required item; `plan review` lists them
crucible approve --gate 2 --project prj_xp-301 --run run_2 --plan b3:51c0…
```

### 8.3 GATE 3 to GATE 4.5

```bat
:: Operator (scheduler) — transformation, two auditors in parallel, GATE 4 and rehearsal in the study's
::   test environment (identity_test, GATE 4.5). With sink_edc_migrator_package the rehearsal package is
::   written (PACKAGE_WRITTEN), loaded by the vendor's loader outside CRUCIBLE, and read back (docs/23
::   §5.1, §8); it counts against the study's loader budget (docs/24 §3.4).
::   (run-level GATE 0 checks #6, 9, 10 run here, H-178)
crucible run start --project prj_xp-301 --run run_2
crucible status --project prj_xp-301 --run run_2

:: Supervisor — the patterns of the amendment (P-024: weight recorded in pounds at 3 sites;
::   P-025: weight outside [20, 300] kg) and the LB pattern P-026 (H-250: 35 LBLOC rows whose visit
::   does not exist go to the unscheduled event group UNS). Decisions and counts: docs/10 §0.3
crucible decide --project prj_xp-301 --run run_2 --pattern P-024 --action … --reason "…"
crucible decide --project prj_xp-301 --run run_2 --pattern P-025 --action … --reason "…"
crucible decide --project prj_xp-301 --run run_2 --pattern P-026 --action CHANGE_OPS --reason "Visit not recorded in the legacy EDC; confirmed with the sites"
:: Supervisor — groups the decided policies into one amendment; applying it is mechanical, with no
::   separate signature: sign-off 2 shows it item by item (AMENDMENT_APPLIED, H-210b)
crucible amend propose --project prj_xp-301 --run run_2
crucible amend apply --project prj_xp-301 --run run_2 --amendment amd_1

:: Supervisor — the 37 LBLOC rows whose visit does not exist in SV (T5, HIERARCHY_INCOMPLETE: the
::   vendor's loader would silently drop a partial hierarchy, H-225). No row is skipped (H-250): SKIP is
::   only for rows proven NO_INFORMATION. 35 are placed in the unscheduled event group UNS by policy
::   P-026 (CHANGE_OPS -> assign_unscheduled, docs/21 §0.7), decided above with P-024/P-025 and carried
::   in the same amendment amd_1
:: Supervisor — the other 2 are fixed one by one with CORRECT (the visit key is corrected to an existing
::   visit, with the site's confirmation) through `crucible intervene` (docs/11)

:: Automatic (H-185) — the coordinator job re-runs GATE 3–4.5 for the re-queued tranches. Each
::   re-rehearsal first runs a scoped reset-test --run run_2 of this run's own earlier test writes.
::   `status` then reports "ready for sign-off 2"; study state REHEARSED. Optional full rehearsal
::   (k = 1): measures the production duration (§9.5)
crucible status --project prj_xp-301 --run run_2

:: Operator — signed report of GATE 4 and of the rehearsal
crucible report --project prj_xp-301 --run run_2
```

### 8.4 Sign-off 2, cutover, load and readback

```bat
:: Release — confirms the evidence, including the amendment item by item, the 37 row decisions and the
::   applied design change DC-C-01, the loss and exclusion register item by item (DM.AGE REDUNDANT; the
::   312 form-level legacy queries that are QUERY_NOT_TRANSFERABLE; docs/10 §0.3), and signs sign-off 2 (0 OPEN patterns, H-192):
::   APPROVAL_SIGNED and LOSS_REGISTER_SIGNED. Study state SIGNED_OFF_2
crucible ack --project prj_xp-301 --run run_2 --item <id>   # once per sign-off 2 evidence block
crucible approve --gate 4 --project prj_xp-301 --run run_2

:: Cutover window per study inside wave W2 (§9, docs/24 §8.2). In XP-301 the sites' data entry was frozen
::   before the final extract that run_2 uses, so the load scope is full and no delta run is needed;
::   otherwise the final extract and a delta run come here. Study state CUTOVER. Then Release — go/no-go
::   (GO_NO_GO_RECORDED, H-189, H-231)
crucible cutover record --project prj_xp-301 --run run_2 …

:: Release — GATE 5 on identity_prod (GATE 5.1 re-checks the source fingerprint, H-187). With
::   sink_edc_migrator_package: the production package is written (PACKAGE_WRITTEN) in hierarchy order
::   (subjects and events before forms) and loaded by the vendor's loader (docs/23 §5.1)
crucible load --project prj_xp-301 --run run_2
::   → 6 VS forms rejected by the destination; their 23 dependent LB item groups held
::     (PARENT_NOT_LOADED). docs/10 §0.3
:: Release — GATE 5.5: value-level readback from the study data extract and the audit trail export,
::   item by item against B; every difference classified as migration difference or rule effect
::   (H-229, H-230, docs/23 §8, §9); invariants against the prod ledger; final_row_status
crucible verify --project prj_xp-301 --run run_2
:: Release — signed report and evidence. run_2 has discrepancies (6 rejected, 23 held), so it does not
::   end CLOSED: it stays ACTIVE until the child run of §8.5 covers them and then ends SUPERSEDED (H-180)
crucible report --project prj_xp-301 --run run_2
crucible evidence export --project prj_xp-301 --run run_2
```

### 8.5 If something must be fixed after the load

```bat
:: Operator — child run on the same extract (corrective reload, §2.3) for the 6 rejected VS forms and
::   their 23 held LB item groups
crucible run new --project prj_xp-301 --extract b3:9f2a… --parent-run run_2
::   → run_3; it carries run_2's interventions and ROWS_REVIEWED decisions (H-182); the cause of the
::     rejection is fixed (plan or intervention), GATE 2 (sign-off 1 of the diff, only if the plan
::     changes) to 5.5 is repeated only for what is affected, with upsert and CORRECTIVE_RELOAD; target
::     keys are read back first and items edited in V since the load are held as
::     DEST_MODIFIED_SINCE_LOAD (H-188); the commands are those of §8.2–8.4 with --run run_3. The child
::     uses one more load of the study's loader budget (docs/24 §3.4). When run_3's GATE 5.5 covers all
::     of run_2's keys with discrepancies, run_2 moves to SUPERSEDED (H-180); with run_3 CLOSED the study
::     state is RECONCILED
```

### 8.6 Close

```bat
:: Operator or Release — empties the test environment of what the rehearsals wrote
crucible reset-test --project prj_xp-301

:: Supervisor or Release — attaches external sign-offs (sponsor QA, data manager, UAT; H-202, H-234)
crucible signoff attach --project prj_xp-301 …

:: Supervisor — builds the act and signs (checks the criteria of §6.2, including the signed loss register
::   and the legacy audit archive of the 2.9 M legacy audit records with its join-key index, H-228;
::   no quarantined row and no unloaded row without the sponsor's sign-off, H-250; the end-to-end
::   lineage closure A -> B -> V with lineage_root_abv, H-251)
crucible close --project prj_xp-301 --correction-window-days 30 --retain-extract
:: Release — reviews the same act and signs: PROJECT_CLOSED; study state CLOSED
crucible close --project prj_xp-301

:: Release — after the purge hold
crucible purge --project prj_xp-301
:: Any role — verification of what is retained
crucible audit verify --project prj_xp-301
```

> **Re-extraction mid-project (§4):** `crucible extract --project prj_xp-301 --config config\xp-301.toml
> --previous b3:9f2a…` produces another extract with its diff by key; then `crucible run new --project
> prj_xp-301 --extract <new> --parent-run run_1 [--scope delta]` and the sequence of §8.2–8.4. The earlier
> run is closed (if it loaded) or abandoned (`crucible run abandon --project prj_xp-301 --run run_1
> --reason "Extract replaced"`). At cutover, this is the final extract and the delta run of §9. In XP-301
> this is how `run_1` (pre-freeze extract, rehearsal only) was abandoned and `run_2` created on the final
> extract.


---

## 9. Cutover (H-189)

### 9.1 What it is

Cutover is the controlled step from the legacy system to V: freeze A, take the final extract, load what
changed since the bulk load, decide go/no-go, load inside an agreed window, verify, and hand over. Veeva's
own migration practice is to migrate most data ahead in batches and run a **delta at cutover**, with a
dedicated migration user, dry runs in a sandbox built from prod, and access blocked for non-Admin users
during the load (Veeva, *Migration Best Practices*,
<https://limited.veevavault.dev/migrations/references/migration-best-practices/>). The **Cutover** screen
(`docs/10`) shows this section's steps and their state.

**Per study, inside a wave (H-231).** In the portfolio, cutover is planned by **wave** (`docs/24` §8) and
executed **per study**: each study has its own freeze, final extract, delta run, go/no-go, load and
readback, and a study that slips leaves its wave without affecting the others. For a live clinical study
the "legacy freeze" of step 2 is a **site data-entry freeze** in the legacy EDC (§9.10). Study
environments map to identities: development and test to `test`, production to `prod`. While a study is
in this section's steps its study state is `CUTOVER` (`docs/24` §2), and its automatic work goes first in
the capacity scheduler (`docs/24` §3.3).

### 9.2 Sequence

| # | Step | Who | Record |
| --- | --- | --- | --- |
| 1 | **Bulk load** done earlier: one or more runs `CLOSED` on `identity_prod` (§8.2–8.4) | Operator, Supervisor, Release | `RUN_CLOSED` |
| 2 | **Legacy freeze**: A becomes read-only for the business. For a live study, the **site data-entry freeze** of the study (§9.10, H-231) | Source owner; for a study, its data manager (outside CRUCIBLE) | `source_freeze_ref` in the final extract's manifest (§4.6, H-187) |
| 3 | **Final extract** with `--previous <extract of the bulk load>` | Operator | `EXTRACT_WRITTEN`, diff by key (§4.2) |
| 4 | **Delta run**: `run new --extract <final> --parent-run <bulk run> --scope delta` (§4.5) | Operator | `RUN_CREATED` |
| 5 | GATE 2–4.5 of the delta, sign-off 1 of the diff, re-rehearsal, sign-off 2. The final rehearsal before sign-off 2 reads back 100 % (H-208) | Operator, Supervisor, Release | `APPROVE_GATE2`, `APPROVE_GATE4` events |
| 6 | Removed rows decided (§4.4) | Supervisor | `REMOVALS_DECIDED` |
| 7 | **Go/no-go** checklist and decision (§9.3, §9.4) | Release | `GO_NO_GO_RECORDED`, `crucible.cutover.v1` |
| 8 | Access control on V switched on for the load (§9.9) | Destination owner (outside CRUCIBLE) | Declared in the checklist |
| 9 | **GATE 5** inside the window; GATE 5.1 re-checks the source fingerprint (§4.6) | Release | `SOURCE_FINGERPRINT_CHECKED`, `DEST_RESPONSE` |
| 10 | **GATE 5.5** (readback 100 %), final report | Release | `READBACK_COMPARED`, `RUN_CLOSED` |
| 11 | Access restored, go-live communicated, hypercare starts (§6.7) | Destination owner, Release | Communications log (§9.7) |

### 9.3 Go/no-go checklist

The checklist is built by the engine from the run's state and from declarations entered on the Cutover
screen. An item checked by the engine cannot be ticked by hand.

| Item | Checked by |
| --- | --- |
| Sign-off 2 of the run signed and not invalidated | Engine |
| Last rehearsal is current for the sealed tranche set and read back 100 % (H-208) | Engine |
| 0 patterns `OPEN`, 0 `pending_decision` rows (H-192) | Engine |
| Source fingerprint matches the extract (§4.6) | Engine (`source.fingerprint`) |
| Contract snapshot of `identity_prod` unchanged since sign-off 2; extensions applied in prod (H-191) | Engine |
| No pending reboot; Windows Update deferred for the window (`docs/04` GATE 0 #13, H-203) | Engine |
| Load window ≥ estimated duration from measured throughput (§9.5) | Engine, from the declared window |
| Calendar: the window avoids Vault General Release week and the weekend after (§9.8) | Engine, from the declared release dates |
| Access control during the load declared by the destination owner (§9.9) | Declaration |
| Rollback criteria agreed (§9.6) | Declaration |
| Communications plan and log started (§9.7) | Declaration |
| External sign-offs attached (UAT plan, QA; §6.1) | Engine checks they are present |
| Site data-entry freeze declared for the study, with the reference of the communication to sites (§9.10, H-231) | Declaration |
| Loss and exclusion register signed at sign-off 2 (`LOSS_REGISTER_SIGNED`, H-228) | Engine |
| Loader budget of the study leaves this load and one corrective reload (`docs/24` §3.4) | Engine |
| Load window ≤ the agreed freeze window minus the time to resume data entry in Vault EDC (§9.10) | Engine, from the declared windows |

### 9.4 The decision

```text
crucible cutover record --project <project_id> --run <run_id> …
```

- Method `cutover.record`, capability **`APPROVE_CUTOVER`** (Release), with re-authentication. Allowed only
  **after sign-off 2** of the run.
- Event **`GO_NO_GO_RECORDED`**; artifact **`crucible.cutover.v1`** (schema in `docs/20`): the checklist
  with each item's result, the declarations, the load window, the estimate, the rollback criteria, the
  communications log so far and the decision (`GO` or `NO_GO`) with its reason. No PHI.
- **`NO_GO`**: GATE 5 does not start. A new record is needed for a later window.
- **`GO`**: GATE 5 of the run may start inside the declared window (`docs/04` GATE 5).

### 9.5 Load window versus measured throughput

- The estimate comes from **measured** throughput, not from a nominal rate: records per hour measured in the
  full rehearsal (`k = 1`, H-185) or, failing that, in the last rehearsal, scaled to the rows the run will
  send. For XP-301 the estimate is built from the item values of `docs/10` §0.3 and the rate measured in
  its own full rehearsal (the round-4 example of 15.8 M rows is retired, H-222). A delta run sends only `ADDED` and
  `CHANGED` keys, so its estimate is usually far smaller.
- The estimate includes the GATE 5.5 readback (100 %, H-208) and the API time measured in the rehearsal;
  the broker backs off on Vault's burst limit (`docs/09`), so the measured time already includes delays.
- If the estimate does not fit in the window, the item fails: the answer is a longer window or `NO_GO`, not
  a reduced readback.

### 9.6 Rollback criteria

- **Deletes in V are irreversible**: Vault has no recycle bin for object records (H-218,
  <https://medical.veevavault.help/en/gr/33784/>). "Rollback" therefore never means restoring V.
- The criteria are declared before `GO`: which observations stop the load (for example, a threshold of
  `DEST_REJECTED` rows, any `READBACK_MISMATCH`, `EXTRACT_MISMATCH`, `CONTRACT_DRIFT`) and what follows each.
- The possible responses are only these: **pause** (`load pause`, `LOAD_PAUSED`; the batch in flight
  finishes); **fix forward** with a corrective child run (§2.3); or **delete** what this run wrote with
  `purge-dest` (Release executes, Supervisor confirms, H-194). The ledger is the only record of what was
  deleted.
- Legacy A stays frozen and available until the go-live is confirmed; reopening it for the business is the
  source owner's decision, recorded in the communications log.

### 9.7 Communications log

A log of the cutover's communications, without PHI: who was informed, when and of what (freeze start,
go/no-go, load start, pause or stop, load end, go-live, access restored). Entries are added on the Cutover
screen; the log is part of `crucible.cutover.v1` and of the run's evidence.

### 9.8 Calendar check

The window must avoid the **Vault General Release** week and the weekend after it (Veeva *Migration Best
Practices*, above). In General Release week, raw objects are also locked from configuration changes
(<https://platform.veevavault.help/en/gr/62987/>). The engine is offline, so the release dates are entered
by the destination owner on the Cutover screen; the engine checks the declared window against them. The
contract snapshot after a Vault release follows `docs/09` and H-203.

### 9.9 Access control during the load

While GATE 5 runs, business users must not edit the records being loaded. This is controlled **in V, by the
destination owner, outside CRUCIBLE**: **Configuration Mode** (blocks non-Admin users) or, for Clinical
Operations, **Study Migration Mode** (hides the study's data from non-Admins,
<https://general.veevavault.dev/clinical/migrations/guides/clinical>). The checklist records which one the
destination owner declared and when it was switched on and off. CRUCIBLE does not switch it.

> **Round 5 (H-222, H-240).** Configuration Mode and Study Migration Mode above are measures for Vault
> object records (`sink_vault_objects`). For Vault EDC casebook data, keeping sites out of the study's
> casebooks during the load is the site data-entry freeze of §9.10 plus whatever access control the study
> administrator applies in Vault, declared in the checklist; CRUCIBLE does not switch it (`docs/23` §5).

### 9.10 Site data-entry freeze of a live study (H-231)

A live study keeps collecting data in the legacy EDC until its cutover. The freeze is the window during
which **the study's sites stop entering data in the legacy EDC and have not yet started in Vault EDC**.

- **Declared, not enforced, by CRUCIBLE.** The study's data manager declares the freeze start (with the
  reference of the communication to sites) on the Cutover screen; it becomes the `source_freeze_ref` of the
  final extract (§4.6). Freezing the legacy EDC is done in the legacy system, outside CRUCIBLE.
- **Its length is the binding constraint.** The window must contain the final extract, the delta run up
  to sign-off 2, the go/no-go, the production load, GATE 5.5 and the hand-over. The go/no-go checklist
  compares the measured durations of these steps from the study's own rehearsal with the agreed freeze
  window (§9.3, §9.5).
- **Delta first.** Most data is loaded earlier in a bulk load (step 1) so that the freeze only covers the
  delta; with the Migrator package each load counts against the study's loader budget (`docs/24` §3.4).
- **End of the freeze.** Sites resume data entry in Vault EDC once GATE 5.5 closes without open migration
  differences and the go-live is communicated (communications log, §9.7). A `NO_GO` or a stop during the
  load keeps the freeze or, by the source owner's decision, reopens the legacy EDC; a reopened legacy EDC
  means a new final extract and a new delta run.
- **Per study.** Each study of a wave has its own freeze window; the wave only aligns them in the
  calendar (`docs/24` §8).
