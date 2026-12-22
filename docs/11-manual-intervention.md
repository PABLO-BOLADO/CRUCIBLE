# 11 — Intervention at any point (D-1)

> **Origin of this document.** The original brief asked for a UI *"to be able to intervene in any part of
> the process"*. The plan had reduced that to a read-only board with actions only in `BLOCKED`. **That did
> not meet the requirement.** This document closes deviation D-1.

> **Fifth-round changes (H-222, H-225, H-226, H-228).** The primary target is now Vault EDC casebook data.
> A row of B is a record of the casebook (a form, an event or an item group) placed by its **structural key**
> `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)`.
> `CORRECT` therefore acts on an **item value** or on a **structural key component** (§3.2.1). Decisions on
> the **loss and exclusion register** are a separate decision type (§3.7). Examples use the reference study
> XP-301 (`docs/10` §0.3); the reference case of rounds 1–4 is retired (H-222).
>
> **H-249 and H-250 (no information loss).** No intervention or register decision can drop clinical source
> data. `SKIP` is accepted only for a row proven `NO_INFORMATION`; `QUARANTINE` is temporary and must be
> empty at sign-off 2 and the close act; rows unloaded at close need the sponsor's sign-off
> (`SPONSOR_DECLINED`). A column with no item goes to the triage and, if clinical, to a design change
> (`docs/23` §3.4), never to an accepted loss.

---

## 1. The principle

> **Automation does not hijack control.** The human with the `INTERVENE` capability (Supervisor role,
> `docs/03` §12) can force any tranche, block, row or field of B into a state, at any moment, as long as
> it is recorded.
>
> **The Auditor does not intervene** (H-43): whoever verifies cannot modify what they verify.

But one rule stays: **the board is still read-only by default**. Cards are not dragged, because the state
is derived from the artifacts. Intervening is not "moving a card": it is **issuing an instruction that the
engine executes and records**.

---

## 2. The difference between "deciding a policy" and "intervening"

| | Deciding a policy | Intervening |
| --- | --- | --- |
| Scope | A **pattern** (N rows) | A tranche, a block, **a row** or **a field** of a row of B |
| When | Normal stop in the queue | At **any** point, without stopping the run |
| Expected frequency | Tens | Exceptional (and the `pending_decision` rows, at most tens) |
| Record | Override with `evidence_hash`, grouped into an amendment (`docs/07` §2.1b) | `MANUAL_INTERVENTION` event (or `ROWS_REVIEWED` for a batch, §3.5) |
| Appears in the report | Yes, grouped | **Yes, listed one by one** |

With the EDC target there is a third kind of decision, the **loss-register entry**: it records what is not
carried into Vault, and it is neither a policy nor an intervention (§3.7).

---

## 3. Surface: the command

```
crucible intervene <target> --action <action> --reason <code> --reason-text "<text>" [--value <value>]
```

The normative signature of every command is in the CLI table of `docs/14` §1 (H-179). Actions come only
from the closed enum `intervention_action` (`docs/03` §10).

### 3.1 Possible targets

| Target | Scope | Actions |
| --- | --- | --- |
| `--field <target object> <key> <field>` | **One field** of a row of B, in `B/blocks/` or in `B/held/` (H-211). For the EDC target the object is a **form** (or `events`) and the field is an **item** of the design or a **structural key component** (§3.2.1) | `CORRECT` |
| `--row <target object> <key>` | **One row** of A, in the pair that feeds that object | `SKIP`, `QUARANTINE`, `RELEASE_QUARANTINE` (H-182) |
| `--block LBLOC/b0` | A block of a source dataset | `REOPEN`, `BLOCK` |
| `--tranche LB/LBLOC/b0/T3` | A tranche (`docs/06` §1) | `FORCE_TRANCHE`, `REOPEN`, `BLOCK` |

- **`<key>`** is the row's natural key (`docs/04` §5.3): with `object_union` it includes the `union_tag`,
  and with `explode` the index of the expanded row. It is the same identity as the idempotency key, so it
  survives a re-plan and a re-extraction (`docs/22` §4). In XP-301 the local-lab row `LL-109295` of the
  union `LB` ∪ `LBLOC` has the key `LBLOC:LL-109295` (H-254).
- The **A cell address** (`LBLOC!D9295`) still serves to **find** the row (`crucible goto`,
  Inspector), but it is not a target of `CORRECT` (H-70, see §3.2).

> **There is no column scope** (H-21). Acting on a whole column is a **policy** (`docs/07`) or a plan
> change, not an intervention: it has to go through the decision queue with an impact view and an
> `evidence_hash`.

### 3.2 Actions

| Action | Effect |
| --- | --- |
| `CORRECT` | Sets the **interpreted** value of **one field** of a row of B, `(target object, key, field)`, to a declared, typed value. The row may be in `B/blocks/` or held in `B/held/` (a T5 row always is, H-211). It is a new record, not an overwrite; the RAW layer of A does not change |
| `QUARANTINE` | The **row** leaves B in that pair: `quarantined` (`docs/03` §2.1). It produces no value. **Temporary** (H-250): sign-off 2 and the close act are refused while any row stays quarantined; it ends with `RELEASE_QUARANTINE`, a `CORRECT`, a `SKIP` of a `NO_INFORMATION` row or a `SPONSOR_DECLINED` decision |
| `RELEASE_QUARANTINE` | Releases a quarantined **row** in that pair: it is evaluated again and gets its profile like any other row (H-182) |
| `LOAD_SUPPLEMENTAL` | Loads the **row** whole into the supplemental form `<FORM>SUPP` of its dataset (RAW-exact text of every source column, `SUPPREASON` with the mandatory reason code and reference, `SUPPSRCKEY`); the normal pairs do not send it (H-266) |
| `FORCE_TRANCHE` | Reassigns the tranche to another profile (e.g. from T3 to T1 after review). **It does not change any value** |
| `REOPEN` | Sends a card back to `PLANNED` to be reprocessed |
| `SKIP` | The **row** is not migrated in that pair, with a reason: `a_cell_disposition = rejected` (it used to say `deferred`, which is a pending, blocking state). **Only for a row proven `NO_INFORMATION`** (an `EMPTY` row, an exact `DUPLICATE_ROW` of a loaded row, a `TECHNICAL` row of the source profile's list; `docs/03` §2.5, H-250); the host refuses it for any other row. When a dataset feeds several forms, the decision names one with `form` and the row stays in the others; it is then proven when every cell that form would read is empty or is loaded by another form |
| `BLOCK` | Forces the tranche into `BLOCKED` for review |

**Exact semantics (H-70).** Previously `CORRECT` targeted a cell of A but changed "the value of B": with
`split`, `concat`, `explode` or `object_split` it was not known which cell of B it touched. Now the target
is always a field of B:

| Plan operation | What `CORRECT` affects |
| --- | --- |
| `split` (1 column → N fields) | **Only** the named field. The other parts of the `split` still come from the plan |
| `concat` (N columns → 1 field) | The whole resulting field. The A columns that feed it do not change |
| `explode` (1 row → N rows) | **Only** the expanded row whose index is in the key. Correcting all N requires N interventions |
| `object_split` (1 table → N objects) | Only the named object. The same row of A in another object does not change |

- The value is declared with its INTERP **kind** (`{"kind":"date","v":"1987-03-14"}`, `docs/20` §5) and
  validated against the field's contract; a value the destination would reject is not accepted.
- **A `REFERENCE` value (H-211).** `CORRECT` can set a reference field (the output of `resolve_ref`,
  INTERP kind `REFERENCE`, `docs/02` §A.4): the value is the parent object, its lookup field and the parent's key.
  It is accepted only if the parent resolves under the field's `match` rule (in B for `in_b`, in
  `v_lookup/` for `in_v`); otherwise it is rejected and the row stays `ORPHAN_REFERENCE`. A corrected
  reference never contains a destination id (`docs/04` §2.7). References between records are how
  `sink_vault_objects` and the generic sinks link rows (H-240). In the casebook model the parent of a record
  is given by its **structural key** instead, and it is corrected as in §3.2.1.
- The corrected cell keeps its `b_cell_origin`; the shadow `__src_<col>` keeps the RAW of A. The report
  lists it (§7).
- **`FORCE_TRANCHE`** only changes the profile, and with it the treatment (priority, audit, rehearsal):
  the values of B are exactly the ones the plan produces. It cannot take a row out of T5: a
  `pending_decision` row only leaves with `CORRECT`, `SKIP` or `QUARANTINE`.
- **`QUARANTINE`** is always of the whole row in that pair, never of a cell: a row missing one of its
  mandatory fields could not be loaded. Its children **inherit** the disposition with reason code
  `PARENT_QUARANTINED` (and with `SKIP`, `PARENT_REJECTED`): they are not T5 rows, need no decision of
  their own and do not count toward `manual_review_count` (`docs/06` §3, H-183).
- **`RELEASE_QUARANTINE` (H-182).** Releasing a quarantine is an intervention, not a policy. Before the
  load, the released row is re-evaluated in this run; its tranche and its children's tranches are
  re-queued (the children lose the inherited `PARENT_QUARANTINED`). After the load, it is done in a
  **child run** (`--parent-run`, `docs/04` §5.8), which reloads the released row as a corrective load.
- **Child runs carry the interventions (H-182).** A child run inherits the parent's interventions and its
  `ROWS_REVIEWED` decisions, each with a verdict: `CARRIED_FORWARD` if the evidence it was decided on is
  unchanged, `STALE_EVIDENCE` if it changed, in which case it has to be decided again (the same rule as a
  new extract, `docs/22` §2.3, §4.3). In XP-301 the 2 `CORRECT` decided in `run_2` (and the policy P-026,
  which is part of the plan) are carried into its corrective child run `run_3` as `CARRIED_FORWARD` and do not come back as
  `pending_decision` (`docs/10` §0.3.5).

#### 3.2.1 Interventions on casebook records (H-225, H-226)

For the EDC target a row of B in a pair (source dataset, form) is one casebook record: a form, an event or
an item group, placed by its structural key. `CORRECT` acts on one of two kinds of field:

| Field | What `CORRECT` sets | Validated against | Effect |
| --- | --- | --- | --- |
| **Item value** (an item of the form, named by its item OID in the design, e.g. `LBORRES`) | The interpreted value of that item, typed as the design says: codelist **code** (never a label), value + unit code, date `yyyy-MM-dd` with `UN` for unknown parts, DateTime with `Z`, Time `HH:mm`, checkbox `true`/`false`, numeric precision and text length of the item (`docs/23` §4) | The item definition in the signed CDE (`docs/05`, `docs/23` §3) | The row is re-evaluated in its tranche; the other items of the record still come from the plan |
| **Structural key component** (`subject`, `event_group`, `event`, written in lower case to set them apart from item OIDs) | The position of the record in the casebook: which subject, event group or event it belongs to | The design (the event exists in the schedule) **and** B (the parent position exists: the subject's casebook, and for `event` an event of that subject that occurred) | The sequence numbers (`event_group_seq`, `form_seq`, `item_group_seq`) are **derived again**, deterministically (H-225); the row leaves `HIERARCHY_INCOMPLETE` and its tranche is re-queued |

- **Sequence numbers are never a target.** They are derived from the source order and the design's order;
  correcting one by hand would break determinism. A record placed in the wrong repeat is corrected through
  its structural key or its source order key, never by typing a sequence.
- **`site` is not a target.** It follows from the subject (the subject's site in the design). A subject that
  belongs to another site is a source-data matter for the sponsor, not an intervention.
- **`form` and `item_group` are not targets.** They are the pair: moving data to another form is a mapping
  change (sign-off 1 of the diff), not an intervention.
- **No new design elements here (H-226, H-249).** A value is accepted only if the design already has the
  item, the code and the event. An intervention never adds items, codes or events; clinical data with no
  place in the design goes to the triage and the design change path (`docs/23` §3.4), never to a loss.
- **A `HIERARCHY_INCOMPLETE` row leaves T5 with `CORRECT` of its structural key, or with a policy that
  places it** (`assign_unscheduled` into the design's unscheduled event group, `docs/21` §0.7, H-250).
  `SKIP` only if the row is proven `NO_INFORMATION`; `QUARANTINE` only until sign-off 2.

**Reference case XP-301** (`docs/10` §0.3.3). Of the 37 `LBLOC` rows that cannot be placed in the
casebook, 35 are placed in the unscheduled event group `UNS` by policy P-026 (`assign_unscheduled`,
H-250) and **2 are corrected** by re-attaching each to an existing visit of the same subject:

```
crucible intervene --field LB LBLOC:LL-109295 event --action CORRECT --value WK12 \
  --reason DOMAIN_KNOWLEDGE --reason-text "Requisition shows Week 12; site confirmed in reply to legacy query"
crucible intervene --field LB LBLOC:LL-108766 event --action CORRECT --value WK16 \
  --reason DOMAIN_KNOWLEDGE --reason-text "WK20 marked not done; site confirmed the sample belongs to Week 16"
```

| Row (found from) | Subject | Before | After | Derived position |
| --- | --- | --- | --- | --- |
| `LBLOC:LL-109295` (`LBLOC!D9295`) | `XP301-041-0028` | legacy `W14` (not in the schedule) | `WK12` (occurred) | `WK12[1] · WK12 · LB[1] · LB[19]` |
| `LBLOC:LL-108766` (`LBLOC!D8766`) | `XP301-037-0121` | `WK20` (marked not done) | `WK16` (occurred) | `WK16[1] · WK16 · LB[1] · LB[19]` |

- Both rows were held in `B/held/` as T5 (H-211); once corrected they are re-evaluated, the tranche
  `LB/LBLOC/b0/T5` is re-queued and they reach `B/blocks/` in the `LB` form of the existing visit, after its
  18 central-lab item groups. With the 35 rows placed in `UNS`, all 12,480 `LBLOC` rows reach B (H-250).
- The interface collects the value with an event selector that offers only the subject's occurred events,
  and shows the echo of the derived position before applying (`docs/10` §13).
- **An item-value `CORRECT`** looks the same with an item OID as the field, for example
  `crucible intervene --field VS XP301-044-0009:1 VSORRES_HEIGHT --action CORRECT --value 172 …` for a height keyed in
  metres; the value is validated against the item's type, precision and unit codelist. XP-301 has no
  item-value interventions: its value defects are decided as policies (P-017, P-024, P-025), because they
  are patterns, not single values (§9).
- **The legacy audit trail is not touched.** The source record keeps its legacy audit records in the archive;
  the intervention is a CRUCIBLE event with its own reason, and the join key index links both
  (`docs/20` §11.2).

### 3.3 `--reason` is mandatory

It must be a `reason_code` from the closed enum (`docs/03` §5), plus free text. An intervention without a
reason is not accepted.

### 3.4 The actor is not written: it is taken from the session

Every intervention has an author, and the author **is not a parameter**: it is the Windows account of the
client that asks for it, which the engine host reads from the named pipe client's token at `SecurityIdentification` level (H-174)
(`docs/14` §1.3, `docs/20` §7): SID and `DOMAIN\user`. There used to be `--actor <id>`, which allowed
writing someone else's name. In the MVP the identity is the session's; the target model with a personal
signature is in `docs/14` §1.3.

### 3.5 Batch decision on `pending_decision` rows: `crucible review-rows` (H-100, H-179)

T5 rows (orphan, corrupt, ambiguous without a policy, mandatory absent) stay `pending_decision`
(`docs/03` §2.1) until someone decides. There are at most `max_manual_review_records` of them (default 50);
inherited `PARENT_*` rows are not among them (H-183). Deciding them with 50 separate `intervene` calls
would be slow and would fill the event chain; that is why there is a batch command:

```
crucible review-rows --run <id> --decisions <file> --reason <code> --reason-text "<text>" [--filter pattern=<id>]
```

- **This is the single form of the command (H-179)**; `docs/14` §1 and `docs/22` §8.3 use it. The optional
  `--filter pattern=<id>` restricts the batch to the pending rows of one pattern.
- The decisions file lists, per row, `(target object, key, action[, field, value])`, with an action from
  `docs/03` §10 only: `CORRECT`, `SKIP` or `QUARANTINE`. It may contain patient values: it has to be
  **under the data root**, and the command refuses it if it is not (`docs/14` §4).
- The whole batch produces **a single `ROWS_REVIEWED` event**, with the batch hash and the number of rows
  per action. Each decided row still appears **listed** in the report (§7).
- Capability `DECIDE` (Supervisor): deciding pending rows is a decision, not a data correction. In the
  interface it is the Pending row review screen, with multiple selection.
- Effect on the sign-offs: the same as an intervention (§8). After sign-off 1 it does **not** invalidate
  it; it is accounted for at sign-off 2.
- **XP-301** (`docs/10` §0.3.3, §24): the 37 `HIERARCHY_INCOMPLETE` rows of `LB/LBLOC/b0/T5` are resolved
  with 2 `CORRECT` interventions (§3.2.1) and the policy P-026 (`CHANGE_OPS` → `assign_unscheduled`, part
  of amendment `amd_1`), which places the other 35 in `UNS`; no row is skipped and no register entry
  results (H-250). A batch of `SKIP` is valid only for rows proven `NO_INFORMATION` (B_poor duplicates,
  `docs/25` §4.1).

### 3.6 Accepting unloaded rows is a different command: `crucible accept-unloaded` (H-184)

`review-rows` decides rows of A that are `pending_decision`. It is **not** used for rows the destination
rejected or that the load held back (`final_row_status` `DEST_REJECTED` / `HELD`). Accepting those at the
close is a separate command:

```
crucible accept-unloaded --project <p> --run <r> --decisions <file>
```

- Method `rows.accept_unloaded`, event **`UNLOADED_ACCEPTED`**, **one reason per row** in the decisions
  file.
- Capability **`ACCEPT_UNLOADED`**, which needs **both** a Supervisor **and** a Release: dropping clinical
  rows that already failed to load is not a decision for one role (`docs/03` §12). Since H-250 it also needs
  the **sponsor's external sign-off** for those rows (`ATTACH_SIGNOFF`, role `sponsor_data_owner`): the rows
  become `SPONSOR_DECLINED`; no CRUCIBLE role alone can leave clinical rows unloaded.
- The default path stays "fix them through a child run" (`docs/22` §6.2); `accept-unloaded` is the
  explicit, recorded exception. XP-301 took the default path: the 6 rejected `VS` forms and the 23 held
  `LB` item groups of `run_2` were loaded by the corrective child run `run_3`, and nothing was accepted
  unloaded (`docs/10` §0.3.5).

### 3.7 Loss-register decisions are not interventions (H-226, H-228, H-249)

With the EDC target, what the migration does **not** carry into Vault is recorded in the **loss and
exclusion register** (`crucible.loss_register.v1`, `docs/20` §11.1; content in `docs/23` §7; decision type
in `docs/07` §10). Deciding an entry is a third kind of human decision, next to policies and interventions:

| | Intervention | Loss-register decision |
| --- | --- | --- |
| Scope | A tranche, block, row or field of B | An **entry**: a source column or rows proven `NO_INFORMATION`, data the sponsor declined (`SPONSOR_DECLINED`), a group of queries that cannot be carried, the legacy audit trail, the original signer and date of signatures, attributes the sink cannot set |
| What it changes | A value, a position or a state in B | Nothing in B: it records that something is **not carried** and where it is kept (the legacy archive) |
| Action | `docs/03` §10 | Source data: acknowledgement of the triage proof (`NO_INFORMATION`) or the sponsor's sign-off (`SPONSOR_DECLINED`); `ACCEPT` on a `CLINICAL` column is refused (H-249). Non-data items: `ACCEPT` (`docs/03` §9) with a reason code (`REGULATORY` or `DOMAIN_KNOWLEDGE`), a reason text and its `evidence_hash` |
| Capability | `INTERVENE` | `DECIDE` (Supervisor) |
| Signed | Accounted for at sign-off 2 | **Each entry acknowledged and signed with sign-off 2** (`LOSS_REGISTER_SIGNED`) |

```
crucible decide --run <id> --loss-entry <n> --action ACCEPT --reason <code> --reason-text "<text>"
```

- Method `decisions.decide`, like a policy decision; the signature of the command is in `docs/14` §1.
- **Where entries come from.** GATE 2 drafts them (`docs/04` §2.17.5). Some arrive already decided and only
  show their origin: a triage proof (H-249), a `ROWS_REVIEWED` batch that skipped `NO_INFORMATION` rows
  (§3.5, H-250), or a fixed policy of H-228 (the audit trail and the original signer and date are
  always archived, never replayed). The rest need a decision.
- **Clinical data never ends here as a loss (H-249, H-250).** A clinical column with no item goes to a
  design change (`docs/23` §3.4; `docs/10` §41): proposed with evidence, approved one item at a time,
  applied by the study designer and carried. A clinical row that cannot be placed is corrected or placed by
  `assign_unscheduled`. Only the sponsor can decline (`SPONSOR_DECLINED`, with its external sign-off).
- **A `SKIP` is not a loss.** It is allowed only for rows proven `NO_INFORMATION`; the batch drafts one
  `data_row` entry with the proof (for example "identical on every cell to a loaded row").
- **The reason text carries no cell values.** The register holds addresses, counts and digests; values stay
  in the archive (`docs/10` §38).
- **Effect on the sign-offs.** An undecided entry blocks sign-off 2. A **new** entry after sign-off 2 (for
  example, a query found not transferable in a delta) invalidates it, like an intervention (§8.1).

**Reference case XP-301** (`docs/10` §0.3.4, which lists the entries and their counts; H-249, H-250, H-254):
`DM.ETHNIC_OTHER_TEXT` is carried through design change `DC-C-01` and the 35 orphan rows are placed in
`UNS`, so neither is an entry. How the entries are decided:

| Entries | What is not carried | How it was decided |
| --- | --- | --- |
| One per source column proven `NO_INFORMATION` (`DM.AGE` among them) | Columns that carry no information (`INTENTIONAL_DROP`; `EMPTY`, `REDUNDANT` or `TECHNICAL`) | Triage proof acknowledged at sign-off 2; for `DM.AGE`: on every row it equals the age at the `SCR` date from `BRTHDAT`; Vault sets `AGE` by rule `R01` and the legacy values are compared after the load |
| Form-level legacy queries | `QUERY_NOT_TRANSFERABLE` | `crucible decide --run run_2 --loss-entry 35 --action ACCEPT --reason REGULATORY --reason-text "Target takes event- and item-level queries only; kept in the archive; open ones handed to the study team"` |
| Legacy audit trail · original signers and dates · authorship of the carried queries | Non-data items | Policy H-228 (each signed casebook is carried as the `ESIG` attribute) |

---

## 4. What an intervention produces

1. A **`MANUAL_INTERVENTION` event** in the audit chain of the worker/coordinator, with:

   ```
   { intervention (hash), actor, ts_unix_ms, before_hash, after_hash, caused_by, run_id, tranche, exec_hash }
   ```

2. An **intervention artifact** in `interventions/<id>.json`, append-only, with the schema of `docs/20` §5
   (without actor or time: those go in the event).
3. A new `exec_hash` on the affected tranche and, if the row is a parent of others, on the child tranches
   (`docs/04` §3.6), and their re-queueing in `state.db` (`PLANNED`), if the action requires it.

---

## 5. Why this does not break determinism

- The intervention does **not** change the extract of A or the plan: it is an **execution input** of the
  tranche.
- **It does not enter the plan hash (H-70).** Previously it went into `inputs.interventions_hash`: each
  intervention changed the `plan_hash` of **all** tranches. Now it enters the **`exec_hash` of the
  tranche** it touches (`docs/04` §3.6). B stays reproducible: same plan + same interventions → same B.
- **Both auditors read the tranche's interventions.** That is why a cell corrected by hand does not
  produce a disagreement: Auditor 2 re-derives B with the same correction applied.
- Interventions enter the **run manifest**, so a run with interventions **is distinguishable** from one
  without them. A child run's manifest lists the carried interventions with their verdicts (§3.2, H-182).
- The original artifacts are not touched: the intervention produces new artifacts (`D1`).

---

## 6. In the interface

- **"Intervene…" button always visible** on the board.
- When it is pressed, the user selects the scope (field of B / row / block / tranche) and the action.
  **There is no column scope** (§3.1): the earlier version offered it here and forbade it in §3.1 (H-70).
- **Confirmation with an impact view** (like U1): how many cells and rows it affects, including the child
  tranches re-queued by the cascade, and **which sign-off** will have to be signed again (§8).
- The "Intervention" screen of `docs/10` collects the `CORRECT` value with a typed control and an echo of
  the interpreted value (for a `REFERENCE`, the parent key and whether it resolves; for a structural key,
  the casebook position it derives, `docs/10` §13).
- **Undo:** the intervention produces a new result for the affected tranches, which are reprocessed inside
  the same run, with their own progress (H-211).
- Interventions are shown **highlighted** in the inspector and on the board.

---

## 7. The honesty rule (mandatory)

The final report includes a **"Manual interventions"** section that lists **all** of them:

```
Manual interventions: 2 (XP-301, run_2; carried into run_3 as CARRIED_FORWARD)
  LB LBLOC:LL-109295 event  W14 → WK12  CORRECT  DOMAIN_KNOWLEDGE  DOM\asanz  2026-12-07T08:14Z
  LB LBLOC:LL-108766 event  WK20 → WK16 CORRECT  DOMAIN_KNOWLEDGE  DOM\asanz  2026-12-07T08:21Z
Rows placed by policy P-026 (assign_unscheduled → UNS, amendment amd_1): 35 (H-250)
  LB LBLOC:LL-102482  W14 → UNS[1]  …  (one line per row)
```

The actor is shown as `DOMAIN\user`, as the Windows account gives it (`docs/20` §0). The rows decided with
`review-rows` (§3.5) are listed the same way, one per line, with the batch they belong to. Interventions
carried into a child run are listed with their verdict (`CARRIED_FORWARD` / `STALE_EVIDENCE`, H-182).
A structural key correction shows the position before and after. The loss register (§3.7) is listed in
its own section of the report, entry by entry, next to this one. The event codes shown are structural
keys, not clinical values; item values never appear in this list (`docs/10` §21.1).

> **If there are interventions, it says so.** They are not diluted in the total of "migrated cells". An
> auditor has the right to know what a person touched and what they did not.

---

## 8. What intervention does NOT allow

| Does not allow | Why |
| --- | --- |
| **Modifying A** | A is untouchable (the "Original" principle) |
| **Skipping the sign-off** | A run without sign-offs cannot be loaded |
| **Keeping an already signed sign-off 2** | Any intervention after **sign-off 2** **invalidates** it (`APPROVAL_INVALIDATED`) and requires signing it again |
| **Acting on a whole column** | That is a policy (`docs/07`) |
| **Disabling the audit** | The command to do it does not exist |
| **Introducing SQL or code** | The vocabulary is closed; you intervene with actions from the enum |
| **Deleting an audit event** | The chain is append-only |
| **Changing an artifact already written** | New artifacts are produced |
| **Taking a row out of `pending_decision` with `FORCE_TRANCHE`** | It only leaves with an explicit decision: `CORRECT`, `SKIP` or `QUARANTINE` (§3.2) |
| **Accepting `DEST_REJECTED` / `HELD` rows with `review-rows`** | That is `accept-unloaded`, with both Supervisor and Release (§3.6, H-184) |
| **Adding an item, code or event to the study design** | The design is the contract and is never changed by an intervention (H-226); clinical data with no place goes to the design change path (`docs/23` §3.4, H-249) |
| **Skipping a clinical row, or keeping a row quarantined at sign-off 2** | `SKIP` only for `NO_INFORMATION` rows; quarantine is temporary (H-250, §3.2) |
| **Typing a sequence number** | Sequences are derived deterministically from the structural key and the source order (H-225, §3.2.1) |
| **Editing or replaying the legacy audit trail** | It is kept unchanged in the certified archive (H-228); an intervention adds its own event |
| **Deciding a loss-register entry** | That is `decide --loss-entry` with `DECIDE`, signed with sign-off 2 (§3.7) |

### 8.1 Interventions and sign-offs (H-100)

| Moment of the intervention | Sign-off 1 | Sign-off 2 |
| --- | --- | --- |
| Before sign-off 1 | Signed with it | — |
| **Between sign-off 1 and sign-off 2** | **Not invalidated.** The intervention does not change the plan (§5) | It is **accounted for** at sign-off 2: it appears listed in its evidence and the signer sees it |
| **After sign-off 2** | Not invalidated | **Invalidated** (`APPROVAL_INVALIDATED`): it has to be signed again |

> **Origin (H-100).** The earlier version said that any intervention after sign-off 1 invalidated it,
> while `docs/04` §3.6 spoke of "the later sign-offs". With this document's reading, deciding 37 T5 rows
> required re-signing the plan 37 times. Sign-off 1 approves the **plan**; interventions do not change it,
> so it is sign-off 2 (which approves **what is going to be loaded**) that accounts for them. A **policy**
> decision is a change of the plan: it goes through the amendment (`docs/07` §2.1b), which is applied
> mechanically and shown item by item at sign-off 2 (H-210b).

---

## 9. When it is the right mechanism and when it is a sign of a problem

| Situation | Intervene or policy? |
| --- | --- |
| A specific wrong value found in review | **Intervene (`CORRECT`)** |
| A pattern of 4,000 malformed dates | **Policy**, not 4,000 interventions |
| A stuck tranche that has to be reprocessed | **Intervene (`REOPEN`)** |
| Many tranches stuck by the same rule | **GATE 2**, not mass intervention |
| A local-lab row attached to a visit that does not exist, confirmed by the site (XP-301: 2 rows) | **Intervene (`CORRECT` of the structural key `event`)** |
| Rows that cannot be placed and have no confirmed position (XP-301: 35 rows) | **Policy** `assign_unscheduled` into the unscheduled event group (`docs/21` §0.7, H-250); never `SKIP` |
| A whole site with a visit missing from the schedule | **Pattern and policy** (`assign_unscheduled`), or a design change if the design has no place (H-249); not one intervention per row |
| A source column with no item in the design | **Triage**, then a register entry with proof (`NO_INFORMATION`) or a **design change** (`docs/23` §3.4, H-249), not an intervention |
| Values in the wrong unit at 3 sites (XP-301: P-024, 4,843 cells) | **Policy** (`normalize_unit`), not 4,843 interventions |

> **If the number of interventions grows, it is a sign that GATE 2 failed.** The report makes it visible,
> and a run with many interventions should be reviewed before loading.
