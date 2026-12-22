# 10 — UI / UX

This document closes deviation **D-4**: the original brief asked for something **"PowerQuery-like"** and a UI
that is **"clean and functional, so you can intervene in any part of the process"**. It defines the complete
flow, every screen, the stack and the acceptance criteria for each one.

> **Audit changes (H-42 to H-48).** Screens were missing (object mapping, rulepack, sign-off 2, load,
> report, intervention, history, contract, settings); the roles did not match the matrix; several examples
> were impossible (`"03/14/1987"` read as `dmy`, column C shown as `A1`), and the stack was undecided. All of
> that is closed here.

> **Second- and third-round changes (H-99, H-100, H-102, H-109, H-127, H-144, H-149 to H-173).** The
> mockups had impossible figures (a date of birth as a unique key, 2,104 ambiguous dates where more than a
> hundred thousand would appear, 14 blocks in a one-block table): now **all** of them use a single numeric
> case (§0.3). Added: the amendment tray, the pending-row review, the project close, arbitration, defects,
> SPC, purge in V, held rows, "My work" and inspection mode (§23–§32). The sign-offs separate automatic
> checks from judgments and show the chain anchor. The transport becomes a named pipe (§22).

> **Fourth-round changes (H-174 to H-213).** The UI is a client of the **single engine host** on
> `\\.\pipe\crucible` (§22, H-174). The close act is immutable and a closed project is reopened, not
> withdrawn (§29, H-176). Extraction is project-scoped (§3, H-177). New screens: **Cutover** (§34, H-186,
> H-189) and **Hypercare** (§35, H-209). The amendment has no signature of its own (§23, H-210b), sign-off 2
> signs the exact set of sealed tranche manifests (§11, H-210a) and SPC is removed (§27, H-210e). The
> reference case uses `run_<n>` and `prj_<slug>` ids (§0.3, H-195). New acceptance criteria U23–U29 (§33).

> **Fifth-round changes (H-222 to H-240).** The target is now **Vault EDC casebook data** (H-222) and the
> reference case is study **XP-301** (§0.3), a legacy-EDC export mapped onto a Vault EDC study design. The
> reference case of rounds 1–4 is retired (H-222; history in `docs/19`): its subject count was not plausible
> for one study. Every mockup now uses XP-301. The Contract
> screen shows the **study design** (CDE) instead of object fields (§17, H-226); the Load and readback screen
> shows the **sinks** and the **value-level reconciliation with rule effects** (§14, H-223, H-229, H-230).
> New screens: **Portfolio** (§36, H-232, H-233), **Template library** (§37, H-227), **Loss and exclusion
> register** (§38, H-228), **Legacy audit archive** (§39, H-228) and **Green-lane batch sign-off** (§40,
> H-233). The product is **English only** (H-238). New acceptance criteria U30–U37 (§33).
>
> **H-249.** New screen **Design change** (§41, acceptance U38); the loss and exclusion register screen
> becomes the **Exclusion register** with triage classes and proofs (§38); sign-off 1 and sign-off 2 show
> source outcomes and design changes (§8, §11); XP-301 gains design change `DC-C-01` (item `ETHOTH`, casebook
> version 2, §0.3.1).
>
> **H-254.** Every XP-301 figure of §0.3 and of the mockups is taken from the generated C_massive
> `EXPECTED.json` (`docs/25` §5): 122 source columns in XPT order, 16,339,430 cells, 10,818,150 item values
> (non-empty values sent), a 38-entry exclusion register, design change ids `DC-<set>-<nn>`.

---

## 0. Principles, formats and reference case

### 0.1 UX principles

> **The user sees exactly what will run. There is no hidden state.**

1. Every screen shows the **artifacts** that justify what it says (visible, copyable hash).
2. Every action that changes state **launches a job** (JSON-RPC method, `docs/20` §7) and leaves an audit
   event. The UI has no business logic of its own.
3. The board is **read-only**: cards are not dragged. State is a visible consequence.
4. **A disabled button says why** (missing capability, pending confirmation, stopped gate). And it is not
   the control: the control is the engine (`docs/03` §12).
5. **Units always explicit:** rows, cells, item values, forms, item groups, blocks or tranches; never a
   number without a unit.
6. **Scores in basis points** (0–10,000), as in the engine: what the human sees is what the machine
   decides.
7. **PHI does not leave the window (H-149).** Hashes and addresses are copied, never cell values (§21.1).
8. **You always know which role you are acting as (H-171).** Each action's dialog shows the active role and
   the capability it uses.
9. **Exceptions first (H-233).** Across the portfolio, a screen shows what needs a human; what is inside
   tolerance runs without asking (§36).

### 0.2 Single formats (H-172, H-165)

| What | Format in the interface | Example |
| --- | --- | --- |
| Hash (BLAKE3) | `b3:` + **12 hex characters** + `…`; click = copies all 64 | `b3:9f2a41c07e1d…` |
| Chain root (anchor) | The same **12 characters** as a short code, and the 64 with a copy button | `3c9e71b0a4d2` |
| Number | English thousands separator (comma) and unit | `1,279,000 rows` |
| Percentage | English decimal separator (point), with as many decimals as needed not to round to 100 % | `99.9971 %` |
| Time | Local, with its offset | `2026-12-07 10:14 (UTC+01:00)` |
| Cell address | `dataset!ColumnRow`, with the physical position next to it (`docs/02` §B.2) | `LBLOC!K3797 (record 3,797 of lbloc.xpt)` |
| Block | `b` + base-36 (`docs/02` §B.3) | `b9`, `bA`, `bB` |
| Tranche | `<form>/<source dataset>/<block>/<profile>` (`docs/06` §1); shortened to `VS/b0/T4` only when the form has no union | `LB/LBLOC/b0/T3` |
| Structural key (H-225) | `site · subject · event_group[seq] · event · form[seq] · item_group[seq] · item` | `029 · XP301-029-0122 · WK12[1] · WK12 · LB[1] · LB[19] · LBDAT` |

The mockups in this document show the English resource file of the interface (§21).

The **report** (`docs/20` §6) does not use these screen formats: it uses ISO 8601 in UTC (`…Z`) and a thin
space as the thousands separator, because it is evidence and does not depend on the language of whoever
reads it (H-165).

### 0.3 Reference case: study XP-301 (every mockup uses these figures)

> **Origin (H-99, H-161, H-45, H-195).** The earlier mockups had impossible figures; rounds 2–4 replaced
> them with a single case checked by script. That case is **retired in round 5 (H-222; history in
> `docs/19`)**: its subject count was not plausible for one clinical study, and the target is now a Vault EDC casebook. Its pattern P-018
> (impossible dates) has no counterpart in XP-301. Run and project ids keep the round-4 form `run_<n>` and
> `prj_<slug>` (H-195).

**This section is the only place where the figures of XP-301 are stated in full.** Other documents cite
`docs/10` §0.3. XP-301 is synthetic: it is exactly what the **C_massive** generator produces with its fixed
seed (`docs/25` §5), mapped onto the **V_vault** study design (`docs/25` §2), so every number below is
reproducible. The figures marked "fixed" come from the round-5 case; since H-254 every figure here is the
one the generator writes to C_massive `EXPECTED.json` (the generator is the authority, `docs/25` §8.2), and
the sums, percentages, blocks and addresses were re-checked against it with a script.

#### 0.3.1 The study and its sources

Study **XP-301**: synthetic phase III study, **48 sites**, **6,000 subjects** (casebooks), migrated from a
legacy-EDC export (source profile **`generic_odm`**: ODM 1.3.2 `odm.xml` + SAS XPT datasets +
`queries.csv`, `docs/04` §1.8) into the V_vault design, casebook version 1, and after its one design change
into **casebook version 2** (H-249, below). These are the **standalone** labels (a fresh copy of the V_vault
resident). In the resident sequence of `docs/25` §1 XP-301 is the **third migration** (after A_control and
B_poor): it starts from **casebook version 7** and its design change publishes **version 8**
(`testdata/RESIDENT_EXPECTED.json`, step 3; H-253, H-255, H-266). Every other figure of §0.3 is the same in both
modes. Sites are `001`–`048`;
subject ids are `XP301-<site>-<nnnn>` (`XP301-012-0044`, `docs/25` §5.1). Each subject has **11 scheduled
events**: Screening `SCR`, Baseline `BL`, Week 2, 4, 8, 12, 16, 20, 24 (`WK02` … `WK24`), End of Treatment
`EOT` and Follow-up `FU` (fixed; names as in `docs/25` §2.2, H-243).

**Extract `b3:9f2a41c07e1d…`**, `rows_per_block = 100,000` (fixed in the extract, `docs/04` §1.1). Column
letters follow the order of each XPT file.

| Source dataset | Rows | Columns | Cells | Blocks | Last block | Natural key | Target |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `DM` | 6,000 (fixed) | 20 | 120,000 | 1 (`b0`) | 6,000 rows | C `SUBJID` | form `DM` |
| `SV` | 61,212 (fixed) | 11 | 673,332 | 1 (`b0`) | 61,212 rows | C `SUBJID` + D `EVENTOID` | events |
| `VS` | 61,212 (fixed) | 23 | 1,407,876 | 1 (`b0`) | 61,212 rows | C `SUBJID` + D `EVENTOID` | form `VS` |
| `LB` (central lab) | 1,101,816 (fixed) | 12 | 13,221,792 | 12 (`b0`–`bB`) | 1,816 rows | C `SUBJID` + D `VISIT` + F `LBTESTCD` | form `LB` (union) |
| `LBLOC` (local lab) | 12,480 (fixed) | 17 | 212,160 | 1 (`b0`) | 12,480 rows | J `RECORDID` | form `LB` (union) |
| `AE` | 14,950 (fixed) | 20 | 299,000 | 1 (`b0`) | 14,950 rows | C `SUBJID` + G `FORMSEQ` (also K `AESPID`) | form `AE` (log) |
| `CM` | 21,330 (fixed) | 19 | 405,270 | 1 (`b0`) | 21,330 rows | C `SUBJID` + G `FORMSEQ` | form `CM` (log) |
| **Total** | **1,279,000** | **122** | **16,339,430** | **18** | — | — | 5 forms + events |

- Sums (H-254): rows 6,000 + 61,212 + 61,212 + 1,101,816 + 12,480 + 14,950 + 21,330 = **1,279,000**;
  columns 20 + 11 + 23 + 12 + 17 + 20 + 19 = **122**; cells 120,000 + 673,332 + 1,407,876 + 13,221,792 +
  212,160 + 299,000 + 405,270 = **16,339,430**; `LB` = 61,212 occurred events × 18 tests; `LB` blocks:
  11 × 100,000 + 1,816 = 1,101,816.
- **Column layout (H-254).** Every dataset except `LB` starts with the ten ODM context columns A `STUDYID`,
  B `SITEID`, C `SUBJID`, D `EVENTOID`, E `EVENTSEQ`, F `FORMOID`, G `FORMSEQ`, H `IGOID`, I `IGSEQ`,
  J `RECORDID` (the legacy record id); `LB`, the central-lab transfer, has A `STUDYID`, B `SITEID`,
  C `SUBJID`, D `VISIT`, E `LBDTM` (SAS datetime), F `LBTESTCD`, G `LBORRES` … K `LBNRIND`, L `ACCSNUM`.
  Dates are `DD MON YYYY` except `LBLOC.K`. Columns used below: `DM` K `RFICDAT`, L `BRTHDAT`, M `AGE`,
  R `ETHOTH` (ODM item `ETHNIC_OTHER_TEXT`); `VS` R `TEMP`, T `WEIGHT`, U `WEIGHTU`; `LBLOC` D `EVENTOID`
  (event code), J `RECORDID` (`LL-1nnnnn`), K `LBDAT` (collection date), M `LBORRES`.
- **Side streams** of the same package (`docs/04` §1.9), counted apart from the dataset rows: the legacy
  audit trail (**2,904,118** `AuditRecord`s, fixed), signatures (**171,350** form-level signatures in
  `odm.xml`, covering **5,940** signed casebooks; 60 casebooks are unsigned, H-254), the visit status
  (**4,788** visits marked *not done*) and **9,870** legacy queries (fixed).

**The target: V_vault design, casebook version 1** (`cde.json` `b3:c01d5e8a3f92…`, `docs/25` §2; the
design names below are those of `docs/25` §2, which is authoritative for them). 13 event groups, one event
each: the 11 scheduled ones, `LOGS` (log forms) and the repeating `UNS` (unscheduled); 8 forms (`DM`, `VS`,
`LB`, `AE`, `CM`, `EX`, `MH`, `DS`), each with one item group of the same name; 75 items, 29 codelists,
5 unit codelists; the SDS rule list has 6 rules (`R01`–`R06`, `docs/25` §2.6). `EX`, `MH` and `DS` have no
source in the export and stay empty (declared at sign-off 1).

**Design change `DC-C-01` → casebook version 2 (H-249).** GATE 2 against version 1 leaves
`DM.ETHNIC_OTHER_TEXT` (XPT column R `ETHOTH`; free text, 214 non-empty values out of 6,000 cells, 12
distinct, at 46 sites) with `NO_TARGET_ITEM`. The
triage classifies it `CLINICAL` (not empty, not a function of mapped columns, not in the `generic_odm`
technical list); the exhaustive search over the 75 items rejects the five closest (`DM.ETHNIC` and
`DM.RACE` by codelist, three by form). CRUCIBLE drafts one design change (`crucible.design_change.v1`,
`docs/20` §11.7): new item **`ETHOTH`**, "Ethnicity, other, specify", type text, on form `DM` (item group
`DM`), `required = false`, no rules; its length comes from the observed values: **24** (the longest of the
214, H-254). `DOM\jbolado` proposes it, `DOM\asanz` approves it (re-authentication), the sponsor's
data manager signs it externally (`DM-XP301-04-DC1`), and the study designer applies it from the
`design_change_spec` (in the test sets: `vaultsim apply-design-change`, `docs/25` §2.9). CRUCIBLE checks
that version 2 holds exactly that one addition (`EXACT`), re-baselines, re-runs GATE 2 and sign-off 1 is
given against **casebook version 2** (`cde.json` of version 2: JCS SHA-256 `2edb3cf6ba54…` in the test
data, H-254): **76 items**. XP-301 feeds 5 forms (**44 items**: `DM` 9, `VS` 7, `LB` 9, `AE` 10, `CM` 9).

| Pair (source dataset, form), H-225 | One row of A is | Items per row | Item values in B (H-254) |
| --- | --- | --- | --- |
| `DM` → `DM` | one form | 9 (8 + `ETHOTH`, H-249; `AGE` is set by rule `R01`) | 48,214 |
| `SV` → events | one event record (event date) | — | 61,212 event dates |
| `VS` → `VS` | one form | 7 (`VSPERF` + 6 results; each unit is part of its value) | 428,484 |
| `LB` → `LB` | one item group `LB` (repeating, one per test) | 9 (with the constant `LBSRC` and `LBTIM` from `LBDTM`) | 9,911,936 |
| `LBLOC` → `LB` | one item group `LB`, `union_tag = LBLOC` | 8 (with the constant `LBSRC`) | 99,790 (12,480 rows; 35 of them in `UNS`, H-250) |
| `AE` → `AE` | one log form (repeating) | 10 | 147,333 |
| `CM` → `CM` | one log form (repeating) | 9 | 182,393 |
| **Total** | | | **10,818,150 item values** |

- **Item values (H-254)** are the **non-empty values sent in B**: empty source cells and sentinels mapped to
  NULL are not counted. 48,214 + 428,484 + 9,911,936 + 99,790 + 147,333 + 182,393 = **10,818,150**; of
  them 214 are `ETHOTH` values (H-249) and 35 × 8 = 280 come from the orphan `LBLOC` rows placed in `UNS`
  (H-250). Counted as mapped non-empty source cells instead (`LBDTM` once, constant `LBSRC` not counted)
  the figure would be 8,602,038; the readback compares the values in B.
- **Event records (fixed):** 61,212 occurred (from `SV`) + 4,788 did-not-occur (from the visit status) =
  **66,000** = 6,000 × 11. At the final extract every scheduled event has either occurred or been marked
  not done. The unscheduled `UNS` events created by P-026 (H-250) come on top: **35** instances, one per
  orphan row placed there (event dates sent: 61,212 + 35 = 61,247).
- **Forms:** `DM` 6,000 + `VS` 61,212 + `LB` 61,212 + `AE` 14,950 + `CM` 21,330 = **164,704** scheduled,
  plus one `LB` form per `UNS` instance (35) = **164,739** (H-254).
- **Item groups:** `DM` 6,000 + `VS` 61,212 + `LB` 1,114,296 + `AE` 14,950 + `CM` 21,330 = **1,217,788**.
- **`LB` item groups:** 1,101,816 central + 12,480 local = **1,114,296**. Sequence numbers are derived
  deterministically (H-225): central tests take `LB[1]`–`[18]` in design order, local results follow in
  source order (`[19]`, …).
- `LB` and `LBLOC` are unioned into form `LB` with `union_tag` = the dataset name (`docs/04` §2.2).
- **Carried through the design change (H-249):** `DM.ETHNIC_OTHER_TEXT` → `DM.ETHOTH` (casebook version 2,
  above). Its cells are `consumed`; nothing of it is lost.
- **Not carried as data, proven `NO_INFORMATION` (H-249):** `DM.AGE` is **set by the design**: rule `R01`
  (`docs/25` §2.6) computes it from `BRTHDAT` and `RFICDAT`, and every XP-301 birth date is complete. The
  legacy value is triaged `REDUNDANT`: on all 6,000 rows it equals the declared function "age in completed
  years at the `SCR` event date from `BRTHDAT`" (both mapped), with zero counter-examples. It is not loaded
  (`INTENTIONAL_DROP`), it is kept in the archive and compared after the load as a rule effect (§0.3.5).

#### 0.3.2 The date column: `LBLOC.K` (`LBDAT`) → `LB.LBDAT`

Scenario: a local-lab collection date that is mostly `dd/mm/yyyy`, with an ISO minority from one site's
newer system (site `044`).

| Content of `LBLOC.K` | Cells | What the plan does |
| --- | --- | --- |
| ISO `yyyy-mm-dd` | 883 | `date-iso` |
| `dd/mm/yyyy` with day > 12 (only `dmy` possible) | 7,137 | `date-dmy` |
| `dd/mm/yyyy` with day = month ≤ 12 ("ambiguous without effect", H-158) | 356 | Both readings agree: not counted |
| `dd/mm/yyyy` with day ≠ month, both ≤ 12 (**ambiguous**) | **4,104** (fixed) | `ERROR (AMBIGUOUS_FORMAT)` unless a policy applies → pattern **P-017** |
| **Total** | **12,480** | |

- `LBDAT` holds no sentinel (H-254): the 25 sentinel cells of `LBLOC` (`ND` 18, `-99` 7) are in M
  `LBORRES`, where the rulepack maps them to NULL.
- `dd/mm/yyyy` values: 12,480 − 883 = 11,597; with day ≤ 12: 4,104 + 356 = 4,460 (**38.46 %**, as
  expected with uniform days); ambiguous with effect: 35.39 %.
- P-017 affects 4,104 rows = **32.88 % of `LBLOC`**, all in `b0`, at 9 sites (`024`, `026`, `029`, `030`,
  `031`, `032`, `037`, `041`, `043`). None of the 37 orphans below is among them.
- Column coverage without policies: 8,376 cells (67.12 %); with P-017: 12,480 (100 %).
- The value written is `yyyy-MM-dd` (H-226; `docs/23` §4).

#### 0.3.3 Patterns, profiles and manual review

| Pattern | Where | Instances | Decision | When | Resulting profile |
| --- | --- | --- | --- | --- | --- |
| P-017 | `LBLOC.K`, `dmy`/`mdy` ambiguity | 4,104 cells (1 block) | `CHANGE_OPS` → `date-dmy` | GATE 2, before sign-off 1 | T3 |
| P-024 | `VS.T` `WEIGHT` (item `VSORRES_WEIGHT`) recorded in pounds (`VS.U` `WEIGHTU = LB`) at 3 sites (`001`, `011`, `018`); the item's unit codelist `UNIT_WEIGHT` has `KG` only | 4,843 cells (1 block) | `CHANGE_OPS` → `normalize_unit` lb → kg (factor 0.45359237, scale 1, `HALF_EVEN`; original unit kept in the shadow and the archive) | GATE 3 → **amendment** | T4 → T2 |
| P-025 | `VS.T` `WEIGHT` outside the rulepack's soft range [20, 300] kg (other sites) | 9 cells (1 block) | `ACCEPT` (`DOMAIN_KNOWLEDGE`: the sites confirmed the values; carried as recorded). V_vault has **no** weight range rule, so no query follows in Vault (H-243) | GATE 3 → **amendment** | T4 → T2 |
| P-026 (H-250) | `LBLOC` rows whose event does not exist for the subject and whose right visit is not confirmed | 35 rows (1 block) | `CHANGE_OPS` → `assign_unscheduled` into the unscheduled event group `UNS` (`docs/21` §0.7); the legacy visit code and date stay in the shadow and the archive | GATE 3 → **amendment** | T5 → T2 |

- Cells in patterns: 4,104 + 4,843 + 9 = **8,956** (H-254).
- **T5 rows (`manual_review_count`):** **37** `LBLOC` rows whose event does not exist in `SV` for that
  subject → `HIERARCHY_INCOMPLETE` (fixed): 22 with a legacy event code that is not in the schedule (e.g. `W14`),
  11 pointing at an event marked not done, 4 for an event of the schedule with no `SV` row; 22 + 11 + 4 = 37.
  All in `LB/LBLOC/b0/T5`. **37 ≤ 50.** Predicted in GATE 2 = observed in GATE 3.2.
- **Resolution of the 37 (H-250: no row is skipped):** **2 `CORRECT`** of the structural key `event`
  (Pending-row review, §24), re-attaching each row to an existing visit of the same subject (§13;
  `docs/11` §3.2), and **35 placed in `UNS`** by policy P-026 (`assign_unscheduled`, part of amendment
  `amd_1` with P-024 and P-025). They create **35** `UNS` event instances (one per row: subject, legacy
  visit and collection date), so 35 extra event records, 35 `LB` forms and 35 `LB` item groups (H-254). The
  two `CORRECT`s (H-254):
  - `LBLOC!D9295`, key `LBLOC:LL-109295`, subject `XP301-041-0028`: legacy code `W14` (not in the schedule)
    → event `WK12`.
  - `LBLOC!D8766`, key `LBLOC:LL-108766`, subject `XP301-037-0121`: event `WK20`, marked not done (the row
    carries the scheduled code) → event `WK16`.
  - `LBLOC` rows reaching B: 12,480 − 37 + 2 + 35 = **12,480** (all of them).
- **Tranches: 36 (H-254).** `DM/b0/T1`, `events/SV/b0/T1`, `VS/b0/T1`, `VS/b0/T4` (P-024 and P-025, 4,852
  rows; T2 after the amendment), `LB/LB/b0`–`bB/T1` (12), `LB/LB/b0`–`bB/T2` (12: the 2,204 rows with a
  sentinel `ND` or `-99` in `LBORRES`, spread over all 12 blocks), `LB/LBLOC/b0/T1`, `LB/LBLOC/b0/T2`
  (18 sentinel rows), `LB/LBLOC/b0/T3` (P-017), `LB/LBLOC/b0/T5` (the 37), `AE/b0/T1`, `AE/b0/T2` (75 rows
  with a Unicode hyphen), `CM/b0/T1`, `CM/b0/T2` (107): 1 + 1 + 2 + 24 + 4 + 2 + 2 = 36. Blocks with at
  least one T2–T5 tranche: 16 (`VS` `b0`, `LB` `b0`–`bB`, `LBLOC` `b0`, `AE` `b0`, `CM` `b0`).

#### 0.3.4 Queries, signatures, attributes and the audit archive

| Stream | Count | Outcome |
| --- | --- | --- |
| Legacy queries | 9,870 (fixed) | 9,301 item-level + 257 event-level = **9,558 carried** (`queries.csv`: 412 Open, 236 Answered, 8,910 Closed); **312 form-level** → `QUERY_NOT_TRANSFERABLE`, register entry 35 (fixed; H-254). None of them sits on a rejected or held row |
| Signatures | 171,350 form-level signatures in `odm.xml`, covering 5,940 signed casebooks (60 unsigned) | Each signed casebook is carried as the `ESIG` attribute (5,940); the original signers and dates are kept in the archive (register entry 37) |
| Frozen forms · SDV forms · locked forms | 81,967 · 62,054 · 0 | Carried as attributes (`attributes.csv`, 144,021 rows); the study is live, so nothing is locked |
| Attribute rows | 5,940 + 81,967 + 62,054 = 149,961 | |
| Legacy audit records | 2,904,118 (fixed) | **Archived** in `crucible.audit_archive.v1` with the join key index (`docs/20` §11.2); not replayed into Vault (register entry 36) |

- Audit records per dataset (H-254): `DM` 130,996 · `SV` 172,817 · `VS` 1,466,163 · `LB` 0 (the central-lab
  transfer is not in `odm.xml`, so it has no audit records) · `LBLOC` 201,177 · `AE` 417,055 · `CM` 515,910;
  sum **2,904,118**.
- **Join key index:** 1,279,000 dataset rows + 4,788 not-done visit records = **1,283,788** source record
  ids. After `run_2` GATE 5.5: 1,283,759 carry a Vault identity, **29** do not (6 rejected + 23 held).
  After the corrective child run `run_3`: all **1,283,788** carry one (H-250: no row is skipped).
- None of the 6 rejected `VS` forms or the 23 held `LB` item groups belongs to a signed casebook or a frozen
  form, so the corrective load in `run_3` breaks no signature.

**Loss and exclusion register** (`crucible.loss_register.v1`, `docs/20` §11.1; signed at sign-off 2). Since
H-249 and H-250 it holds no clinical data accepted as a loss: `DM.ETHNIC_OTHER_TEXT` is carried through
design change `DC-C-01` and the 35 orphan `LBLOC` rows are placed in `UNS`, so neither is an entry (both were
entries in earlier rounds). Every source column proven `NO_INFORMATION` is an entry (`docs/23` §3.5,
`docs/20` §11.1), so the register holds **38 entries** (H-254):

| Entry | Category | Reason | Scope | Count | Decision |
| --- | --- | --- | --- | --- | --- |
| 1–34 | `data_item` | `INTENTIONAL_DROP` | one per source column proven `NO_INFORMATION`: **`EMPTY` 4** (`AE` and `CM` `EVENTOID`, `EVENTSEQ`); **`REDUNDANT` 23** (`STUDYID` × 7, the constant `'XP-301'`; `FORMOID` × 6 and `IGOID` × 6, constants per dataset; `SV.FORMSEQ` and `SV.IGSEQ`, constant 1; `LBLOC.IGSEQ`, the rank of the row within subject and event; `DM.AGE`, set by the design, rule `R01`); **`TECHNICAL` 7** (`RECORDID` × 6, `LB.ACCSNUM`) | each column's rows: 3,125,832 cells | Proof per column over all its rows, 0 counter-examples (H-249); entry 5 is `DM.AGE` |
| 35 | `query` | `QUERY_NOT_TRANSFERABLE` | form-level legacy queries | 312 queries | Override `ACCEPT` (`REGULATORY`) |
| 36 | `audit_trail` | — | `odm.xml` `AuditRecord` | 2,904,118 records | Policy H-228 |
| 37 | `signature` | — | original signers and dates of the form-level signatures | 171,350 signatures | Policy H-228 |
| 38 | `query_authorship` | — | original authors of the 9,558 carried queries (the target attributes them to the migration user) | 9,558 queries | Policy |

**Source outcomes of XP-301 (H-249, `docs/03` §2.3; counts H-254):** of the **122** source columns, **87**
`MAPPED` (49 to an item, 6 as the unit of an item, 32 into the structural key), **34** `NO_INFORMATION`
(`EMPTY` 4, `REDUNDANT` 23, `TECHNICAL` 7; entries 1–34 above), **1** `NEW_ITEM` (`ETHNIC_OTHER_TEXT` →
applied, carried) and `SPONSOR_DECLINED` 0. In cells: 16,339,430 = 13,213,598 consumed by B + 3,125,832
`NO_INFORMATION`. **Row outcomes (H-250, `docs/03`
§2.5):** all 1,279,000 rows `LOADED` at close (after `run_3`); `NO_INFORMATION` 0; `SPONSOR_DECLINED` 0.
**Design version note (H-253, H-255):** the figures assume C_massive migrated alone into a fresh copy of the
V_vault resident (casebook version 1 → 2). In the resident sequence of `docs/25` §1 (A_control, then
B_poor, then C_massive) XP-301 is the third migration: the design it finds is casebook version 7 (A_control's
`DC-A-01`, B_poor's `DC-B_poor-01`–`05`) and the same change `ETHOTH` publishes **version 8** (one version per
applied design change; `testdata/RESIDENT_EXPECTED.json`, `docs/25` §8.4). The counts do not change.

#### 0.3.5 Load (GATE 5), readback (GATE 5.5) and final status

**Sink:** `sink_edc_migrator_package` for both identities (`test` and `prod`, the study's test and
production environments, H-231). CRUCIBLE writes the packages; the vendor's load operation runs them
unchanged (H-223; `docs/23` §5.1). The plan splits production into **3 loads** so that a rejected parent is
known before its dependents are written: **L1** events + `DM` + `VS`; **L2** `LB` + `AE` + `CM`; **L3**
`queries.csv` + `attributes.csv`. The corrective child run uses **L4**. 4 of the 7 loads per study are
used (`docs/23` §5.1). The budget is counted per study migration (H-253): in the resident sequence the
loads of A_control and B_poor do not count against XP-301, which uses the same 4 loads (vault loads 5–8).

- **Rejected at load (fixed):** the loader rejects **6 `VS` forms** in L1 (`REJECTED_BY_DESTINATION`, read
  from the `Failed_Skipped` sheet of the vendor's report). All 6 are **Baseline** forms of 6 subjects.
- **Held (fixed):** the XP-301 plan declares one load dependency beyond the hierarchy: every post-Baseline
  `LB` item group with `LBTESTCD = CREAT` depends on the subject's Baseline `VS` form (the dependency and its
  reason are stated once, in `docs/23` §2.3; it is a plan declaration, not a V_vault rule, H-243). The 6
  subjects left the study early and have **23** such item groups in later events (5 + 4 + 4 + 4 + 3 + 3 =
  23): they are held before L2 is written (`load_hold = PARENT_NOT_LOADED`).

Final status per row, per (source dataset, form) pair (`final_row_status`, `docs/03` §6.3), **after
`run_2`**:

| Pair | `LOADED_CREATED` | `LOADED_UPDATED` | `LOADED_UNCHANGED` | `HELD` | `DEST_REJECTED` | `NOT_SENT` | `NOT_MAPPED` / `ARCHIVED_ONLY` | Total |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `DM` → `DM` | 6,000 | 0 | 0 | 0 | 0 | 0 | 0 | 6,000 |
| `SV` → events | 61,212 | 0 | 0 | 0 | 0 | 0 | 0 | 61,212 |
| `VS` → `VS` | 61,206 | 0 | 0 | 0 | 6 | 0 | 0 | 61,212 |
| `LB` → `LB` | 1,101,793 | 0 | 0 | 23 | 0 | 0 | 0 | 1,101,816 |
| `LBLOC` → `LB` | 12,480 | 0 | 0 | 0 | 0 | 0 | 0 | 12,480 |
| `AE` → `AE` | 14,950 | 0 | 0 | 0 | 0 | 0 | 0 | 14,950 |
| `CM` → `CM` | 21,330 | 0 | 0 | 0 | 0 | 0 | 0 | 21,330 |
| **Total** | **1,278,971** | **0** | **0** | **23** | **6** | **0** | **0** | **1,279,000** |

- Rows of B: **1,279,000** (every row of A, H-250); sent: 1,279,000 − 23 held = **1,278,977**, that is
  1,278,971 created plus 6 rejected.
- No casebook of XP-301 exists in production before the load, so nothing is `LOADED_UPDATED` or
  `LOADED_UNCHANGED`. Collisions with existing casebooks are exercised with the 20 casebooks of V_vault in
  the test sets (`docs/25` §2), not here. With the package sink the status of each row comes from the
  readback, not from the vendor's report (`docs/04` §5.11).
- Not in the table (not rows of A): 4,788 did-not-occur events, 9,558 queries and 149,961 attribute rows,
  all written and read back.
- **Item values loaded by `run_2` (H-254):** 10,818,150 − 6 × 7 (rejected `VS`: 42) − 23 × 9 (held `LB`:
  207) = **10,817,901**.

**Value-level reconciliation (GATE 5.5, H-229, H-230)**, from the study data extract (SAS) and the audit
trail export, after `readback_normalize`:

| Check | Expected | Read back | Result |
| --- | --- | --- | --- |
| Item values compared with B | 10,817,901 | 10,817,901 equal | **0 migration differences** |
| Event records | 61,212 occurred + 4,788 did not occur + 35 `UNS` | same | ✓ |
| Casebooks · forms · `LB` item groups | 6,000 · 164,733 · 1,114,273 | same | ✓ (164,739 − 6; 1,114,296 − 23) |
| Attributes: signed · frozen · locked · SDV | 5,940 · 81,967 · 0 · 62,054 | same | ✓ |
| Migrated queries | 9,558 | 9,558 | ✓ |
| **Rule effects: derived values** | — | 6,000 `DM.AGE` values set by rule `R01`; 61,206 `VS.VSORRES_BMI` values written by rule `R02` | `RULE_EFFECT`, matched to the SDS. `AGE`: 5,988 equal the legacy value, 12 differ (the legacy system computed age at the Screening date, `R01` at informed consent) and are listed. `VSORRES_BMI` has no mapping (derived item, `docs/25` §2.3), so it is counted, never compared with B |
| **Rule effects: system queries** | — | 12 queries opened by rules after the load | All matched to the SDS rule list: 9 by `R03` (systolic not greater than diastolic, as recorded at the sites) and 3 by `R05` (temperature out of range). None flagged for review: the SDS lists every rule (with no SDS, all would be flagged, `docs/23` §9). The 9 P-025 weights raise no query: V_vault has no weight range rule |

- Rule effects: 6,000 + 61,206 = 67,206 derived values + 12 system queries. Queries in V after the load:
  9,558 + 12 = **9,570**.
- **Corrective child run `run_3`** (`--parent-run run_2`, load L4): sends the 6 `VS` forms and the 23 `LB`
  item groups (29 rows); every other key is *not_resent*: 1,279,000 = 29 sent + 0 held + 1,278,971
  not_resent (H-181). The 6 rejections were caused by a destination-side setting fixed by the study team
  before L4. After `run_3`, by reference run (`docs/03` §6.3): `VS` → `VS` 61,212 `LOADED_CREATED`, `LB` →
  `LB` 1,101,816 `LOADED_CREATED`; **total 1,279,000 `LOADED_CREATED` = 1,279,000**, 0 `DEST_REJECTED`,
  0 `HELD`, and all 10,818,150 item values are in Vault (H-250: no row left unloaded at close). The 6
  loaded `VS` forms add 6 `R02` values, so the rule effects at close are 6,000 `R01` + 61,212 `R02` =
  67,212 derived values plus the 12 system queries. This is the planned final state of the generated
  data (C_massive `EXPECTED.json`, H-254); the `vaultsim` support it needs for adding item groups to an
  existing form is being completed (`docs/25` §2.9).
- **Cutover.** A single cutover per study inside a portfolio wave (H-231): the sites' data entry is frozen
  before the final extract, and GATE 5 of `run_2` is the production load (scope `full`). An earlier
  `run_1` on a pre-freeze extract rehearsed in the test environment only and was abandoned (§16). The delta
  path is shown in §34 and specified in `docs/22` §9.

#### 0.3.6 People and portfolio context

**People** (Windows accounts, `docs/14` §1.3): `DOM\jbolado` Operator · `DOM\asanz` Supervisor ·
`DOM\rgil` Auditor · `DOM\mlopez` Release. External sign-off for XP-301 (H-234): the sponsor's data manager
(`DM-XP301-04`) and QA. Project `prj_xp-301`, runs `run_1` (`ABANDONED`), `run_2` and `run_3`; the run
folder is `projects\prj_xp-301\runs\run_2\` under the data root (H-195).

**Portfolio snapshot** (2026-12-07 09:30, used by §36–§40; `docs/24`). XP-301 is one of **170** studies on
the engine host. The other study codes are synthetic labels for the snapshot.

| What | Figures |
| --- | --- |
| Studies by state (H-232) | `INTAKE` 88 · `PROFILED` 21 · `MAPPED` 14 · `SIGNED_OFF_1` 9 · `REHEARSED` 6 · `SIGNED_OFF_2` 3 · `CUTOVER` 2 · `RECONCILED` 4 · `CLOSED` 18 · `BLOCKED` 5 = **170** |
| Studies by source profile | `rave` 77 · `inform` 38 · `generic_odm` 41 · `generic_csv` 14 = 170 |
| Mapping templates (approved) | `rave/cdash-core@3` 77 studies · `inform/cdash-core@2` 38 · `generic_odm/cdash-core@3` 41 (XP-301 pins it) · `generic_csv/cdash-core@1` 14 |
| Parallel runs | 6 active of a capacity of 6 |
| Exceptions (need a human) | 9: 5 `BLOCKED` studies (`RV-208`, `IN-044`, `RV-131`, `IN-207`, `GC-019`), 2 sign-offs 1 due (`XP-117`, `RV-150`), 2 sign-offs 2 due outside the green lane (XP-301, `IN-160`) |
| Green lane | `XP-302`, `RV-118`, `IN-212`: `REHEARSED`, zero open exceptions, sign-off 2 due |
| SLA risk | 2 studies (`RV-208`, `IN-207`) |
| Template draft | `generic_odm/cdash-core@4` (adds the local-lab union learnt in XP-301); impact on the 41 studies: 22 re-proposed automatically (`INTAKE`/`PROFILED`), 7 with a draft diff (`MAPPED`), 6 pinned to `@3` (`SIGNED_OFF_1` to `CUTOVER`), 6 not affected (`RECONCILED`/`CLOSED`); 22 + 7 + 6 + 6 = 41 |

- `REHEARSED` 6 = XP-301 + `IN-160` + the 3 green-lane studies + `XP-118` (its sign-off 2 is planned for
  its own wave and is not due yet).

---

## 1. The complete flow

```
 0. PORTFOLIO (many studies in parallel: queue, capacity, exceptions, templates, green lane — §36–§40)
 │
 └─► per study:
 1. CONNECT → 2. EXPLORE → 3. RULEPACK → 4. MAP AND BUILD → 5. SIGN OFF 1 → 6. EXECUTE → 7. SIGN OFF 2, CUT OVER AND LOAD → 8. CLOSE
    package     profiles     review the     forms + per-column    sign the       gates 3–4.5   evidence, loss register,        project act,
    and design  of A and V   draft          step editor           template diff  and board     go/no-go, load, readback        hypercare
```

| Step | Screen(s) | Usual role | Gate |
| --- | --- | --- | --- |
| 0 | §36 Portfolio · §37 Template library | Operator (`PORTFOLIO_ADMIN`) · Supervisor (promotes templates) | — |
| 1 | §3 Connection | Operator | 0 |
| 2 | §4 Explorer | Operator | 1 |
| 3 | §5 Rulepack | Operator → Supervisor (promotes) | 1→2 |
| 4 | §6 Object mapping (forms) · §7 Step editor · §10 Decision queue · §38 Loss register (drafted) | Operator / Supervisor | 2 |
| 5 | §8 Sign-off 1 | Supervisor | 2 |
| 6 | §9 Board · §10 Queue · §23 Pending amendment and Amendment review · §24 Pending-row review · §25 Arbitration · §26 Defects and patterns · §12 Inspector · §13 Intervention · §38 Loss register (decisions) | Everyone, according to role | 3–4.5 |
| 7 | §11 Sign-off 2 (or §40 Green-lane batch sign-off) · §34 Cutover (H-189) · §14 Load and readback · §28 Held rows · §15 Report | Release | 4.5–5.5 |
| 8 | §29 Project close · §30 Purge in V (if needed) · §35 Hypercare (during the purge hold, H-209) | Release + Supervisor | after 5.5 |

Always available: §31 My work, §16 Run history, §17 Contract, §18 Settings, §32 Inspection mode, §39 Legacy
audit archive.

> **Step 4 is what makes it feel like PowerQuery.** Without it, the program is a console with a status
> panel. **Step 0 is what makes it a factory** (H-232): one operator runs many studies, and sees only what
> needs a human (H-233).

### 1.1 Screens by role

"Acts" = can launch the screen's method (capability from `docs/03` §12); "reads" = sees it read-only;
"—" = it does not appear in their menu (the engine would reject it anyway).

| Screen | Operator | Supervisor | Auditor | Release | Capability used |
| --- | --- | --- | --- | --- | --- |
| Portfolio (H-232) | acts (queue, priorities, capacity) | reads | reads | reads | `PORTFOLIO_ADMIN`, `BOARD` |
| Template library (H-227) | acts (draft) | acts (promotes) | reads | reads | `PLAN_PROPOSE`, `PROMOTE_TEMPLATE` |
| Connection, Explorer | acts | acts | reads | reads | `EXTRACT`, `RUN` |
| Rulepack | acts (draft) | acts (promotes) | reads | reads | `PLAN_PROPOSE`, `RULEPACK_PROMOTE` |
| Object mapping, Step editor | acts (draft) | acts | reads | reads | `PLAN_PROPOSE`, `OVERRIDE_MAPPING` |
| Decision queue, Defects and patterns | reads | acts | reads | reads | `DECIDE` |
| Exclusion register (H-228, H-249) | reads | acts (decides entries, acknowledges proofs) | reads | reads (signs it inside sign-off 2) | `DECIDE`; signed by `APPROVE_GATE4` |
| Design change (H-249) | acts (submits the proposal, attaches nothing) | acts (reviews one item at a time; never the proposer) | reads | reads; attaches the sponsor's sign-off | `PLAN_PROPOSE`, `APPROVE_DESIGN_CHANGE`, `ATTACH_SIGNOFF`, `CONTRACT_REBASELINE` |
| Sign-off 1 | reads | **signs** | reads | reads | `APPROVE_GATE2` |
| Pending amendment, Amendment review (H-210b) | acts (prepares) | acts (applies) | reads | reads | the capability `docs/03` §12 lists for `amend apply` |
| Pending-row review | reads | acts | reads | reads | `DECIDE` |
| Board, Inspector, History, Report | reads | reads | reads | reads | `BOARD`, `READ_PHI`, `REPORT` |
| Legacy audit archive (H-228) | reads | reads | reads | reads | `BOARD`, `READ_PHI` (values) |
| Intervention | — | acts | — | — | `INTERVENE` |
| Arbitration | reads | acts | acts | reads | `ARBITRATE` |
| Contract | reads | acts (re-baseline; extensions only for `sink_vault_objects`) | reads | reads | `CONTRACT_REBASELINE`, `APPROVE_EXTENSION` |
| Settings | acts (technical config) | acts | reads | reads | `CONFIG_CHANGE` |
| Sign-off 2 | reads | reads | reads | **signs** | `APPROVE_GATE4` |
| Green-lane batch sign-off (H-233) | reads | reads | reads | **signs** (one signature per study) | `APPROVE_GATE4` |
| Cutover (H-189) | reads | reads | reads | acts (go/no-go) | `APPROVE_CUTOVER` |
| Load and readback, Held rows | reads | reads | reads | acts | `LOAD` |
| Purge in V | — | confirms (second identity, `purge-dest confirm`, H-194) | — | acts | `PURGE_DEST` |
| Project close | reads | **signs** | reads | **signs** | `APPROVE_CLOSE` (both signatures); `ACCEPT_UNLOADED` (Supervisor **and** Release, H-184, plus the sponsor's sign-off, H-250); `ATTACH_SIGNOFF` (Supervisor or Release, H-202); `REOPEN_PROJECT` (Supervisor or Release, H-176) |
| Hypercare (H-209) | acts (child run) | acts (triage, reopen) | reads | acts (reopen) | `RUN`, `DECIDE`, `REOPEN_PROJECT` |
| My work, Inspection mode | reads | reads | reads | reads | `BOARD` |

- **Segregation of duties (H-234).** One operator can run the whole portfolio, but each study's GxP
  sign-offs need at least one **other named identity** (a Supervisor, or the sponsor's data manager or QA as
  an external sign-off, `docs/24` §7). The screens show it per study; the engine enforces it.

---

## 2. Window structure

```
┌──────────────────────────────────────────────────────────────────────────────────────────────────┐
│ CRUCIBLE · prj_xp-301 (XP-301) · run_2 (ACTIVE) · GATE 3 · DOM\asanz · role: [Supervisor ▾]      │
│ My work: 3 · waiting for Supervisor for 1 h 05 min (amendment) · portfolio: 9 exceptions [🔔 4] [?] [⚙] │
├───────────┬──────────────────────────────────────────────────────────────────────────────────────┤
│ Portfolio │                                                                                      │
│ ───────── │                                                                                      │
│ 1 Connect │                                                                                      │
│ 2 Explore │                         WORK AREA                                                    │
│ 3 Rulepack│                                                                                      │
│ 4 Mapping │                                                                                      │
│ 5 Sign 1  │                                                                                      │
│ 6 Board   │                                                                                      │
│ 7 Load    │                                                                                      │
│ 8 Close   │                                                                                      │
│ ───────── │                                                                                      │
│ My work   │                                                                                      │
│ History   │                                                                                      │
│ Contract  │                                                                                      │
│ Loss reg. │                                                                                      │
│ Archive   │                                                                                      │
├───────────┴──────────────────────────────────────────────────────────────────────────────────────┤
│ extract b3:9f2a41c07e1d… · plan v3 b3:7f21d9a04b6c… · contract cde.json v1 b3:c01d5e8a3f92… · disk 212 GB │
│ engine host: connected (\\.\pipe\crucible, signature ✓)                           [Intervene…]   │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- The sidebar shows the current step and the **locked** ones (with a padlock and the reason).
  **Portfolio** opens §36; selecting a study there opens its project in this window.
- The bottom bar always shows the current hashes, the state of the connection to the engine host and the
  **Intervene…** button (if the role allows it).
- **Actor and active role (H-171).** The actor is the client's Windows account, which the engine host reads
  from the pipe connection (`docs/14` §1.3, H-174). A person with several roles **chooses the active role**
  in the top bar; each action's dialog repeats it ("acting as Supervisor, capability `DECIDE`").
- **"Waiting for X since…" (H-152).** If the run is stopped waiting for a role, the top bar says so with
  the elapsed time, for every connected account.
- **Bell:** persistent notification center (§20.2).

---

## 3. Screen — Connection (plug in)

```
┌─ New migration · project prj_xp-301 · study XP-301 ───────────────────────────────────────────────┐
│ SOURCE (A)                                                                                        │
│   Source profile: [generic_odm ▾]  adapter ODM 1.3.2 + SAS XPT · template generic_odm/cdash-core@3│
│   Package: [C:\data\XP-301\export\                  ] [Browse]                                    │
│   Datasets (XPT): DM · SV · VS · LB · LBLOC · AE · CM                                             │
│   Side streams: odm.xml (audit trail, signatures, visit status) · queries.csv                     │
│   Encoding: [windows-1252 ▾]  Time zone: [Europe/Madrid ▾]  ⚠ declared                            │
│   Order key: DM [C] · SV [C,D] · VS [C,D] · LB [C,D,E] · LBLOC [A] · AE [C,D] · CM [C,D]          │
│   rows_per_block: [100,000]                              [Preview 20 rows]                        │
│   Site data-entry freeze (source_freeze_ref): [CC-2026-109 · frozen 2026-12-01 18:00 ]            │
│                                                                                                   │
│ DESTINATION (V) · Vault EDC study XP-301                                                          │
│   Contract: [cde.json · casebook version 1 ] ✓ b3:c01d5e8a3f92… · SDS workbook (rule list) ✓      │
│   Sink:  (•) sink_edc_migrator_package   ( ) sink_edc_api   ( ) sink_edc_internal (interface)     │
│          ( ) sink_vault_objects (non-casebook objects)   ( ) generic · SQL · file                 │
│   prod  package → …\prj_xp-301\runs\<run>\package\prod\  (run by the vendor's load operation)     │
│   test  package → …\prj_xp-301\runs\<run>\package\test\  · readback: study data extract +         │
│         audit trail export (imported files)                                                       │
│                                                                                                   │
│ Output: C:\CRUCIBLE-data\projects\prj_xp-301\ (fixed, outside OneDrive)                           │
│ [Validate preconditions]   ✓ BitLocker · ✓ no sync · ✓ firewall (everything blocked except the    │
│   broker) · ✓ signed binaries · ✓ key K · ✓ crash dumps disabled                                  │
│   ✓ clipboard history and sync disabled by policy                                                 │
│   ✓ no pending reboot · active hours configured · disk 412 GB                                     │
└───────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Encoding and time zone are mandatory (D12).** There is no "auto". The preview shows 20 rows decoded
  with the chosen encoding so that mojibake is visible **before** extracting.
- **Source profile (H-224).** The profile bundles the adapter, a default rulepack and the mapping template
  (`docs/03` §14.2, `docs/24` §4). Vendor-specific export layouts (`rave`, `inform`) are ⚠️ unverified and
  are declared as configuration of the profile.
- **The contract is the study design (H-226).** The destination is chosen by its Casebook Design Export
  (`cde.json`) at a casebook version, and optionally the SDS workbook for the rule list (§17; `docs/23` §3).
- **The sink (H-223).** One sink per destination identity (`docs/03` §14.1). With
  `sink_edc_migrator_package` the identity is a folder: CRUCIBLE writes the package and never connects; the
  load is run by the vendor's load operation. `sink_edc_api` connects through the egress broker to the
  public Clinical Data API (⚠️ API version pinned per identity, `docs/23` §5.2). `sink_edc_internal` is an
  interface only. The screen says, under each choice, what is public and what is unverified (`docs/23` §1).
- Each failed precondition shows **how to fix it** (e.g. "run the installer as administrator to create
  the firewall rule"). The preconditions are those of GATE 0 (`docs/04`), including the clipboard ones
  (H-149) and the pending reboot (H-167).
- **Site data-entry freeze (H-187, H-231).** The extract dialog records the declared freeze
  `source_freeze_ref` (who, when, reference) in the extract manifest. GATE 5.1 later re-checks a cheap
  source fingerprint against it (§34).
- **Extraction is project-scoped (H-177).** *Extract* runs `crucible extract --project prj_xp-301
  --config <cfg>` (method `extract.start`, event `EXTRACT_WRITTEN`). A run is created afterwards on that
  extract: `crucible run new --project prj_xp-301 --extract b3:9f2a41c07e1d… [--parent-run <r>]
  [--scope full|delta]`. The full signatures live in `docs/14` §1.
- **Re-extract (H-106, H-177).** If the project already has an extract, the button is **Re-extract…**: it
  runs the same project-scoped command with `--previous <extract_hash>` (there is no separate
  `reextract` verb). Extraction is always complete. Before launching it the screen lists what it
  invalidates (plan, sign-offs, tranches) and how interventions are redirected by `key_hash` (`docs/22`
  §4). After extracting, it shows the extract diff by key (`ADDED · REMOVED · CHANGED · UNCHANGED`) and the
  removals "in V, absent from A". In XP-301 the final extract after the site freeze replaced the pre-freeze
  extract of `run_1` (§0.3.5).

**Acceptance:** *Extract* cannot be pressed without encoding, time zone and preconditions in green; the
preview uses exactly the engine's reader; *Re-extract* shows the list of invalidations before confirming.

---

## 4. Screen — Explorer

```
┌─ Extract b3:9f2a41c07e1d… · 7 datasets · 1,279,000 rows · 16,339,430 cells · 18 blocks ────────────────┐
│ Dataset  Rows        Col.  Recognized*  Ambiguous  Unknown  Empty/null  Candidate key                  │
│ DM       6,000       20    95.00 %      0.00 %     0.18 %   4.82 %      C (unique)                     │
│ SV       61,212      11    100.00 %     0.00 %     0.00 %   0.00 %      C+D (unique pair)              │
│ VS       61,212      23    100.00 %     0.00 %     0.00 %   0.00 %      C+D (unique pair)              │
│ LB       1,101,816   12    99.97 %      0.00 %     0.02 %   0.02 %      C+D+F (unique triple)          │
│ LBLOC    12,480      17    98.04 %      1.93 %     0.01 %   0.01 %      J (unique)                     │
│ AE       14,950      20    89.28 %      0.00 %     0.00 %   10.72 %     C+G (unique pair)              │
│ CM       21,330      19    87.11 %      0.00 %     0.00 %   12.89 %     C+G (unique pair)              │
│ * % of cells, with the unpromoted `default` rulepack: an estimate, not coverage                        │
│ Side streams: 2,904,118 audit records · 171,350 signatures · 4,788 not-done visits · 9,870 queries     │
│                                                                                                        │
│ Destination design: cde.json casebook version 2 · 8 forms · 76 items · 29+5 codelists · 6 rules (SDS)  │
│ Select a dataset → columns, profile and heatmap of shapes                                              │
└────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **It does not show "coverage"** (H-45): before a plan exists there is no coverage; there are **shapes
  recognized** by the rulepack (GATE 1 pre-classification, `docs/03` §6.1).
- The ambiguous values of `LBLOC` are the 4,104 cells of P-017 (1.93 % of the dataset's 212,160 cells,
  H-254). `DM`'s 0.18 % unknown are the 214 free-text values of `ETHNIC_OTHER_TEXT`; the unknown cells of
  `LB` (2,204) and `LBLOC` (25) are the sentinels `ND` and `-99` of `LBORRES`, not yet approved. The empty
  cells of `AE` and `CM` are mostly the empty `EVENTOID` and `EVENTSEQ` of log forms and open end dates.
  The explorer shows the design after design change `DC-C-01` (casebook version 2, `ETHOTH` added, H-249;
  §0.3.1); before it, version 1 with 75 items.
- The side streams show **counts only** (`docs/04` §1.9); their content is browsed in the Legacy audit
  archive (§39).
- "Candidate key": a column, or a combination of columns, with uniqueness ≥ threshold (`docs/02` §B.8). If
  a dataset has none, it is marked `⚠`: ordering will be by the full RAW row (`docs/04` §1.0.2) and exact
  duplicates are reported.
- When a column is chosen: profile (nulls, empties, lengths, shapes with their count). The **top values**
  show only the **shape** (not the value) for columns that are a **candidate key**: it is the only
  "identifying" criterion that exists before mapping (H-173). Other values are visible only with
  `READ_PHI`.

---

## 5. Screen — Rulepack (draft and promotion)

```
┌─ Rulepack clinical-xp301 · draft · seeded from generic_odm/cdash-core@3 ────────────────┐
│ Rule         Class   Covers (cells)  Misses   Conflict       State                      │
│ date-dmon    date    134,028         —        —              [✓ promote]                │
│ date-iso     date    883             —        —              [✓ promote]                │
│ date-dmy     date    11,597          —        date-mdy ⚠     [✓ promote]                │
│ date-mdy     date    4,460           —        date-dmy ⚠     [  promote]                │
│ sas-datetime datetime 1,101,816      —        —              [✓ promote]                │
│ number-dot   number  5,524,483       —        —              [✓ promote]                │
│ ─────────────────────────────────────────────────────────────────────────────────────── │
│ PROPOSED SENTINELS (approved one by one)                                                │
│   "ND"  LB.G + LBLOC.M LBORRES · 1,156 (1,138 + 18)             [approve] [reject]      │
│   "-99" LB.G + LBLOC.M LBORRES · 1,073 (1,066 + 7) · ⚠ numeric   [approve] [reject]     │
│ RANGES (declared by the human)   [+ add range]                                          │
│   VS.T WEIGHT   20 … 300 (kg)                                                           │
│ Examples of "date-dmy": LBLOC!K3 "19/02/2025" · LBLOC!K3797 "01/12/2024" (amb.)         │
│ [Promote selected]  (Supervisor)                                                        │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

- Each rule shows **real examples** with the address of a cell it covers and one it misses.
- "Covers" counts the cells whose shape the rule detects (H-254, from the generated extract): `date-dmon`
  covers the `DD MON YYYY` dates, `UN` parts included (`DM` 12,000 · `SV` 61,212 · `AE` 27,733 · `CM`
  33,083); `date-iso` the 883 ISO dates of `LBLOC.K`; `date-dmy` the 11,597 `dd/mm/yyyy` values of
  `LBLOC.K`; `date-mdy` the 4,460 of them with day ≤ 12 (4,104 ambiguous + 356 with day = month), all also
  detected by `date-dmy`; `sas-datetime` the 1,101,816 `LB.E` `LBDTM` values. `number-dot` covers the other
  numeric cells (5,524,483: results, ranges, sequence numbers, site numbers, `AGE`, `CMDOSE`). The sentinel
  `-99` is numeric, hence the warning: it is approved only for `LBORRES`.
- Conflicts (`dmy`/`mdy`) are marked in amber: they feed the ambiguity census (`docs/08` §6).
- **Seeded from the template (H-227).** A study rulepack starts from the PHI-free seed of its mapping
  template (`docs/20` §11.3); what the study adds (sentinels and ranges taken from the data) is PHI and
  stays in the study (`docs/13`).
- Promoting creates a new version with a hash; if there was already an approved plan, the screen warns which
  approvals it will invalidate (impact matrix, `docs/22` §5).

---

## 6. Screen — Object mapping (forms and casebook structure)

For the EDC target the "objects" are the **forms** of the study design, and each pair is (source dataset,
form) (H-225; `docs/03` §2.1).

```
┌─ Dataset → form mapping · template generic_odm/cdash-core@3 · design cde.json v1 ────────────────────┐
│ Source (A)   Form                Destination (V)   Evidence                                           │
│ DM       ──► dataset→form   ──►  DM                C unique · 6,000 subjects · 48 sites ✓ in design   │
│ SV       ──► dataset→events ──►  events            D → event via visit_to_event (11 of 11 events)     │
│ VS       ──► dataset→form   ──►  VS                C+D ⊂ SV (100 %)                                   │
│ LB       ──► object_union   ──►  LB (item group    C+D ⊂ SV (100 %)                                   │
│ LBLOC    ──┘ union_tag           LB, repeating)    C+D ⊂ SV (99.70 %) · 37 HIERARCHY_INCOMPLETE ⚠     │
│ AE       ──► dataset→form   ──►  AE (log)          C ⊂ DM (100 %)                                     │
│ CM       ──► dataset→form   ──►  CM (log)          C ⊂ DM (100 %)                                     │
│ No source: EX · MH · DS (stay empty; declared at sign-off 1)                                          │
│                                                                                                       │
│ Structural key (H-225): site ← SITEID · subject ← SUBJID · event_group, event ← visit_to_event        │
│   form_seq (logs) ← source order · item_group_seq (LB) ← design order, then source order              │
│ Load dependencies: casebook ◄ event ◄ form ◄ item group · LB (CREAT, after BL) ◄ VS (BL)              │
│ [Import mapping specification (CSV)…]   [Diff against the template]                                   │
└───────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- It shows the evidence (key inclusion) that justifies each arrow; never names.
- `dataset→form` is proposed **from the mapping template first**, then by scoring for what the template does
  not cover (H-227; `docs/04` §2.17.2). *Diff against the template* lists what this study changes: in XP-301,
  the `LBLOC` union and its 7 data columns (§8, H-254). `object_union` and `object_split` are proposed by the Operator by
  hand (H-118), and the screen says so.
- **Structural keys (H-225).** The screen shows where each component of the structural key comes from.
  `visit_to_event` is a study binding supplied at GATE 2 (`docs/20` §11.3). Sequence numbers are derived
  deterministically; they are never typed.
- **Hierarchy (H-225).** A row that cannot be placed in the full hierarchy is T5 `HIERARCHY_INCOMPLETE`: the
  vendor loader drops partial hierarchies silently, so CRUCIBLE stops them here. In XP-301: 37 `LBLOC` rows
  (12,480 − 37 = 12,443 placed = 99.70 %).
- **Load dependencies** are declared by the plan (`docs/23` §2.3) and drive the load order and the holds
  (§28): in XP-301 each post-Baseline `LB` item group with `LBTESTCD = CREAT` depends on the subject's
  Baseline `VS` form (§0.3.5; `docs/23` §2.3).
- Sites and subjects are checked against the design: all 48 sites exist in the study; no XP-301 casebook
  exists yet in production.

---

## 7. Screen — Step editor (the "PowerQuery" piece)

The list of steps **is** the plan: there is no hidden state between what is seen and what is executed.

```
┌─ LBLOC · column K (LBDAT) → LB.LBDAT (Date) ─── draft v3 (not signed off) · DOM\jbolado ─────────────────────┐
│ Candidates: LB.LBDAT 9,120 bp · AE.AESTDAT 7,410 bp · CM.CMSTDAT 7,050 bp (margin 1,710 bp)                  │
│ ⚠ DOM\asanz also has this draft open                                                                         │
│                                                                                                              │
│  STEPS                                      PREVIEW after step [2 ▾] (20 of 12,480, stratified)              │
│  ────────────────────────────────────────   ──────────────────────────────────────────────────────────────── │
│   1. trim                         [↑↓✕]     LBLOC!K3      "19/02/2025" → 2025-02-19 ✓                        │
│ ▶ 2. parse_date([date-iso,                  LBLOC!K11598  "2024-08-29" → 2024-08-29 ✓ (iso)                  │
│        date-dmy, date-mdy])       [↑↓✕]     LBLOC!K4      "07/07/2024" → 2024-07-07 ✓ ambiguous, no effect   │
│                                             LBLOC!K3797   "01/12/2024" → ✗ ERROR (AMBIGUOUS_FORMAT)          │
│   + add step ▾ (compatible only)                          step 2 · dmy 2024-12-01 | mdy 2024-01-12           │
│  ────────────────────────────────────────   ──────────────────────────────────────────────────────────────── │
│  Column coverage: 8,376 of 12,480 cells (67.12 %) · with P-017: 12,480 (100 %)                               │
│  Ambiguous: 4,104 cells (day ≠ month, both ≤ 12) → pattern P-017 → 1 policy decision                         │
│  Ambiguous without effect (day = month): 356 → not counted                                                   │
│  Errors: 0 cells besides the ambiguous ones                                                                  │
│  Manual review from this column: 4,104 records without policies → 0 with P-017                               │
│  Impact of the last change (add date-iso to step 2): 883 cells stop being ERROR · 0 become ERROR             │
│  Target format: yyyy-MM-dd (design item type Date; UN allowed for unknown parts, docs/23 §4)                 │
│  State: ⚠ NEEDS_REVIEW (dmy/mdy ambiguity)                                                                   │
│  [Save draft]  [Undo Ctrl+Z]  [See full evidence]  [Discard changes]                                         │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

### 7.1 Editor rules

1. **Each step is an operation of the closed vocabulary** (`docs/04` §2.11). There is no text field for SQL
   or code.
2. **Coverage is recomputed when a step is added or moved**, per distinct value (not per cell), with a
   target response of **< 1 s** on columns with up to 10⁶ distinct values; above that, the UI shows progress
   and does not block.
3. **The order of the steps can be changed**; the order is part of the `plan_hash`.
4. **Each preview row shows address, original (RAW) and result.** `⚠` ambiguity, `✗` error.
5. **"Add step" offers only operations compatible** with the current type (matrix in `docs/05` §5).
6. **Candidates are sorted by score** (basis points) and show the field name as a **hint**: the human
   resolves context ties at a glance, but the name does not score (`docs/04` §2.6).
7. The sample is the **stratified** one of `docs/04` §8.5: it prioritizes ambiguous shapes and extremes.

### 7.2 What the third round adds (H-157, H-158, H-169)

| Element | Rule |
| --- | --- |
| **Preview per step** | Selecting a step (`▶`) makes the preview show the data **after that step**, as in Power Query |
| **Step that failed** | An `ERROR` names the step and the `reason_code`: `ERROR (OUT_OF_RANGE) · step 3` |
| **The preview does not promise what the engine does not give** | An ambiguous value without a policy is shown as `ERROR (AMBIGUOUS_FORMAT)` with **both readings** (`dmy … \| mdy …`), which is what `parse_date` returns (`docs/21` §4). Before, the `dmy` reading was shown with a `⚠`, and U5 would have failed |
| **Ambiguous without effect** | Day = month (`05/05/1979`): both readings agree; it is shown as a valid value with the note, and it does **not** count in the census or in the queue |
| **Impact of the change** | After each edit: "N cells change result · M become ERROR" compared with the previous state of the draft |
| **Undo and redo** | `Ctrl+Z` / `Ctrl+Y` per editing session. Removing a step (`✕`) asks for confirmation if the step had an effect |
| **Warning: draft over an approved plan** | If sign-off 1 exists, the header says "plan v3 APPROVED → editing draft v4 · will invalidate sign-off 1 (the Supervisor will have to sign off the diff again)" |
| **Cancellable computation** | A new edit cancels the previous computation (request cancellation, `docs/20` §7); while it recomputes, the figures are marked "outdated" |
| **Concurrent editing** | If another account has the same draft open, a visible warning. When saving with an obsolete `plan_version` (code 6), the screen offers to **re-apply** your own changes onto the new version, step by step, instead of a dead-end error |

### 7.3 Comparison view

For `split`, `concat`, `coalesce` and `to_json`, the editor shows **N columns of A on the left** and **the
result on the right**, with each source's contribution. Table operations (`object_union`, `object_split`,
`explode`, `resolve_ref`) are edited in the Object mapping screen.

### 7.4 What the editor does NOT have (on purpose)

- **No free expression editor.** It would be the end of determinism.
- **No "script" or "custom step".** If a transformation does not exist in the vocabulary, it is added to the
  vocabulary (with tests), not written by hand.
- **No whole-row view.** That is what the Inspector is for (§12).

**Acceptance:** U5 (the preview matches GATE 3, including the `ERROR`s with both readings) and U16
(cancellation).

---

## 8. Screen — Sign-off 1 (GATE 2 → 3)

```
┌─ Sign-off 1 · XP-301 · plan v3 b3:7f21d9a04b6c… · DOM\asanz · acting as Supervisor (APPROVE_GATE2) ────┐
│ 7 datasets → 5 forms + events · 122 columns · template generic_odm/cdash-core@3                         │
│   112 columns as in the template · 8 in the template diff (in review) · 2 without target                │
│ Judgments reviewed: 12 / 20   ████████████░░░░░░░░                                                      │
│                                                                                                         │
│ ▾ Template diff (8) · LBLOC → LB (union, union_tag = LBLOC)                                             │
│      D EVENTOID → structural key event (map_enum visit_to_event)             [✓ reviewed]               │
│      L LBTESTCD → LB.LBTESTCD · K LBDAT → LB.LBDAT · M LBORRES + N LBORRESU (unit) ·                    │
│      O LBORNRLO · P LBORNRHI · Q LBNRIND                                     [ review…]                 │
│ ▾ Dates (one confirmation per column, 9)                                                                │
│      LBLOC.K LBDAT → LB.LBDAT      [✓ confirmed]  iso + dmy · P-017 = dmy                               │
│      DM.L BRTHDAT  → DM.BRTHDAT    [ confirm…]    dd MON yyyy                                           │
│ ▸ No target in version 1 (2, H-249)  DM.R ETHOTH CLINICAL → design change DC-C-01 applied:              │
│                       → DM.ETHOTH (casebook v2, EXACT) · DM.M AGE NO_INFORMATION REDUNDANT (6,000)      │
│ ▸ As in the template (112), by ascending margin: AE.N AEENDAT → AE.AEENDAT 3,620 bp · …                 │
│ ▸ Decided policies (1): P-017 date-dmy (4,104 cells)                                                    │
│ ▸ Open patterns (2, T4, 4,852 cells): P-024 · P-025 → will go to the queue in GATE 3                    │
│ ▸ Forms with no source (3): EX · MH · DS stay empty                                                     │
│ ▸ Codelist maps from the template (existing codes only) · Imported overrides (0)                        │
│ ▸ Sink and load plan (H-223)                                                                            │
│      sink_edc_migrator_package · L1 events + DM + VS · L2 LB + AE + CM · L3 queries + attributes        │
│      Documented for the Migrator path only: rules deactivated during the load and reactivated after;    │
│      provenance fields (Source System, Source ID, …) ⚠ how they are supplied is unverified              │
│ ▸ Queries and attributes: 9,558 carried · 312 form-level to the loss register (drafted)                 │
│                                                                                                         │
│ AUTOMATIC CHECKS (no checkbox)                                                                          │
│  ✓ 0 DEFERRED mappings · ✓ plan compiles · ✓ predicted manual review: 37 records (≤ 50)                 │
│  ✓ source outcomes: 0 NEW_ITEM open · 1 applied (DC-C-01) · 0 SPONSOR_DECLINED · gap 1 ≤ 10 (H-249)     │
│  ✓ contract cde.json v2 b3:… (DC-C-01) · rulepack b3:5a6c0e93d1f4… · template b3:41e7c2a90b3d…          │
│  ✓ segregation of duties: sign-off 2 assigned to another identity (DOM\mlopez) (H-234)                  │
│                                                                                                         │
│ Chain root: 3c9e71b0a4d2  [copy 64 hex]   Recorded in: [email to QA ▾] [CC-2026-118     ]               │
│ [Sign sign-off 1…]  (disabled: 8 judgments missing, 5 of them date confirmations)                       │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Confirmation of a date column (opened with *confirm…*):

```
┌─ Confirm format · LBLOC.K LBDAT → LB.LBDAT ─────────────────────────────────────────┐
│ Rules: date-iso · date-dmy · date-mdy · policy P-017 = dmy                          │
│ 20 examples (stratified sample; ambiguous first)              dmy          mdy      │
│   LBLOC!K3797  "01/12/2024"                                  2024-12-01 | 2024-01-12│
│   LBLOC!K3765  "11/04/2025"                                  2025-04-11 | 2025-11-04│
│   …                                                                                 │
│ Event date of the same visit (from SV), for context:  2024-12-01 · 2025-04-11       │
│ [I confirm the order is day/month]                (event EVIDENCE_ACKNOWLEDGED)     │
└─────────────────────────────────────────────────────────────────────────────────────┘
```

- **Template first, then the diff (H-227).** Sign-off 1 reviews the **diff against the approved template**,
  not the whole mapping. In XP-301 the template covers 112 columns unchanged (H-254; among them the ODM
  context columns of every dataset, 32 of which the template's rules prove `NO_INFORMATION`: constants,
  empty log-form event columns and the technical list); the diff is the local-lab union (7 `LBLOC` data
  columns + `EVENTOID` as the structural key `event` = 8); 112 + 8 + 2 without target = 122. Columns taken
  unchanged from the template are listed by ascending margin and can be opened, but they are not judgments
  of this study.
- **Form → column tree (H-155).** The screen groups by form with its totals and lets each group be expanded.
  Progress counts **judgments**: 8 in the diff + 2 without target + 9 date confirmations + 1 policy = 20.
- **One confirmation per date column** (9 in the case: `DM` 2, `SV` 1, `LB` 1, `LBLOC` 1, `AE` 2, `CM` 2),
  with 20 examples and **both readings** side by side: this is where the shared-blind-spot error becomes
  visible. The event date of the same visit is shown as context; it does not decide.
- **No target item (H-249).** Every column that opened with `NO_TARGET_ITEM` is listed with its source
  outcome (`docs/03` §2.3): `NO_INFORMATION` with its triage class and proof (drafted as an entry of the
  exclusion register, §38, signed at sign-off 2), or `NEW_ITEM` with its design change (§41). An item set by
  a design rule (`AGE`, rule `R01`) is not loaded: the design computes it, the legacy column is proven
  `REDUNDANT`, and the readback compares it as a rule effect (§14).
- **Sign-off 1 waits for the design change (H-249).** While a design change is proposed, under review or
  not applied, *Sign sign-off 1…* is disabled with the reason "design change DC-<set>-<nn> pending". An applied
  change comes back as a new casebook version: `CONTRACT_DRIFT`, new CDE snapshot, re-baseline (§17),
  GATE 2 again, and this sign-off shows the new items and their mappings as part of the diff.
- **No "add item" here (H-241, H-249).** Neither this screen nor the mapping screen (§6) offers to add an
  item, column or code. The only path is the Design change screen (§41), with its own capability
  (`APPROVE_DESIGN_CHANGE`) and the sponsor's external sign-off.
- **Automatic checks versus judgments (H-154).** What the machine already checks (compiles, no `DEFERRED`,
  manual review ≤ threshold, source outcomes and design gap, hashes) is shown **without a checkbox**: ticking it
  adds no judgment. Checkboxes are only for judgments, and they become active **after** the detail is
  expanded.
- **Sink and load plan (H-223).** The sink and the split into loads are plan choices shown here; what the
  vendor documents only for the Migrator path is labelled as such, and what is unverified carries `⚠`
  (`docs/23` §5.1, §12). For the secondary sink `sink_vault_objects` this block shows, instead, the
  per-object `migration_mode` and `no_triggers` of H-212 (U27): turning `no_triggers` on for an object adds
  one judgment that must be acknowledged here.
- **Each confirmation is an `EVIDENCE_ACKNOWLEDGED` event (H-74)** with the item and the hash **of the
  canonical data** shown, not of what was painted: it does not depend on the interface language (H-165).
  `approve.gate2` checks in the engine that they are all present (`docs/04` §2.16).
- **Anchor (H-73).** The screen shows the chain root (12-character code and the 64 hex) and a "recorded in"
  field (minutes, email to QA, RFC 3161 timestamp). The reference is stored in the sign-off event.
- **Signature (H-151).** *Sign sign-off 1…* asks for re-authentication, verified by the engine host (§19.1,
  H-198), and shows a **fixed text**: "I, DOM\asanz, as Supervisor, approve plan v3 b3:7f21d9a04b6c… —
  2026-12-06 16:40 (UTC+01:00)".
- It cannot be signed with `DEFERRED` mappings or with a predicted `manual_review_count` > threshold. It
  **can** be signed with open T4 patterns: they will go to the queue in GATE 3 and, if decided, to an
  amendment (§23).
- **Withdraw my sign-off (H-166).** Until the production load starts, whoever signed it can withdraw it
  (event `APPROVAL_WITHDRAWN`, capability `APPROVE_GATE2`; `docs/22` §7). The screen first lists what it
  invalidates: the run stops transforming with that plan and, if there was a sign-off 2, it falls too. Done
  tranches do not become `STALE`: if the same plan is signed again, they remain valid.

**Acceptance:** U2, U14, U15, U27, U31.

---

## 9. Screen — Board (read-only)

```
┌─ XP-301 · run_2 · GATE 3 · 12/18 blocks sealed · 903,492 rows of A in sealed blocks ────────────────────┐
│ BLOCKS       PENDING 0 · INDEXED 0 · PROFILED 1 (LBLOC b0, with 2 tranches to admit)                    │
│ TRANCHES     PLANNED 3 [WIP 6] ▸ TRANSFORMED 2 [WIP 6] ▸ ┬ AUDITOR1 3 [WIP 6] ┬ ▸ ARBITRATED 1 [WIP 1]  │
│                                                        └ AUDITOR2 3 [WIP 6] ┘                           │
│              ▸ RECONCILED 2 [WIP 6] ▸ DONE 22          BLOCKED 1 · STALE 0 · REBASELINED 0              │
│              (of the 3 in AUDITOR1 ∥ AUDITOR2: Auditor 1 has emitted on 3, Auditor 2 on 1)              │
│ ─────────────────────────────────────────────────────────────────────────────────────────────────────── │
│ MAP column × block · form LB ← LB (12 blocks) ∪ LBLOC (1 block)        [view as table]                  │
│                         LB             LBLOC                                                            │
│                         0123456789AB   0                                                                │
│   structural key        111111111111   5                                                                │
│   LBDAT                 111111111111   3                                                                │
│   rest                  222222222222   2                                                                │
│   state                 ✓✓✓✓✓✓✓✓▸▸▸▸   ▸ (T1, T2 in progress · T3, T5 to admit)                         │
│  1 T1 · 2 policy · 3 T3 · 4 T4 · 5 T5 · S STALE · R REBASELINED │ ✓ sealed · ▸ in progress · · to admit │
│ ─────────────────────────────────────────────────────────────────────────────────────────────────────── │
│ BLOCKED (1 tranche) · decision pending                         Pending amendment: 2 policies [open]     │
│  VS/b0/T4 · P-024 (4,843 cells) · P-025 (9 cells)              Pending rows (T5): 37 predicted, in      │
│                                                                LB/LBLOC/b0/T5 (to admit) [review]       │
│ SLO GATE 3: 41/90 min · disk 212 GB free                                                                │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **The board counts cards** (blocks in the first 3 columns, tranches in the rest); rows are shown apart as
  a metric (H-44). In the snapshot (H-254): 3 + 2 + 3 + 1 + 2 + 22 + 1 = 34 tranches in columns and 2 to
  admit = **36**. Sealed blocks: `DM`, `SV`, `AE`, `CM` and `LB` `b0`–`b7` = 12, with 1 + 1 + 2 + 2 + 16 = 22
  tranches `DONE`; rows in them: 6,000 + 61,212 + 14,950 + 21,330 + 8 × 100,000 = 903,492. The other 6
  blocks are `LB` `b8`–`bB` (8 tranches), `VS` `b0` (T1, and T4 `BLOCKED`) and `LBLOC` `b0` (T1 and T2 in
  progress, T3 and T5 to admit); the 11 tranches in progress are 8 + 1 + 2.
- **Auditors in parallel (H-75, H-162).** `AUDITOR1` and `AUDITOR2` are two **parallel** columns: the same
  card is in both. For Auditor 1 the board only says "emitted", **never** whether it passed, until Auditor 2
  emits its own (`docs/04` §3.2.1).
- **The map** replaces the progress bar: one cell per (column, block) with the **worst profile** (known since
  the GATE 2 dry run, H-111) and a state row. For the EDC target the first row is the **structural key**
  (H-225): the `5` of `LBLOC` `b0` is the 37 `HIERARCHY_INCOMPLETE` rows. Click → list of tranches; double
  click → Inspector on the first affected cell.
- **Map accessibility (H-163).** Each cell carries a **letter or number** besides the colour (palette suited
  to colour blindness, validated for deuteranopia), so colour is never the only signal. *View as table*
  opens the same information in a grid with `role="grid"` and arrow-key navigation.
- **`STALE` and `REBASELINED` (H-156)** have their own counter and letter on the map (`S`, `R`): after a
  targeted re-plan you can see what is regenerated and what was kept with proof (`docs/04` §3.2.6).
- **Actions only in `BLOCKED`, the amendment tray and the pending rows.** Nothing else can be dragged or
  clicked. "Intervene…" is always in the bottom bar for whoever has the capability.
- **Cancel a job (H-166).** A launched job (re-plan, re-rehearsal, verification) can be cancelled from its
  progress bar (`job.cancel`, event `JOB_CANCELLED`; capability: that of the method that launched it;
  `docs/22` §7). What is already written is kept; partial output is discarded.
- **No SPC line (H-210e).** The board footer showed SPC signals; SPC is out of scope (§27).
- **"Ready for sign-off 2" (H-185).** The coordinator job re-runs GATE 3–4.5 automatically for re-queued
  tranches; when nothing is left, the top line says "ready for sign-off 2".
- The same board, reduced to one line per study, is what the Portfolio screen aggregates (§36).

---

## 10. Screen — Decision queue

In GATE 2 (before sign-off 1) the queue contains P-017:

```
┌─ Decision 1 of 1 · GATE 2 · draft v3 ─────────────────────────── impact: 4,104 records ─┐
│ Pattern P-017 · LBLOC.K (LBDAT) · ambiguity · 4,104 instances in 1 block                 │
│ Conflicting shapes: date-dmy vs date-mdy (day ≠ month, both ≤ 12)                        │
│ Hint from the rest of the column: 7,137 values with day > 12 → only dmy possible ·       │
│                                   0 values with month > 12                               │
│                                                                                          │
│ If I choose:              change against     out of     collection date more than        │
│                           the other reading  range      3 days from its event date       │
│  ( ) date-dmy             4,104              0          0                                │
│  ( ) date-mdy             4,104              0          4,104                            │
│  ( ) quarantine           4,104 rows to quarantine · cascade: 0 (item groups have no     │
│                           children)                                                      │
│ Affects: 1 column · 1 block (b0 4,104) · 32.88 % of LBLOC · 9 sites                      │
│                                                                                          │
│ Preview (5 of 4,104):                   dmy            mdy                               │
│   LBLOC!K3797  "01/12/2024"   →   2024-12-01  |  2024-01-12                              │
│   LBLOC!K3765  "11/04/2025"   →   2025-04-11  |  2025-11-04                              │
│                                                                                          │
│ 1/2/3 select · Ctrl+Enter confirm · E evidence · J/K next/previous                       │
└──────────────────────────────────────────────────────────────────────────────────────────┘
```

In GATE 3 (after sign-off 1) the same screen adds a fixed strip (H-210b), here for P-024 and P-025:

```
│ ⓘ This decision is not applied until the amendment is applied (amend apply). It goes to  │
│   the "Pending amendment" tray with the run's other decisions; sign-off 2 shows it item  │
│   by item.                                                                               │
```

- **The preview shows both readings in parallel**: that is what makes the error visible before deciding.
- The **hint** uses the rest of the column: if 7,137 values only admit `dmy`, it says so. It does not
  decide.
- **Differential impact (H-159).** Identical figures for every option told nothing. The screen shows what
  **distinguishes** each option: how many values change against the other reading, how many would fall out
  of range and how many would produce a cross-field inconsistency — here, a collection date more than
  3 days from the event date of the same visit (from `SV`): 0 with `dmy` (all 4,104 within) and 4,104 with
  `mdy` (none within; H-254, from the generated data).
- **No accidental action (H-159).** A key **selects**; **Ctrl+Enter confirms**. Undo is not a single key: it
  is the *Undo decision* action of the defect register, with its impact view.
- **Remappable, focus-bound shortcuts (H-163).** Shortcuts are only active with the focus in the queue, can
  be remapped or disabled in Settings, and do not clash with screen readers' browse mode.
- **Cost (H-113).** Deciding a policy recomputes only its pattern (per-row bitmap); the full verification is
  done once before signing.
- **Mandatory impact view (U1).**
- **No new codes here (H-226, H-249).** For `CODELIST_CODE_UNKNOWN` patterns the options offer only
  **existing** codes of the item's codelist with the same meaning (`map_enum`) or quarantine, and
  *Propose codelist extension…*, which opens the Design change screen (§41) with a `codelist_extension`
  draft. The queue never adds a code and never accepts the value as lost (`docs/07` §9).

---

## 11. Screen — Sign-off 2 (GATE 4.5 → 5)

```
┌─ Sign-off 2 · XP-301 · run_2 · DOM\mlopez · acting as Release (APPROVE_GATE4) ─────────────────────────┐
│ AUTOMATIC CHECKS (no checkbox, verified by the engine)                                                 │
│  ✓ Identity: extract b3:9f2a41c07e1d… · plan v4 b3:2b8e4f17c3a9… · contract cde.json v1 b3:c01d5e8a3f9…│
│  ✓ Signed set (H-210a): 36 sealed tranche manifests · Merkle root b3:6e2c90d4a17f…  [list]             │
│  ✓ Coverage A→B and B→A: balances in all 18 blocks · per (dataset, form) pair                          │
│  ✓ Manual review: 37 predicted = 37 observed · 0 pending (35 → UNS by P-026 · 2 CORRECT) · 0 SKIP      │
│  ✓ UNRESOLVED_FLAGGED: 0 · MANUAL_REVIEW_PREDICTION_MISMATCH: no · patterns OPEN: 0                    │
│  ✓ GATE 4.5 rehearsal in the test environment (H-223, H-230): full, through sink_edc_migrator_package; │
│    value-level readback 10,818,150 item values · 0 migration differences · rule effects as expected    │
│    (67,212 derived values · 12 system queries, all matched to the SDS) · oracle 10⁴/10⁴                │
│  ✓ Package checks: UTF-8 · hyphen-minus only · every file < 4 GB · item group sequences present ·      │
│    loads planned 3 of 7 per study                                                                      │
│  ✓ Loss register: 38 entries, all decided (H-228) · NOT_MAPPED rows: 0 · quarantined 0 (H-250)         │
│  ✓ Source outcomes (H-249): 0 NEW_ITEM open · DC-C-01 applied EXACT (casebook v2) · 0 SPONSOR_DECLINED │
│  ✓ Lineage B ↔ A (H-251): 100 % of cells, engine = verifier-py · lineage_root_ab b3:…                  │
│ JUDGMENTS (the checkbox becomes active when the detail is expanded)                     reviewed 4/8   │
│  [✓] ▸ Manual interventions: 2 (LBLOC structural key event → existing visit)      [see one by one]     │
│  [✓] ▸ Arbitrations: 1 TRANSFORMER_BUG regenerated · 1 UNKNOWN → INTERPRETER_BUG (DOM\rgil)            │
│  [✓] ▸ Comparison with V: 0 of 6,000 casebooks exist in prod · 48 of 48 sites exist · 0 collisions     │
│  [✓] ▸ Amendment v3→v4 (H-210b), item by item: P-024 normalize_unit lb→kg 4,843 cells ·                │
│        P-025 ACCEPT 9 cells                                                                            │
│  [ ] ▸ Loss and exclusion register, entry by entry (38)                      [open register §38]       │
│  [ ] ▸ Rule effects expected in production: R01 (6,000 AGE) · R02 (61,212 BMI) ·                       │
│        R03 (9 queries) · R05 (3 queries); all in the SDS rule list                                     │
│  [ ] ▸ Design diff test ↔ prod: casebook version 1 in both · 0 differences                             │
│  [ ] ▸ Declared risks: shared blind spot · provenance fields unverified · sign-off without a personal  │
│        signature (MVP)                                                                                 │
│ EXTERNAL SIGN-OFFS (H-202, H-209, H-234)                                  [Attach…] (ATTACH_SIGNOFF)   │
│  ✓ UAT sampling plan · sponsor data manager · DM-XP301-04 · n = 400 records · b3:d81f3a6c02e9…         │
│  ✓ QA review of the migration plan · QA · QA-2026-131 · b3:4c7a19e0b5d2…                               │
│ Sign-off 1: DOM\asanz (another identity ✓) · amendment v3→v4 applied (AMENDMENT_APPLIED)               │
│ Load: sink_edc_migrator_package · scope full · prod = study XP-301 production environment              │
│ Chain root: 8d14f6e2c07b  [copy 64 hex]   Recorded in: [paper minutes ▾] [Minutes 2026/12-07]          │
│ [Sign sign-off 2…]  (disabled: 4 judgments missing)  · signs the loss register (LOSS_REGISTER_SIGNED)  │
└────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Checks versus judgments (H-154).** Identity, coverage, predicted = observed and unresolved patterns are
  invariants the engine checks: they are shown without a checkbox. Checkboxes remain for what needs human
  judgment, and the blocks that `docs/04` §4.5 asked for are added: the design diff test ↔ prod and the
  comparison with what already exists in production.
- **The signed set (H-210a).** Sign-off 2 signs the **Merkle root of the exact set of sealed tranche
  manifests**. *List* opens the 36 manifests with their hashes. GATE 5.1 only checks that each tranche
  manifest it loads belongs to that signed set. Re-baseline and amendment artifacts are shown here as
  evidence; they are not in the load path.
- **The amendment, item by item (H-210b).** The amendment has no signature of its own (§23): this is where
  its items are judged, one checkbox per amendment, with each policy, its reason and its examples.
- **The loss register, entry by entry (H-228).** Each entry of `crucible.loss_register.v1` is acknowledged
  (`EVIDENCE_ACKNOWLEDGED`); signing sign-off 2 signs the register and emits **`LOSS_REGISTER_SIGNED`**
  (`docs/07` §10.3, `docs/20` §11.1). An entry without a decision disables the signature.
- **No information loss (H-249, H-250).** The signature is disabled while any source column is `NEW_ITEM`
  without an applied design change (§41), while a `SPONSOR_DECLINED` decision waits for the sponsor's
  sign-off, while any row is quarantined, or while a `SKIP` covers a row not proven `NO_INFORMATION`.
- **One-to-one lineage B ↔ A (H-251).** The automatic checks show the result of the pre-load closure of
  `docs/04` §4.9: every cell of B traced to its cells of A and reproduced by re-applying the signed plan,
  every cell of A consumed or with a proven outcome, on 100 % of cells, computed by the engine and by
  `verifier-py` with equal results. Its root `lineage_root_ab` is part of what sign-off 2 signs; a
  disagreement or an unexplained cell disables the signature.
- **Rule effects (H-229).** The rehearsal measured them first (`docs/04` §4.5.2): the signer sees which
  derived values and system queries to expect in production, matched to the SDS rule list or flagged.
- **0 patterns `OPEN` (H-192).** Sign-off 2 cannot be signed with a pattern in state `OPEN`.
- **External sign-offs (H-202, H-209, H-234).** QA and the sponsor's data manager are not tool roles: their
  sign-offs are attached as `external_signoffs[]` (reference, role, hash of the attached document; event
  `EXTERNAL_SIGNOFF_ATTACHED`, capability `ATTACH_SIGNOFF`, Supervisor or Release). The **business UAT
  sampling plan** (sample size, sign-off) is one of them. They become part of the sign-off 2 evidence, and
  they are how a one-operator portfolio still gets a second named identity per study (H-234).
- **Each checkbox is an `EVIDENCE_ACKNOWLEDGED` event** (item + hash of the canonical data) that
  `approve.gate4` requires in the engine, also from the CLI (H-74).
- **Anchor (H-73):** chain root with its short code and the "recorded in" field, as in sign-off 1.
- **Signature with re-authentication and fixed text (H-151, H-198).**
- It cannot be signed with `UNRESOLVED_FLAGGED`, with predicted ≠ observed, **with rows in
  `pending_decision`** (H-100; Pending-row review screen), with `OPEN` patterns (H-192), with an undecided
  loss-register entry or with a `NOT_MAPPED` row (H-228).
- **Invalidation.** An intervention or a new loss-register entry after the signature **invalidates
  sign-off 2** (in red, with `APPROVAL_INVALIDATED`). An intervention after sign-off 1 does **not**
  invalidate sign-off 1: it is accounted for here, under "Manual interventions" (H-100).
- **Same actor (I2).** If the same identity signed both sign-offs, the screen shows the deviation
  `SAME_ACTOR_BOTH_APPROVALS` before signing.
- **Withdraw my sign-off (H-166).** Before GATE 5 starts, Release can withdraw their sign-off
  (`APPROVAL_WITHDRAWN`, capability `APPROVE_GATE4`, `docs/22` §7). The only thing it invalidates is that
  GATE 5 does not start.
- **Green lane (H-233).** A study with zero open exceptions can be signed in a batch session (§40). XP-301 is
  not eligible: it has manual interventions and an amendment, which are judged here item by item.
- **Next step:** the Cutover screen (§34) records the go/no-go before GATE 5 starts (H-189).

**Acceptance:** U2, U12, U14, U15, U25, U32.

---

## 12. Screen — Cell inspector (the navigable "line by line")

```
┌─ LBLOC!K3797 (record 3,797 of lbloc.xpt) · extract b3:9f2a41c07e1d… ─────────────────────────┐
│ A  · RAW_TEXT · 10 bytes · "01/12/2024"                       [hide value]                   │
│       raw digest = b3:7a1c0f93e2b4…  ✓ verified against block LBLOC/b0                       │
│      [1] plan v4: trim → parse_date([iso, dmy, mdy]) · P-017 = dmy                           │
│ B  · LB · key LBLOC:LL-103797 · LBDAT = 2024-12-01                                           │
│       structural key 029 · XP301-029-0122 · WK12[1] · WK12 · LB[1] · LB[19] · LBDAT          │
│       shadow __src_K = "01/12/2024"                                                          │
│       interp digest = b3:2e9f4b71a0c6…  ✓ verified                                           │
│       Auditor 1 emitted · Auditor 2 emitted · ARBITRATED: agree                              │
│      [2] load (GATE 5) · L2 · package 1 (prod) b3:58c1e0d92a7f…                              │
│ V  · casebook XP301-029-0122 · WK12 · LB[1] · LB[19] · LBDAT · idempotency key cr1-7kq2m4x6… │
│       read back (study data extract): 2024-12-01 ✓ matches                                   │
│       provenance (audit trail export): Source ID = LBLOC:LL-103797 ⚠ unverified field        │
│ Legacy audit trail: 4 records (created 2024-12-01, changed 12-19, 12-23, 2025-01-07) [§39]   │
│                                                                                              │
│ Tranche: LB/LBLOC/b0/T3 · row 3,797 · no interventions                                       │
│ Go to: [T] tranche [B] block [K] natural key [S] structural key [G] address [←/→] prev/next  │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **The three digests are verified live when it opens.** If one does not match, it is marked in red with the
  first broken link.
- **Structural key (H-225).** The B layer shows where the value sits in the casebook; *[S]* jumps to any
  structural key. With the package sink the V layer is built from the readback (`docs/04` §5.12): the
  casebook position, the value read back and, where the audit trail export carries it, the provenance.
- **Legacy audit trail (H-228).** The inspector links the row to its legacy audit records through the join
  key index of the archive (§39).
- **Auditor state (H-162).** While the tranche has not passed `ARBITRATED`, the screen shows "Auditor 1
  emitted · Auditor 2 pending", never "A1 PASS".
- It shows the RAW value **only to roles with `READ_PHI`** (all of them in the MVP; see §19). Viewing values
  is recorded as `CELL_VALUE_VIEWED` events, **coalesced per session and range** of cells (H-211): moving
  through neighbouring rows of the same session extends one event instead of writing one per cell. The value
  cannot be copied (§21.1); the address and the hashes can.
- Row 3,797 is in `b0` because `(3,797 − 1) div 100,000 = 0` (`docs/02` §B.2).

---

## 13. Screen — Intervention

```
┌─ Intervene · XP-301 · DOM\asanz · acting as Supervisor (INTERVENE) ────────────────────────────┐
│ Scope:  (•) field of B  ( ) row  ( ) block [   ]  ( ) tranche [   ]                            │
│ Target: form LB · key LBLOC:LL-109295 (found from LBLOC!D9295) · field: [structural key: event ▾]│
│ Action: [CORRECT ▾]                                                                            │
│ Now:    event "W14" → not in the schedule · row HIERARCHY_INCOMPLETE (T5, in B/held/)          │
│ New value: event [WK12 ▾] (occurred events of XP301-041-0028: SCR · BL · WK02 … WK24)          │
│   Echo: "WK12" → 041 · XP301-041-0028 · WK12[1] · WK12 (occurred, event date 2024-06-17)       │
│         → LB[1] · LB[19] (after the 18 central tests) · valid against the design ✓             │
│         collection date LBDAT 2024-07-23 · 36 days after the event date (shown, not judged)    │
│ Reason: [DOMAIN_KNOWLEDGE ▾]  Text: [Requisition shows Week 12; site confirmed in reply  ]     │
│                                     [to legacy query on the paper requisition, page 2     ]    │
│                                                                                                │
│ Impact: 1 row · 8 item values · reprocesses LB/LBLOC/b0/T5 (37 rows) · 0 children              │
│ Will require: nothing on sign-off 1 (does not invalidate it) · accounted for at                │
│               sign-off 2 (Release)                                                             │
│ [Apply…]  (asks for re-authentication)                                                         │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- No column scope (that is a policy, `docs/11` §3.1).
- Without a reason it is not applied. The actor is not chosen: it is the client's account.
- **Actions** are those of `docs/03` §10: `CORRECT · SKIP · QUARANTINE · RELEASE_QUARANTINE` (H-182).
  `SKIP` is enabled only for a row proven `NO_INFORMATION`, and `QUARANTINE` is temporary: it must be
  released before sign-off 2 (H-250).
- **Two kinds of field (H-225; `docs/11` §3.2).** `CORRECT` sets either an **item value** of the form or a
  **structural key component** (`subject`, `event_group`, `event`). Sequence numbers are never typed: they
  are derived again from the corrected key. A structural key correction is accepted only if the new
  position exists (here: an event of that subject that occurred, in B); otherwise the row stays
  `HIERARCHY_INCOMPLETE`.
- **Typed control with echo (H-164).** The value is entered with a control of the target's type (date
  picker, number with the declared locale, **codelist code** selector, event selector for a structural key)
  and the **echo** of the interpreted value is shown. It is validated against the **study design** before
  applying: codes only, never labels or new values (H-226; a new value exists only through a design change,
  §41, H-249).
- **Who must sign again (H-164).** The screen says it explicitly: after sign-off 1, it does not invalidate
  it and is accounted for at sign-off 2 (H-100); after sign-off 2, it invalidates it and Release must sign
  again.
- **Re-authentication on apply (H-151, H-198).**
- In XP-301 there are exactly two interventions: this one and `LBLOC!D8766` (event `WK20`, marked not done,
  → `WK16`) (§0.3.3).

---

## 14. Screen — Load and readback (GATE 5 / 5.5)

The screen adapts to the sink (H-223). With **`sink_edc_migrator_package`** CRUCIBLE writes each load
package and **does not load**: the vendor's load operation runs it, and CRUCIBLE imports the vendor's
report (counts only) as evidence and then reads back. With **`sink_edc_api`** CRUCIBLE loads through the
public Clinical Data API within its limits. `sink_edc_internal` shows the calls made to the interface.
`sink_vault_objects` keeps the per-object view of round 4 (§14.2).

```
┌─ Load · XP-301 · prod · sink_edc_migrator_package · scope full · DOM\mlopez (Release) ─────────────────────────────┐
│ Load  Content                    Package (PACKAGE_WRITTEN)   Rows        Vendor report (imported)   State           │
│ L1    events · DM · VS           b3:58c1e0d92a7f… 0.03 GB    128,424 +   success 128,418 ·          ✓ read back     │
│                                                              4,788 DNO   failed 6 (Failed_Skipped)                  │
│ L2    LB · AE · CM               b3:1c7e44a09f3b… 0.19 GB    1,150,553   —                          … waiting for   │
│                                  (23 LB item groups held: PARENT_NOT_LOADED)                        the load        │
│ L3    queries · attributes       not written yet             9,558 +     —                          after L2        │
│                                                              149,961                                                │
│ Loader budget: 3 of 7 loads planned · volume 0.24 GB of 100 GB · largest file LB.csv 0.17 GB < 4 GB ✓               │
│ Invariants per load: rows of B = written + held + not_resent ✓ · written = created + updated + unchanged +          │
│   rejected (from the readback) ✓                                                                                    │
│ Measured in the full rehearsal: L1 0 h 40 min · L2 3 h 10 min · L3 0 h 50 min · readback 2 h 20 min                 │
│ Machine: sleep blocked while jobs run · no pending reboot                                                           │
│ [Write next package]  [Import vendor report…]  [Import readback files…]  [Held rows]                                │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

```
┌─ Readback · XP-301 · run_2 · L1–L3 · study data extract (SAS) b3:0b7d51e3c9a2… · audit trail export b3:e93a2c… ─┐
│ COUNTS PER HIERARCHY LEVEL                    B (sent)     V (read back)                                         │
│   sites · casebooks                           48 · 6,000   48 · 6,000                       ✓                    │
│   events (occurred · did not occur · UNS)     61,212 · 4,788 · 35   same                    ✓                    │
│   forms                                       164,733      164,733  (6 VS rejected, not sent again here) ✓       │
│   LB item groups                              1,114,273    1,114,273  (23 held)             ✓                    │
│   attributes: signed · frozen · locked · SDV  5,940 · 81,967 · 0 · 62,054   same            ✓                    │
│   migrated queries                            9,558        9,558                            ✓                    │
│ VALUES (item by item, after readback_normalize)                                                                  │
│   compared 10,817,901 · equal 10,817,901 · MIGRATION DIFFERENCES 0                                               │
│ RULE EFFECTS (H-229; CRUCIBLE does not execute Vault rules)                                                      │
│   derived values   6,000  DM.AGE  rule R01 (SDS ✓) · 5,988 = legacy AGE · 12 ≠ [list]     RULE_EFFECT            │
│                    61,206 VS.VSORRES_BMI  rule R02 (SDS ✓) · derived item, not mapped   RULE_EFFECT              │
│   system queries   9      VS.VSORRES_SYSBP  rule R03 (SDS ✓) · systolic ≤ diastolic   RULE_EFFECT                │
│                    3      VS.VSORRES_TEMP  rule R05 (SDS ✓) · out of range         RULE_EFFECT                   │
│ Queries in V: 9,558 migrated + 12 system = 9,570                                                                 │
│ Join key index: 1,283,759 of 1,283,788 source records joined · 29 not joined (6 rejected · 23 held)              │
│ [Record GATE 5.5]  (enabled: every rule effect matched to the SDS)                                               │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **What matters (H-168):** the planned and measured time per load, the loader budget against the
  per-study limits, the **held** rows (`load_hold`) with a link to the Held rows screen, and exactly what
  each button does.
- **The package is not the load (H-223).** *Write next package* writes the next load
  (`crucible.migrator_package.v1`, event `PACKAGE_WRITTEN`, `docs/20` §11.4) and the plaintext hand-over
  copy through the broker. The vendor's load operation runs it unchanged; CRUCIBLE never types the
  production confirmation of the vendor's tool. *Import vendor report…* attaches the vendor's migration
  report (counts only, `docs/23` §5.1) as evidence; the rejected keys it lists become `DEST_REJECTED` once
  the readback confirms they are absent.
- **Loads in order (§0.3.5).** L2 is written only after L1 is read back, so that the dependents of a
  rejected parent are held before they are written (here: 23 `CREAT` item groups of the 6 rejected Baseline
  `VS` forms). L3 goes last because signatures and freeze propagate downward (`docs/23` §6).
- **Limits per sink (H-240).** Package: every file < 4 GB, 7 loads and 100 GB per study, UTF-8, hyphen-minus
  only. API: 100 subjects or events per call, 25 forms × 100 items per set-data call, burst limit per
  5-minute window, 20 logins per minute (`docs/23` §5, §10). The package writer and the broker split before
  they exceed one; nothing is sent to fail.
- **Value-level reconciliation is the core (H-230).** The readback compares **every item value** with B by
  structural key, plus counts per hierarchy level and attribute counts. The vendor's reports give counts
  only; the reconciliation is CRUCIBLE's (`docs/04` §5.12, `docs/23` §8).
- **Rule effects (H-229).** A post-load value or query that a rule of the design produced is not a
  migration difference. It is matched to the SDS rule list when available; otherwise it is **flagged for
  review** and *Record GATE 5.5* stays disabled until the Supervisor classifies it (`DECIDE`; reason code
  `RULE_EFFECT`). Nothing is silently accepted. A difference no rule explains is `READBACK_MISMATCH`
  (corrective reload, `docs/04` §5.8).
- **Provenance (H-223).** Where the audit trail export carries the migration provenance fields, the readback
  checks that each loaded item carries its source record id. How the Migrator receives them is ⚠️
  unverified (`docs/23` §12); the screen marks the check accordingly.
- **The join key index (H-228)** is completed here: each joined source record gets its Vault identity
  (`docs/20` §11.2). What stays unjoined is listed, and each one is either in the loss register or waiting
  for a corrective child run.
- **Readback files.** Whether the public API exposes the study data extract and audit trail export jobs in
  every release is ⚠️ unverified; without it the study team produces the files and *Import readback files…*
  records their hashes (`docs/04` §5.12).
- **System protection (H-167):** while there are jobs, the engine host asks Windows not to suspend the
  machine (`SetThreadExecutionState`, ⚠️ unverified). Signing out with a job in progress shows a warning
  (§20.4).
- **Resuming** can only be done by Release (`LOAD`); the screen says so (§20.3). **Cancelling** (H-166)
  stops writing or sending and keeps what is done (`job.cancel`, `JOB_CANCELLED`); with the API sink it
  resumes as after an outage, querying by key first (`docs/22` §7).

### 14.1 With `sink_edc_api` (top-ups and small loads)

The same screen shows calls instead of packages: per call, the subjects, events or forms sent, the result,
the remaining burst budget and the next back-off. The public API returns `SUCCESS:UPDATED` even when nothing
changed, so `LOADED_UNCHANGED` comes from the readback, not from the response (`docs/04` §5.11). Signatures,
freeze and lock have no public endpoint: with this sink they are loss-register entries unless the Migrator
path carries them (H-223).

### 14.2 With `sink_vault_objects` (secondary sink, H-240)

For non-casebook Vault objects the screen keeps the round-4 view: one line per object with created,
updated, unchanged, rejected and held; REST bulk `/vobjects` with at most **500 records per request**
(`max_batch_records = 500`, confirmed:
<https://general.veevavault.dev/vault-api/api-reference/25.3/vault-objects/create-upsert-object-records/>);
`X-VaultAPI-BurstLimitRemaining` and `X-VaultAPI-ResponseDelay` with back-off near 10 % remaining (H-208);
a per-record no-op warning counts as `LOADED_UNCHANGED` (H-213). XP-301 does not use it.

**Acceptance:** U26, U33, U34.

---

## 15. Screen — Report and evidence package

View of the report (`docs/20` §6) by sections, with each figure linked to its artifact. Buttons: **Generate
PDF/A**, **Export evidence package** (report + manifests + chains + plan + `verifier-py`, no PHI; event
`EVIDENCE_EXPORTED`), **Verify with verifier-py** (launches the verification and shows the result). The
report includes the **human waiting time** per sign-off and per decision (H-152) and uses ISO 8601 in UTC
and a thin space as the thousands separator (§0.2).

For the EDC sinks the report adds (H-228, H-229, H-230): the signed **loss register** entry by entry, the
**value-level reconciliation** with its rule effects (matched or reviewed), the package manifests and the
vendor reports attached as evidence, and the manifest of the **legacy audit archive** with its counts and
join key index. The archive itself is PHI and is not in the evidence package; its hash is.

**Validation package (H-202).** *Export validation package* runs `crucible evidence export --profile
validation`: IQ (installer manifest, firewall dump, GATE 0 output), OQ (tests traced to requirements), PQ
(full rehearsal on production-like data), the URS → FS → test traceability matrix with requirement ids
`REQ-<area>-<n>` (`docs/16`), and the migration plan and report templates. The `external_signoffs[]` of
sign-off 2 and of the close act are listed with their hashes.

## 16. Screen — Run history and comparison

List of the project's runs with extract, parent run, scope (`full`/`delta`), plan, state (`ACTIVE`,
`ABANDONED`, `CLOSED`, `SUPERSEDED`), sign-offs, engine version and date. Selecting two runs **on the same
extract** → plan diff and cell-by-cell diff (possible because they share addresses, `docs/02` §B.7).

- **`SUPERSEDED` (H-180).** A run that wrote to production with discrepancies ends `SUPERSEDED` when a child
  run's GATE 5.5 covers all of its keys (event `RUN_SUPERSEDED`); the history shows it with a link to the
  child run that superseded it. `RUN_CLOSED` marks a normal closure.
- **New child run (H-177).** *New run…* creates a run on an existing extract: `crucible run new --project
  prj_xp-301 --extract <extract_hash> [--parent-run run_2] [--scope full|delta]` (signatures in
  `docs/14` §1). A child run carries the parent's interventions and row decisions (`docs/22` §2.3).
- **Abandon run (H-166).** The *Abandon run…* button lists what remains (artifacts kept, what was written to
  the test environment according to the `test` ledger), asks for a reason and re-authentication, and leaves
  the run `ABANDONED` (event `RUN_ABANDONED`, capability `RUN`; `docs/22` §7). It is terminal. The button is
  disabled if the run wrote to `identity_prod`: that run ends with its GATE 5.5 and is corrected with a child
  run (`docs/22` §7.2). In the case, `run_1` (on the pre-freeze extract, test environment only) is
  `ABANDONED`; `run_2` is the production run and `run_3` its corrective child run.
- A run pinned to another engine version opens read-only and says so (code 9, `docs/14` §11).

## 17. Screen — Contract (the study design)

For the EDC target the contract is the **study design** at a casebook version: the Casebook Design Export
(`cde.json`) and, optionally, the Study Design Specification workbook for the rule list (H-226; `docs/23`
§3). `contract_hash` is computed over the canonical CDE. **CRUCIBLE never changes the design silently or by
itself**: a new casebook version comes only from an approved design change applied by a design sink (§41,
H-249).

```
┌─ Contract · XP-301 · prod · cde.json casebook version 1 · b3:c01d5e8a3f92… · SDS b3:7d02a5e1c4f8… ────────┐
│ DESIGN TREE                                    Fed by XP-301        Item type / codelist / unit codelist  │
│ ▾ Event groups (13): SCR · BL · WK02 … WK24 · EOT · FU · LOGS · UNS                                       │
│   ▾ WK08  event WK08 · forms VS, LB  (schedule ✓ 11 scheduled events, one per event group)                │
│ ▾ Forms (8)                                                                                               │
│   ▸ DM    1 item group · 9 items                 8 items + AGE (rule R01)  BRTHDAT date±UN · SEX SEX · …  │
│   ▾ VS    1 repeating item group · 11 items      7 items                                                  │
│       VSORRES_WEIGHT  unit(4,1)  unit codelist UNIT_WEIGHT {KG}           ← VS.T + VS.U (unit)            │
│       VSORRES_TEMP    unit(4,1)  unit codelist UNIT_TEMP {C, F}            ← VS.R + VS.S (unit)           │
│   ▸ LB    1 repeating item group LB · 13 items     9 items (LB ∪ LBLOC)                                   │
│   ▸ AE (log) · CM (log)                          10 + 9 items                                             │
│   ▸ EX · MH · DS                                 no source (empty)                                        │
│ Codelists 29 · unit codelists 5 · items 75 (43 fed) · rules 6 in the SDS (R01, R02, R03, R05 seen)        │
│ ───────────────────────────────────────────────────────────────────────────────────────────────────────   │
│ DIFF test ↔ prod: casebook version 1 in both · 0 differences ✓                                            │
│ DIFF against the signed contract (drift check before GATE 5): 0 differences ✓                             │
│ Design changes (H-249): DC-C-01 approved · applied as version 2 · EXACT (+ DM.ETHOTH)  [open §41]         │
│ [Re-baseline…] (CONTRACT_REBASELINE)   [Show source columns with no item (2)]                             │
└───────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **What is shown (H-226).** The design tree: event groups, events and schedule, forms, item groups
  (repeating or not), items with their type, precision, length, codelist (codes and labels) and unit
  codelist, and the rule list from the SDS. For each item, which source column feeds it; for each source
  column without an item, its source outcome and its register entry or design change (H-249). The mockup
  shows version 1, before `DC-C-01`; after it the header reads casebook version 2, `DM` has 10 items and the
  totals read items 76 (44 fed, H-254).
- **Value formats come from the design** (`docs/23` §4): codes, not labels; value + unit code; dates
  `yyyy-MM-dd` with `UN`; DateTime with `Z`; Time `HH:mm`; checkbox `true`/`false`; precision and length from
  the item.
- **Diff and drift.** The diff against the approved contract detects drift (a new casebook version published
  in the study's environment) and the **test ↔ prod** diff compares the two CDEs (`docs/04` §4.5.2). The
  re-baseline flow (`docs/04` §2.14) classifies the diff into "no effect on the plan" and "affects a
  mapping".
- **No silent extensions for the EDC target (H-226, H-249).** A missing item or codelist value is never
  added by a mapping or a load: the options are an existing item or code, or a **design change** (§41)
  proposed with evidence, reviewed one by one, applied by a design sink as a new casebook version and
  followed by a re-baseline. Picklist extensions (`APPROVE_EXTENSION`, H-117) remain only for
  `sink_vault_objects`, whose contract is still objects, fields and relationships (`docs/05` §1.2).
- The CDE JSON schema in detail is ⚠️ unverified (`docs/23` §12): the contract reader is configuration,
  tested against V_vault (`docs/25` §2).

## 18. Screen — Settings

Versioned configuration (`config/crucible.toml`) read-only with its hash, split into `[semantics]` (part of
the plan) and `[runtime]` (not part of it); editing creates a new version and warns which approvals it
invalidates (impact matrix, `docs/22` §5). Roles of the Windows accounts (`roles.toml`, read-only here: it
lives under the data root and changes only through `roles.change`, capability `ROLES_ADMIN`, H-207).
No interface language setting: the product is English only (H-238). Keyboard shortcuts (remap or
disable, H-163). Minutes of inactivity before locking (§19.1). Portfolio capacity limits (runs in parallel,
API budget per vault, loader budget per study) are runtime configuration edited from the Portfolio screen
with `PORTFOLIO_ADMIN` (§36, `docs/24` §3).

---

## 19. Roles in the interface

The four roles and the capability matrix are in **`docs/03` §12** (single source). The interface:

- shows as active only the steps the role can execute (table §1.1);
- explains the reason for each disabled button;
- **does not enforce permissions**: the engine does.

**In the ideal case, the human intervenes at sign-off 1 (possibly with zero items) and at sign-off 2.**

In the MVP every role sees PHI in the Inspector; separating PHI visibility by role is a declared later
improvement.

### 19.1 Active role, re-authentication and locking (H-151, H-171, H-198)

| Mechanism | Rule |
| --- | --- |
| Active role | Selector in the top bar if the account has several roles; each dialog repeats it |
| Which actions re-authenticate | Exactly those marked in the **"reauth" column of `docs/03` §12**, the only list (H-198). The UI reads it from the engine; it does not keep its own list |
| How re-authentication works | **Verified by the engine host, not by the UI (H-198).** The UI opens the Windows credential prompt to collect fresh credentials, and the host verifies them through an SSPI/Negotiate exchange over the pipe (`docs/14` §1.3, ⚠️ unverified API details). The password never travels in a JSON-RPC message, and there is no client-side Windows Hello check. Target model: a per-user Hello/TPM key signs a challenge from the host, checked against `signers.toml` |
| Fixed signature text | "I, `<account>`, as `<role>`, approve `<what>` `<short hash>` — `<local time with offset>`" |
| Inactivity lock | After N minutes without activity, the window locks and **hides all PHI**; it unlocks with re-authentication. Event `SESSION_EXPIRED` |

---

## 20. States, notifications and resumption

### 20.1 State catalogue (every screen implements all of them)

| State | What is shown |
| --- | --- |
| Empty | Useful message: "queue empty: 0 items, everything auto-approved with margin ≥ 3,500 bp" is a **success** |
| Loading | Progress with unit and ETA; never a spinner without text |
| Error | `reason_code`, explanation, related artifact and the right action |
| Blocked | Which gate, why, who can unblock it and since when it has been waiting |
| No capability | Which capability is missing and which role has it |
| Outdated | A figure being recomputed (§7.2) |

### 20.2 Notifications and notification center (H-152, H-173)

Runs last hours. Since there is no email (egress), notifications live inside CRUCIBLE itself:

- **Catalogue** (`docs/20` §7.3): `job.progress`, `gate.stopped`, `decision.required`,
  `approval.invalidated`, `slo.violation`, `run.finished`. No text contains a cell value.
- **Each notification carries its target role.** The notification center is **persistent** (read from the
  engine host's state), so a notification for the Supervisor is seen by the Supervisor on connecting, even
  if another account launched the run. Windows notifications are only an echo: "Do not disturb" silences
  them.

| Notification | Target role |
| --- | --- |
| `decision.required` (pattern, pending amendment, pending rows, loss-register entry, rule effect flagged for review) | Supervisor |
| Template draft ready for promotion (H-227) | Supervisor |
| Green-lane studies ready for batch sign-off (H-233) | Release |
| Study `BLOCKED`, capacity slot free, SLA risk (H-232, H-235) | Operator |
| `decision.required` (arbitration `UNKNOWN` / `PLAN_BUG`) | Auditor and Supervisor |
| `gate.stopped` | Whoever can unblock it according to the `reason_code` |
| `approval.invalidated` | The signer of the invalidated sign-off |
| `run.finished`, sign-off 2 available, go/no-go pending | Release |
| `slo.violation`, `job.progress` | Operator |
| Project reopened (`PROJECT_REOPENED`, H-176) | Both signers of the close act |

- **Escalation:** if a notification is still unattended after the configured time, it is repeated in the top
  bar of every connected account ("waiting for Supervisor for 2 h 14 min").
- **Human waiting time** per notification: it goes into the report.

### 20.3 Resumption (H-169)

When reconnecting after an engine host failure:

> `"XP-301 · run interrupted 3 h ago · 12/18 blocks sealed · resuming will recompute 1 tranche
> (different exec_hash: 2 interventions) · 0 pending decisions · requires: Operator or Supervisor
> (RUN) · invalidates no sign-off"` with a single button.

**Never "resume blindly".** Each tranche recomputed states its reason, and the screen says which role can
press the button (only Release resumes the load, `LOAD`), why a hash changed and which sign-off it
invalidates.

### 20.4 Long runs and the operating system (H-167)

- While there are jobs, the engine host prevents the machine from sleeping (`SetThreadExecutionState`,
  ⚠️ unverified).
- GATE 0 requires no pending reboot and configured active hours (`docs/04` GATE 0).
- Signing out of Windows with an active run shows a warning with what is in progress. Closing the
  **interface** never affects the run (U9, §22).

---

## 21. UX details

- **Full keyboard navigation**; shortcuts visible, remappable and active only with the focus in their panel
  (H-163).
- **Grid of millions of rows (H-160).** TanStack Virtual is not enough: a browser limits the height of an
  element (in the order of 3·10⁷ px, ⚠️ unverified), which with 24 px rows does not reach 1.4 M rows. The
  grid uses **scaled scrolling** (the scrollbar maps to the logical position) or **paging** with fixed-size
  pages, and a **"Go to row or address"** field. Changing page **cancels** previous requests (`docs/20` §7).
- **Accessibility:** WCAG AA contrast, visible focus, screen reader (ARIA), resizable text, colour never the
  only signal (icons ✓ ⚠ ✗ or letters next to the colour; alternative table for the map, §9).
- **Language:** the product is **English only**: interface, messages, notifications, plan and report
  (owner's decision, round 4, confirmed in round 5 by H-238). Texts still live in a resource file so
  wording can be reviewed in one place, but no other language ships. The plan and the report have fixed English text because their content is
  evidence. The hash of each confirmation is computed over the **canonical data**, never over the painted
  text (H-165).
- **Numbers and times** as in §0.2.

### 21.1 PHI does not leave the window (H-149)

| Exit route | Rule |
| --- | --- |
| Copy | **Hashes and addresses** are copied, never cell values. Controls that show PHI do not allow selecting text to copy |
| Clipboard | What is copied is published with the formats that exclude it from history and cloud (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`, ⚠️ unverified). GATE 0 checks that history and sync are disabled by policy |
| Screenshots and recording | Windows with PHI (Inspector, previews, queue, row review) use `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` (⚠️ unverified): they come out black in screenshots, recordings and system snapshots |
| Inactivity | Lock that hides PHI (§19.1) |

---

## 22. Stack (DECIDED)

**Tauri 2** for the interface. The interface is a **client** of the **single engine host** of the
installation, and talks to it with **JSON-RPC over the local named pipe `\\.\pipe\crucible`** (`docs/20` §7,
`docs/14` §1, H-174). **Closing the interface never stops a run.**

> **Origin (H-127, H-153).** The earlier version started the engine as a child of the interface and talked
> over its stdio: closing the interface closed the channel (and probably the engine), and a second client
> entered an "observer mode" with commands queued on disk. That did not meet U9. **It replaces the stdio
> decided in H-48**; Tauri 2 stays.

> **Origin (H-174).** Round 3 used one pipe per run (`\\.\pipe\crucible-<project_id>-<run_id>`) served by a
> separate coordinator process. It could not serve project-level methods (`project.create`, `extract`,
> `rulepack.*`, `close`, `purge`, `run.list`…) and was circular (`run_<n>` was assigned by a coordinator that
> did not exist yet). Now there is one host per installation behind one well-known pipe.

| Reason | Detail |
| --- | --- |
| Grid of millions of rows | TanStack Virtual with scaled scrolling or paging (§21) |
| Accessibility | Real ARIA, much more mature than egui |
| PowerQuery-like editor | Rich UI components (dragging steps, side-by-side view) |
| No sockets | The channel is a **local named pipe**, not TCP: there is no port to listen on |

**Processes and transport (H-127, H-128, H-174):**

- **One long-lived engine host per installation**, behind the single pipe `\\.\pipe\crucible`. The host
  owns all project-level state (`project.json`, the project ledger, ID counters, the project lock) and is its
  **only writer**. It runs **one coordinator job per active run as a task inside the host**, not as a
  separate process. The egress broker stays a separate process (the only networked one).
- **MVP:** the host is a detached process started by the user on a single machine; it runs under the account
  that started it (declared limitation: that account can technically read the data root; hash chains and
  external anchors detect tampering). **Target:** a Windows service with a virtual account. The
  scheduled-task launcher and the separate MVP "run account" are dropped.
- The interface and the CLI connect to the pipe with **their own account**. The pipe has a DACL that admits
  only the accounts in `roles.toml` (plus the administrators group, with `ROLES_ADMIN` only, H-207) and
  rejects remote clients (`PIPE_REJECT_REMOTE_CLIENTS`). The host identifies the actor at
  `SecurityIdentification` level (it needs the caller's SID, not full impersonation).
- **The client checks the server** before sending anything: `GetNamedPipeServerProcessId` and the
  Authenticode signature of that executable, so a fake server cannot squat the pipe name (the bottom bar
  shows "signature ✓", §2). ⚠️ Windows API details unverified; confirmed in Phase 0.
- **No observer mode.** Several clients (each role's interface, the CLI) connect at the same time and receive
  the same notifications in real time. There is still **a single writer**: the host. There is no command
  queue on disk.
- The host **does not write to stdout**. Messages up to 1 MiB, listings with `cursor`, cancellation of jobs
  (`job.cancel`) and of requests; logs never go through the channel (H-148).

**Mandatory hardening** (compensates for the larger surface compared with egui):

- Strict CSP with no remote origins; `freezePrototype`; `isolation` pattern.
- **No remote capabilities** and no `http` in Tauri's allow-list; only the commands that forward to
  JSON-RPC.
- **WebView2 Fixed Version** bundled (no auto-update) and offline installer.
- **WebView2 data (H-144, H-199).** WebView2's user data folder lives **outside the data root**, in each
  user's own local profile (not synced), one per user; it is **deleted when the interface closes**. The
  interface's logs also live in the user's profile and never contain cell values (U10). HTTP cache,
  persistent storage and browser crash reports are **disabled** (⚠️ options unverified). The UI shows PHI:
  none of it may remain in the browser profile (`docs/14` §4).
- **The data root is written only by the host and the broker** (`docs/14` §4.1, §7). The UI has **no**
  direct access to the data file system: everything goes through the host.

---

## 23. Screens — "Pending amendment" tray and Amendment review (H-102, H-150, H-210b)

Deciding a policy in GATE 3 changes the plan. Originally each decision required its own sign-off 1 of the
diff (about 120 signatures per run, `docs/07` §5) and there was no screen to sign it: the run had no way out.
Round 2 **grouped** the decisions into an amendment signed **once**. Round 4 removes that signature too
(H-210b): each `decide` is already a Supervisor action with an event, so `amend apply` is **mechanical**
batching, and the items are judged one by one at sign-off 2 (§11), as interventions already are (H-100).
The full sign-off 1 stays for mapping and operation changes.

```
┌─ Pending amendment · XP-301 · run_2 · draft v4 over plan v3 ─────────────────────────────────┐
│ Policies in the amendment: 2                                   since 2026-12-07 09:12          │
│  P-024 · VS.T WEIGHT in lb at 3 sites  · 4,843 cells · normalize_unit lb→kg  [remove]          │
│  P-025 · VS.T WEIGHT outside [20, 300] · 9 cells     · ACCEPT                [remove]          │
│ Affected pairs: VS→VS  (policy_hash per pair)                                                  │
│ Unchanged pairs: DM→DM · SV→events · LB→LB · LBLOC→LB · AE→AE · CM→CM                          │
│ Re-queues: 1 tranche (VS/b0/T4 → T2)                                                           │
│ Predicted manual review: 37 → 37 (recomputed)                                                  │
│ [Add another decision…]                     [Review and apply] → Supervisor                    │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

```
┌─ Amendment review · plan v3 b3:7f21d9a04b6c… → v4 b3:2b8e4f17c3a9… · DOM\asanz (Supervisor) ──┐
│ Only the diff:                                                                                 │
│  + policy P-024 (VS→VS) CHANGE_OPS normalize_unit lb→kg · DOMAIN_KNOWLEDGE · 4,843 cells ·     │
│    sites 001, 011, 018 · original unit kept in the shadow and the archive                      │
│  + policy P-025 (VS→VS) ACCEPT · DOMAIN_KNOWLEDGE · 9 cells · carried as recorded;             │
│    V_vault has no weight range rule, so no query                                               │
│ AUTOMATIC CHECKS                                                                               │
│  ✓ only 1 pair changes · ✓ 1 tranche is re-queued; the other 35 are untouched · ✓ 37 ≤ 50      │
│  ✓ every converted value fits VSORRES_WEIGHT unit(4,1), unit codelist UNIT_WEIGHT {KG}         │
│ EXAMPLES                                                                                       │
│  ▸ P-024: 20 examples (lb → kg)        ▸ P-025: 9 examples                                     │
│ No signature: the items are judged one by one at sign-off 2 (Release).                         │
│ [Apply amendment…]  (amend apply · event AMENDMENT_APPLIED)                                    │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- The tray opens from the board, from "My work" and from the queue. Each queue decision in GATE 3 enters the
  amendment draft (event `AMENDMENT_PROPOSED`); applying it emits **`AMENDMENT_APPLIED`** with the artifact
  `crucible.amendment.v1` (`docs/20` §3.5). The `AMENDMENT_APPROVED` event no longer exists (H-210b).
- **Only the pattern's tranches are re-queued** (H-102): the remaining 35 (36 − 1) are untouched.
- An Operator can prepare the tray; applying it is a Supervisor action (capability and re-authentication as
  listed for `amend apply` in `docs/03` §12).
- The amendment artifact is evidence shown at sign-off 2; it is not in the load path (H-210a).

**Acceptance:** U11.

---

## 24. Screen — Pending-row review (H-100)

A T5 row does not become `rejected` automatically: it stays in `pending_decision` (`docs/03` §2.1) until
someone decides. Sign-off 2 cannot be signed with pending rows.

```
┌─ Pending rows (T5) · XP-301 · run_2 · 37 rows · DOM\asanz (Supervisor, DECIDE) ─────────────────────────────┐
│ Filter: [reason ▾ HIERARCHY_INCOMPLETE] [form ▾ LB]                   selected: 2 of 37                      │
│ [■] Address        Key              Tranche          Reason                Position sought                   │
│ [ ] LBLOC!D9295    LBLOC:LL-109295  LB/LBLOC/b0/T5   HIERARCHY_INCOMPLETE  XP301-041-0028 · W14 (unsched.) ← │
│ [ ] LBLOC!D8766    LBLOC:LL-108766  LB/LBLOC/b0/T5   HIERARCHY_INCOMPLETE  XP301-037-0121 · WK20 (not done) ←│
│ [■] LBLOC!D2482    LBLOC:LL-102482  LB/LBLOC/b0/T5   HIERARCHY_INCOMPLETE  XP301-026-0104 · W14 (unsched.)   │
│ [■] LBLOC!D3997    LBLOC:LL-103997  LB/LBLOC/b0/T5   HIERARCHY_INCOMPLETE  XP301-029-0144 · UNS (no SV row)  │
│ …                                                                                                            │
│ By cause: event not in the schedule 22 · event marked not done 11 · scheduled event with no SV row 4         │
│ The other 35 (event missing, no confirmed visit): policy P-026 assign_unscheduled → UNS (H-250)              │
│   [Propose policy for the 35…] opens the decision queue · SKIP disabled: no row here is NO_INFORMATION       │
│ Impact of P-026: 35 rows → B in UNS · 280 item values carried · original visit kept in the shadow            │
│   and the archive · 0 register entries                                                                       │
│ [Intervene on the selected row…] (CORRECT of the structural key event)                                       │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Batch decision:** a single action and a single `ROWS_REVIEWED` event for N rows, with a reason
  (`crucible review-rows`, signature in `docs/14` §1). It is "minimal intervention": in XP-301 the 37 rows
  are resolved with 1 policy (P-026) and 2 interventions, not with 37 dialogs.
- **No row loss (H-250).** `SKIP` is offered only for rows proven `NO_INFORMATION` (an empty row, an exact
  duplicate of a loaded row, a technical row of the source profile's list); for any other row the option is
  disabled with its reason. A row whose event is missing is placed by `assign_unscheduled` into the
  design's unscheduled event group (*Propose policy…*, `docs/21` §0.7); `QUARANTINE` is temporary and
  blocks sign-off 2 while any row stays quarantined.
- Rows that can be fixed are corrected with **Intervene** (§13): for `HIERARCHY_INCOMPLETE`, a `CORRECT` of
  the structural key; when reprocessed they stop being T5.
- **Skipped rows carry no information (H-228, H-250).** A `SKIP` drafts a `data_row` entry of the register
  (§38) with the `NO_INFORMATION` proof of each row. XP-301 skips no row.
- They count in `manual_review_count` as before: it is the list of tens (`docs/04` §8.3).
- **Releasing a quarantine** is not done here: it is the intervention action `RELEASE_QUARANTINE` (§13,
  `docs/03` §10) carried into a corrective child run (`docs/04` §5.8, H-182).

**Acceptance:** U12.

---

## 25. Screen — Arbitration (H-156)

Only what the machine could not classify reaches the human: `UNKNOWN` and `PLAN_BUG` (`docs/08` §3).

```
┌─ Arbitration · VS/b0/T1 · automatic classification: UNKNOWN · DOM\rgil (Auditor) ──────────────────┐
│ Discrepancy narrowed to 1 cell: VS!R41877 → VS.TEMP                                                │
│ Golden corpus: PASSES in both (the failure is specific to the input)                               │
│ Minimal repro: RAW "37.25" · plan: trim → cast(decimal, scale 1, half_even) (design Number(4,1))   │
│                         Transformer (Auditor 1 agrees)          Auditor 2                          │
│   result                37.2                                    37.3                               │
│   interp digest         b3:a3d90c1e7f42…                        b3:58be2f06c9d1…                   │
│ Classify: ( ) SOURCE_DATA  ( ) TRANSFORMER_BUG  (•) INTERPRETER_BUG  ( ) PLAN_BUG                  │
│ Reason: [Auditor 2's interpreter rounds half_up; the plan declares half_even (docs/21 §0.5)]       │
│ [Record classification…]                                                                           │
└────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- It shows the **minimal repro**, the two results side by side with their digests and the classification
  (`docs/03` §8). Classifying requires `ARBITRATE` (Auditor or Supervisor).
- `PLAN_BUG` opens a policy decision (it goes to the queue and, in GATE 3, to the amendment).
- Auditor 1's verdict is visible here because Auditor 2 has already emitted its own (`VERDICT_A1`
  revealed).
- The scale comes from the item's precision in the design (H-226).

## 26. Screen — Defect and pattern register (H-156)

```
┌─ Defects · XP-301 · run_2 · 3 patterns · 8,956 cells · 37 T5 rows ───────────────────────────────┐
│ Pattern Column        Class       Instances   Blocks   State      Policy              Decided by │
│ P-017   LBLOC.K       ambiguity   4,104       1        RESOLVED   date-dmy             DOM\asanz │
│ P-024   VS.T          isolated    4,843       1        OPEN       normalize_unit (amd.) —        │
│ P-025   VS.T          isolated    9           1        OPEN       ACCEPT (amd.)        —         │
│ T5 rows (not patterns): 37 · HIERARCHY_INCOMPLETE                       [Review rows]            │
│ Detail: examples with address · evidence_hash · history (CARRIED_FORWARD / STALE_*)              │
│ [Undo decision…] (with impact view)                                                              │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- 4,104 + 4,843 + 9 = 8,956 cells in patterns. The 37 T5 rows are counted apart, in rows: they are not
  added to the cells.
- "(amd.)" = decided in the pending amendment, not yet applied: the state stays `OPEN`. Sign-off 2 cannot be
  signed while any pattern is `OPEN` (H-192).

## 27. Screen — SPC (removed, H-210e)

> **Origin (H-210e).** This screen showed per-column control charts (CUSUM) with pre-registered parameters
> (`config/spc.toml`) and linked signals to the statistical discriminator. SPC and the discriminator never
> decided anything, so round 4 **removes them from scope**: there is no SPC screen, no SPC line on the board
> and no `spc.toml`. The section number is kept so that references stay valid.

## 28. Screen — Held rows (H-77)

```
┌─ Held rows (load_hold) · XP-301 · prod · run_2 ─────────────────────────────────────────────────┐
│ Reason               Form   Rows                 Cause                                 What is missing │
│ PARENT_NOT_LOADED    LB     23 item groups       6 Baseline VS forms rejected in L1    Load parent     │
│                             (CREAT, later events) (REJECTED_BY_DESTINATION) [see]                      │
│ DEST_COLLISION       —      0                                                                          │
│ REF_UNRESOLVED_IN_V  —      0                                                                          │
│ Per subject: 5 + 4 + 4 + 4 + 3 + 3 = 23                                                                │
│ Total held: 23 · LB → LB: 1,101,816 rows in B = 1,101,793 written in L2 + 23 held                      │
│ [See rejected parents] [Prepare corrective child run…] (docs/04 §5.8)                                  │
└────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- A hold is **state of V**, not of the data: it does not change the T1–T6 profile (`docs/03` §6.2). That is
  why this screen is different from quarantine (which decides about rows of A).
- **Dependencies come from the plan (§6).** In XP-301 a post-Baseline `LB` item group with
  `LBTESTCD = CREAT` depends on the subject's Baseline `VS` form (`docs/23` §2.3); when that form is
  rejected, its dependents are held before the next package is written.
- If the parent is corrected and loaded (corrective child run), the held rows are sent in that run. In
  XP-301 `run_3` loads the 6 `VS` forms and the 23 `LB` item groups in L4 (§0.3.5).
- Whatever is still held when the project closes appears as `HELD` in the act (§29). The default path is to
  fix it through a child run; accepting it unloaded is an explicit two-role decision (H-184) that also needs
  the sponsor's external sign-off: the rows become `SPONSOR_DECLINED` (H-250).

## 29. Screen — Project close (act, H-109, H-176)

```
┌─ Close · project prj_xp-301 · act sequence 1 · runs: run_3 (CLOSED) · run_2 (SUPERSEDED) · run_1 (ABANDONED) ─────────────┐
│ Final status per row (final_row_status), per (dataset, form) pair (H-193, H-225), by reference run                        │
│ Pair              CREATED      UPDATED  UNCHANGED  HELD  DEST_REJECTED  NOT_SENT  NOT_MAPPED/ARCHIVED_ONLY  Total         │
│ DM→DM             6,000        0        0          0     0              0         0                         6,000         │
│ SV→events         61,212       0        0          0     0              0         0                         61,212        │
│ VS→VS             61,212       0        0          0     0              0         0                         61,212        │
│ LB→LB             1,101,816    0        0          0     0              0         0                         1,101,816     │
│ LBLOC→LB          12,480       0        0          0     0              0         0                         12,480        │
│ AE→AE             14,950       0        0          0     0              0         0                         14,950        │
│ CM→CM             21,330       0        0          0     0              0         0                         21,330        │
│ Total             1,279,000    0        0          0     0              0         0               1,279,000 = rows of A ✓ │
│ (6 VS and 23 LB by run_3 · every other key by run_2)                                                                      │
│ Also written and read back: 4,788 did-not-occur events · 35 UNS events · 9,558 queries · 149,961 attribute rows           │
│ Item values in V: 10,818,150 = item values of B ✓ · migration differences 0 · rule effects 67,212 + 12 queries (classified)│
│ Loss register: 38 entries, signed at sign-off 2 (LOSS_REGISTER_SIGNED) b3:3f8a0c62d1e7… · design change DC-C-01 b3:…      │
│ Lineage A → B → V (H-251): 100 % of cells, engine = verifier-py, 0 unexplained · lineage_root_abv b3:… ✓                  │
│ Audit archive: 2,904,118 records · join index 1,283,788 of 1,283,788 joined · 0 unjoined ✓                                │
│ No ACTIVE run ✓ · 0 pending_decision ✓ · 0 quarantined ✓ · 0 unloaded (H-250) · evidence exported ✓                       │
│ External sign-offs (H-202): QA release QA-2026-140 b3:7b1e5d09c3a2… · sponsor DM DM-XP301-07 b3:20f6c8a4e91d… [Attach…]   │
│ Purge hold: until 2027-01-07 (B and the extract are kept; afterwards B can be purged; the archive is never purged)        │
│ Retained: plan, chains, manifests, reports, loss register, audit archive, encrypted extract (docs/14 §4.1)                │
│ Signatures (APPROVE_CLOSE): Supervisor DOM\asanz [✓ signed · withdraw]   Release DOM\mlopez [Sign act…]                   │
│ Chain root: 0a7d3e91c5b2  [copy 64 hex]   Recorded in: [paper minutes ▾] [Close minutes ]                                 │
└───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Once both have signed, the same screen becomes read-only (H-176):

```
┌─ Close · project prj_xp-301 · CLOSED ─────────────────────────────────────────────────────────────────┐
│ Act 1 · sequence 1 · b3:e5a07c2d9b14… · signed by DOM\asanz and DOM\mlopez · immutable                 │
│ Purge hold: until 2027-01-07 · hypercare open (§35)                                                    │
│ [View act 1 as signed]   [Reopen project…]  (REOPEN_PROJECT · Supervisor or Release · reason + reauth) │
└────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- The act (`crucible.close_act.v1`, `docs/20` §3.6; process in `docs/22` §6) carries the final status of
  **every row of A, per (source dataset, form) pair** (H-193, H-225): the sum per pair must equal that
  pair's rows, or it cannot be signed. Rows of datasets that feed no form count as `NOT_MAPPED` (with a
  `NO_INFORMATION` proof), or as `ARCHIVED_ONLY` when the sponsor declined their design change (`docs/03`
  §6.3, H-249); with `object_split` a row has one
  status per pair. Each (pair, key)'s status comes from its **reference run** (the last writer in the
  ledger, H-181), so a child run does not double-count rows: in XP-301 the 29 keys of `run_3` take their
  status from `run_3`, the rest from `run_2`.
- **End-to-end lineage A → B → V (H-251).** The act cannot be signed without the final closure of
  `docs/04` §5.13: for every cell of A the expected value in V equals the value read back at the structural
  key its lineage names, and every value CRUCIBLE wrote to V traces back to cells of A; differences are only
  classified `RULE_EFFECT`s. Engine and `verifier-py` agree; the act carries `lineage_root_abv`.
- **No row loss at close (H-250).** `HELD`, `DEST_REJECTED` and quarantined rows must be 0, or every
  unloaded row is `SPONSOR_DECLINED` with the sponsor's external sign-off (`ACCEPT_UNLOADED`).
- **EDC evidence (H-228, H-230).** The act binds the hash of the signed loss register and of the audit
  archive manifest (`docs/20` §11.1, §11.2), and states the value-level result: item values in V against B,
  migration differences, rule effects. Every unjoined source record of the archive must be a loss-register
  entry.
- It requires **both signatures** (Supervisor and Release, in any order and on the same act hash), each with
  re-authentication and anchor (`CHAIN_ANCHORED`). The second emits `CLOSE_ACT_SIGNED` and `PROJECT_CLOSED`,
  and the project becomes `CLOSED`. In the portfolio the study moves to `CLOSED` (§36).
- The screen's checks are the criteria of `docs/22` §6.2; if one is missing, *Sign act…* is disabled and
  says which.
- **What stays `HELD` or `DEST_REJECTED`** appears so that it is on record, not to hide it. The default path
  is to fix it through a child run, as XP-301 did with `run_3`. Accepting it is the command `crucible
  accept-unloaded --project <p> --run <r> --decisions <file>` (method `rows.accept_unloaded`, event
  **`UNLOADED_ACCEPTED`**, one reason per row), with capability **`ACCEPT_UNLOADED`**, which requires
  **both** Supervisor and Release (H-184). It is no longer done with `review-rows`. Since H-250 it is
  refused until the sponsor's sign-off (role `sponsor_data_owner`) is attached; the accepted rows are
  `SPONSOR_DECLINED` and get a register entry.
- **External sign-offs (H-202).** QA and the sponsor's data manager sign outside the tool; their documents
  are attached as `external_signoffs[]` (reference, role, hash; event `EXTERNAL_SIGNOFF_ATTACHED`, capability
  `ATTACH_SIGNOFF`, Supervisor or Release) and become part of the act.
- **Withdraw my signature (H-176)** is possible **only before both signatures exist** (`APPROVAL_WITHDRAWN`,
  `docs/22` §7). The `CLOSED → OPEN` transition by withdrawal no longer exists.
- **The signed act is immutable (H-176).** After both signatures, a problem is handled by **Reopen
  project…**: a reason and re-authentication, signed by Supervisor or Release (capability `REOPEN_PROJECT`,
  event `PROJECT_REOPENED`, both signers notified, §20.2), then a corrective **child run** (§16), then a
  **new** act with `sequence: 2` and `supersedes: <hash of act 1>`, signed again by both. Act 1 stays valid
  as a historical record and is always viewable as signed.
- **Purge hold (H-176).** The former "correction window" survives only as a hold on purging B and the
  extract. Reopening after the hold is allowed only if the extract was retained; otherwise the new act
  declares what can no longer be verified. The loss register and the audit archive are never purged by
  `purge` (`docs/14` §4.1).

## 30. Screen — Purge in V (H-156)

Deleting in V is **irreversible**: Vault has no recycle bin for object records (confirmed:
<https://medical.veevavault.help/en/gr/33784/>; `docs/04` §5.8). The screen applies to
**`sink_vault_objects`** (H-240). For the EDC sinks CRUCIBLE does not delete casebook data: the public
sources used for this plan list no casebook delete operation for it (⚠️ unverified, `docs/23` §12), so a
correction is a corrective load or is done by the study team in Vault.

```
┌─ Purge in V · XP-301 · PRODUCTION · DOM\mlopez (Release, PURGE_DEST) ────────────────────────┐
│ Sink of the prod identity: sink_edc_migrator_package → purge not available                   │
│ Dry run (deletes nothing): 0 records in V match no row of B                                  │
│   run_1 wrote only to the test environment (ABANDONED) · run_2 and run_3 left no extra keys  │
│ Nothing to purge.                                                                            │
│ [Purge…] (disabled: the sink has no delete operation; nothing to purge)                      │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Always the dry run first**: the exact list, with its origin in the ledger (`project/ledger/<identity>/`,
  hash-chained segments, `docs/22` §3) and the children they would have in V.
- With `sink_vault_objects`: **type the vault name** (one click is not enough) and **two roles** (H-194):
  Release executes (`PURGE_DEST`) and **another identity** with the Supervisor role confirms the list
  (`crucible purge-dest confirm`, event `PURGE_CONFIRMED`). Both with re-authentication.
- The test environment is cleaned with `reset-test` (`PURGE_TEST`), without two roles (`docs/22` §3); how
  test casebooks are cleared with the Migrator path is ⚠️ unverified (`docs/04` §4.5.2).

## 31. Screen — My work (H-171)

```
┌─ My work · DOM\asanz · active role: Supervisor ────────────────────────────────────────┐
│ For me                                                          waiting since          │
│  ● Apply amendment (2 policies) · XP-301                       1 h 05 min     [open]   │
│  ● Review 37 pending rows (T5) · XP-301                        3 h 40 min     [open]   │
│  ● Decide loss-register entry 35 (312 queries) · XP-301    2 h 10 min     [open]       │
│  ● Sign-off 1 · XP-117 (template diff: 4 items)                1 d 2 h        [open]   │
│  ● Promote template generic_odm/cdash-core@4 (impact: 41)      5 h            [open]   │
│ What is waiting on others                                                              │
│  ○ Auditor DOM\rgil: 1 UNKNOWN arbitration (VS/b0/T1) · XP-301                         │
│  ○ Release DOM\mlopez: sign-off 2 · XP-301 (blocked: amendment + 37 rows + 1 entry)    │
└────────────────────────────────────────────────────────────────────────────────────────┘
```

- One tray **per role**: decisions, amendments, pending rows, loss-register entries, arbitrations,
  sign-offs, confirmations, the go/no-go, hypercare issues to triage, template promotions. If the account has
  several roles, one tab per role.
- Across the portfolio, each line names its study; the Portfolio screen (§36) shows the same items grouped by
  study.
- It is fed by the notification center (§20.2): what notifies is what appears here.

## 32. GxP inspection mode (H-170)

To attend an inspector: **read-only**, with no state-changing method available.

```
┌─ Inspection mode (read-only) · project prj_xp-301 ─────────────────────────────────────────────────────┐
│ Go to: [casebook XP301-029-0122 · WK12 · LB · LB[19] · LBDAT ] (crucible goto --remote-id)             │
│ V  LBDAT = 2024-12-01 · loaded by run_2 (L2) · read back ✓ · provenance Source ID LBLOC:LL-103797 ⚠    │
│ B  LB · key LBLOC:LL-103797 · tranche LB/LBLOC/b0/T3 · plan v4 · no interventions                      │
│ A  LBLOC!K3797 (record 3,797 of lbloc.xpt) · "01/12/2024" · P-017 = dmy                                │
│ Legacy audit trail: 4 records (created 2024-12-01 by site user, last changed 2025-01-07) [archive §39] │
│ Decisions that affect it: P-017 (sign-off 1, DOM\asanz) · sign-off 2 (DOM\mlopez)                      │
│ [View sign-off 1 as signed]  [View sign-off 2 as signed]  [View loss register]  [View close acts]      │
└────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Record view V → B → A**: from a Vault position (casebook, event, form, item group, item) to its row of B
  and its cell of A, with the decisions and sign-offs that affect it. It is the Inspector (§12) walked
  backwards.
- **The legacy audit trail joins in (H-228).** The inspector sees, next to the migrated value, the legacy
  audit records of the same source record through the join key index (§39): who changed the value before the
  migration and when. That is what the EMA guideline expects of migrated data (`docs/23` §11).
- **Sign-off as signed:** the sign-off screen is rebuilt from the `EVIDENCE_ACKNOWLEDGED` events (items and
  hashes) and the signature event; if a hash does not match, it is marked. *View close acts* lists every act
  of the project in `sequence` order, each with the act it supersedes (H-176).
- PHI follows the rules of §21.1.

---

## 33. Interface acceptance criteria (Phase 8)

| # | Criterion |
| --- | --- |
| U1 | Every policy shows the **differential** impact view before confirming |
| U2 | Sign-off 1 impossible without one confirmation per date column; sign-off 2 impossible without the judgments; in both, the engine rejects the signature (also from the CLI) if an `EVIDENCE_ACKNOWLEDGED` is missing (code 2) |
| U3 | No UI action has an effect without a corresponding audit event (test: compare events and actions) |
| U4 | A user without the capability who calls the method directly receives `exit_code = 7` |
| U5 | The editor preview matches the real GATE 3 result for the same 20 rows, including the `ERROR (AMBIGUOUS_FORMAT)` with both readings |
| U6 | Grid of 10⁷ rows with smooth scrolling (≥ 50 fps on the reference machine), and "Go to" reaches the last row of 10⁸ |
| U7 | Full mouse-free navigation in the decision queue, the sign-offs, the amendment and the row review; no decision is confirmed with a single key |
| U8 | WCAG 2.1 AA accessibility audit with no blocking failures, including the board map (letter as well as colour, and alternative table) and the remappable shortcuts |
| U9 | Closing the interface never stops a run; reopening it shows the run in progress with real-time notifications (named pipe `\\.\pipe\crucible` of the engine host, H-174); two clients from different accounts see the same thing at the same time |
| U10 | No notification text or UI log contains a cell value; copying from a screen with PHI leaves only hashes or addresses on the clipboard (test with canaries) |
| U11 | N GATE 3 decisions are applied with **one** `amend apply` (one `AMENDMENT_APPLIED` event) and no separate signature; only the tranches of those patterns are re-queued; sign-off 2 lists each amendment item (H-210b) |
| U12 | With a row in `pending_decision`, sign-off 2 cannot be signed; a batch decision on N rows produces **one** `ROWS_REVIEWED` event |
| U13 | The purge in V does not run without a dry run, the typed vault name and the confirmation of a second identity (`purge-dest confirm`, event `PURGE_CONFIRMED`, H-194) |
| U14 | Every action marked "reauth" in `docs/03` §12, and only those, asks for re-authentication, and the engine host verifies it (a client that skips the prompt is rejected, H-198); the inactivity lock hides all PHI |
| U15 | The hash of each `EVIDENCE_ACKNOWLEDGED` does not depend on the painted text: changing any UI wording leaves it unchanged (it is computed over the canonical data) |
| U16 | A new edit in the editor cancels the previous computation; no outdated figure is shown without a mark |
| U17 | Windows with PHI come out black in a screenshot |
| U18 | "My work" for each role lists exactly the open notifications for that role; the report includes the human waiting time |
| U19 | In inspection mode no state-changing method is available; the rebuilt sign-off matches the signed hashes |
| U20 | The close act cannot be signed if the sum of `final_row_status` of a **table→object pair** does not equal its rows (including `NOT_MAPPED`, H-193); it requires both signatures |
| U21 | Withdrawing a sign-off, abandoning a run and cancelling a job emit their event (`APPROVAL_WITHDRAWN`, `RUN_ABANDONED`, `JOB_CANCELLED`) and check the capability in the engine |
| U22 | The figures of every mockup in this document are those of the case in §0.3 (documentation review) |
| U23 | **Cutover (H-186, H-189).** GATE 5 does not start without a GO recorded on the Cutover screen after sign-off 2, by Release (`APPROVE_CUTOVER`); the decision emits `GO_NO_GO_RECORDED` and writes `crucible.cutover.v1` with the freeze reference, the source fingerprint check, the scope (`full`/`delta`), the window against the measured throughput, the rollback criteria and the communications log; a window that overlaps a declared Vault General Release week or the weekend after shows a warning |
| U24 | **Close act (H-176, H-184).** After both signatures, *withdraw* is not available and the act cannot change; *Reopen project…* requires a reason and re-authentication, emits `PROJECT_REOPENED` and notifies both signers; the next act carries `sequence: 2` and `supersedes` = the hash of act 1, which stays viewable as signed; accepting unloaded rows needs both Supervisor and Release and emits `UNLOADED_ACCEPTED` |
| U25 | **Sign-off 2 (H-210a, H-202, H-209, H-192).** It shows the exact set of sealed tranche manifests with its Merkle root, each amendment item with its own checkbox and the attached `external_signoffs[]` (including the UAT sampling plan); it cannot be signed with any pattern `OPEN` |
| U26 | **Load and history (H-213, H-180).** The Load screen shows `LOADED_UNCHANGED` separately from created and updated and checks `rows of B = sent + held + not_resent`; the run history shows `SUPERSEDED` runs with a link to the child run that superseded them |
| U27 | **Sign-off 1 (H-212; `sink_vault_objects` only, H-240).** It shows `migration_mode` and `no_triggers` per object; turning `no_triggers` on for an object adds a judgment that must be acknowledged before signing |
| U28 | **Hypercare (H-209).** An issue resolves to its V record (`remote_id`) and to the V → B → A trace; opening a child run from a closed project first requires `PROJECT_REOPENED`; after the purge hold, reopening is offered only if the extract was retained |
| U29 | **UI data outside the data root (H-199, H-211).** WebView2 user data and UI logs are written only under the user's profile (test: with the data-root ACL in place, the UI process writes no file there); viewing a range of cells in one session produces one coalesced `CELL_VALUE_VIEWED` event |
| U30 | **Reference case (H-222).** Every mockup uses study XP-301 and the figures of §0.3; none uses the retired case of rounds 1–4 (its table and object names are listed once in `docs/19`, H-248); the per-pair sums of §0.3.5 and §29 equal the rows of each pair, and the item-value, query, audit-record and join-index sums of §0.3 hold (documentation review, script) |
| U31 | **Template diff at sign-off 1 (H-227).** Sign-off 1 lists the columns taken unchanged from the pinned mapping template apart from the template diff, and only the diff, the date confirmations, the columns without target and the policies are judgments; a plan that would add an item, form or codelist value to the design cannot be signed (H-226) |
| U32 | **Loss register (H-228).** Sign-off 2 cannot be signed with an undecided loss-register entry or a `NOT_MAPPED` row; each entry is acknowledged one by one; signing emits `LOSS_REGISTER_SIGNED` with the register hash; a new entry after sign-off 2 invalidates it (`APPROVAL_INVALIDATED`) |
| U33 | **Readback and rule effects (H-229, H-230).** The Load and readback screen compares every loaded item value with B by structural key and shows counts per hierarchy level and attribute counts; a post-load difference is either a migration difference (`READBACK_MISMATCH`) or a `RULE_EFFECT` matched to the SDS rule list or flagged; GATE 5.5 cannot be recorded while a rule effect is flagged and unreviewed |
| U34 | **Sinks (H-223, H-240).** With `sink_edc_migrator_package` the screen writes packages and never shows a "send" action; each package shows its manifest hash and the loader budget (loads and volume per study, file size < 4 GB); with `sink_edc_api` no call exceeds the public per-call limits; text that is vendor-specific and unverified carries `⚠` |
| U35 | **Portfolio (H-232, H-233).** The Portfolio screen shows by default only studies with an open exception, a due sign-off or an SLA risk; its counts per state sum to the number of studies; starting a run is refused when the capacity scheduler has no free slot, and one study never has two active runs; a failure in one study does not stop another (`docs/24` §11) |
| U36 | **Green-lane batch sign-off (H-233, H-234).** A study with any open exception, intervention, amendment item or undecided loss-register entry cannot enter a batch; a batch of N studies produces N sign-off 2 signatures, each over its own study's evidence and loss register, plus one `BATCH_SIGNOFF_SESSION` event; the signer must be a different identity from each study's sign-off 1 signer |
| U38 | **Design change (H-249).** No screen except Design change (§41) can propose a new item, form or code. A proposal cannot be submitted for a column whose triage is not `CLINICAL`, and it shows the triage proof and the five closest items with their rejection reasons. Each item is reviewed alone, with re-authentication, by a Supervisor who is not the proposer; there is no "approve all". A rejection without a destination is refused. Export is disabled until every item is decided and the sponsor's sign-off is attached. After the design sink applies the change, the verification shows `EXACT` or lists every missing, unexpected and altered element; only `EXACT` re-baselines. Above `max_new_items_per_study` the study shows `BLOCKED` with `DESIGN_GAP_TOO_LARGE`. Sign-off 1 is disabled while a change is pending and sign-off 2 while a `NEW_ITEM` is unapplied or a sponsor decision is pending. The Exclusion register (§38) offers no "accept as a loss" for source data |
| U37 | **Templates and archive (H-227, H-228).** Promoting a mapping template requires `PROMOTE_TEMPLATE`, shows the impact on every study that pins it and emits `TEMPLATE_PROMOTED`; no pinned study changes silently. The Legacy audit archive viewer finds the legacy audit records of a migrated value from its Vault position and back through the join key index, shows values only with `READ_PHI`, and its counts match the archive manifest |

---

## 34. Screen — Cutover (H-186, H-189, H-231)

The cutover is the step between sign-off 2 and the production load. It records the site data-entry freeze,
the final extract, the load scope, the **go/no-go** decision and everything needed to defend it later. The
runbook is `docs/22` §9; this screen is its interface. For a live study it runs **per study inside a
portfolio wave** (H-231; `docs/24` §8). It follows the vendor's published practice (bulk load early, delta
at cutover, avoid the weekend after a General Release, block non-admin users during the load:
<https://limited.veevavault.dev/migrations/references/migration-best-practices/>).

```
┌─ Cutover · XP-301 · wave 3 · run_2 · prod · sink_edc_migrator_package · DOM\mlopez (Release, APPROVE_CUTOVER) ──┐
│ SOURCE                                                                                                          │
│  ✓ Site data-entry freeze: CC-2026-109 · 48 of 48 sites · declared by DOM\jbolado ·                             │
│    frozen since 2026-12-01 18:00 (UTC+01:00)                                                                    │
│  ✓ Final extract b3:9f2a41c07e1d… taken after the freeze · source fingerprint matches (2026-12-07 19:40)        │
│ LOAD SCOPE                                                                                                      │
│  (•) full: 1,279,000 rows of B in 3 loads + 4,788 did-not-occur events + 9,558 queries +                        │
│      149,961 attribute rows (first load of this idempotency domain)                                             │
│  ( ) delta over a final extract: only ADDED + CHANGED keys · UNCHANGED = not_resent · REMOVED per docs/22 §4.4  │
│ WINDOW                                                                                                          │
│  2026-12-12 08:00 → 2026-12-13 20:00 (UTC+01:00) · 36 h                                                         │
│  Measured in the full rehearsal: L1 0 h 40 + L2 3 h 10 + L3 0 h 50 + readback 2 h 20 = 7 h 00 min               │
│  Plus the vendor's load operation hand-over per load (declared): 3 × 2 h = 6 h · total 13 h 00 min              │
│  Margin: 23 h 00 min ✓ · loader budget after this cutover: 3 of 7 loads, 0.24 of 100 GB                         │
│  Calendar: no Vault General Release in the window or the weekend after (declared by the study team) ✓           │
│ CHECKLIST                                                                                                       │
│  ✓ sign-off 2 signed (signed set b3:6e2c90d4a17f…) · loss register signed   ✓ backup taken (BACKUP_TAKEN)       │
│  ✓ no pending reboot · Windows Update deferred for the window   ✓ design in prod = casebook version 1           │
│  [✓] ▸ Access control during the load (site users blocked), declared by the study team                          │
│  [✓] ▸ Rollback criteria reviewed (below)                                                                       │
│  [ ] ▸ Communications sent: 2 of 3 (log below)                                                                  │
│ ROLLBACK CRITERIA (declared for this cutover)                                                                   │
│  Pause if: a load reports failed > 0.1 % of its rows · readback shows a migration difference ·                  │
│  source fingerprint mismatch                                                                                    │
│  No rollback by deletion: correction = corrective child run (as run_3 did) or by the study team in Vault        │
│ COMMUNICATIONS LOG                                                       [+ add entry]                          │
│  2026-12-05 10:00 sites: freeze notice · 2026-12-07 18:30 vendor load operation: window confirmed               │
│ DECISION  [GO…]  [NO-GO…]  reason [                           ]   (GO_NO_GO_RECORDED · crucible.cutover.v1)     │
│           (disabled: 1 checklist item missing)                                                                  │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Site data-entry freeze and fingerprint (H-187, H-231).** The freeze declared in the extract
  (`source_freeze_ref`, §3) is shown with who declared it, when, and how many sites confirmed it. The
  screen shows the latest **source fingerprint** check (row counts per dataset and, where the source allows
  it, a max update stamp or checksum; read-only method `source.fingerprint`, event
  `SOURCE_FINGERPRINT_CHECKED`). GATE 5.1 repeats it; a mismatch stops the load with `EXTRACT_MISMATCH` and
  points to a new extract plus a delta run.
- **Load scope (H-186).** `full` sends every row of B. `delta` (`crucible run new … --scope delta` over a
  final extract) sends only the `ADDED` and `CHANGED` keys of the extract diff; `UNCHANGED` keys count as
  *not_resent* (H-181) and `REMOVED` keys follow `docs/22` §4.4. Snapshot semantics do not change. In the
  case the scope is `full` (§0.3); in a bulk-then-delta migration the bulk run is loaded earlier and the
  cutover run is the delta. With the package sink every delta consumes one of the 7 loads per study, and
  the screen shows what remains.
- **Window versus measured throughput (H-185).** The ETA comes from the **full rehearsal** (`k = 1`) in the
  study's test environment, which measures each load and the readback. With the package sink the vendor's
  load operation runs each package: its hand-over time is declared, not measured, and the screen shows it
  apart.
- **Calendar check (H-189, H-203).** The study team declares the Vault release dates; a window that falls
  in a General Release week or the weekend after shows a warning in amber, and the GO dialog repeats it.
- **Access control during the load** is declared by the study team and applied **outside CRUCIBLE**; the
  screen only records the declaration.
- **Rollback criteria.** CRUCIBLE does not delete casebook data (§30), so rollback means *pause and correct
  forward*: the criteria say when to stop writing the next package (§14), and corrections go through a
  child run.
- **Communications log.** Free-text entries with time and audience (no PHI, §21.1); they go into the cutover
  record.
- **Decision (H-189).** *GO…* and *NO-GO…* ask for a reason and are recorded with event
  **`GO_NO_GO_RECORDED`** and artifact **`crucible.cutover.v1`** (capability **`APPROVE_CUTOVER`**, Release,
  only after sign-off 2). The checklist judgments are `EVIDENCE_ACKNOWLEDGED` events, as in the sign-offs.
  GATE 5 starts only after a GO (`docs/04` GATE 5, `docs/22` §9). A NO-GO leaves the run waiting; a new
  window needs a new decision. The study's portfolio state moves to `CUTOVER` with the GO (§36).

**Acceptance:** U23.

## 35. Screen — Hypercare (H-209)

After go-live, issues reported by the sponsor or the sites are taken in, traced and triaged **during the
purge hold** (§29), while B and the extract are still kept. The flow is: issue → Vault position → triage →
child run when it is a migration defect.

```
┌─ Hypercare · prj_xp-301 · CLOSED (act 1) · purge hold until 2027-01-07 · DOM\asanz (Supervisor) ────────────────────┐
│ Issue      Reported  V position                       Trace V → B → A                         Triage               │
│ INC-4471   12-15    XP301-029-0122 · WK12 · LB[19] ·    LBLOC!K3797 "01/12/2024" · P-017 = dmy   no defect: source │
│                      LBDAT = 2024-12-01               · event date 2024-12-01                  and archive agree ✓ │
│ INC-4475   12-16     XP301-015-0016 · SCR · DM · AGE = 77   not loaded: set by rule R01 ·     no migration defect  │
│                                                       legacy AGE 78 (loss register entry 5)    (rule effect, one   │
│                                                                                                of the 12 listed)   │
│ INC-4478   12-17     — (not in V)               legacy form-level query on XP301-001-0004 ·    no defect: accepted │
│                                                       loss register entry 35 · in the archive  loss; site may      │
│                                                                                               re-raise it in Vault │
│ [+ New issue…]  external reference · description (no PHI) · Vault position or address                              │
│ A migration defect would open: [Reopen project…] (REOPEN_PROJECT, reason + reauth), then                           │
│   crucible run new --project prj_xp-301 --extract b3:9f2a41c07e1d… --parent-run run_3                              │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Intake.** An issue is entered with its external reference (the client's ticket) and a description
  without PHI. It is resolved to a Vault position with `crucible goto --remote-id` (as in inspection mode,
  §32), or to an address when the record never reached V (skipped, rejected or held rows, or a loss-register
  entry).
- **Trace.** The V → B → A trace with the decisions and sign-offs that affect the record (§32), its
  `final_row_status` in the act, its legacy audit trail (§39) and, if it was not carried, its loss-register
  entry (§38).
- **Triage** (Supervisor) classifies the issue: no defect (with the evidence that explains it), a rule effect
  of the design, data defect to correct, or a destination-side matter outside CRUCIBLE. The classes for data
  defects are those of `docs/03` §8.
- **Child run.** A correction is a corrective child run (§16) that carries the parent's interventions and row
  decisions (`docs/22` §2.3) and, on a closed project, needs **Reopen project** first (§29, H-176). Its GATE
  5.5 feeds a new close act (`sequence: 2`, `supersedes` act 1). A child run started from hypercare usually
  sends only a handful of records: the rest are *not_resent* (H-181). With the package sink it consumes one
  more load of the study's budget.
- **After the purge hold.** The screen stays readable. Reopening is offered only if the extract was retained;
  otherwise the new act declares what can no longer be verified (H-176).
- **Business UAT** happens before go-live: its sampling plan and sign-off are attached to sign-off 2 as an
  external sign-off (§11, H-209).

**Acceptance:** U28.

---

## 36. Screen — Portfolio (H-232, H-233)

The portfolio is the migration factory (`docs/24`): each study is a project, the engine host runs several in
parallel under a **capacity scheduler**, and the operator sees **only what needs a human**. The screen is a
client of the same engine host (§22); it has no state of its own.

```
┌─ Portfolio · 170 studies · engine host CRUCIBLE-01 · DOM\jbolado (Operator, PORTFOLIO_ADMIN) · 2026-12-07 09:30 ────────┐
│ STATES  INTAKE 88 · PROFILED 21 · MAPPED 14 · SIGNED_OFF_1 9 · REHEARSED 6 · SIGNED_OFF_2 3 · CUTOVER 2 ·               │
│         RECONCILED 4 · CLOSED 18 · BLOCKED 5                                            [all studies ▸]                 │
│ CAPACITY  runs 6/6 · CPU 61 % · memory 54 % · disk 3.1 TB free · API budget (test vault) 38 % used ·                    │
│           next free slot: ≈ 40 min (IN-044 readback)                                                                    │
│ ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────     │
│ EXCEPTIONS (9) — only what needs a human                                        filter: [all roles ▾] [SLA risk ▾]      │
│  Study   State          Needs                                              Who                  Waiting   SLA           │
│  RV-208  BLOCKED        GATE 2 · CODELIST_CODE_UNKNOWN pattern (212 values) Supervisor          2 d 4 h   ⚠ at risk     │
│  IN-207  BLOCKED        sign-off 2 waits for external QA sign-off (H-234)   QA (external)       3 d 1 h   ⚠ at risk     │
│  IN-044  BLOCKED        GATE 5.5 · 14 migration differences                 Supervisor          6 h       ✓             │
│  RV-131  BLOCKED        loader budget: 7 of 7 loads used; delta needs one   Operator + vendor   1 d       ✓             │
│  GC-019  BLOCKED        GATE 1 · EXTRACT_ABORTED (truncated cm.csv)          Operator            3 h       ✓            │
│  XP-117  MAPPED         sign-off 1 due · template diff 4 items              Supervisor          1 d 2 h   ✓             │
│  RV-150  MAPPED         sign-off 1 due · template diff 11 items             Supervisor          5 h       ✓             │
│  XP-301  REHEARSED      sign-off 2 due · not green lane (2 interventions,   Release             4 h       ✓ wave 3      │
│                         amendment)                                                                                      │
│  IN-160  REHEARSED      sign-off 2 due · not green lane (1 arbitration)     Release             2 h       ✓             │
│ GREEN LANE (3)  XP-302 · RV-118 · IN-212 — sign-off 2 due, zero open exceptions      [Open batch sign-off ▸ §40]        │
│ QUEUE (next to start)  1. RV-162 (priority 1, PROFILED) · 2. XP-305 (2, INTAKE) · 3. IN-219 (2, INTAKE)  [reorder…]     │
│ Running without exceptions: 4 studies (GATE 3: 2 · GATE 4.5: 2)                              [show]                     │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Exceptions only (H-233).** The default view lists a study only when it needs a human: a blocked gate, an
  open pattern, a sign-off due, a failed reconciliation, an external sign-off missing, or an **SLA risk**.
  Everything inside tolerance runs without asking and is one click away ("all studies", "running without
  exceptions"). The list is the union of the "My work" trays of every role (§31), grouped by study.
- **States (H-232).** The study state machine is `INTAKE → PROFILED → MAPPED → SIGNED_OFF_1 → REHEARSED →
  SIGNED_OFF_2 → CUTOVER → RECONCILED → CLOSED`, with `BLOCKED` (`docs/24` §2). A state change is a
  `STUDY_STATE_CHANGED` event, derived from the study's gates and sign-offs; nobody sets it by hand. The
  counts per state always sum to the number of studies.
- **Capacity scheduler (H-232).** The host runs several projects in parallel, limited by CPU, memory, disk,
  the API budget of each vault and the vendor loader's per-study limits (`docs/24` §3). **One active run per
  project** stays the rule. When no slot is free, the next study waits in the queue; the screen says when a
  slot is expected to free up.
- **Queue and priorities.** The Operator orders the queue (`PORTFOLIO_ADMIN`): priority and readiness
  (`STUDY_ENQUEUED` when a study enters it). Reordering never starts or stops a run by itself.
- **SLA risk (H-235).** Each study has a target date (its wave's cutover). The risk is computed from the
  **measured** lead time per stage (portfolio report, `docs/24` §9), not from a promise; "at risk" means the
  remaining measured lead time exceeds the time left.
- **Failure isolation (`docs/24` §11).** A failure in one study (`GC-019`) blocks only that study.
- **Segregation of duties (H-234).** The screen shows, per study, who is the second named identity for its
  sign-offs; a study whose only signer is the operator is itself an exception.

**Acceptance:** U35.

---

## 37. Screen — Template library (H-227)

Mapping templates are versioned and promoted like rulepacks: one library per source profile and standard
form set (`docs/24` §4; artifact `crucible.mapping_template.v1`, `docs/20` §11.3). A new study's mapping is
proposed from its template first.

```
┌─ Template library · DOM\asanz (Supervisor, PROMOTE_TEMPLATE) ──────────────────────────────────────────────────┐
│ Template                    Version  State      Studies pinned  Forms                           Promoted by   │
│ rave/cdash-core             @3       APPROVED   77              DM VS LB AE CM EX MH DS         DOM\asanz     │
│ inform/cdash-core           @2       APPROVED   38              DM VS LB AE CM EX MH DS         DOM\asanz     │
│ generic_odm/cdash-core      @3       APPROVED   41 (XP-301)     DM VS LB AE CM EX MH DS         DOM\asanz     │
│                             @4       DRAFT      —               + LB ∪ LBLOC union              DOM\jbolado   │
│ generic_csv/cdash-core      @1       APPROVED   14              DM VS LB AE CM                  DOM\asanz     │
│ ────────────────────────────────────────────────────────────────────────────────────────────────────────────  │
│ DIFF generic_odm/cdash-core @3 → @4                                                                           │
│  + union LB ∪ LBLOC → LB (union_tag) · LBLOC columns D–L → structural key event + 7 items (from XP-301)       │
│  ~ codelist map AE.AEOUT: + label "Recovering" → code RECOVERING                                              │
│  Evidence: plans of XP-301 (plan v4 b3:2b8e4f17c3a9…) and XP-302                                              │
│ IMPACT on the 41 studies that pin @3 (impact matrix, docs/22 §5)                                              │
│  22  INTAKE / PROFILED          re-proposed from @4 automatically                                             │
│   7  MAPPED                     draft diff to review (no sign-off yet)                                        │
│   6  SIGNED_OFF_1 … CUTOVER     stay pinned to @3 · adopting @4 would invalidate sign-off 1                   │
│   6  RECONCILED / CLOSED        not affected                                                                  │
│ [Promote @4…]  (PROMOTE_TEMPLATE · event TEMPLATE_PROMOTED)                                                   │
└───────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Template first (H-227).** GATE 2 proposes the mapping from the pinned template, then scoring for what
  the template does not cover (`docs/04` §2.17.2). Sign-off 1 reviews the **diff against the template**
  (§8, U31).
- **Promotion.** An Operator drafts a version (`PLAN_PROPOSE`); a Supervisor promotes it
  (`PROMOTE_TEMPLATE`, event `TEMPLATE_PROMOTED`). The draft shows its diff and the plans it was learnt from.
- **Impact on every study that uses it (H-227).** A promotion re-evaluates every study that pins the
  template and shows the impact matrix before confirming. **No pinned study changes silently** (`docs/24`
  §4): studies past sign-off 1 stay pinned unless their Operator re-proposes, which needs sign-off 1 of the
  diff again.
- **No PHI.** A template holds controlled terms of the design and matching hints, never a value seen in a
  study (`docs/20` §11.3).
- Vendor-specific layouts behind `rave` and `inform` are ⚠️ unverified (no access) and are configuration of
  the profile (H-224).

**Acceptance:** U37.

---

## 38. Screen — Exclusion register (loss and exclusion register, H-228, H-249)

Everything from the source that does **not** reach Vault as data, entry by entry, with **why it is not a
loss of information**, where it is kept and who decided it. The register (`crucible.loss_register.v1`,
`docs/20` §11.1; content in `docs/23` §7) is mandatory for every study with an EDC sink, even when empty.
Since H-249 and H-250 it holds **no clinical data accepted as a loss**: source data is here only as
`NO_INFORMATION` (with the proof of its triage class `EMPTY`, `REDUNDANT` or `TECHNICAL`) or
`SPONSOR_DECLINED` (with the sponsor's signed decision); clinical data with no item goes to a design change
(§41). Entries are drafted by GATE 2, decided or acknowledged by the Supervisor, and **signed with sign-off
2** (`docs/07` §10).

```
┌─ Exclusion register · XP-301 · run_2 · draft · DOM\asanz (Supervisor, DECIDE) ──────────────────────────────────────────────────┐
│ #     Category          Class / reason          Scope                               Count              Kept in   Decision       │
│ 1–34  data_item         NO_INFORMATION          34 source columns, one entry each   3,125,832 cells    archive   ✓ 34 proofs    │
│         EMPTY 4         AE and CM: EVENTOID, EVENTSEQ (empty on every row of a log form)                                        │
│         REDUNDANT 23    STUDYID ×7 · FORMOID ×6 · IGOID ×6 · SV.FORMSEQ, SV.IGSEQ · LBLOC.IGSEQ · DM.AGE                        │
│         TECHNICAL 7     RECORDID ×6 · LB.ACCSNUM (generic_odm closed list)                                                      │
│   5   data_item         REDUNDANT               DM.AGE (set by rule R01)            6,000 values       archive   ✓ proof        │
│                                                 f = age at SCR from BRTHDAT · 6,000/6,000 rows, 0 counter-examples · b3:2a7c…   │
│ 35    query             QUERY_NOT_TRANSFERABLE  form-level legacy queries           312 queries        archive   [ decide… ]    │
│ 36    audit_trail       —                       odm.xml AuditRecord                 2,904,118 records  archive   ✓ policy H-228 │
│ 37    signature         —                       original signers and dates          171,350 signatures archive + ✓ policy H-228 │
│                                                 (ESIG carried per casebook: 5,940)                     evidence                 │
│ 38    query_authorship  —                       authors of the carried queries      9,558 queries      archive   ✓ policy       │
│ Totals: 38 entries · NO_INFORMATION 34 (EMPTY 4 · REDUNDANT 23 · TECHNICAL 7) · SPONSOR_DECLINED 0 · query 1 ·                  │
│         audit_trail 1 · signature 1 · query_authorship 1                                                                        │
│ Not here, carried: DM.ETHNIC_OTHER_TEXT → DM.ETHOTH (design change DC-C-01, §41) · 37 orphan LBLOC (35 UNS + 2 CORRECT)         │
│ Balance with the coverage matrix: every dropped column has exactly one entry ✓ · 0 skipped rows                                 │
│ Archive manifest b3:a51c7e09d3f2… · join index unjoined (pre-load): 0 ✓                                                         │
│ Signed with sign-off 2 (LOSS_REGISTER_SIGNED): not yet · 1 entry undecided                                                      │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Decision of an entry (opened with *decide…*):

```
┌─ Decide entry 35 · QUERY_NOT_TRANSFERABLE · 312 form-level queries · XP-301 ──────────────┐
│ Why it cannot be carried: the target accepts event- and item-level queries only           │
│ By form: VS 112 · SV 110 · AE 32 · CM 30 · LBLOC 15 · DM 13 (= 312)                       │
│ By status: Closed 269 · Answered 20 · Open 23 (= 312)                                     │
│ The 43 not closed: listed by subject and form [list] (no query text shown here)           │
│ Kept in: archive queries.parquet (b3:9e2b…) · re-joinable by form position ✓              │
│ Action: ACCEPT (non-data item) · reason [REGULATORY ▾]                                    │
│ Text: [Form-level queries cannot be carried; kept in the certified archive; the 43 not   ]│
│       [closed are handed to the study team to re-raise at item level in Vault           ] │
│ Alternatives (not decided here): none for form-level queries                              │
│ [Record decision…]  (asks for re-authentication · override with evidence_hash)            │
└───────────────────────────────────────────────────────────────────────────────────────────┘
```

- **What becomes an entry** (`docs/07` §10.1): a source column or dataset proven `NO_INFORMATION`, a
  clinical column, dataset or codelist value the sponsor declined (`SPONSOR_DECLINED`), queries that cannot
  be carried, the legacy audit trail (always one entry), the original signer and date of signatures,
  attributes the sink cannot set (H-249, H-250).
- **Classes, not opinions (H-249).** A `NO_INFORMATION` entry shows its triage class and its proof: for
  `EMPTY` the count of null, empty or whitespace cells (= all rows); for `REDUNDANT` the declared function,
  the mapped columns it reads, rows checked and counter-examples (always 0); for `TECHNICAL` the entry of
  the source profile's closed list. The Supervisor acknowledges the proof; *Reclassify as clinical* is the
  only reclassification offered, and it sends the column to the triage's exhaustive search and the Design
  change screen (§41). There is no "accept as a loss" action for source data.
- **`SPONSOR_DECLINED` entries** show the rejected design change (§41) and the sponsor's external sign-off
  (reference, role `sponsor_data_owner`, document hash). Without that sign-off the entry stays pending and
  blocks sign-off 2.
- **Non-data items** (queries, signatures, audit trail, attributes) are decided as before: an override with
  action `ACCEPT`, a reason code and a reason text bound to its `evidence_hash` (`DECIDE`, Supervisor;
  re-authentication as `docs/03` §12 lists for `DECIDE`). Entries that come from a fixed policy (H-228) show
  their origin and need no separate decision. See `docs/11` §3.7.
- **No "Request design change…" here (H-249, replaces H-241).** The earlier action recorded a request as the
  entry's decision and kept the data out of the load. A clinical column is never an entry: its design change
  is proposed, reviewed and applied in §41, and the column is carried.
- **The text field warns** against writing cell values; the register carries no values, only addresses,
  counts and digests (`docs/20` §11.1). Values stay in the archive (§39), visible only with `READ_PHI`.
- **Signed at sign-off 2.** Each entry is acknowledged at sign-off 2 (§11); signing emits
  `LOSS_REGISTER_SIGNED`. An entry without a decision disables sign-off 2. A new entry after sign-off 2
  invalidates it.
- The register is listed in full in the report and the close act (§15, §29), and is never purged.

**Acceptance:** U32.

---

## 39. Screen — Legacy audit archive viewer (H-228)

The legacy audit trail, signatures, queries and annotations are kept as a **certified dynamic archive**
(`crucible.audit_archive.v1`, `docs/20` §11.2), not replayed into Vault. This screen makes the archive and
the migrated data **re-joinable** in both directions through the join key index (EMA guideline §6.10 and
§6.12; FDA Q&A Q5 and Q8; `docs/23` §6, §11).

```
┌─ Legacy audit archive · XP-301 · manifest b3:a51c7e09d3f2… (post_load, completed by run_3) · DOM\rgil (Auditor) ──────┐
│ Counts: 2,904,118 audit records · 171,350 signatures · 9,870 queries · source ODM 1.3.2 (bytes kept unchanged)        │
│   per dataset: DM 130,996 · SV 172,817 · VS 1,466,163 · LB 0 · LBLOC 201,177 · AE 417,055 · CM 515,910                │
│ Join key index: 1,283,788 source records · 1,283,788 joined to a Vault position · 0 unjoined (H-250)                  │
│ Verified by verifier-py: counts recomputed from the ODM file ✓ · manifest signature ✓                                 │
│ ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────     │
│ Find: (•) Vault position [XP301-012-0044 · BL · VS[1] · VSORRES_WEIGHT] ( ) source record ( ) address ( ) loss entry   │
│ Source record: VS · VS-0014967 · VS!T14967 · structural key 012 · XP301-012-0044 · BL[1] · BL · VS[1] · VS[1]        │
│ Vault: casebook XP301-012-0044 · BL · VS · VSORRES_WEIGHT = 60.4 kg · loaded by run_2 (L1) · read back ✓ [hide values]│
│ LEGACY AUDIT TRAIL (3 records)                                                                                        │
│   2025-03-15 09:23 (UTC−05:00)  site012.crc2   created  WEIGHT  "60.2"                                                │
│   2025-03-15 09:24              site012.crc2   created  WEIGHTU "kg"                                                  │
│   2025-03-24 12:40              site012.crc1   changed  WEIGHT  "60.2" → "60.4"   reason: "Source document updated"   │
│ SIGNATURE: form VS signed 2025-11-02 by site012.pi (form-level; ESIG carried per casebook; original kept here)        │
│ QUERIES: 0 on this item                                                                                               │
│ [Export certified copy of this record (no PHI outside the data root)]   [Open in inspector §12]                       │
└───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Both directions.** From a Vault position to the legacy audit trail of its source record, and from a
  source record id, an address or a loss-register entry to the Vault position (or to "not carried", with its
  entry). The join is by the structural key and the idempotency key (`docs/20` §11.2).
- **Counts first.** The header shows the manifest's counts and that `verifier-py` recomputed them
  independently; the screen never shows a count it did not verify.
- **PHI.** Values, user ids and query texts are visible only with `READ_PHI`, follow §21.1 and are logged as
  `CELL_VALUE_VIEWED` (coalesced, H-211). The archive is encrypted at rest and never purged by `purge`
  (`docs/14` §4.1).
- **Certified copy.** Whether the archive satisfies a sponsor's definition of a certified copy is the
  sponsor's decision, recorded as an external sign-off (H-202; `docs/20` §11.2). The screen shows that
  sign-off when it exists.
- **Not replayed (H-228).** The public documentation says that pre-migration audit trail is not migrated;
  the screen says so in its help text and never offers to "push" audit records to Vault.

**Acceptance:** U37.

---

## 40. Screen — Green-lane batch sign-off (H-233, H-234)

One signer can approve **several studies in one session** only if each study has **zero open exceptions**.
The session still produces **one sign-off 2 signature per study, over that study's own evidence**
(`docs/24` §6). It saves the navigation, not the judgment.

```
┌─ Green-lane batch sign-off · DOM\mlopez · acting as Release (APPROVE_GATE4) · session 2026-12-07 10:05 ─────────────────┐
│ ELIGIBLE (zero open exceptions)                                                                                         │
│  [■] XP-302  generic_odm  rehearsal: 0 migration differences · rule effects 2,941 (all matched) · loss register 5       │
│              entries (template + policy) · 0 interventions · 0 amendments · sign-off 1 by DOM\asanz ✓       [review ▸]  │
│  [■] RV-118  rave         rehearsal: 0 differences · rule effects 1,207 (all matched) · loss register 4 entries ·       │
│              0 interventions · 0 amendments · sign-off 1 by DOM\asanz ✓                                      [review ▸] │
│  [■] IN-212  inform       rehearsal: 0 differences · rule effects 3,310 (all matched) · loss register 6 entries ·       │
│              0 interventions · 0 amendments · sign-off 1 by DOM\asanz · external QA ✓                        [review ▸] │
│ NOT ELIGIBLE (full sign-off 2, §11)                                                                                     │
│  XP-301  2 manual interventions · 1 amendment (2 policies) · 3 rule effects reviewed by hand                            │
│  IN-160  1 arbitration (UNKNOWN → INTERPRETER_BUG)                                                                      │
│ ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────     │
│ Per study, before it can be signed: open [review ▸] → acknowledge its loss register and its checks (EVIDENCE_ACKNOWLEDGED) │
│ Reviewed: XP-302 ✓ · RV-118 ✓ · IN-212 [ ]                                                                              │
│ [Sign 3 studies…]  → 3 signatures (approve.gate4 per study) + BATCH_SIGNOFF_SESSION                                     │
│                     (disabled: IN-212 not reviewed)                                                                     │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Eligibility (H-233; `docs/24` §6).** A study enters the green lane only with zero open exceptions: no
  open pattern, no pending row, no unresolved arbitration, no manual intervention or amendment item to judge,
  no undecided loss-register entry, no migration difference, no unreviewed rule effect, and all external
  sign-offs attached. The engine computes eligibility; the screen shows why a study is not eligible.
- **One signature per study.** Signing produces, for each selected study, the same `approve.gate4` as §11,
  with its own fixed text, its own chain anchor and its own `LOSS_REGISTER_SIGNED`; the session adds one
  `BATCH_SIGNOFF_SESSION` event that lists the studies and their signature events. Re-authentication
  follows `docs/03` §12 for `APPROVE_GATE4`.
- **Each study is still reviewed.** *Review ▸* opens the study's sign-off 2 in compact form; its checks and
  loss-register entries are acknowledged one by one, as in §11. A batch cannot be signed until every study
  in it is reviewed.
- **Segregation of duties (H-234).** The batch signer must be a different identity from each study's
  sign-off 1 signer; a study whose external sign-off is required and missing is not eligible.
- **No eligibility after the fact.** If a study gains an exception during the session (a new rehearsal
  result, an intervention), it leaves the batch before signing and the screen says why.

**Acceptance:** U36.

---

## 41. Screen — Design change (H-249)

The only place where a new item, a new form or a new codelist code is **proposed**, **reviewed** and
**followed until it is applied** (`docs/23` §3.3–§3.6; `docs/04` §2.17.5). It opens from sign-off 1 (§8),
the Contract screen (§17), the Decision queue (*Propose codelist extension…*, §10) and the Exclusion
register (*Reclassify as clinical*, §38). One design change per source dataset (`crucible.design_change.v1`,
`docs/20` §11.7).

```
┌─ Design change DC-C-01 · XP-301 · DM · base casebook version 1 b3:c01d5e8a3f92… · DOM\asanz (Supervisor) ┐
│ Proposed by DOM\jbolado (Operator) · DESIGN_CHANGE_PROPOSED · gap 1 of max 10 (max_new_items_per_study) │
│ ITEM 1 of 1 ─ DM.ETHNIC_OTHER_TEXT (R ETHOTH) → new item                                                │
│  Triage: CLINICAL on 6,000/6,000 rows · EMPTY no (214 non-empty) · REDUNDANT no (no declared function   │
│          holds) · TECHNICAL no (not in the generic_odm list) · proof b3:…                               │
│  Search: 75 items of 8 forms scored · map_enum, concat, to_json tried · 5 closest:                      │
│     DM.ETHNIC   codelist (free text does not resolve to a code)                                         │
│     DM.RACE     codelist                                                                                │
│     MH.MHTERM   form (subject-level datum, not a medical history record)                                │
│     AE.AETERM   form · CM.CMTRT form                                                                    │
│  Values (READ_PHI): 214 non-empty · subjects 214 · sites 46 · 12 distinct · max length 24   [show]      │
│  Proposed: form DM · item group DM · item ETHOTH (CDASH style, no collision ✓)                          │
│            label "Ethnicity, other, specify" · Text(24) · required = false · no rules                   │
│  Decision: (•) approve  ( ) edit name/placement/type  ( ) reject → destination [existing item ▾]        │
│  [Record decision…]  (re-authentication · one item · DESIGN_CHANGE_APPROVED)                            │
│ ─────────────────────────────────────────────────────────────────────────────────────────────────────── │
│ Sponsor sign-off (ATTACH_SIGNOFF): DM-XP301-04-DC1 · sponsor_data_owner · b3:…            ✓ attached    │
│ Design sink: design_change_spec  [Export specification…]  (enabled: all items decided, sign-off ✓)      │
│ Applied: casebook version 2 read · verification EXACT · added DM/DM/ETHOTH · missing 0 · unexpected 0 · │
│          altered 0 · DESIGN_CHANGE_APPLIED → CONTRACT_REBASELINED → GATE 2 → sign-off 1 again           │
└─────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Triage first.** The screen opens only for a column, dataset or codelist value classified `CLINICAL`
  (`docs/23` §3.5). Each of the three negative checks shows how it failed on 100 % of the rows. If a
  person moved the column towards `CLINICAL` by hand, the screen says so; nothing here can move it away.
- **Exhaustive search as evidence.** The five closest items of **every form** are listed with their score
  and the reason each was rejected (hard gate, score below `S_min_assign`, codelist, length, form,
  cardinality). *Use this item instead* turns the row into a claimed pair for GATE 2 and withdraws the item
  from the proposal.
- **The proposal is CRUCIBLE's draft.** Placement, name (design naming convention and CDASH, with the
  collision check), label, type, length and precision from the observed data, a codelist only for a closed
  set (CDISC Controlled Terminology when a codelist matches), `required = false`, no rules. The Operator
  submits it (`design_change.propose`, `PLAN_PROPOSE`); the submitting identity is shown and cannot review.
- **One item at a time, never batched.** Each item needs its own decision with re-authentication
  (`design_change.review`, `APPROVE_DESIGN_CHANGE`); there is no "approve all" and the change is never in
  the green lane (§40). *Edit* changes name, placement, type or length and records the edit. *Reject*
  requires a destination: an existing item (back to GATE 2 as a claimed pair) or `SPONSOR_DECLINED`, which
  waits for the sponsor's signed decision and then appears in the Exclusion register (§38).
- **Sponsor sign-off.** The sponsor's data owner or study designer signs the change outside CRUCIBLE; it is
  attached with `ATTACH_SIGNOFF`. *Export specification…* (`design_change_spec`) stays disabled until every
  item is decided and that sign-off is attached.
- **Applied, then verified.** After the study designer applies the change (or `vaultsim apply-design-change`
  in the test sets), *Read new design* takes the new export and shows the verification: `EXACT`, or every
  missing, unexpected and altered element. Only `EXACT` emits `DESIGN_CHANGE_APPLIED` and starts the
  re-baseline (§17); a `MISMATCH` keeps the study `BLOCKED`.
- **Gap guard.** The header shows the study's proposed items against `max_new_items_per_study`. Above it the
  study is `BLOCKED` with `DESIGN_GAP_TOO_LARGE` and no new proposal can be submitted until a person reviews
  the design version, the mapping template and the dataset-to-form mapping.
- **Codelist extension and new form.** The same screen shows a `codelist_extension` (new codes with their
  source values' counts and the CDISC CT code when one exists) and a `new_form` (form name, label,
  repeating flag, the events that hold it, and one item group with all the dataset's items).
- **Portfolio.** Every study with a design change shows an exception on the Portfolio screen (§36); proposed,
  approved, rejected and applied items are counted in the portfolio report (`docs/24` §9).

**Acceptance:** U38.

