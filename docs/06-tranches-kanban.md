# 06 — Tranches, Kanban and scheduler

This document solves the **audit choke** problem: auditing a block of 10⁶ rows in one go means a single
problem holds everything back.

---

## 1. Tranche: the unit of work

A **tranche** is the subset of rows of **one block of one source dataset, going to one target form**,
that share a **risk profile**. Its identifier is `<target form>/<source dataset>/<block>/<profile>`,
e.g. `LB/LBLOC/b0/T3` in the reference case XP-301 (`docs/10` §0.3). **It does not include a column**: a
tranche is a set of rows, not of cells.

- **Naming (H-222, H-225).** For the Vault EDC target the target object is a **form** of the study design
  and the source object is a **source dataset** of the legacy-EDC package (`docs/04` §1.8). The id has the
  same four parts as before (`<target object>/<source object>/<block>/<profile>`); only the names change.
  For the secondary sink `sink_vault_objects` (H-240) the target is still a Vault object.
- The **source dataset** is in the id because blocks are numbered per source: with `object_union`
  (`LB` ∪ `LBLOC` → form `LB`) there would be two `LB/b0/T1` (H-54); with the source they are
  `LB/LB/b0/T1` and `LB/LBLOC/b0/T1`. On screens where there is no ambiguity it is shortened to
  `DM/b0/T1`.
- **T6 does not form tranches**: it is a per-row flag. A tranche has one profile from T1–T5.

**It is not a partition by size: it is a partition by the nature of the problem.**

> Auditing by block chokes. Auditing by tranche lets the clean stretches move fast and the problematic
> ones slow down **without blocking the rest**.

---

## 2. The six profiles and when they are formed

| Tranche | Criterion | Formed in |
| --- | --- | --- |
| **T1 clean** | Everything maps without ambiguity, 100 % coverage | GATE 2 dry run |
| **T2 policy** | A data defect (typo, one-off) **resolved by an approved policy** | GATE 2 dry run |
| **T3 resolved ambiguity** | Format ambiguity **resolved by an approved policy** (e.g. "in this column, `dmy`") | GATE 2 dry run |
| **T4 defective** | A row that breaks **only a rulepack soft rule** (a range) **without** a policy: it goes to the queue (H-192) | GATE 2 dry run |
| **T5 uninsertable** | A mapped field whose final value is `ERROR`, breaks a hard contract constraint or has an unresolved reference, or is **ambiguous without a policy** (H-192); for the EDC target also a row with an incomplete casebook hierarchy (`HIERARCHY_INCOMPLETE`, H-225) or a codelist value with no code and no policy (`CODELIST_CODE_UNKNOWN`, H-226). Its rows stay `pending_decision` until an explicit decision (H-100) | GATE 2 dry run |
| **T6 multiplexed** | Flag: the row expands into N rows of B | GATE 2 dry run |

All are **re-verified in GATE 3** when transforming (`docs/04` §3.1).

> **T3 and T5 no longer overlap (H-57b).** Previously T3 was "ambiguity without a policy" and T5 included
> "ambiguous without a policy": the same condition, so T3 was unreachable. Now T3 is ambiguity **covered**
> by a policy (it does not count toward `manual_review_count`) and the uncovered one is T5 (it does count,
> `docs/04` §8.3). T3 is kept apart from T2 because ambiguity is the most silent risk (P3) and deserves to
> be audited separately.

> **No profile is formed in GATE 1 (H-08).** The earlier version formed T1–T4 in GATE 1 (according to
> `docs/04`) or T1–T3 in GATE 1 and T4 in GATE 3 (according to this document), but T2 needs policies and
> T3 a rulepack, which do not exist yet in GATE 1. What GATE 1 produces is a **pre-classification**
> (`docs/03` §6.1) that only serves to estimate the work in the Explorer.

> **The assignment comes from the dry run (H-111).** The second version formed them "in GATE 3", but the
> board put tranches in `PLANNED` **before** `TRANSFORMED`, and the profile depends on the result of the
> operations. Now the GATE 2 dry run (which already transforms the whole extract in counting mode,
> `docs/04` §2.10) writes the assignment to `tranches/assign/`. With the plan signed off, tranches exist
> before transforming, and GATE 3 recomputes each profile and checks that it matches.

---

## 3. The profile predicate (an algorithm, not prose)

```
inherited(row) =                                   -- evaluated first (H-183)
  PARENT_REJECTED     if a parent row is rejected        (cascade, docs/04 §2.7)
  PARENT_QUARANTINED  if a parent row is quarantined
  waits_for_parent    if a parent row is pending_decision (no profile, no decision of its own)
  none                otherwise

profile(row) =                                     -- only for rows with inherited(row) = none
  T5  if ∃ mapped field:  final_value = ERROR
                          ∨ breaks_hard_contract_constraint      (incl. mandatory absent without default,
                                                                  LENGTH_EXCEEDED)
                          ∨ unresolved_reference                 (orphan)
                          ∨ hierarchy_incomplete                 (EDC: HIERARCHY_INCOMPLETE, H-225)
                          ∨ codelist_code_unknown_without_policy (EDC: CODELIST_CODE_UNKNOWN, H-226)
                          ∨ ambiguous_without_policy
  T4  if ∃ cell: breaks_only_rulepack_soft_rule ∧ ¬policy        (and not T5)
  T3  if ∃ cell: format_ambiguity ∧ approved_policy              (and not T5/T4)
  T2  if ∃ cell: data_defect ∧ approved_policy                   (and not T5/T4/T3)
  T1  otherwise
```

- **Strict precedence: T5 > T4 > T3 > T2 > T1.**
- **T6 is an orthogonal flag**, not a level: a row can be `T1` and `T6` at the same time.
- The reason for each row's assignment is written to `tranches/assign/<block>.parquet`.
- **It is a pure function** of the values, the plan (policies are part of the plan), `v_lookup/` (the
  lookup in V frozen in GATE 2, `docs/04` §2.7) and the parents' dispositions (`inherited`): same A + same
  plan + same inputs → same tranches. Test 18.
- **The T4/T5 boundary is mechanical (H-192).** **T5** if any mapped field's final value is `ERROR`,
  breaks a hard contract constraint, or has an unresolved reference (and a format ambiguity no policy
  covers). **T4** if the row breaks **only** a rulepack soft rule (a range, e.g. P-025 in XP-301: `VS`
  weight outside [20, 300] kg, 9 cells, `docs/10` §0.3). A T4 row is insertable, but its pattern stays `OPEN` until a policy decides it: **sign-off 2
  requires 0 patterns `OPEN`** (`docs/04` §4.5.1), so no T4 row is loaded unreviewed.
- **T5 is not a rejection (H-100).** A T5 row stays `pending_decision` (`docs/03` §2.1) until someone
  decides `CORRECT`, `SKIP` or `QUARANTINE` (`docs/11`). If it is corrected, it is evaluated again and may
  move to another profile.
- **`HIERARCHY_INCOMPLETE` is T5 (H-225).** A row that cannot be placed in the full casebook hierarchy
  `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)`
  is T5 **before** the load, because the vendor loader silently drops partial hierarchies (`docs/04` §2.7,
  §3.5; `docs/23` §2). Example (XP-301): the 37 `LBLOC` rows whose visit does not exist in `SV` are T5 in
  tranches `LB/LBLOC/<block>/T5` and are decided as 35 rows to the unscheduled event group `UNS` (`assign_unscheduled`, pattern P-026) + 2
  `CORRECT` (`docs/10` §0.3); no row is skipped (H-250).
- **No target item is not a profile.** A column with no item in the design (`NO_TARGET_ITEM`) goes to the
  triage (`docs/04` §2.17.5): `dropped` with a `NO_INFORMATION` proof, or carried after a design change
  (H-249); it does not make its row T5.
- **Child rows inherit the parent's disposition (H-183).** The cascade (`docs/04` §2.7) no longer turns
  children into T5 rows:
  - A child of a **rejected** or **quarantined** parent inherits that disposition automatically:
    `a_cell_disposition = rejected` / `quarantined`, with reason code **`PARENT_REJECTED`** /
    **`PARENT_QUARANTINED`** and a pointer to the parent. It goes to `B/held/`. It is **not** a T5 pending
    decision and does **not** count toward `manual_review_count` (`docs/04` §8.3). Sign-off 2 lists these
    rows **grouped by parent**.
  - A child of a **`pending_decision`** parent **waits** for the parent's decision and needs none of its
    own. It does not count toward `manual_review_count`; sign-off 2 cannot be signed anyway while the
    parent is pending (`PENDING_DECISION`). When the parent is decided, the child tranches are re-queued
    (§4.3) and the child either inherits `PARENT_*` or gets its own profile.
  - Example (XP-301): quarantining one subject whose 11 events all occurred makes at least 11 `SV` +
    11 `VS` + 11 × 18 = 198 `LB` = 220 inherited `PARENT_QUARANTINED` rows and 0 new decisions, instead of
    220 `pending_decision` rows that would trip `max_manual_review_records`.
- **The state of V does not change the profile.** Collisions with V or parents deleted in V are
  `load_hold` (`docs/03` §6.2), which GATE 4 and 5 assign without touching the sealed tranches.

---

## 4. The Kanban board

### 4.1 Two levels of granularity

Columns 1–3 are **block** columns (GATE 1 reads A once; a tranche **is not born in `PENDING`**). Columns
4–11 are **tranche** columns: a tranche is born in `PLANNED` when the GATE 2 dry run has assigned the
profiles of its block and the plan is signed off (H-111). **The board counts cards** (blocks in 1–3,
tranches in 4–11), never rows; rows are shown separately as a metric.

| # | Column | Level | Max WIP |
| --- | --- | --- | --- |
| 1 | `PENDING` | block | ∞ |
| 2 | `INDEXED` | block | `n_workers` |
| 3 | `PROFILED` | block | `n_workers` |
| 4 | `PLANNED` | **tranche** | `n_workers` |
| 5 | `TRANSFORMED` | tranche | `n_workers` |
| 6 | `AUDITOR1` ∥ | tranche | `n_workers` |
| 7 | `AUDITOR2` ∥ | tranche | `n_workers` |
| 8 | `ARBITRATED` | tranche | **1** |
| 9 | `RECONCILED` | tranche | `n_workers` |
| 10 | `BLOCKED` | — | ∞ (does not consume WIP) |
| 11 | `DONE` | tranche | ∞ |

> **∥ Parallel columns (H-75).** A transformed tranche enters `AUDITOR1` and `AUDITOR2` at the same time;
> the two auditors **always** run, independently, and the card moves to `ARBITRATED` when both have
> emitted a verdict. If Auditor 2 waited for Auditor 1's green, it would learn that verdict from the mere
> fact of running (`docs/04` §3.2.1). Meanwhile the UI shows Auditor 1's state as "emitted", **without**
> saying whether it passed.

### 4.2 Board rules

1. **A card does not advance unless the previous one is green** (except the two parallel audit columns,
   which wait for each other).
2. **WIP is never exceeded.** The bottleneck becomes **visible**, and that is deliberate: a hidden
   bottleneck turns into a jam.
3. **`BLOCKED` does not consume WIP** and does not stop the others.
4. **Every card carries a `reason_code`.**
5. **The board is READ-ONLY.** Actions **launch jobs**, they do not move cards. The state is a visible
   consequence, with its justifying artifact.
6. **`state.db` is a cache, not an artifact.** It is derived from the artifacts and reconciled; if they
   disagree, the artifact wins.
7. **Disk back-pressure:** if a stage produces faster than the next one consumes, `free_disk` is
   watched; above a threshold **production is throttled**, it does not fail.

### 4.3 Verification loops = moves between columns

| Finding | Re-enters at |
| --- | --- |
| Broken transformation rule | `PLANNED` of the affected range |
| **Unsuitable plan** (list > tens) | **Targeted re-plan** (`docs/04` §3.2.6): all tranches of the affected table→object pairs become `STALE`; only those that **prove** by digest that their output does not change are kept as `REBASELINED` |
| Data defect with a policy | `PLANNED` once the amendment that contains it is applied, and **only the tranches with rows of the pattern** (H-102): the `policy_hash` is per pair, and the dry run's bitmap says which tranches have rows of the pattern (`docs/04` §2.10, §3.6). The other tranches of the pair are not re-queued |
| Uninsertable row verified by hand | `PLANNED` with the decision applied (`CORRECT`, `SKIP` or `QUARANTINE`; one by one or with `crucible review-rows`, `docs/11`) |
| Decision or intervention on a **parent** row | `PLANNED` for the **child** tranches that reference it: their `exec_hash` includes the digest of the parents' dispositions (`docs/04` §3.6, H-104). The children then inherit `PARENT_REJECTED` / `PARENT_QUARANTINED` or get their own profile (§3, H-183) |
| Re-queued tranches after a rehearsal (GATE 4.5) | **Automatic re-rehearsal loop (H-185).** The coordinator job stays alive and re-runs GATE 3–4.5 by itself for every re-queued tranche; no one has to relaunch the run. Each re-rehearsal starts with a **scoped `reset-test --run`** of this run's own earlier test writes, so that `create_only` does not collide with the previous rehearsal's records. When nothing is left re-queued, `status` reports "ready for sign-off 2" (`docs/04` §4.5, `docs/22` §8.3) |
| Sealed block | When **all** its tranches have passed `ARBITRATED` (the verdict of both auditors). GATE 4 (`RECONCILED`) works **on** sealed blocks, so it cannot be a condition for sealing (`docs/04` §3.2; the earlier version was circular, H-78) |

---

## 5. The scheduler (an algorithm, not a list of columns)

```
coordinator loop:
  1. reconcile state.db with the artifacts (the cache never wins)
  2. for each column, count the current cards
  3. candidates = cards in the previous column with the previous one green
  4. candidates = candidates − BLOCKED − those that exceed the WIP of the target column
  5. sort by (risk_priority asc, block_id asc, tranche_id asc)
       → T1 first: clean work advances and problematic work does not hold it back
  6. dispatch up to n_workers, each to one card
  7. wait for an event; repeat
```

- **A single dispatcher.** Workers do not take work by themselves: this avoids race conditions on WIP.
- **The order is deterministic** (three stable keys). Two executions with the same state dispatch in the
  same order.
- **`ARBITRATED` with WIP 1** is a deliberate bottleneck: it is where the two verdicts are compared.

### 5.0 Topological order of objects in the assignment (H-104)

The parent→child cascade (`docs/04` §2.7) makes the disposition of a child row depend on the disposition
of its parent (§3, H-183). If the dispatcher sorted only by (risk, block, tranche), a form could end up T1
and be sealed before its subject was decided. Therefore:

1. The **profile assignment** (GATE 2 dry run, and its re-verification in GATE 3) walks the objects in
   **topological order**, derived from the plan's `resolve_ref` operations. For the EDC target this is the
   casebook hierarchy (site → subject → event → form → item group): in XP-301, subjects (from `DM`) are
   assigned before events (from `SV`), and events before the forms that sit in them.
2. A child object **is not assigned** until **all the blocks** of its parents are assigned. Within one
   level of the order, the order of §5 still holds.
3. If a parent's disposition changes later (a decision, an intervention), the `exec_hash` of the child
   tranches changes and the scheduler re-queues them in `PLANNED` (§4.3).

With a reference cycle (`docs/04` §5.2), the reference that the load fills in on the second pass does not
count for ordering the assignment. Its cascade still applies through point 3: if the parent ends up
rejected, the child is re-queued.

### 5.1 Risk priority

```
priority(T1) < priority(T2) < priority(T3) < priority(T4) < priority(T5)
```

T6 does not change the priority: it is a flag.

Lower number = dispatched earlier. T1 always first.

---

## 6. `state/state.db` (the state substrate)

SQLite in WAL mode, one writer (the coordinator), N readers.

```sql
CREATE TABLE block_card (           -- board columns 1–3
  block_id     TEXT PRIMARY KEY,   -- <source object>/<block>  (EDC: <source dataset>/<block>)
  column_name  TEXT NOT NULL,      -- PENDING | INDEXED | PROFILED
  sealed       INTEGER NOT NULL,   -- 0/1 (block manifest written)
  reason_code  TEXT,
  updated_seq  INTEGER NOT NULL
);

CREATE TABLE tranche (
  id           TEXT PRIMARY KEY,   -- <target object>/<source object>/<block>/<profile>
                                   --   (EDC: <target form>/<source dataset>/<block>/<profile>)
  block_id     TEXT NOT NULL,      -- <source object>/<block>
  profile      TEXT NOT NULL,      -- T1..T5
  t6_rows      INTEGER NOT NULL,   -- rows with the T6 flag (a count, not a profile)
  a1_state     TEXT NOT NULL,      -- PENDING | EMITTED (without revealing the verdict)
  a2_state     TEXT NOT NULL,      -- PENDING | EMITTED
  status       TEXT NOT NULL,      -- CURRENT | STALE | REBASELINED
  column_name  TEXT NOT NULL,      -- board column (H-211)
  reason_code  TEXT,
  updated_seq  INTEGER NOT NULL,
  lease_until  INTEGER,            -- worker TTL
  actor        TEXT
);

CREATE TABLE chain_root (
  chain      TEXT NOT NULL,        -- coord | broker | w00..wNN
  block_id   TEXT NOT NULL,
  root_hash  BLOB NOT NULL,
  seq        INTEGER NOT NULL,
  PRIMARY KEY (chain, block_id)
);
```

> **Erratum (H-211).** In the earlier text the comment on `status` swallowed the `column_name TEXT NOT
> NULL` column of the `tranche` table; it is now its own line.

- **The column is derived from the presence of artifacts** (idempotent) and persisted as a cache.
- After a crash, it is recomputed from the artifacts and reconciled; if they disagree, **the artifact
  wins** and the discrepancy is recorded.
- **Leases:** if a worker does not renew its lease (because the coordinator died), the TTL expires, the
  worker finishes its atomic step and stops. The coordinator re-queues those tranches when it restarts.

---

## 7. Why this does not contradict D1 (immutable artifacts)

`state.db` **is not an artifact of truth**: it is a **queryable projection** of the state that can be
rebuilt completely from the artifacts. If it is deleted, it is regenerated. That is why it is legitimate
for it to be written and modified: it holds nothing that is not already in the immutable artifacts.
