# 03 — Taxonomy: closed enums

All these enums are **closed**, with an exhaustive `match` required (no `_` arm). They are the vocabulary
shared by GATE 2 (overrides), GATE 3.2 (flags), GATE 5 (holds) and the reports. If each gate invented its
own, the report would not be comparable across executions.

> **Single-source rule.** If another document cites a value that is not here, the error is in that
> document. This is the only place where enums, roles and capabilities are defined.

---

## 1. `gate_id`

```
GATE_0_PRECONDITIONS
GATE_1_INDEXING
GATE_2_EVALUATION
GATE_3_TRANSFORMATION
GATE_3_2_SECOND_AUDIT
GATE_4_RECONCILIATION
GATE_4_5_REHEARSAL
GATE_5_LOAD
GATE_5_5_POST_LOAD_RECONCILIATION
```

## 2. `disposition` — what happens to a **column** of A (plan level)

| Value | Meaning |
| --- | --- |
| `mapped` | 1:1 to a destination field |
| `concatenated` | Several columns of A → one field of V |
| `split` | One column of A → several fields of V |
| `reference` | The column is an FK resolved with `resolve_ref` to a Reference field |
| `json_parked` | Goes to an existing JSON/long-text field of the destination |
| `dropped` | **Not migrated, with a reason and a content fingerprint**. With an EDC sink a dropped column must have the source outcome `NO_INFORMATION` or `SPONSOR_DECLINED` (§2.3, H-249) |
| `deferred` | Pending decision (**blocks** sign-off 1) |
| `value_set_extension` | Requires extending the destination's value set. **Generic and Vault objects sinks only**: with an EDC sink it does not compile; a missing codelist value goes through a codelist extension in a design change (`docs/23` §3.3–§3.4, H-249) |
| `multiplexed` | The column makes one row of A produce N rows of B (`explode`) |

### 2.1 `a_cell_disposition` — what happens to a **cell of A** (coverage matrix, 4 bits)

> Not to be confused with §2 (a decision about a column). This one is a **partition**: each cell of A has
> exactly one value. It is assigned by applying the **precedence** from top to bottom; the first one that
> holds wins.

| Code | Value | Holds when… |
| --- | --- | --- |
| 5 | `deferred` | Its column is `deferred` (can only exist before sign-off 1) |
| 9 | `pending_decision` | Its **row** is T5 and **nobody has decided** on it yet (H-100) |
| 7 | `rejected` | Its **row** was rejected by an **explicit decision** — `SKIP`, a `REJECT` policy or a batch decision of `crucible review-rows` — or **inherited** from a rejected parent row (`PARENT_REJECTED`, H-183) |
| 6 | `quarantined` | Its **row** is quarantined (policy or intervention), or **inherited** from a quarantined parent row (`PARENT_QUARANTINED`, H-183) |
| 8 | `exploded_empty` | Its row produced 0 rows of B (`explode` with `on_empty = no_rows`) |
| 4 | `dropped` | Its column is consumed by **no** mapping of **any** table→object pair |
| 1 | `consumed` | Some mapping consumes it and its row has at least one row in B |
| 0, 2, 3, 10–15 | reserved | — |

**Precedence:** `deferred` → `pending_decision` → `rejected` → `quarantined` → `exploded_empty` →
`dropped` → `consumed`.

> **Origin (H-100).** Previously a T5 row with no policy received `rejected` automatically: up to 50
> clinical rows could be left out without anyone looking at them. Now a T5 row starts as
> `pending_decision` and only moves to `rejected` (or to `quarantined`, or back to B with `CORRECT`) through
> an explicit decision. **Sign-off 2 is not signed** while any remain (`PENDING_DECISION`, `docs/04`
> §4.5.1).

> **Origin (H-183).** A parent→child cascade multiplied T5 rows: one quarantined subject with 8 visits × 40
> labs produced 328 `pending_decision` rows and tripped `max_manual_review_records`. Child rows now
> **inherit** the parent's disposition automatically: `rejected` / `quarantined` with reason codes
> `PARENT_REJECTED` / `PARENT_QUARANTINED`. Inherited rows **do not count** toward `manual_review_count`,
> and sign-off 2 lists them grouped by parent. A child of a `pending_decision` parent waits for the
> parent's decision and needs none of its own.

- `constant`, `split_part` and "multiplexed" **are not** dispositions of A: they describe cells of **B**
  (§2.2). (The previous version mixed them, and the invariant "Σ dispositions = cells of A" could not
  balance.)
- **A column that only feeds the key** (a natural-key column that is not mapped to any field but enters the
  idempotency key, `docs/04` §5.3) is `consumed`, not `dropped`: its value reaches V through the key
  (H-124). With `object_union`, each source table declares its own `natural_key` (`docs/20` §2).
- The **reasons** (`reason_code`) of cells that are not `consumed` are stored separately (`docs/04` §7.4).

#### 2.1.1 Disposition per pair with `object_split` (H-105)

With `object_split` one row of A feeds **several** `table→object` pairs, and it can be T1 for one target
and T5 for another. Illustration (not in XP-301, which uses no `object_split`; same example as `docs/04`
§2.2): a legacy wide dataset `VSDM` split into forms `DM` and `VS`, whose row is T1 for `DM` and T5 for `VS`
(H-243). That is why the **row state is per pair**: for each pair, the row reaches B, or stays
`pending_decision`, `rejected`, `quarantined` or `exploded_empty`. The disposition of **the cell** (still a
single one, because the matrix is of cells of A) is obtained as follows:

1. `deferred` if its column is.
2. `consumed` if **some** pair consumes its column **and** in that pair the row reaches B.
3. If some pair consumes its column but in none of them does the row reach B: the row's state in those
   pairs, the first by precedence (`pending_decision` → `rejected` → `quarantined` → `exploded_empty`).
4. If no pair consumes its column: `dropped` if the row reaches B in some pair; otherwise, the row's state
   across all pairs, the first by precedence.

With a single pair (the `table→object` case) these rules give the same result as the table above. The
per-row invariant is checked **per pair** (`docs/04` §7.1).

> **Pairs in the casebook model (H-225).** With the EDC sinks (§14.1) a "`table→object` pair" reads
> **"(source dataset, form) pair"**: the source dataset (e.g. `VS`) and the target form definition of the
> study design (e.g. `VS`). A union of datasets into one form (`LB` + `LBLOC` → form `LB` in the reference
> case XP-301, `docs/10` §0.3) is one pair per source dataset. Every rule in this section and in §6.3 holds
> unchanged with that reading. The same reading applies to "object" in the rest of this document unless
> the text names `sink_vault_objects`.

### 2.2 `b_cell_origin` — where a **cell of B** comes from

It is **derived** from the plan (`docs/02` §B.9, rule 3); it is not stored cell by cell.

| Value | Meaning |
| --- | --- |
| `derived` | Computed from one or more cells of A of the same row |
| `constant` | A plan `constant` |
| `split_part` | Part `i` of a `split` |
| `exploded` | Value of row `i` of an `explode` |
| `reference` | Output of `resolve_ref` |

Each cell of B has **exactly one**. Shadow columns (`__src_*`) are not cells of B for coverage purposes.

### 2.3 `source_outcome` — where each source column, dataset and codelist value ends (H-249)

```
MAPPED · NO_INFORMATION · NEW_ITEM · SPONSOR_DECLINED
```

Applies to every study with an EDC sink (D16, `docs/00` §5; normative rule in `docs/23` §3.3). Every source
column, every source dataset and every source codelist value has **exactly one** outcome at sign-off 2;
there is no other exit.

| Value | Meaning | Column disposition (§2) |
| --- | --- | --- |
| `MAPPED` | Carried by an **existing** item, directly or by a declared transformation | `mapped`, `concatenated`, `split`, `reference`, `multiplexed` |
| `NO_INFORMATION` | Proven on 100 % of rows to carry no information not already carried; triage class `EMPTY`, `REDUNDANT` or `TECHNICAL` (§2.4) with its proof hash | `dropped` (reason = the triage class) |
| `NEW_ITEM` | Clinical information with no existing item: a design change (`crucible.design_change.v1`, `docs/20` §11.7) is proposed. While the change is not applied the column is `deferred`; once applied and re-baselined it is mapped to the new item and counts as carried | `deferred`, then `mapped` |
| `SPONSOR_DECLINED` | The sponsor, as data owner, declined the proposed change in a signed external decision (`ATTACH_SIGNOFF`, role `sponsor_data_owner`). Rows of a whole declined dataset end `ARCHIVED_ONLY` (§6.3) | `dropped` (reason `SPONSOR_DECLINED`) |

- No CRUCIBLE role can give a `CLINICAL` column any outcome other than `MAPPED`, `NEW_ITEM` or
  `SPONSOR_DECLINED`: `ACCEPT` or `MARK_DROPPED` (§9) on such a column is refused by the host.
- `NEW_ITEM` without an applied change, or `SPONSOR_DECLINED` waiting for the sponsor's sign-off, **blocks**
  sign-off 2 (`docs/04` §4.5.1).

### 2.4 `triage_class` — class of an unmatched source column (H-249)

```
EMPTY · REDUNDANT · TECHNICAL · CLINICAL
```

Assigned by deterministic checks over 100 % of the rows, in this order; the first that holds decides
(`docs/23` §3.5):

| Value | Proven when | Outcome |
| --- | --- | --- |
| `EMPTY` | Every cell is null, empty or whitespace | `NO_INFORMATION` |
| `REDUNDANT` | On every row it equals a declared deterministic function of `MAPPED` columns, verified on every row | `NO_INFORMATION` |
| `TECHNICAL` | It is in the source profile's closed list of system metadata carried by another path (archive, provenance, attributes) | `NO_INFORMATION` |
| `CLINICAL` | None of the above | Exhaustive search, then `MAPPED` or `NEW_ITEM` (or `SPONSOR_DECLINED`) |

A person may reclassify a column only **towards** `CLINICAL`, never away from it.

### 2.5 `row_outcome` — where each source row ends (H-250)

```
LOADED · NO_INFORMATION · SPONSOR_DECLINED
```

D16 applied to rows (`docs/04` §3.5, §7.1). Every source row, per pair, has exactly one outcome at sign-off 2
and at the close act:

| Value | Meaning |
| --- | --- |
| `LOADED` | The row reaches V: directly, after a signed `CORRECT`, or placed by a declared operation (`assign_unscheduled`, `docs/21` §0.7). Rows `DEST_REJECTED` or `HELD` in one run become `LOADED` through a corrective child run |
| `NO_INFORMATION` | Proven: an `EMPTY` row, a `DUPLICATE_ROW` identical on every cell to a loaded row, or a `TECHNICAL` row on the source profile's closed list (for example a declared test site or test subject). Only these rows may be `SKIP`ped |
| `SPONSOR_DECLINED` | The sponsor's external signed decision only (`ATTACH_SIGNOFF`, role `sponsor_data_owner`): for rows of a declined dataset (`ARCHIVED_ONLY`), or for rows left unloaded at close (`ACCEPT_UNLOADED`) |

- `rejected` (§2.1) is reachable only for `NO_INFORMATION` rows (and their inherited children) or
  `SPONSOR_DECLINED` rows; `quarantined` is temporary and must be 0 at sign-off 2 and at the close act.

## 3. `raw_kind` — class of the cell in the index

```
NULL · EMPTY · WHITESPACE · TEXT · NUMBER · DATE · BOOLEAN · BINARY · ERROR
```

It is derived **only** from the RAW layer (`docs/02` §A.5). `SENTINEL` **is not** a `raw_kind`: it is an
interpretation of the rulepack and is computed in GATE 2.

Mapping of the two RAW types added in the second round (H-141), with no new class:

| RAW type | `raw_kind` | Why |
| --- | --- | --- |
| `RAW_TIME` | `DATE` | `DATE` is the **temporal** class of the index (date, instant and time). A time without a date is neither text nor a number |
| `RAW_BIGDEC` | `NUMBER` | It is a decimal, like `RAW_DECIMAL`; only the payload size changes |

The 9 classes stay the same, so the cell index (`docs/04` §1.3) does not change format.

## 4. `defect_class` — classification of a defect

| Class | Who resolves it | Example |
| --- | --- | --- |
| `typo` | Human policy, applied in bulk | Wrong character, double space |
| `isolated` | Human policy, applied in bulk | `31/02/1990`, value out of range |
| `systematic` | **Automatic** → regenerates a range | Rule misapplied over a range of blocks |
| `structural` | **Immediate stop** | Totality or lineage broken |

## 5. `reason_code` — reason for a decision or a flag

### 5.1 Mapping (GATE 2)

```
DOMAIN_KNOWLEDGE · REGULATORY · KEY_CONFLICT · SUSPECT_EVIDENCE
INTENTIONAL_DROP · AMBIGUOUS_FORMAT · TYPE_MISMATCH · LENGTH_EXCEEDED
REQUIRED_MISSING · READ_ONLY_FIELD · PICKLIST_VALUE_ABSENT · LOOKUP_UNRESOLVED
MAPPING_SPEC_IMPORTED · NO_TARGET_ITEM · CODELIST_CODE_UNKNOWN · DESIGN_GAP_TOO_LARGE
SPONSOR_DECLINED
```

### 5.2 Data (GATE 1 / 3)

```
DUPLICATE_ROW · ENCODING_INVALID · ORPHAN_REFERENCE · OUT_OF_RANGE
PARENT_REJECTED · PARENT_QUARANTINED · HIERARCHY_INCOMPLETE · QUERY_NOT_TRANSFERABLE
```

### 5.3 Audit (GATE 3.2)

```
HASH_MISMATCH · COVERAGE_BROKEN · LINEAGE_BROKEN · CONFORMANCE_BELOW_EXPECTED
SYSTEMATIC_COLUMN_FAILURE · DATA_DEFECT_ISOLATED · PLAN_INADEQUATE
MANUAL_REVIEW_PREDICTION_MISMATCH
```

### 5.4 Destination (GATE 4 / 5 / 5.5)

```
REJECTED_BY_DESTINATION · PARTIAL_FAILURE · IDENTITY_MISMATCH
PLAN_VERSION_STALE · RATE_LIMITED · READBACK_MISMATCH
DEST_COLLISION · REF_UNRESOLVED_IN_V · CONTRACT_DRIFT · CORRECTIVE_RELOAD
PARENT_NOT_LOADED · SESSION_EXPIRED · NATURAL_KEY_CHANGED
DEST_MODIFIED_SINCE_LOAD · RULE_EFFECT
```

### 5.5 System

```
SLO_VIOLATION · PRECONDITION_FAILED · EXTRACT_MISMATCH · MANUAL_INTERVENTION
CARRIED_FORWARD · STALE_EVIDENCE · STALE_MAPPING · REBASELINED
CAPABILITY_DENIED · APPROVAL_INVALIDATED · SAME_ACTOR_BOTH_APPROVALS
EXTRACT_ABORTED · DISK_FULL · WORKER_OOM · CHAIN_TAIL_TORN
ENGINE_VERSION_MISMATCH · PENDING_DECISION
```

| New code | When |
| --- | --- |
| `EXTRACT_ABORTED` | A cut in GATE 1 discards the partial extract (`docs/04` §1.0, H-115) |
| `DISK_FULL` | A gate stops for lack of disk (`docs/01` §6.2, H-134) |
| `WORKER_OOM` | A worker exceeds its memory limit; it is re-queued with half the batch (`docs/01` §7.2, H-133) |
| `CHAIN_TAIL_TORN` | The tail of a chain was cut and is set aside as `.torn` (`docs/01` §6.2, H-134) |
| `ENGINE_VERSION_MISMATCH` | The engine version is not compatible with the run (exit code 9, §13; `docs/14` §11) |
| `PENDING_DECISION` | `pending_decision` rows remain: sign-off 2 is not signed (§2.1, H-100) |
| `PARENT_REJECTED` / `PARENT_QUARANTINED` | A child row inherits its parent row's `rejected` / `quarantined` disposition automatically; it does not count toward `manual_review_count` (§2.1, H-183) |
| `DEST_MODIFIED_SINCE_LOAD` | Before a corrective reload, the read-back value in V differs from the ledger's `b_row_digest` (after `readback_normalize`): a business user changed it after the load. Also a `load_hold` value (§6.2, H-188) |
| `HIERARCHY_INCOMPLETE` (§5.2) | A source record cannot be placed in the full casebook hierarchy `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)`: for example a local-lab row whose visit does not exist. The row is **T5** before the load, because the vendor loader silently drops partial hierarchies (H-225; `docs/23` §2) |
| `NO_TARGET_ITEM` (§5.1) | A source column or dataset has no item (or form) in the study design after the GATE 2 assignment. **It is not an end state** (H-249, replaces the earlier "never adds items, archived only" rule of H-226/H-228): it opens the **triage** (§2.4, `docs/23` §3.5). The column ends as `NO_INFORMATION` with its proof, `NEW_ITEM` through an approved and applied design change, or `SPONSOR_DECLINED` (§2.3) |
| `DESIGN_GAP_TOO_LARGE` (§5.1) | The number of `NEW_ITEM` items proposed for one study exceeds `max_new_items_per_study` (default 10). The study is `BLOCKED` (§11.7): the gap usually means the wrong design version, the wrong mapping template or a wrong dataset-to-form mapping, and a person reviews that first (H-249; `docs/23` §3.4) |
| `SPONSOR_DECLINED` (§5.1) | Reason of a `dropped` clinical column whose design change the sponsor declined in a signed external decision (§2.3, H-249) |
| `INTENTIONAL_DROP` (§5.1) | A column dropped on purpose. With an EDC sink it is valid only for a column whose triage class is `EMPTY`, `REDUNDANT` or `TECHNICAL`, with its proof; never for a `CLINICAL` column (H-249) |
| `CODELIST_CODE_UNKNOWN` (§5.1) | A source value (code or label) does not resolve to a **code** of the item's codelist in the design. CRUCIBLE never adds a codelist value by itself: the value follows a signed `map_enum` to an existing code with the same meaning, or a **codelist extension** proposed as a design change (H-249, `docs/23` §3.3); until then it is T5 |
| `QUERY_NOT_TRANSFERABLE` (§5.2) | A legacy query cannot be carried under the target's public query rules (for example a form-level query; only event and item level are accepted). It is listed in the loss register and kept in the legacy archive (H-228; `docs/23` §6) |
| `RULE_EFFECT` (§5.4) | A post-load difference produced by a rule of the study design (derived value, system query), not by the migration. It is classified at GATE 5.5, never silently accepted: it is either matched to a rule in the SDS rule list or flagged for review (H-229; `docs/23` §9) |

`EXTRACT_MISMATCH` (§5.5) is also the stop when the source fingerprint re-checked at GATE 5.1 does not
match the extract's (H-187). `IDENTITY_MISMATCH` (§5.4) is also the stop when the `vaultId` returned by
`/auth` differs from `Identity.remote_id` (H-215). `LENGTH_EXCEEDED` (§5.1) also marks a value longer than
the field length in the contract snapshot, which makes the row T5 before the load (H-221).

## 6. `tranche_profile` — risk profile of a row

```
T1_CLEAN · T2_POLICY · T3_AMBIGUOUS · T4_DEFECTIVE
T5_UNINSERTABLE · T6_MULTIPLEXED
```

> `T6` is **orthogonal**: it is a **per-row** flag in addition to the main profile; it does not form
> tranches of its own. The profile is assigned in the **GATE 2 dry run** with the signed plan, and GATE 3
> re-verifies it (`docs/06` §2–3, H-111). It is a pure function of the row, the plan, `v_lookup/` (H-103)
> and the parents' dispositions (H-104).

### 6.1 `preclass` — GATE 1 pre-classification (not a tranche)

```
P_SHAPE_RECOGNIZED · P_SHAPE_AMBIGUOUS · P_SHAPE_UNKNOWN · P_EMPTY_OR_NULL
```

It is used to estimate the work before the plan. It is never used for dispatching or for auditing.

### 6.2 `load_hold` — hold at load time (not a profile)

```
NONE · DEST_COLLISION · REF_UNRESOLVED_IN_V · PARENT_NOT_LOADED · DEST_MODIFIED_SINCE_LOAD
```

GATE 4 and GATE 5 assign it according to the **state of V**, which is not a function of the row or the
plan. That is why it does not change the T1–T6 profile (which is): a T1 row can be held at load time.

- **`DEST_MODIFIED_SINCE_LOAD` (H-188).** Before a corrective reload (`docs/04` §5.8), the target keys are
  read back. If V differs from the ledger's `b_row_digest` (after `readback_normalize`), a business user
  edited the record after CRUCIBLE wrote it, and the row is held instead of being silently overwritten.
  The field-by-field diff at sign-off 2 of the correction shows the **current V value**, not only what
  CRUCIBLE wrote.

### 6.3 `final_row_status` — where each row ended up, after the load (H-109)

```
LOADED_CREATED · LOADED_UPDATED · LOADED_UNCHANGED · HELD · DEST_REJECTED · NOT_SENT · NOT_MAPPED
ARCHIVED_ONLY
```

| Value | Meaning |
| --- | --- |
| `LOADED_CREATED` | The row of B was sent and the destination **created** the record |
| `LOADED_UPDATED` | The row of B was sent and the destination **updated** an existing record (`upsert`, corrective reload) |
| `LOADED_UNCHANGED` | The row of B was sent and the destination reported **no change in values** (Vault per-record WARNING no-op, `docs/20` §9.2.1, H-213) |
| `HELD` | The row of B was not sent: it has `load_hold ≠ NONE` (§6.2) |
| `DEST_REJECTED` | The row of B was sent and the destination **rejected** it |
| `NOT_SENT` | The row of A did not reach B in that pair: `rejected`, `quarantined` or `exploded_empty` (§2.1) |
| `NOT_MAPPED` | The row belongs to a source table that feeds **no** object (no pair) (H-193) |
| `ARCHIVED_ONLY` | The row belongs to a source dataset whose design change the sponsor **declined** (`SPONSOR_DECLINED`, §2.3): it is not sent, it is kept in the legacy archive (`crucible.audit_archive.v1`) and it is **listed in the loss and exclusion register** (`crucible.loss_register.v1`, `docs/20` §11.1) signed at sign-off 2 (H-228). Since H-249 it applies **only** to `SPONSOR_DECLINED` data; a dataset with no target form is otherwise proposed as a new form (`NEW_ITEM`) or proven `NO_INFORMATION` |

- **`ARCHIVED_ONLY` and `NOT_MAPPED` (H-228, H-249).** With the EDC sinks, a source dataset that feeds no
  form has a source outcome (§2.3): a new form through an applied design change (its rows then belong to a
  pair and get a load status), `NO_INFORMATION` (rows `NOT_MAPPED`, with the register entry and its proof),
  or `SPONSOR_DECLINED` (rows `ARCHIVED_ONLY`). Sign-off 2 is not signed while a `NOT_MAPPED` row of a study
  with an EDC sink has no `NO_INFORMATION` register entry. A **column** with no target item does not change
  its row's status: in XP-301 `DM.ETHNIC_OTHER_TEXT` is carried through design change `ETHOTH` (casebook
  version 2) and its cells are `consumed`; a `NO_INFORMATION` or `SPONSOR_DECLINED` column has its cells
  `dropped` (§2.1) and one register entry. `ARCHIVED_ONLY` is counted like `NOT_MAPPED`: per unmapped
  dataset, never inside a pair.

- It is assigned **per** `table→object` **pair** (§2.1.1): to each row of B and, with `NOT_SENT`, to each
  row of A that produced no row of B in that pair. `NOT_MAPPED` is assigned per row of a table that has no
  pair, and is counted under that table alone. **Sums are always per pair** (and per unmapped table), never
  per source table across pairs: with `object_split` a row of A counts once in each pair it feeds (H-193).
- It balances with the load invariants (`docs/04` §7.1): `LOADED_CREATED` + `LOADED_UPDATED` +
  `LOADED_UNCHANGED` + `DEST_REJECTED` = sent; `HELD` = held. In a **child run**, the invariant gains a
  term: **`|B rows| = sent + held + not_resent`**, where *not_resent* = a key already in the ledger with
  the same `b_row_digest`, which the child does not send again (H-181).
- **Which run gives the status (H-181).** For the close act, each (pair, key) takes its
  `final_row_status` from its **reference run** — the last writer in the ledger (`docs/22` §2.4). The
  newest `CLOSED` run gives the status only for keys that are not in the ledger. A key that a child run did
  not resend therefore keeps the status its reference run recorded, and no row is counted twice.
- `pending_decision` has no final status: sign-off 2 is not signed with pending rows, so none remain at
  load time.
- **At close (H-250).** `DEST_REJECTED` and `HELD` must be 0 at the close act, or every such row is
  `SPONSOR_DECLINED` with the sponsor's external sign-off (`ACCEPT_UNLOADED`). `NOT_SENT` covers only
  `NO_INFORMATION` rows (skipped) or `exploded_empty`; a quarantined row cannot reach the close act.
- It is the basis of the **close act** (`docs/22` §6): the cell of A of a row that V rejected is still
  `consumed` in the coverage matrix, and without this status the final report would not say where it ended
  up.

## 7. `kanban_column`

```
PENDING · INDEXED · PROFILED · PLANNED · TRANSFORMED
AUDITOR1 · AUDITOR2 · ARBITRATED · RECONCILED · BLOCKED · DONE
```

## 8. `arbitration_class` — result of arbitration

```
SOURCE_DATA · TRANSFORMER_BUG · INTERPRETER_BUG · PLAN_BUG · UNKNOWN
```

`PLAN_BUG` and `UNKNOWN` are the **only** ones that reach a human this way.

## 9. `override_action` — action of a policy or an override

```
ACCEPT · REJECT · REPLACE_TARGET · CHANGE_OPS · MARK_DROPPED · DEFER
MARK_QUARANTINE · MAP_NULL · MAP_SENTINEL · REJECT_BLOCK
```

## 10. `intervention_action` — action of an intervention (`docs/11`)

```
CORRECT · QUARANTINE · RELEASE_QUARANTINE · LOAD_SUPPLEMENTAL · FORCE_TRANCHE · REOPEN · SKIP · BLOCK
```

`SKIP` produces `a_cell_disposition = rejected` with a reason (not `deferred`, which is blocking). Since
H-250, `SKIP` is accepted by the host **only for a row proven `NO_INFORMATION`** (§2.5); `QUARANTINE` is
temporary and blocks sign-off 2 and the close act while any row stays quarantined.

**`LOAD_SUPPLEMENTAL` (H-266)** is a row decision with a mandatory `reason_code` and a reference (`sponsor_signoff`
or `reference`). In every normal pair (`casebook` and the column supplemental forms of H-265) the row is not sent;
the dataset's `decided_supplemental` pair reads it and loads it **whole** into the supplemental form `<FORM>SUPP`
of its dataset: every source column as RAW-exact text, plus `SUPPREASON` and `SUPPSRCKEY`, in a repeating form with
the subject, event and repeat keys of the casebook. Its cells are `consumed`, its final row status is
`LOADED_CREATED`, and it is never `ARCHIVED_ONLY`; for a subject whose casebook already exists in V, the supplemental
form instances are a top-up beside the site's casebook (never overwriting it). A `LOAD_SUPPLEMENTAL` decision does
not block sign-off 2.

`pending_decision` rows (§2.1) are decided with `CORRECT`, `SKIP` or `QUARANTINE`, one by one or in a batch
with `crucible review-rows` (capability `DECIDE`; a single `ROWS_REVIEWED` event, `docs/11` §3.5, H-100).

**`RELEASE_QUARANTINE` (H-182)** releases a quarantined row of A so that it goes to B again. After a load it
is applied in a corrective child run (`docs/22` §2.3). A child run **carries** its parent's interventions
and `ROWS_REVIEWED` decisions with the `CARRIED_FORWARD` / `STALE_EVIDENCE` verdicts (§11.5), so its
rows do not come back as `pending_decision`.

## 11. States

### 11.1 `mapping_status` — state of a mapping in the plan

```
PROPOSED · AUTO_APPROVED · NEEDS_REVIEW · APPROVED · REJECTED · DEFERRED
```

### 11.2 `artifact_status` — state of a block or tranche against the plan

```
CURRENT · STALE · REBASELINED
```

### 11.3 `pattern_status` — state of a defect pattern

```
OPEN · RESOLVED · UNRESOLVED_FLAGGED
```

`UNRESOLVED_FLAGGED` exists only in `proceed_flagged` mode (`docs/04` §9.1) and **blocks sign-off 2**.

### 11.3b `mapping_status` and re-sign-off

An `APPROVED` mapping that changes (an edit in the editor, a new policy that affects it) goes back to
`NEEDS_REVIEW` and requires signing off the diff again (`docs/04` §2.16).

### 11.4 `verdict` — an auditor's verdict per tranche

```
PASS · FAIL
```

### 11.5 `override_carry` — verdict when the plan changes

```
CARRIED_FORWARD · STALE_EVIDENCE · STALE_MAPPING
```

### 11.6 `run_state` and `project_state` — lifecycle (H-101, H-109, H-176, H-180)

```
run_state      = ACTIVE · ABANDONED · CLOSED · SUPERSEDED
project_state  = OPEN · CLOSED
```

| State | Meaning |
| --- | --- |
| `ACTIVE` (run) | The run exists and can advance through the gates (event `RUN_CREATED`) |
| `ABANDONED` (run) | Abandoned with a reason (`RUN_ABANDONED`); its artifacts are kept, it does not advance any further |
| `CLOSED` (run) | Finished: it is a run that delivers the migration and enters the close act (event `RUN_CLOSED`, H-180) |
| `SUPERSEDED` (run) | Terminal. The run wrote to production with discrepancies, and a child run's GATE 5.5 covers **all** of its keys (event `RUN_SUPERSEDED`, H-180). It enters the close act as history; its keys' reference run is the child |
| `OPEN` (project) | Accepts new runs |
| `CLOSED` (project) | Close act signed (`APPROVE_CLOSE`, `PROJECT_CLOSED`); does not accept new runs |

- **Reopening (H-176).** A `CLOSED` project goes back to `OPEN` only through `PROJECT_REOPENED`
  (capability `REOPEN_PROJECT`, with a reason). The signed act stays valid as a historical record;
  re-closing produces a **new** act that supersedes it (`docs/20` §3.6). The `CLOSED → OPEN` transition by
  signature withdrawal is removed: a close-act signature can be withdrawn only **before both signatures
  exist**.

What creates and what closes each one, and the transitions: `docs/22` §1–2 and §6–7.

### 11.7 `study_state` — state of a study in the portfolio (H-232)

```
INTAKE · PROFILED · MAPPED · SIGNED_OFF_1 · REHEARSED · SIGNED_OFF_2 · CUTOVER · RECONCILED · CLOSED · BLOCKED
```

| State | Meaning |
| --- | --- |
| `INTAKE` | Enqueued (`STUDY_ENQUEUED`); source profile (§14.2) and mapping template declared; nothing read yet |
| `PROFILED` | GATE 1 done with the profile's adapter, and the study design (CDE) snapshotted |
| `MAPPED` | GATE 2 done: plan proposed from the template first, dry run complete; sign-off 1 is next |
| `SIGNED_OFF_1` | Sign-off 1 signed |
| `REHEARSED` | GATE 4 closed and the GATE 4.5 rehearsal read back 100 %; ready for sign-off 2 |
| `SIGNED_OFF_2` | Sign-off 2 signed, with the loss register (`LOSS_REGISTER_SIGNED`); no `NEW_ITEM` unapplied and no sponsor decision pending (H-249) |
| `CUTOVER` | Inside the study's cutover: site data-entry freeze, final extract, delta, go/no-go, production load (`docs/22` §9) |
| `RECONCILED` | GATE 5.5 closed on production: value-level reconciliation done, no open migration difference |
| `CLOSED` | Close act signed (`project_state = CLOSED`, §11.6) |
| `BLOCKED` | Any state except `CLOSED` moves here when a blocking condition holds; the state it came from is kept and derived again when the condition clears |

- The study state is **derived** by the engine host from the project's events and recorded with
  `STUDY_STATE_CHANGED`. It cannot be set by hand. It does not replace `run_state` or `project_state`
  (§11.6): a study is one project (H-232).
- Triggers, transitions and the blocking classes: `docs/24` §2.
- **Design changes (H-249).** A study whose design change is proposed, under review or waiting to be
  applied stays in its state (`MAPPED`, or later) with an open exception; once applied, the re-baseline
  sends it back to `MAPPED` for a new GATE 2 and sign-off 1. More than `max_new_items_per_study` proposed
  items moves it to `BLOCKED` with `DESIGN_GAP_TOO_LARGE`.

### 11.8 Green-lane batch sign-off (H-233)

A signer may sign sign-off 1 (`APPROVE_GATE2`) or sign-off 2 (`APPROVE_GATE4`) for **several studies in one
session** (`crucible approve batch`, method `approve.batch`) only for studies with **zero open exceptions**
for that sign-off (the green-lane conditions of `docs/24` §6.2). The rule:

1. Only sign-off 1 and sign-off 2 are batched. Close acts, cutover go/no-go, `ACCEPT_UNLOADED`,
   `PURGE_DEST`, `APPROVE_DESIGN_CHANGE` (H-249) and every two-person action are **never** batched. A study
   with a design change is never in the green lane (`docs/24` §6.2). At most `batch_max_studies` studies per
   session.
2. The signer re-authenticates **once for the session**, bound to the hash of the session manifest, which
   lists every (project, run, hash to sign). This satisfies the **Reauth** column of §12.3 for each
   signature in the session.
3. The session produces **one signature per study**, over that study's own evidence (`APPROVAL_SIGNED`,
   `CHAIN_ANCHORED` and, for sign-off 2, `LOSS_REGISTER_SIGNED` in that study's chain). There is no
   portfolio-level signature. One `BATCH_SIGNOFF_SESSION` event then lists the session manifest hash and
   each per-study signature.
4. The engine re-checks each study at signing time. A study that fails is not signed; the others are.
5. Segregation of duties (§12.3, `docs/24` §7.2) and `SAME_ACTOR_BOTH_APPROVALS` apply per study, as if
   signed alone.

Dashboard and flow: `docs/24` §5–§6.

## 12. Roles and capabilities (SINGLE SOURCE)

### 12.1 The four roles

| Role | What it does | When it acts |
| --- | --- | --- |
| **Operator** | Prepares and launches: extract, proposed plan, runs, bench | Whenever there is technical work |
| **Supervisor** | Decides policies, signs **sign-off 1**, intervenes; confirms `purge-dest` | GATE 2 and stops that need a decision |
| **Auditor** | Verifies and queries; resolves `UNKNOWN`/`PLAN_BUG` arbitrations as **third auditor** | Only on an anomaly. **Does not intervene or load** |
| **Release** | Signs **sign-off 2**, records the cutover go/no-go and runs the load | GATE 4 → 5 |

> There used to be three different role lists (`docs/10` §9, the matrix and the glossary), and one of them
> called a role "Coordinator", which is also the name of the process. Now only this one exists.

QA and the clinical data owner are **not** tool roles: their sign-offs are recorded as external sign-offs
(`ATTACH_SIGNOFF`, `docs/20` §3.6, H-202).

### 12.2 `capability`

```
EXTRACT · PLAN_PROPOSE · RUN · BENCH · DECIDE · ARBITRATE · APPROVE_GATE2
APPROVE_GATE4 · LOAD · PURGE · PURGE_DEST · OVERRIDE_MAPPING
AUDIT_VERIFY · REPORT · BOARD · INTERVENE · RULEPACK_PROMOTE
CONTRACT_REBASELINE · MATERIALIZE · CONFIG_CHANGE · ROLES_ADMIN · READ_PHI
APPROVE_EXTENSION · APPROVE_CLOSE · PURGE_TEST · MATERIALIZE_KEY · KEY_ROTATE · BACKUP
REOPEN_PROJECT · ACCEPT_UNLOADED · APPROVE_CUTOVER · ATTACH_SIGNOFF
PROMOTE_TEMPLATE · PORTFOLIO_ADMIN · APPROVE_DESIGN_CHANGE
```

### 12.3 Matrix (enforced in the command layer, not in the UI)

The **Reauth** column is the **only** list of actions that need re-authentication (H-198). Re-authentication
is verified by the engine host, not by the client (`docs/14` §1.3). Other documents cite this column and
never restate it.

| Capability | Operator | Supervisor | Auditor | Release | Reauth |
| --- | --- | --- | --- | --- | --- |
| `EXTRACT`, `BENCH` | ✅ | ✅ | ❌ | ❌ | No |
| `RUN` | ✅ | ✅ | ❌ | ❌ | Only `run abandon` |
| `PLAN_PROPOSE` (includes editing steps in a **draft** plan) | ✅ | ✅ | ❌ | ❌ | No |
| `CONFIG_CHANGE` (technical config; **not** roles) | ✅ | ✅ | ❌ | ❌ | No |
| `DECIDE` (includes `crucible review-rows` and `removals.decide`) | ❌ | ✅ | ❌ | ❌ | Yes |
| `OVERRIDE_MAPPING` | ❌ | ✅ | ❌ | ❌ | No (overrides take effect only through sign-off 1, which re-authenticates) |
| `ARBITRATE` (resolve `UNKNOWN` / `PLAN_BUG`) | ❌ | ✅ | ✅ | ❌ | No |
| `RULEPACK_PROMOTE`, `CONTRACT_REBASELINE` | ❌ | ✅ | ❌ | ❌ | No |
| `PROMOTE_TEMPLATE` (promote a mapping template or source profile in the template library, `docs/24` §4, H-227) | ❌ | ✅ | ❌ | ❌ | Yes (a promotion re-evaluates every study that pins or uses the template, `docs/24` §4.6; round-5 final review) |
| `PORTFOLIO_ADMIN` (portfolio queue, priorities, capacity limits, `docs/24` §3, H-232) | ✅ | ❌ | ❌ | ❌ | No |
| `APPROVE_GATE2` (sign-off 1, and its withdrawal) | ❌ | ✅ | ❌ | ❌ | Yes |
| `INTERVENE` | ❌ | ✅ | ❌ | ❌ | Yes (`intervene`; not `intervene.preview`) |
| `APPROVE_EXTENSION` (approve a `value_set_extension`, with a reference to the destination's change control; generic and Vault objects sinks only, H-249) | ❌ | ✅ | ❌ | ❌ | No |
| `APPROVE_DESIGN_CHANGE` (approve, edit or reject one proposed item of a design change, one by one, never batched; the proposer never approves; also needs the sponsor's external sign-off, H-249) | ❌ | ✅ | ❌ | ❌ | Yes |
| `APPROVE_GATE4` (sign-off 2, and its withdrawal) | ❌ | ❌ | ❌ | ✅ | Yes |
| `LOAD` (includes resuming the load) | ❌ | ❌ | ❌ | ✅ | No |
| `APPROVE_CUTOVER` (cutover go/no-go, after sign-off 2, `docs/22` §9) | ❌ | ❌ | ❌ | ✅ | Yes |
| `PURGE` | ❌ | ❌ | ❌ | ✅ | Yes |
| `KEY_ROTATE` (rotate a project data key, W6) | ❌ | ✅ | ❌ | ✅ | No |
| `BACKUP` (backup and restore of a data root, W7) | ✅ | ✅ | ❌ | ✅ | No |
| `PURGE_DEST` (two-person rule: Release executes, Supervisor confirms) | ❌ | ✅ (confirm only) | ❌ | ✅ (execute) | Yes (both) |
| `PURGE_TEST` (`reset-test`: delete in `identity_test`, `docs/22` §3) | ✅ | ❌ | ❌ | ✅ | No |
| `APPROVE_CLOSE` (close act, `docs/22` §6, and withdrawal before both signatures exist) | ❌ | ✅ | ❌ | ✅ | Yes |
| `REOPEN_PROJECT` (`docs/22` §6, H-176) | ❌ | ✅ | ❌ | ✅ | Yes |
| `ACCEPT_UNLOADED` (accept `DEST_REJECTED`/`HELD` rows at close; needs **both** roles, H-184, **and** the sponsor's external sign-off for those rows, which become `SPONSOR_DECLINED`, H-250) | ❌ | ✅ | ❌ | ✅ | Yes (both) |
| `ATTACH_SIGNOFF` (attach an external sign-off, H-202) | ❌ | ✅ | ❌ | ✅ | No |
| `MATERIALIZE_KEY` (`materialize --print-key`, `docs/12`) | ❌ | ✅ | ✅ | ❌ | Yes |
| `AUDIT_VERIFY`, `REPORT`, `BOARD`, `MATERIALIZE`, `READ_PHI` | ✅ | ✅ | ✅ | ✅ | No |
| `ROLES_ADMIN` | None of the four: held by the **administrators group** (H-207) | | | | No |

- **`ROLES_ADMIN` outside the roles (H-68, H-207).** Previously the Operator had `CONFIG_CHANGE` and the
  roles lived in the config: they could grant themselves any role. Now `roles.toml` lives **under the data
  root** (not in a synced folder) and changes **only** through `roles.change`, with its own event (H-207).
  The **administrators group** is in the pipe DACL with **only `ROLES_ADMIN`** (`docs/20` §7.1), so an
  administrator who holds none of the four roles can reach the pipe and change roles, and nothing else.
  **A role change does not take effect in a run in progress.**
- **Editing steps** in a draft is `PLAN_PROPOSE`; turning the draft into an approved plan is sign-off 1
  (`APPROVE_GATE2`). So the Operator builds and the Supervisor approves.
- `READ_PHI` allows seeing cell values in the UI (Inspector, previews). In the MVP everyone has it;
  separating it is a later improvement.
- **`APPROVE_CLOSE` requires both signatures**, a Supervisor's **and** a Release's (H-109). With only one,
  the act is incomplete and the project stays `OPEN`. A signature can be withdrawn only before both exist;
  after that, the path is `REOPEN_PROJECT` (H-176).
- **`ACCEPT_UNLOADED` requires both roles (H-184)**, a Supervisor's **and** a Release's, each with its own
  call (`crucible accept-unloaded`, `rows.accept_unloaded`, event `UNLOADED_ACCEPTED`), with one reason per
  row. The default path stays "fix through a child run".
- **`PURGE_DEST` two-person rule (H-194).** Release executes (`purge-dest`); a Supervisor confirms
  (`purge-dest confirm`, event `PURGE_CONFIRMED`) with a **different identity**. Nothing is deleted in V
  until the confirmation exists. Deletes in V are irreversible (`docs/09`).
- **`REOPEN_PROJECT` (H-176)** emits `PROJECT_REOPENED` with a reason; both signers of the act are
  notified.
- **`APPROVE_CUTOVER` (H-189)** records the go/no-go decision (`crucible.cutover.v1`, event
  `GO_NO_GO_RECORDED`) after sign-off 2.
- **`ATTACH_SIGNOFF` (H-202)** attaches a QA or clinical data owner sign-off (reference, role, hash of the
  document; event `EXTERNAL_SIGNOFF_ATTACHED`) to the sign-off 2 evidence and the close act. Since H-249 it
  also attaches the sponsor's sign-off of a design change or of a `SPONSOR_DECLINED` decision.
- **`APPROVE_EXTENSION`** (H-117) produces the `EXTENSION_APPROVED` event; without it, a
  `value_set_extension` does not compile (`docs/04` §2.8, §2.14).
- **`APPROVE_DESIGN_CHANGE` (H-249)** approves, edits or rejects **one proposed item** of a design change
  (`crucible.design_change.v1`, `docs/20` §11.7; `docs/23` §3.4), with re-authentication per item and event
  `DESIGN_CHANGE_APPROVED`. It is never batched. The identity that submitted the proposal
  (`DESIGN_CHANGE_PROPOSED`) cannot approve it (`CAPABILITY_DENIED`). Approval is not enough on its own: the
  change is applied only with an **external sign-off** of the sponsor's data owner or study designer
  (`ATTACH_SIGNOFF`, roles `sponsor_data_owner` or `study_designer`). A rejection must name the destination
  of the data (an existing item, or `SPONSOR_DECLINED`).
- **`PURGE_TEST`** acts only on `identity_test` and does not carry the two-person control of `PURGE_DEST`
  (H-108).
- **`MATERIALIZE_KEY`** reveals the key of a materialized database, with the event
  `MATERIALIZE_KEY_REVEALED` (H-137).
- An **amendment** has no signature of its own (H-210b): its policies are `DECIDE` actions, and sign-off 2
  shows it item by item. No capability signs it.
- **`PROMOTE_TEMPLATE` (H-227)** promotes a mapping template version (`crucible.mapping_template.v1`,
  event `TEMPLATE_PROMOTED`), like `RULEPACK_PROMOTE` for rulepacks. A promotion re-evaluates every study
  that uses the template (impact matrix, `docs/22` §5); approved mappings that change go back to
  `NEEDS_REVIEW` (§11.3b).
- **`PORTFOLIO_ADMIN` (H-232)** changes the portfolio queue, study priorities and the capacity scheduler's
  limits (`crucible.portfolio.v1`). It signs nothing and does not move a study past a gate.
- **Green-lane batch sign-off (H-233)** is not a capability: it is a way to exercise `APPROVE_GATE2` or
  `APPROVE_GATE4` over several studies, under the rule in §11.8.
- **Segregation of duties in the portfolio (H-234).** One Operator may **run** the whole portfolio, but each
  study's GxP sign-offs need **at least one other named identity** (a Supervisor, or the sponsor's data
  manager or QA recorded as an external sign-off with `ATTACH_SIGNOFF`). The two-person rules
  (`APPROVE_CLOSE`, `PURGE_DEST`, `ACCEPT_UNLOADED`) stay as they are. See `docs/24` §7.

**A disabled button is not a control.** The command rejects anyone without the capability (exit code 7),
even if they bypass the UI.

> **One person with several roles** (I2, `docs/17`) is legal in the MVP, but each time the same identity
> signs two sign-offs the deviation `SAME_ACTOR_BOTH_APPROVALS` is recorded in the report.

## 13. `exit_code` — CLI scripting contract

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Configuration or argument error |
| 2 | **Gate stopped** — finding that requires a decision |
| 3 | **Invariant broken** |
| 4 | **SLO not met** |
| 5 | **Destination does not match** the sign-off |
| 6 | **Stale plan**: the tranche's `plan_hash`, `policy_hash` or `exec_hash` differ from the signed ones |
| 7 | **Capability denied** to the actor |
| 8 | **GATE 0 precondition not met** |
| 9 | **Engine version incompatible with the run** (`ENGINE_VERSION_MISMATCH`, `docs/14` §11) |
| 10 | Internal error |

## 14. Sinks and source profiles (round 5)

### 14.1 `sink` — load step implementation (H-222, H-223, H-240)

```
sink_edc_migrator_package · sink_edc_api · sink_edc_internal · sink_vault_objects
sink_file · sink_sql · sink_generic
```

| Value | What it does | Status |
| --- | --- | --- |
| `sink_edc_migrator_package` | Writes the loader package documented publicly for the vendor's EDC Migrator (UTF-8 CSV per form definition, event CSV, `queries.csv`, `attributes.csv`, YAML mapping files) with its manifest `crucible.migrator_package.v1`. The vendor's load operation runs it unchanged | **Primary** EDC sink |
| `sink_edc_api` | Loads casebook data through the public Clinical Data API (small loads, top-ups) | EDC sink |
| `sink_edc_internal` | **Interface only**, for an internal loader the vendor may plug in. CRUCIBLE ships no implementation | Interface |
| `sink_vault_objects` | Loads non-casebook Vault object records through `/vobjects` (renamed from the earlier Veeva sink). H-212, H-213, H-214 and H-216 apply only here | Secondary |
| `sink_file`, `sink_sql`, `sink_generic` | Generic sinks of v1 (`docs/01` §3.5) | Unchanged |

Details and limits of each sink: `docs/23` §5.1–§5.4. A project declares exactly one sink per destination
identity.

### 14.2 `source_profile` — source-system profile (H-224)

```
rave · inform · generic_odm · generic_csv
```

A profile bundles a **source adapter** (CDISC ODM 1.3.2, SAS XPT/sas7bdat, CSV), a default rulepack and a
mapping template (`docs/24` §4). Vendor-specific export layouts of `rave` and `inform` are ⚠️ unverified and
are declared as configuration, never hard-coded.

### 14.2b `design_sink` — how an approved design change reaches the target (H-249)

```
design_change_spec · design_sink_internal · vaultsim
```

| Value | What it does | Status |
| --- | --- | --- |
| `design_change_spec` | Writes the approved change as a human-readable specification and a `crucible.design_change.v1` file; the study designer applies it in the vendor's tool; CRUCIBLE reads the new design export and checks it | **Primary** (Phase 7) |
| `design_sink_internal` | Interface only, for a design import the vendor may provide | ⚠️ unverified |
| `vaultsim` | `vaultsim apply-design-change` in the test sets (`docs/25` §2.9) | Tests only |

Details: `docs/23` §3.6.

### 14.3 Names defined elsewhere

The round-5 **artifacts** (`crucible.loss_register.v1`, `crucible.audit_archive.v1`,
`crucible.mapping_template.v1`, `crucible.migrator_package.v1`, `crucible.portfolio.v1`, contract source
`cde.json`) are specified in `docs/20` §11. The round-5 **events** (`STUDY_ENQUEUED`, `STUDY_STATE_CHANGED`,
`TEMPLATE_PROMOTED`, `PACKAGE_WRITTEN`, `AUDIT_ARCHIVED`, `LOSS_REGISTER_SIGNED`, `BATCH_SIGNOFF_SESSION`) are
in the closed `kind` enum of `docs/20` §1.1. The design change artifact `crucible.design_change.v1` (H-249)
is in `docs/20` §11.7, and its events `DESIGN_CHANGE_PROPOSED`, `DESIGN_CHANGE_APPROVED` and
`DESIGN_CHANGE_APPLIED` are in the same `kind` enum.
