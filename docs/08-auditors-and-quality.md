# 08 — Auditors and quality

The two auditors are **programs** (the user's decision), blind to each other. The statistical
discriminator that tried to tell "broken rule" from "bad data" was removed from scope in round 4
(§5, H-210e): that separation is made by the signals of §4 and by hashes.

---

## 0. What each verifier reads (H-103)

All of them read **frozen artifacts**; none of them talks to the network or to the transformer.

| Verifier | Reads | Does not read |
| --- | --- | --- |
| **Auditor 1** | Extract (RAW) · plan · B (`B/blocks/` and `B/held/`) · `v_lookup/` · frozen contract (for the EDC sinks: `cde.json`) | The transformer's internal state |
| **Auditor 2** | Extract (RAW) · plan (JSON) · rulepack · B (`B/blocks/` and `B/held/`) · `v_lookup/` · frozen contract. **For the EDC sinks (§10.1):** also the **source package** itself (the files whose hashes the extract manifest records) and `cde.json` | Auditor 1's verdict and defects until it has emitted its own (§2.2) |
| **Arbiter** | Both verdicts, already revealed, and the artifacts above | — |
| **External oracle** (GATE 4.5) | 10⁴ cells of the extract, the plan and B | CRUCIBLE's code |
| **Value-level reconciliation** (GATE 4.5, 5.5; §10.2) | B · readback files (study data extract, audit trail export) · `cde.json` · SDS rule list · package manifest · loss register · audit archive join index | The vendor's count reports as proof (they are cross-checks only) |
| **`verifier-py`** | Evidence package (signatures, chains, manifests, report); with K, also the extract, B, the readback files and the audit archive | CRUCIBLE's code |

> **`v_lookup/` instead of the V sample.** `resolve_ref` with `match = in_v` needed to ask V in GATE 3,
> which broke the purity of the transformation and forced the auditors to use the network. Now the result
> of `Sink::lookup` is frozen in GATE 2 in `v_lookup/<object>/<field>.parquet.age`, with its hash in the
> plan (`docs/04` §2.7, `docs/20` §8). GATE 3 and both auditors read that artifact; GATE 4.5 and GATE 5
> re-verify it against the identity concerned, and whatever no longer matches goes to `load_hold`. The V
> sample (`v_sample/`) is only used for profiling; no auditor uses it to decide whether something exists.

---

## 1. Auditor 1 — lineage verifier

**Reads:** what §0 lists. **Does not see** the transformer's internal state.

**Checks:**

- coverage matrix (both directions)
- lineage integrity
- hash totals per column
- row and null counts (distinguishing NULL / empty / sentinel)
- domain conformance
- invariants

**Verdict per tranche:** `PASS` / `FAIL` + findings.

---

## 2. Auditor 2 — **blind** re-deriver

**Reads:** A (extract) + plan (JSON, `docs/20` §2) + rulepack + B + **`v_lookup/`** (§0). That is how it
works "with the 3 databases" the original brief asked for: A and B in full, and V through the contract and
the exhaustive lookup frozen in GATE 2 (before loading there is no more V to read). It does **not** read
Auditor 1's verdict: the read path **does not exist** until it has committed its own. It is not hiding in
the UI, it is the absence of the path (§2.2).

**How:**

- It re-derives the expected B from A + plan with a **reference interpreter** that interprets the plan
  **directly**, not the compiled IR.
- Written for **obvious correctness, not for speed**.
- It compares by row and column hashes; then drills down to the cell.

**Structural independence:** `crucible-audit` **does not depend on** `crucible-pipeline` (see `docs/01`
§2). This is checked in CI. It also **does not share** with the transformer the plan parser, the date and
number parser or the regex engine (`docs/01` §2.1): if they shared a library, they would share errors.

**Performance:** written for obvious correctness, but with an SLO: **GATE 3.2 ≤ 2 × the time of GATE 3**
(`docs/15` §5). It parallelizes per tranche like the transformer; what it does not do is optimize inside
the tranche.

### 2.1 How far the independence goes (H-138)

Independence is declared piece by piece, without overstating it:

| Piece | Independent of the transformer? | How |
| --- | --- | --- |
| Plan parser | **Yes** | Its own reader of the plan JSON; it does not use the compiled IR |
| Dates, numbers and units | **Yes** | Its own minimal implementation, only for the rulepack's rules (`docs/21`) |
| Regular expressions | **Yes, with a translator** | The rulepack uses the closed dialect of `docs/21` §0.4. A **translator** converts it into each engine's syntax (the one of `pipeline`, the one of Auditor 2, and the one of `verifier-py`). The dialect's vectors run on all three engines; a pattern that translates differently fails in CI |
| Time zone database (tzdb) | **No: shared** | The three implementations embed **the same version** of the IANA database, pinned in the manifest (`docs/21` §0.4, the single reference for the pin, H-211). An error **in the database itself** (a historical rule recorded wrongly) would be made identically by all three |
| `core::canonical`, hash, ids | No, deliberately | It is the definition of "equal"; `verifier-py` reimplements it against the vectors |

> **Declared blind spot: the tzdb.** Sharing it is the only way for three implementations to give the same
> instant for the same local time. The price is that an error in the database is detected by no auditor.
> It is declared in the report (§6) together with its version. Partial mitigation: the golden corpus
> includes instants at the clock changes of the declared zone (test 40, `docs/15` §4.1).

### 2.2 Auditors in parallel and verdict commitment (H-75, H-140, H-210d)

- **Both auditors always run, in parallel,** on every transformed tranche (`docs/04` §3.2.1). Previously
  Auditor 2 only started if Auditor 1 passed: it knew Auditor 1's verdict from the mere fact of running,
  and a `FAIL` from Auditor 1 was never cross-checked against its own.
- **Commitment.** When it finishes, Auditor 1 publishes `VERDICT_A1_COMMIT` in the chain with
  `H(verdict ‖ nonce)`, without the verdict.
- **Held unrevealed in the coordinator chain (H-210d).** Auditor 1 hands its verdict and defects to the
  coordinator, which holds them **unrevealed** in its own chain until Auditor 2 has emitted. Blindness is
  **structural**: Auditor 2 has no read path to Auditor 1's output (§2), and the
  coordinator exposes none before `VERDICT_A2`. The earlier scheme encrypted Auditor 1's output for a
  **per-run age recipient** whose private key only the coordinator held, wrapped with the KEK; that
  recipient is **dropped**, together with its key-loss handling.
- **Reveal.** After `VERDICT_A2`, the coordinator emits `VERDICT_A1` with the verdict and the nonce.
  Anyone (including `verifier-py`) checks that it matches the commitment.

> **Origin (H-210d).** The per-run recipient plus commit/reveal added key-loss handling (a KEK recovery
> step) without adding blindness that the structure did not already give. The hash commitment stays,
> because it is what lets a third party prove that Auditor 1's verdict was fixed before Auditor 2's.

---

## 3. Arbitration: the machine first

If the two verdicts disagree:

1. **Golden corpus.** If it passes, the failure is specific to the input.
2. **Narrow down** to the **minimal cell** in disagreement.
3. **Produce a minimal repro** (input + plan + expected vs obtained).
4. **Classify** (`docs/03` §8):

| Classification | Does it reach the human? |
| --- | --- |
| `SOURCE_DATA` | ❌ Defect register with its pattern |
| `TRANSFORMER_BUG` / `INTERPRETER_BUG` with a minimal repro | ❌ The tranche is regenerated and it is recorded |
| `PLAN_BUG` | ✅ Requires a policy decision |
| `UNKNOWN` | ✅ With the minimal repro attached |

---

## 4. Separation of signals (avoids the "everything is a transformation error" loop)

| Signal | Diagnosis | Action |
| --- | --- | --- |
| **Disagreement between auditors** | **Our** defect | Regenerate the tranche |
| **Conformance < the plan's `expected_conformance`** | **Data** defect | Defect register |
| **Broken invariant** | **Structural** defect | Immediate stop |

> The plan declares `expected_conformance` per mapping (from the dry run). Actual conformance below that
> expectation is a **data** finding, not an engine failure.

---

## 5. The statistical discriminator — removed in round 4 (H-210e)

The deterministic discriminator ("broken rule" vs "bad data" through a `column × block` contingency table
with chi-square or Fisher, per-column CUSUM change points, and correlation between columns that share a
transformation) is **removed from scope**. It never decided anything: a statistical signal could only
trigger a hash check, and that check already runs on every tranche. The separation between "our defect"
and "data defect" is made by the signals of §4 and by the hard level of §5.2.

### 5.0 Floats in the statistics — removed in round 4 (H-210e)

With no statistics in the decision path or in the report, the D3 exception for floating-point statistics
(fixed-point rounding to millionths, the informative annex excluded from the byte-for-byte comparison of
`verifier-py`) is **no longer needed**. D3 holds without exceptions: zero floats in any decision, and the
whole report is verified byte for byte.

### 5.1 SPC parameters — removed in round 4 (H-210e)

SPC is **removed from scope** (it was already outside the MVP, H-143). `config/spc.toml` no longer exists,
so it is neither an approval input nor part of the impact matrix.

### 5.2 The hard threshold

- **Hard level:** any hash discrepancy → regenerate, without discussion.
- The former statistical level 2 (drift with a documented ARL₀ and a multiplicity correction) is removed
  with SPC (H-210e).

> **Statistics was a drift detector, never a proof of correctness.** Correctness is proven with hashes and
> coverage. Removing it takes nothing away from that proof.

---

## 6. The shared blind spot (declared risk)

The human only sees **disagreements**. An error that **both programs make identically** —the most dangerous
case is a misinterpreted rulepack rule, e.g. `dmy` read as `mdy`— **is detected by neither of them**.

There is another shared blind spot, this one by design: the **time zone database** (§2.1).

### 6.1 The three barriers and two backup checks (H-98)

The documents spoke of "three barriers" (`docs/13` §8, `docs/18`) and five mechanisms were listed here.
They stay as follows, and this is the only valid list:

| # | Barrier | What it covers |
| --- | --- | --- |
| 1 | **Golden corpus per rule** (locale included) in CI (`docs/13` §8) | A rule that does not get it right does not load |
| 2 | **Ambiguity census:** if a column has two candidate rules with coverage > 0, **it is not auto-approved** | Forces review |
| 3 | **Mandatory visual confirmation in GATE 2:** 20 real parsed values per date column, with the original next to them; each confirmation is an `EVIDENCE_ACKNOWLEDGED` event (`docs/04` §2.16) | The human reviews **20 examples per column**, which is where the error is seen |

| Backup check | What it covers |
| --- | --- |
| **External oracle in GATE 4.5** | An independent script recomputes 10⁴ cells |
| **`verifier-py`** | A third party verifies without trusting the tool |

The **mutation protocol** (§7) is not a barrier: it **measures** how much of the remaining risk the two
auditors cover, and leaves the blind spot as a measured percentage.

**It is declared explicitly in the final report**, with the tzdb version. It is not hidden.

---

## 7. Independence: from promise to evidence (mutation protocol)

The auditors' independence **is measured**, not declared.

| Metric | Acceptance threshold |
| --- | --- |
| **Auditor 1** mutants detected (mutation of Auditor 1's code) | ≥ 95 % |
| **Auditor 2** mutants detected by the cross-check with Auditor 1 | ≥ 90 % |
| **Detection matrix:** 25 injected failure classes | **25 / 25** |
| Failures in the **shared blind spot** | Detection **not required**; the % is measured and reported |

### 7.1 The 25 injected failure classes

```
systematic error per column · single-value error · null→zero · zero→null
empty→null · undetected sentinel · length truncation · decimal rounding
time zone offset · date dmy↔mdy · Unicode NFD→NFC loss · decimal separator
lost sign · altered order · introduced duplicate · lost row · extra row
orphan reference · duplicate key · empty mandatory field · value outside picklist
inverted boolean · split with the wrong index · concat in the wrong order · op not applied
```

> **If a mutant survives, the auditor is not independent for that failure.** The survivors are listed in
> the report.

---

## 8. Statistics — removed in round 4 (H-210e)

The drift tests (two-sample KS, chi-square, PSI) only ever served to trigger checks; they never proved
correctness. They are **removed from scope** with SPC and the discriminator (§5). Correctness is proven with
hashes and coverage, not with statistical tests.

---

## 9. What can and cannot be guaranteed (honesty)

- **Yes:** that every cell is accounted for, that none appears without an origin, that the pipeline is
  reproducible byte for byte (with no exceptions since the statistics annex was removed, §5.0, H-210e),
  that injected failures are detected.
- **No:** that an error in the shared time zone database is detected (§2.1).
- **Yes:** that every human intervention is recorded with its author and reason.
- **No:** that the data is clinically correct. The human declares that in the rulepack, not the tool.
- **Yes (EDC sinks, H-230):** that every loaded item value was read back from the target and compared with
  B, and that every difference is classified (§10.2–§10.3).
- **No (EDC sinks):** that a post-load difference is a rule effect when no SDS rule list was supplied: it
  is flagged for review, never accepted silently (§10.3). And nothing about the vendor's loader beyond what
  the readback shows: its behaviour is public only in part (`docs/23` §12).
- **Yes (H-228, H-249):** that what does not reach the target is listed item by item in the loss register and
  kept in the legacy audit archive with a join key, and that every source column left out is `NO_INFORMATION`
  with a proof re-checked on every row or `SPONSOR_DECLINED` with the sponsor's signed decision; and that an
  applied design change added exactly the approved items. **No:** that the legacy audit trail is in the target; it is
  not migrated there, by the target's own rules (`docs/23` §6).

---

## 10. Auditors on casebook data (round 5)

> **Origin (H-222, H-225, H-229, H-230).** The primary target is now Vault EDC casebook data (`docs/23`).
> The auditors keep their roles (§1–§4). What changes is what "B is right" means: each value must sit at the
> right place in the casebook hierarchy, in the format the design accepts, and the proof that V holds it is
> a **value-level readback**, not a count. Examples use study XP-301; its figures are in `docs/10` §0.3.

### 10.1 What each auditor checks on casebook data

| Check | Auditor 1 (lineage) | Auditor 2 (blind re-derivation) |
| --- | --- | --- |
| Coverage per (source dataset, form) pair (H-225) | Both directions, from `coverage/` | Recomputed from its own re-derivation |
| Structural key `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)` | Each B row has a complete key; no two rows share one | **Re-derived** from the source and the plan with its own implementation of `assign_sequence` (`docs/21` §0.6) |
| Hierarchy completeness | Every T5 `HIERARCHY_INCOMPLETE` row is out of B and in the human queue or decided | Re-derives which rows cannot be placed, against the schedule of `cde.json` |
| Values against the design | Codes, value + unit code, formats, length and precision, from `cde.json` | Re-derives the expected value with its own date, number and code handling (§2.1) |
| Loss register (H-228) | Every `dropped` column and every `ARCHIVED_ONLY` or skipped (`NO_INFORMATION`, H-250) row has exactly one entry (`docs/20` §11.1) | Recounts the entries from its own coverage |
| Source outcomes and triage proofs (H-249) | Every source column has one outcome (`docs/03` §2.3); every `NO_INFORMATION` proof holds on 100 % of rows (`EMPTY`, `REDUNDANT` function re-evaluated, `TECHNICAL` list); every applied design change added exactly its approved items | `verifier-py` re-runs the triage checks and the design snapshot diff independently |
| Lineage closures (H-251) | B ↔ A before the load (`docs/04` §4.9) and A → B → V after the readback (`docs/04` §5.13): 100 % of cells, every cell of B reproduced from A by the signed plan, every cell of A consumed or with a proven outcome, every value CRUCIBLE wrote to V traced to A | `verifier-py` computes both closures independently from the evidence (A, B, plan, readback files, with K); its roots must equal the engine's `lineage_root_ab` and `lineage_root_abv` (`docs/20` §11.8) |
| Row outcomes (H-250) | Every source row is `LOADED`, `NO_INFORMATION` (proven) or `SPONSOR_DECLINED` (signed); no row in quarantine at sign-off 2 or close | Recounts the row outcomes from its own re-derivation |
| Legacy audit archive | Archive counts equal the source's (`AuditRecord`, signatures, queries) | Recounts them from the **source package** (below) |

**Auditor 2 recomputes from the source package and the CDE.** On the EDC path the source adapter
(`pipeline::source`, `docs/01` §3.3) is a new place where an error could be shared: if it misread an ODM
repeat key, the extract, B and Auditor 2 would all agree on a wrong value. So Auditor 2 does **not** start
from the extract alone:

1. It opens the **source package** (the files whose hashes the extract manifest records) with **its own
   minimal readers**: the ODM 1.3.2 `ClinicalData` subset that the source profile uses (item data, repeat
   keys, `AuditRecord`, `Signature`, `Annotation`), SAS XPT v5/v8 transport files and CSV with the declared
   dictionary.
2. It checks **extract fidelity**: every RAW cell of the extract equals what its own reader got from the
   source package, and nothing is missing or extra.
3. It re-derives the expected B (values and structural keys) from the source package, the plan JSON and
   `cde.json`, which it reads with its own reader of the normalised file (`docs/20` §11.6), and compares by
   hashes, then cell by cell (§2).

| Piece (round 5) | Independent of `pipeline`? | Note |
| --- | --- | --- |
| ODM 1.3.2 reader | **Yes** | Minimal, only the subset the profile declares; vectors shared with `verifier-py` |
| SAS XPT reader | **Yes** | The XPT transport layout is public; Auditor 2 has its own reader |
| sas7bdat reader | **Partial** ⚠️ | No public specification of the format: Auditor 2 uses a **different** library from `pipeline`, and the report declares the dependency. A profile may require XPT instead to avoid this (`docs/24` §4.2) |
| `assign_sequence`, hierarchy check | **Yes** | Own implementation; vectors in `tests/vectors/ops.jsonl` (`docs/21` §0.6) |
| `cde.json` reader | **Yes** | Reads CRUCIBLE's normalised file; the vendor CDE reader (`load::contract_cde`) is **not** used by Auditor 2. A misread of the vendor file is therefore a **shared input**, caught only by the rehearsal readback (§10.2) and declared in the report |

The 25 injected failure classes (§7.1) apply unchanged. Casebook-specific failures (wrong sequence, partial
hierarchy, label instead of code, unit code mismatch, `UN` in a date that does not allow it) are covered by
the golden vectors of `docs/21` and by the defect manifest of B_poor (`docs/25` §4.1, §8).

XP-301: Auditor 2 re-derives the 37 `LBLOC` rows whose visit is absent from `SV` as `HIERARCHY_INCOMPLETE`
on its own, and recounts the 2,904,118 legacy audit records from `odm.xml` (`docs/10` §0.3).

### 10.2 Value-level reconciliation is the main evidence (H-230)

The vendor's migration reports give **counts** (`docs/23` §5.1, §8.1). They show that something was loaded,
not that the right value is in the right place. CRUCIBLE's main evidence for an EDC study is therefore the
**value-level reconciliation** of GATE 5.5 (and of the final rehearsal at GATE 4.5):

1. **Readback.** The study data extract (CSV or SAS) and the audit trail export are read from the target,
   hashed and registered (`readback.import` or fetched by the broker, `docs/20` §7.2.3).
2. **Item by item.** Each read value is keyed by its structural key, normalised with `readback_normalize`
   and compared with `interp_encode(B)`; **100 %** of the loaded keys at GATE 5.5 (H-208).
3. **Counts per hierarchy level** (sites, subjects, event groups, events occurred and did not occur, forms,
   item groups, item values), **attributes** (signed, frozen, locked, SDV, DMR, ILB) and **queries per
   status**, cross-checked with the package manifest (`docs/20` §11.4) and the vendor's reports.
4. **Audit trail export.** Every loaded record has its creation by the migration identity and, on the
   package path, its provenance fields (when I17 is confirmed).
5. **Classification** of every difference (§10.3) and closure of the invariants per (source dataset, form)
   pair (`docs/04` §7). The result sets `final_row_status` (`docs/03` §6.3); for the package sink there is
   no other source of it.
6. The join index of the audit archive is completed with the outcome (`docs/20` §11.2), so every legacy data
   point can be followed to where it ended up.

**Who checks the reconciliation.** It is computed by `audit::reconcile` (`docs/01` §3.4). The readback files
are in the evidence by hash, so `verifier-py` can recompute it from them and B, with K and its own
normaliser, without trusting CRUCIBLE; a result that differs from the signed one invalidates that evidence.
The vendor's count reports are attached by hash as evidence and never replace the comparison.

XP-301: 6 `VS` forms rejected by the target are `DEST_REJECTED`; their 23 dependent `LB` item groups are
`HELD` (`PARENT_NOT_LOADED`); every other loaded item value is compared one by one (`docs/10` §0.3,
`docs/23` §8.4). The 6 + 23 are corrected and loaded by `run_3` before close (H-250).

**One-to-one, not only counts (H-251).** The reconciliation above compares V with B. The end-to-end closure
of `docs/04` §5.13 adds the cell-level link to A: it is the last validation before the close act, and
`verifier-py` recomputes it on its own; a root that differs from the engine's blocks the act.

### 10.3 Rule effects classification (H-229)

Vault rules (edit checks, derivations) run after the load (when the vendor's loader reactivates them, or on
submit through the API) and may create **derived values** and **system queries**. Those are not migration
errors, and they are not CRUCIBLE's to execute: **CRUCIBLE does not execute Vault rules.** Every post-load
difference is classified:

| Class | When | Outcome |
| --- | --- | --- |
| Equal | Read value = B after normalisation | `LOADED_*` (`docs/03` §6.3) |
| **Migration difference** | Read value ≠ B and no rule of the list explains it | `READBACK_MISMATCH`; the corrective path of `docs/04` §5.8. Blocks `RECONCILED` (`docs/03` §11.7) |
| **Rule effect** | The difference is on an item that a **derivation** of the SDS rule list writes, or it is a **system query** on a loaded item opened by a listed edit check | `RULE_EFFECT` (`docs/03` §5.4), listed in the report with the rule's name |
| **Unmatched candidate** | A difference that looks rule-made but matches no listed rule, or any such difference **when no SDS was supplied** | Flagged **for review** as a pattern in the human queue (`docs/07` §2); **never accepted silently**. A reviewer may accept it as a rule effect with a rationale, which is evidence |
| Repeated on reload | A difference that comes back after a corrective reload | Not a load failure: the item is declared server-managed by re-baseline (`docs/04` GATE 5.5, H-116) |

- The rule list comes from `cde.json` (`rules`, filled from the SDS, `docs/05` §1.6.5). Matching is by
  target item and rule kind only; CRUCIBLE never simulates a rule's logic to "predict" its value.
- **System queries** opened by rules are counted apart from migrated queries, so the query counts of §10.2
  balance.
- The separation of signals of §4 gains a fourth row for the EDC sinks:

| Signal | Diagnosis | Action |
| --- | --- | --- |
| **Post-load difference explained by a listed rule** | **Rule effect**, not a defect | Listed; no action |

- Why it matters for the auditors: without this classification every derivation in the design would look
  like a transformation error at GATE 5.5, the loop that §4 exists to avoid.
