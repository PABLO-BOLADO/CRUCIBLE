# 07 — Defect register and decision queue

This document implements the mechanism that makes **minimal human intervention** possible: the human
decides **policies**, never **rows**.

---

## 1. The defect register

Central component: **defects accumulate and do not block**.

### 1.1 Structure

- **Append-only, indexed by cell address.** This allows late correction: GATE 1 has already indexed
  everything, so correcting in GATE 3 does not force the migration to be redone.
- **One file per producer and tranche, encrypted (H-79).** Each component that detects defects (the
  worker that transforms a tranche, each auditor) writes **its own** defect file for that tranche,
  `.parquet.age`, and never modifies it. "Append-only" means that the register **grows with new files**,
  not that rows are appended to a Parquet file (Parquet does not allow it). This keeps the rule that each
  artifact is written by a single component, even when N workers run at the same time. Exact path in
  `docs/20` §8.
- **Patterns** are grouped by the coordinator (a single writer) in `defects/patterns.parquet.age`.
- **Encrypted:** they contain addresses and reasons of patient cells, and a pattern's evidence includes
  examples (`docs/14` §4.1).
- **Grouping by pattern** (rule + column + shape + class).

### 1.2 Fields of a defect

```
Defect {
  addr:        CellAddr,        // machine address
  addr_text:   String,          // "LBLOC!K3765" (XP-301, H-254)
  class:       DefectClass,     // typo | isolated | systematic | structural
  pattern_id:  String,          // grouping key
  reason_code: ReasonCode,
  disposition: ACellDisposition, // the cell's a_cell_disposition (docs/03 §2.1), not the column's
  resolved_by: Option<EventId>, // event that resolved it: actor and time are there (docs/20 §1)
  fix_hash:    Option<Hash>,    // the correction record that replaces it (never an overwrite)
}
```

> Author and time do **not** go in the defect: they go in the event that resolved it. That way the defect
> register is a reproducible data artifact (D2, H-22).

---

## 2. The human's queue: policies, not rows

### 2.1 How a pattern is presented

Examples from the reference case XP-301 (`docs/10` §0.3; figures are stated there):

> **Pattern `P-017`** · 4,104 instances · `LBLOC.LBDAT` (local-lab collection date) ambiguous `dd/mm`
> vs `mm/dd` (`AMBIGUOUS_FORMAT`)
> · Distribution: per site and per block, in the impact view (`docs/10` U1)
> · Options: `CHANGE_OPS` → `parse_date(["date-dmy"])` · `CHANGE_OPS` → `parse_date(["date-mdy"])` ·
> `quarantine`
> · Evidence: 20 examples with cell address (`docs/04` §8.5) · `evidence_hash: b3:…`

**One decision covers the 4,104 instances.** With the policy the rows are **T3** (ambiguity resolved by a
policy, `docs/06` §2); without it they would be T5. The decision becomes an override with a `reason_code`
that **fixes** future executions: **intervention decreases with use**, without ML.

> **Pattern `P-024`** · `VS` weight recorded in **pounds** in 3 sites (unit mismatch against the item's
> unit codelist) · decided during GATE 3 → amendment
> · Options: `CHANGE_OPS` → `normalize_unit` (lb → kg, declared rounding; original unit kept in shadow) ·
> `quarantine`
> · Result with the policy: **T2** (data defect resolved by a policy)

> **Pattern `P-025`** · 9 instances · `VS` weight outside the declared range `[20, 300]` kg (a rulepack
> **soft** rule, so the rows are **T4**) · decided during GATE 3 → amendment
> · Options: `map_null` · `accept` · `quarantine`
> · Decided in XP-301: `ACCEPT` (`DOMAIN_KNOWLEDGE`: the sites confirmed the 9 values; carried as recorded;
> the design has no weight range rule, so no query follows; `docs/10` §0.3, H-243) · Result: **T2**

A pattern stays `OPEN` (`docs/03` §11.3) until the amendment that carries its policy is applied (§2.1b);
a policy decided but still in the pending amendment does not close it. **Sign-off 2 requires 0 patterns
`OPEN`** (`docs/04` §4.5.1, H-192): a pattern of T4 rows (a soft-rule break, `docs/06` §3) cannot reach
the load without a decision.

### 2.1b The amendment tray (H-102, H-210b)

A policy is **part of the plan**: deciding it during GATE 3 changes what the signed-off plan says. But
there is no signature per policy and B is not invalidated wholesale:

1. Each policy decided in the queue (`crucible decide`) enters the **"Pending amendment"** tray (event
   `AMENDMENT_PROPOSED`). It is not applied yet. Each `decide` is already a Supervisor action with
   re-authentication and its own event.
2. When the Supervisor chooses, the whole tray is applied **mechanically** with `crucible amend apply`:
   **no separate signature** (H-210b). An amendment groups **N policies** and produces **one** artifact
   `crucible.amendment.v1` (`docs/20` §3.5) and one event **`AMENDMENT_APPLIED`**. The former
   "Sign-off 1 — amendment" screen and the `AMENDMENT_APPROVED` event are removed.
3. The amendment changes the **`policy_hash` per table→object pair** (`docs/04` §3.6), only in the pairs
   its policies touch. The `plan_hash` does not change.
4. **Only the tranches with rows of the amendment's patterns are re-queued** (the dry run's bitmap,
   `docs/04` §2.10). The other tranches of those pairs are bound to the new `policy_hash` by the amendment
   itself.
5. The prediction is recomputed for those patterns (`docs/04` §8.3).
6. **Sign-off 2 shows the amendment item by item** (each policy with its pattern, instances, action and
   reason), as it already does for interventions. The person who signs sign-off 2 sees and approves every
   amended policy there. A full sign-off 1 is still required for changes to the **mapping or the
   operations** (re-plan, `docs/04` §3.2.6).

> **Origin (H-102).** Previously each policy was an amendment with a new `plan_hash`: a single policy on
> one column (in XP-301 terms, `LBLOC.LBDAT`) marked all tranches `STALE`, forced a recount of all of B and asked for one sign-off 1 per
> policy. With ~120 decisions per run that had no way out.

> **Origin (H-210b).** The separate "Sign-off 1 — amendment" signature cost a step without protecting
> anything extra: each `decide` is already a signed, re-authenticated Supervisor action, and sign-off 2
> shows every amended item before the load (the same reasoning as H-100 for interventions).

### 2.2 Classes and who resolves them

| Class | Who | Automatic |
| --- | --- | --- |
| `typo` | Human policy, applied in bulk | Yes, if a policy is already fixed |
| `isolated` | Human policy, applied in bulk | Yes, if a policy is already fixed |
| `systematic` | **Automatic** → regenerates the range | Yes |
| `structural` | **Immediate stop** | Yes |

The round-5 reason codes of the Vault EDC target (`HIERARCHY_INCOMPLETE`, `CODELIST_CODE_UNKNOWN`,
`QUERY_NOT_TRANSFERABLE`, `NO_TARGET_ITEM`, `RULE_EFFECT`) are placed in these classes in §9.

---

## 3. What counts as a "record that requires manual review"

The single definition is `manual_review_count`, in `docs/04` §8.3: rows in one of these four categories
**not covered by a policy**, and nothing else. They are the T5 rows of `docs/06` §3, whose boundary with
T4 is mechanical (H-192):

1. **Orphan** — an unresolved reference: no parent in B or in V. For the EDC target this includes
   **`HIERARCHY_INCOMPLETE`**: a row that cannot be placed in the full casebook hierarchy (H-225; XP-301:
   37 `LBLOC` rows).
2. **Corrupt** — a mapped field whose final value is `ERROR`, or that breaks a hard constraint of the
   destination contract (e.g. `LENGTH_EXCEEDED`, or for the EDC target `CODELIST_CODE_UNKNOWN`), with no
   applicable policy. A row that breaks **only** a
   rulepack soft rule (a range) is T4, not T5: it goes to the pattern queue (§2), not to this list.
3. **Ambiguous without a policy** — e.g. a date whose format cannot be determined.
4. **Mandatory absent** without an approved default value.

Exact duplicates (`DUPLICATE_ROW`) are not a fifth category: they are presented as a **pattern** (one
decision for the whole group).

**Inherited rows do not count (H-183).** A child row whose parent is rejected or quarantined inherits that
disposition with reason code `PARENT_REJECTED` / `PARENT_QUARANTINED` (`docs/06` §3). It needs no decision
of its own and is **excluded** from `manual_review_count`; sign-off 2 lists these rows grouped by parent.
A child of a `pending_decision` parent waits for the parent's decision and is not counted either.

> **If anything outside this list reaches the human, it is a design defect.**

### 3.1 What happens to those rows (H-100)

They are the T5 rows. **They are not rejected on their own:** their cells stay `pending_decision`
(`docs/03` §2.1) until a person decides on each one:

| Decision | Result |
| --- | --- |
| `CORRECT` | The value is fixed (`docs/11` §3.2); the row is re-evaluated and may reach B |
| `SKIP` | The row is not migrated: `rejected`, with a reason |
| `QUARANTINE` | The row is not migrated now: `quarantined`. It is released later with the `RELEASE_QUARANTINE` intervention (`docs/11` §3.2, H-182); after the load, through a child run (`docs/04` §5.8) |

- Decided row by row or **in a batch** with `crucible review-rows`: a single `ROWS_REVIEWED` event for
  the whole batch (`docs/11` §3.5).
- **Sign-off 2 is not signed** while any row is `pending_decision` (`PENDING_DECISION`, `docs/04`
  §4.5.1).
- There are at most `max_manual_review_records` such rows (default 50): if there were more, GATE 2 would
  not have passed. Inherited `PARENT_*` rows do not consume this budget (H-183).

---

## 4. The threshold's escape valve (resolves the tension)

At 10⁹ cells, "tens of manual records" is a rate of 5·10⁻⁸. A 30-year-old legacy database **will not meet
that with individual review**. The resolution is not to relax the threshold, it is to understand what
"manual" means:

> **A record counts as manual review only if it requires an INDIVIDUAL decision.**
> A pattern resolved by **one** policy decision —even if it affects 900,000 rows— **does not produce
> 900,000 manual records: it produces 1 policy decision and 0 manual records.**

### 4.1 Correct flow for a large pattern

1. The register groups it by pattern.
2. The supervisor applies **one policy** (with its impact view, `docs/10` U1).
3. The machine applies it to all instances.
4. **None of those rows stays on the manual review list.**

### 4.2 Corollary

If the manual review list goes beyond tens, the cause is one of two:

- **(a)** there are patterns the engine is not grouping → a defect of the **grouper**;
- **(b)** there is a wrongly applied rule that produces singular values → a defect of **GATE 2**.

In both cases **you go back to GATE 2**, not to the human.

---

## 5. Cap and escalation

- `max_decisions_per_run` is configurable (~120 per run with an impact view). It counts **policies**;
  per-row decisions on `pending_decision` rows (§3.1) have their own cap, `max_manual_review_records`, and
  are not added here.
- If it is exceeded, **it escalates**: the run stops with a report of grouped patterns and the supervisor
  decides the scope.
- Decided policies are not applied one by one: they accumulate in the amendment tray (§2.1b), are applied
  together with `amend apply`, and are shown item by item at sign-off 2 (H-210b).
- Patterns are sorted by **impact** (affected instances × criticality of the column), not by order of
  appearance.

---

## 6. Overrides: never an overwrite

An override is **append-only**:

```jsonc
{
  "override_id": "ovr_01H…",
  "plan_id": "plan_01H…",
  "mapping_id": "m_017",
  "original_proposal": { /* literal copy */ },
  "action": "MAP_NULL",                  // see docs/03 §9
  "reason_code": "DOMAIN_KNOWLEDGE",
  "reason_text": "…",
  "evidence_hash": "b3:…",               // the evidence the human saw
  "pattern_id": "P-025"                  // XP-301: VS weight outside [20, 300] kg
}
```

The normative schema is in `docs/20` §4. **Actor and time go in the `OVERRIDE_RECORDED` event** that
records the override, not in the document.

- **The `original_proposal` is never modified.** You can always answer "what did the machine propose and
  what did the human change?".
- **`evidence_hash`** binds the decision to the evidence shown. If the data changes, the hash changes and
  the override becomes **obsolete**.
- When a new plan is approved, each override gets a verdict (`CARRIED_FORWARD` / `STALE_EVIDENCE` /
  `STALE_MAPPING`), see `docs/04` §3.2.7.

---

## 7. Correcting a value and re-entry

- Correcting **is not overwriting**: it is a new record that references the previous hash (`fix_hash`,
  `wasRevisionOf`).
- **Ordered re-entry:** a correction (a policy or a `CORRECT` intervention) sends **only the affected
  tranches** back to `PLANNED`; they are re-transformed, pass through both auditors again and reach GATE 4
  ordered by cell address, without re-running the whole migration. "Affected" is exact: for a policy, the
  tranches with rows of its pattern (§2.1b, H-102); for an intervention, its tranche and the child tranches
  that reference the row (`docs/04` §3.6, H-104).
- A defect corrected in GATE 3 **does not change** the `row_ordinal` of A: thanks to the materialized
  extract, the address stays valid.

---

## 8. The honesty rule

The final report lists **all** manual interventions with their author, reason and cell. **If there are
interventions, it says so.** They are not diluted in the total. See `docs/11`. In the same way, it lists
**every loss-register entry** (§10): what was not carried is never diluted in a total either.

---

## 9. Round-5 reason codes in the defect classes (H-225, H-226, H-228, H-229)

The Vault EDC target adds five reason codes (`docs/03` §5). Three are **data defects** that follow the
classes of §2.2; two are **not defects of the data** and have their own path.

| `reason_code` | Detected in | Defect class | Who resolves it, and how | XP-301 |
| --- | --- | --- | --- | --- |
| `HIERARCHY_INCOMPLETE` | GATE 2 dry run, re-verified in GATE 3 | `isolated` (a T5 row, orphan category of §3). Found at GATE 4 instead, it is `structural`: it should never reach B (`docs/04` §4.8) | Individual row decision: `CORRECT`, `QUARANTINE` (temporary) or `SKIP` (only `NO_INFORMATION` rows, H-250), in bulk with `crucible review-rows` (§3.1). When many rows share one cause (for example a visit missing from the schedule for a whole site), they form a **pattern** and one policy decides them; a missing event is resolved by `assign_unscheduled` into `UNS` (`docs/21` §0.7, H-250) | 37 `LBLOC` rows: 35 to `UNS` (P-026) + 2 `CORRECT` |
| `CODELIST_CODE_UNKNOWN` | GATE 2 (coverage against the codelist) | `typo` or `isolated` (labels instead of codes, misspellings, retired values) | **Policy**: `map_enum` to an **existing** code with the same meaning (`CHANGE_OPS`); otherwise a **codelist extension** proposed as a design change (§10.4, H-249). CRUCIBLE never adds a code by itself (H-226), and no CRUCIBLE role accepts the value as lost: only the sponsor can decline it (`SPONSOR_DECLINED`). Without a policy the row is T5 | — (B_poor injects cases, `docs/25` §4.1) |
| `QUERY_NOT_TRANSFERABLE` | GATE 2 (query mapping), GATE 3 | Not a cell defect: a **loss** | A **loss-register entry** (§10), grouped by kind of query (for example all form-level queries of a form). The query stays in the legacy archive | 312 form-level queries of 9,870 |
| `NO_TARGET_ITEM` | GATE 2 (mapping) | Not a data defect: a **mapping** fact, and not an end state (H-249) | The **triage** (`docs/23` §3.5): `NO_INFORMATION` with its proof → a register entry (§10); `CLINICAL` → exhaustive search, then a **design change** (§10.4) or, only by the sponsor's signed decision, `SPONSOR_DECLINED` (rows of a whole dataset `ARCHIVED_ONLY`, `docs/03` §6.3) | `DM.ETHNIC_OTHER_TEXT` → design change `ETHOTH`, carried; `DM.AGE` → `REDUNDANT` |
| `RULE_EFFECT` | GATE 5.5 (and each rehearsal) | Not a defect: a **classification** of a post-load difference (H-229) | Matched to a rule of the SDS rule list when available; otherwise **flagged for review** by the Supervisor. Never silently accepted (`docs/04` §5.12) | Per `docs/10` §0.3 |

- `HIERARCHY_INCOMPLETE` and `CODELIST_CODE_UNKNOWN` without a policy count toward `manual_review_count`
  (they are T5, §3). `NO_TARGET_ITEM`, `QUERY_NOT_TRANSFERABLE` and `RULE_EFFECT` never do: they are not row
  decisions.
- A `systematic` failure (a rule misapplied over a range of blocks) can produce any of these codes in bulk;
  the class decides first (§2.2): the range is regenerated, it does not reach the human as rows.

---

## 10. Loss-register entries: a decision type (H-226, H-228, H-249)

With the EDC target there is a third kind of human decision, next to **policies** (§2) and **row
decisions** (§3.1): the **loss-register entry**. It records, item by item, what the migration does **not**
carry into Vault, and why. Since H-249 **no source information is lost** (D16, `docs/00` §5): a source
column or dataset is in the register only as `NO_INFORMATION` (proven to carry nothing that is not already
carried) or `SPONSOR_DECLINED` (declined by the sponsor in a signed external decision). Clinical data with
no item goes to a **design change** (§10.4), never to the register as an accepted loss.

### 10.1 What becomes an entry

| What is not carried | Reason code | Kept where |
| --- | --- | --- |
| A source column or dataset proven `NO_INFORMATION` (triage class `EMPTY`, `REDUNDANT` or `TECHNICAL`, with its proof, H-249) | The triage class (`INTENTIONAL_DROP` for the column) | Legacy archive (`crucible.audit_archive.v1`, `docs/04` §1.9) |
| A clinical source column or dataset whose design change the sponsor declined (its rows end `ARCHIVED_ONLY` for a whole dataset) | `SPONSOR_DECLINED` | Legacy archive |
| A legacy query that the target's public query rules cannot carry | `QUERY_NOT_TRANSFERABLE` | Legacy archive |
| A codelist value whose codelist extension the sponsor declined (H-249) | `SPONSOR_DECLINED` | Legacy archive |
| An attribute (signature, freeze, lock, SDV, DMR) the chosen sink cannot set (`docs/04` §5.11) | — (the entry names the attribute) | Legacy archive and evidence (original signer and date) |

The register is the artifact `crucible.loss_register.v1` (`docs/20` §11; content in `docs/23` §7). It is
**mandatory** for every study with an EDC sink, even when it is empty.

### 10.2 The decision: proof, sponsor decision or accepted non-data loss (H-249)

- An entry is drafted by GATE 2 (`docs/04` §2.17) with its scope (column, dataset or group of queries), its
  count and where the data is kept. One entry covers all its instances, like a policy covers a pattern
  (§4).
- **Source data (columns, datasets, codelist values).** The decision is not a person's acceptance of a loss:
  - `NO_INFORMATION`: the entry carries the **proof** of the triage (class, declared function for
    `REDUNDANT`, rows checked, zero counter-examples, proof hash). The Supervisor acknowledges the proof; a
    person may reclassify the column only **towards** `CLINICAL` (`docs/23` §3.5).
  - `SPONSOR_DECLINED`: the entry carries the rejected design change and the sponsor's signed external
    decision (`ATTACH_SIGNOFF`, role `sponsor_data_owner`).
  - `ACCEPT` (or `MARK_DROPPED`) on a column whose triage class is `CLINICAL` is **refused by the host**: no
    CRUCIBLE role can drop clinical data.
- **Non-data items** (queries, query authorship, signatures, attributes, the audit trail). The Supervisor
  decides them as before, as an override with action **`ACCEPT`** (`docs/03` §9), a `reason_code`
  (`REGULATORY` or `DOMAIN_KNOWLEDGE`) and a **reason text**, bound to its evidence by `evidence_hash` (§6).
- The alternatives for clinical data are not register decisions: mapping to an item that genuinely exists
  (a re-plan, sign-off 1 of the diff) or a **design change** (§10.4).
- An entry without a decision blocks sign-off 2.

### 10.3 Signed at sign-off 2

- Sign-off 2 shows the register **item by item** (`docs/04` §4.5.1). Each entry is acknowledged
  (`EVIDENCE_ACKNOWLEDGED`), and signing sign-off 2 signs the register (event `LOSS_REGISTER_SIGNED`).
- A new entry after sign-off 2 (for example a query found not transferable in a delta) invalidates it, as
  an intervention does (`APPROVAL_INVALIDATED`, `docs/11` §8).
- The green-lane batch sign-off accepts a study only with **no unsigned loss-register entry**
  (`docs/03` §11.8, `docs/24` §6).
- The final report and the close act list every entry (§8).

> **Origin (H-228).** Earlier rounds declared the legacy audit trail, queries, signatures and statuses out
> of scope (H-218, superseded in that part). Regulators expect what is not migrated to be decided and kept
> (EMA guideline on computerised systems, 2023, §6.10 and §6.12; FDA Q&A, 2024, Q5 and Q8; `docs/23` §11).
> The loss register makes each such loss an explicit, signed decision.

### 10.4 Design change: a fourth decision type (H-249, supersedes H-241)

When the triage classifies a column (or a whole dataset, or a codelist value) as `CLINICAL` and the
exhaustive search finds no existing item, the decision is a **design change** (`crucible.design_change.v1`,
`docs/20` §11.7; `docs/23` §3.4), not a register entry. It replaces the earlier `design_change_requested`
entry decision, which kept the data out of the load and fell back to `ACCEPT` when rejected.

1. CRUCIBLE drafts the proposal with its evidence: the triage proof, the five closest items and why each
   was rejected, the observed type, length and value counts, the proposed placement, name, label, type,
   length, codelist (CDISC CT when one matches) and `required = false`. An Operator submits it
   (`DESIGN_CHANGE_PROPOSED`).
2. A Supervisor reviews **each item one by one** (`APPROVE_DESIGN_CHANGE`, re-authentication, never
   batched; the proposer never approves): approve, edit or reject (`DESIGN_CHANGE_APPROVED`). A rejection
   names the destination: an existing item, or `SPONSOR_DECLINED`.
3. The sponsor's data owner or study designer signs the change externally (`ATTACH_SIGNOFF`).
4. The design sink applies it as a new casebook version (`design_change_spec`: the study designer, in the
   vendor's tool, under the sponsor's change control; `vaultsim` in tests). CRUCIBLE checks that the new
   design contains exactly the approved additions (`DESIGN_CHANGE_APPLIED`), sees `CONTRACT_DRIFT`,
   re-baselines (`docs/04` §2.14), re-runs GATE 2 and needs sign-off 1 again.
5. While any item is unapplied, or a `SPONSOR_DECLINED` decision waits for the sponsor's sign-off,
   **sign-off 2 is blocked**.

Nothing is ever opened silently or as a side effect of a load, and CRUCIBLE's data sinks never write to the
design (H-226, narrowed by H-249). More than `max_new_items_per_study` proposed items blocks the study
(`DESIGN_GAP_TOO_LARGE`).
