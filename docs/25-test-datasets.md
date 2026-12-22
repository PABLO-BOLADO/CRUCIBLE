# 25 — Test datasets (NORMATIVE SPECIFICATION)

> **Origin (H-236, H-237).** Until round 4 the plan had no test databases: a generic generator (`clean` and
> `dirty`, `docs/15` Phase 0.5) and an old clinical case with a subject count no real study could have.
> Round 5 retires that case and defines **four test sets** that a programmer can build from this document
> alone: **V_vault** (the target study design), **A_control** (realistic source from the open CDISC pilot),
> **B_poor** (small source full of catalogued defects) and **C_massive** (study XP-301, the reference case).
> All four live under `testdata/` in the repository, contain **no PHI**, and are produced by deterministic
> scripts with fixed seeds (H-237). The generator and its seed are the source of truth, not the files.

> **H-249, H-250, H-253 (generators to be updated).** This document now specifies the design change path
> (H-249: no source information lost, no item added without proof), rows without loss (H-250: `SKIP` only
> for `NO_INFORMATION` rows, `assign_unscheduled`, no quarantine left at sign-off 2) and the **resident
> vault** protocol (H-253). The generators under `testdata/gen/` and `vaultsim` were written for the earlier
> rules and **must be updated to these specifications** before tests 78 and 98–100 can pass; until then a
> committed `EXPECTED.json` that contradicts this document is wrong, not this document.

> **N_nhanes (§5A)** is a fifth set added later: a source built from real, public, de-identified survey data
> (CDC NHANES 2017-2018) with a seeded-defect variant. It is outside the XP-301 design and has no oracle load.
>
> **R_rave (§5B) and I_inform (§5C)** are two small **synthetic** source sets added by the production roadmap
> (W3): an ODM 1.3.2 extract with the public Medidata `mdsol:` extensions (audit records, queries,
> signatures) and an Oracle InForm-style export (ODM 1.3.2 + CSV datasets + data dictionary). They contain
> no real data, are built from public documentation only, every element is cited and marked **unverified
> against a real export**, and neither has a target template or an oracle load.

Notation: **Design** = decided here, to be implemented as written. **⚠️** = unverified, or an interpretation
that the owner must confirm. Facts about the vendor come only from public documentation (`docs/23` §1.1);
everything the test sets say about "the vault" is CRUCIBLE's own **test double**, not the vendor's product.

---

## 1. Purpose

| Set | Role | What it proves | Size |
| --- | --- | --- | --- |
| **V_vault** | The **target**: a Vault-EDC-like study design plus a simulated vault holding 20 casebooks | The contract (`docs/23` §3), value formats (`docs/23` §4), hierarchy completeness (`docs/23` §2.3), collisions with existing casebooks (`docs/23` §2.5), readback and value-level reconciliation (`docs/23` §8), rule effects (`docs/23` §9) | 8 forms, 75 items, 29 codelists + 5 unit codelists, 6 rules, 20 casebooks |
| **A_control** | Realistic **control source** | A real study shape goes end to end with **no unexplained finding**; nothing is lost: the questionnaire dataset with no target form is carried through a new-form design change (H-249) | 306 subjects; 226,543 input rows (§3.5) |
| **B_poor** | Small **defect source** | Every catalogued defect (§4.1) is caught with the expected `reason_code`, profile and outcome, and every source outcome of D16 occurs at least once (H-249) | 50 subjects |
| **C_massive** | Large **medium-quality source** = study **XP-301** | The reference case of `docs/10` §0.3 at scale; SLO and capacity measurements (`docs/15` §5) | 6,000 subjects; 1,279,000 source rows; ≈ 8 M item values; 2,904,118 audit records |
| **N_nhanes** | **Real-data source** (CDC NHANES 2017-2018), outside the XP-301 design | What the other sets cannot show: real sentinel codes mixed with values, a top-coded age, numeric-coded categoricals, structural missingness, wide repeated readings, free-text drug names; and a seeded-defect variant on top (§5A). It has no target template and no oracle load; it is a source set | 300 subjects; 69,969 input rows of 7 files (§5A.5) |
| **R_rave** | **Synthetic Rave-shaped source** in the `rwslib` shape (profile `rave`), §5B | A reader for an ODM 1.3.2 snapshot with the public Medidata `mdsol:` extensions (Verify/Freeze/Lock, SpecifyValue, queries, RecordId) and ODM `AuditRecord`/`Signature` can be written and tested against a known shape; every element cited and marked unverified against a real export | 12 subjects, 2 sites, 45 forms, 232 item transactions (1 `IsNull`), 6 queries, 12 signatures |
| **I_inform** | **Synthetic InForm-shaped source** (profile `inform`), §5C | A reader for an Oracle InForm-style export (ODM 1.3.2 + CSV datasets + data dictionary + codelists) can be written and tested against a known shape; every element cited and marked unverified against a real export | 10 subjects, 2 sites, 40 forms, 40 dataset rows, 44 dictionary variables |

Rules that hold for all four sets:

1. **The design rules, and nothing is lost (H-249, H-250).** V_vault is the target. Every source set is
   **mapped onto it**. V_vault gains an item, form, codelist code or unit **only** through an approved design
   change (`crucible.design_change.v1`), scripted in the set's `decisions.json` and applied by
   `vaultsim apply-design-change` (§2.9), never silently and never to make a mapping easier (H-226). Every
   source column, dataset, codelist value and row ends in exactly one outcome (`docs/03` §2.3): carried,
   `NO_INFORMATION` with its proof, or `SPONSOR_DECLINED` with the sponsor's scripted external sign-off;
   only the last two are in the loss and exclusion register (`docs/23` §7).
2. **The vault is resident (H-253).** `V_vault/vault.db` is the **resident vault**. The end-to-end harness
   copies it once to `work/resident.db` and migrates **A_control, then B_poor, then C_massive** into that one
   copy, each through its full lifecycle (GATE 0 → close act). After each migration it proves (a) the
   migration's own closures (`docs/04` §4.9, §5.13, H-251) and (b) **non-regression of the resident**: every
   casebook not written by that migration (the 20 pre-existing ones and every earlier migration's) has the
   same per-casebook hash before and after (§2.9 `snapshot`). Design changes applied in one migration are
   the resident design for the next one (§2.8). Each set can still run **alone** against a fresh copy of
   `vault.db` (unit tests); its `EXPECTED.json` states both modes (§8.2), and
   `testdata/RESIDENT_EXPECTED.json` states the resident after each step (§8.4).
3. **Golden outcomes come from the generator, not from CRUCIBLE.** Each set ships `EXPECTED.json` (§8),
   written by the generator from what it built or injected (or, for A_control, by an independent oracle
   script). Running CRUCIBLE to produce the expectation would be circular.
4. **Determinism.** Same generator version + same seed → byte-identical files, or identical canonical
   dumps for SQLite (§7.3).
5. **Synthetic or open, never real patients** (`docs/14` §4, H-237). Every report built from a test set is
   labelled synthetic (`docs/16` §6).

**R_rave (§5B) and I_inform (§5C)** are small **source-only** sets added by W3: rules 3 (facts written by
the generator, not by CRUCIBLE), 4 (determinism) and 5 (synthetic) apply to them; they have no target
template, no resident vault and no oracle load. They exist for the `rave` and `inform` source profiles,
which are still profile names in the host (the reader and its tests are recorded as **to be executed** in
`delivery/validation/`).

---

## 2. V_vault

V_vault is a **small but realistic study design** in the shape the public documentation describes
(`docs/23` §2–§4), plus a **SQLite vault** (`vault.db`) that plays the target for readback. The study is
**XP-301**, casebook version `1` as committed; design changes of the test sets produce later versions in
copies only, never in the committed files (H-249, H-253). Item names follow CDASH naming (`docs/23` §2.1). Codelist labels come from
CDISC Controlled Terminology (CT), attributed in §9.

> **⚠️ The real CDE JSON schema is not public (I18, `docs/23` §12).** `cde.json` here is **CRUCIBLE's own
> CDE-like format**, carrying exactly the elements `docs/23` §3.2 lists. The CDE reader of `docs/23` §3.1
> reads this format in tests; the reader for real CDE files is fixed by spike #41. The SDS sheets (§2.8)
> are also CRUCIBLE's own layout.

### 2.1 Contents at a glance

| Element | Count | Where |
| --- | --- | --- |
| Event groups | 13 (11 scheduled, `LOGS`, repeating `UNS`) | §2.2 |
| Events | 13 (one per event group) | §2.2 |
| Forms | 8: `DM`, `VS`, `LB`, `AE`, `CM`, `EX`, `MH`, `DS` | §2.3 |
| Item groups | 8 (one per form) | §2.3 |
| Items | 75 | §2.3 |
| Codelists | 29 | §2.4 |
| Unit codelists | 5 | §2.5 |
| Rules | 6 (2 derivations, 4 edit checks) | §2.6 |
| Sites | 48 XP-301 sites (`001`–`048`) | §2.7 |
| Pre-existing casebooks | 20 | §2.7 |

> The round-5 case gave "≈ 10 forms, ≈ 150 items, ≈ 40 codelists" as an order of magnitude. The exact
> design is the one in this section; the figures above are authoritative for the test sets.

### 2.2 Schedule (event groups and events)

Every scheduled visit is its own **non-repeating** event group holding one event of the same name (as in
`docs/23` §2.1, event group `WK08`). Log forms live in the `LOGS` event group. Visits that match no
scheduled event go to the **repeating** event group `UNS` (sequence `1…n`, `docs/23` §2.2).

| Order | Event group = event | Label | Repeating | Target day (window) | Forms |
| --- | --- | --- | --- | --- | --- |
| 1 | `SCR` | Screening | No | −28 to −1 | `DM`, `VS`, `LB` |
| 2 | `BL` | Baseline | No | 1 | `VS`, `LB` |
| 3 | `WK02` | Week 2 | No | 15 ± 3 | `VS`, `LB` |
| 4 | `WK04` | Week 4 | No | 29 ± 3 | `VS`, `LB` |
| 5 | `WK08` | Week 8 | No | 57 ± 5 | `VS`, `LB` |
| 6 | `WK12` | Week 12 | No | 85 ± 5 | `VS`, `LB` |
| 7 | `WK16` | Week 16 | No | 113 ± 7 | `VS`, `LB` |
| 8 | `WK20` | Week 20 | No | 141 ± 7 | `VS`, `LB` |
| 9 | `WK24` | Week 24 | No | 169 ± 7 | `VS`, `LB` |
| 10 | `EOT` | End of Treatment | No | ≤ 183 | `VS`, `LB`, `DS` |
| 11 | `FU` | Follow-up | No | EOT + 28 ± 7 | `VS`, `LB` |
| 12 | `LOGS` | Logs | No | — (no date) | `AE`, `CM`, `EX`, `MH` (all repeating, log forms) |
| 13 | `UNS` | Unscheduled | **Yes** | — | `VS`, `LB` |

- Events 1–11 are the **11 scheduled events** of XP-301 (`docs/10` §0.3). Every event except `LOGS` has an
  **event date**; any of them may be marked **did not occur** with a reason from codelist `DNOREASON`.
- The windows are used only by the generators (to place dates) and by no CRUCIBLE check: a window check is a
  study rule, not a format (`docs/23` §4.1).

### 2.3 Forms, item groups and items

Types: `text(n)` = text of at most *n* characters; `integer(n)` = at most *n* digits; `float(n,p)` = at most
*n* digits of which *p* decimals; `unit(n,p; UL)` = number `float(n,p)` plus a unit code from unit codelist
*UL* (`docs/23` §4.1); `date` = `yyyy-MM-dd`; `date±UN` = date that **allows unknown day and month** (`UN`);
`time` = `HH:mm`; `checkbox` = `true`/`false`; `codelist(CL)` = a code of codelist *CL*. **Req** = required.
**Derived** = written by a rule (§2.6), never by a migration; CRUCIBLE must not map onto it.

Every form has exactly one item group with the form's name. Repeating forms and item groups carry a
sequence (`docs/23` §2.2); `item_group_seq` is set even when the item group does not repeat.

**`DM` — Demographics** (form non-repeating; item group `DM` non-repeating; event `SCR`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 1 | `RFICDAT` | date | — | Yes | Informed consent date; unknown parts **not** allowed |
| 2 | `BRTHDAT` | date±UN | — | No | Birth date |
| 3 | `AGE` | integer(3) | — | Yes | Entered; overwritten by rule `R01` when `BRTHDAT` is complete |
| 4 | `AGEU` | codelist | `AGEU` | Yes | |
| 5 | `SEX` | codelist | `SEX` | Yes | |
| 6 | `RACE` | codelist | `RACE` | Yes | |
| 7 | `ETHNIC` | codelist | `ETHNIC` | No | There is **no** "ethnicity, other, specify" item in version 1: `NO_TARGET_ITEM` opens the triage in B_poor (`BP-26`, declined by the sponsor) and C_massive (design change `DC-C-01` adds `ETHOTH`) (H-249) |
| 8 | `COUNTRY` | codelist | `COUNTRY` | Yes | |
| 9 | `ARMCD` | codelist | `ARMCD` | No | Planned arm |

**`VS` — Vital Signs** (form non-repeating; item group `VS` **repeating**; events `SCR`–`FU`, `UNS`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 10 | `VSPERF` | codelist | `NY` | Yes | Performed |
| 11 | `VSTIM` | time | — | No | |
| 12 | `VSPOS` | codelist | `VSPOS` | No | |
| 13 | `VSTPT` | codelist | `VSTPT` | No | Planned time point |
| 14 | `VSORRES_SYSBP` | unit(3,0; `UNIT_BP`) | — | No | |
| 15 | `VSORRES_DIABP` | unit(3,0; `UNIT_BP`) | — | No | |
| 16 | `VSORRES_PULSE` | unit(3,0; `UNIT_PULSE`) | — | No | |
| 17 | `VSORRES_TEMP` | unit(4,1; `UNIT_TEMP`) | — | No | |
| 18 | `VSORRES_WEIGHT` | unit(4,1; `UNIT_WEIGHT`) | — | No | Kilograms only (`P-024`) |
| 19 | `VSORRES_HEIGHT` | unit(4,1; `UNIT_HEIGHT`) | — | No | Centimetres only |
| 20 | `VSORRES_BMI` | float(4,1) | — | No | **Derived** by `R02` |

**`LB` — Laboratory** (form non-repeating; item group `LB` **repeating, one per test**; events `SCR`–`FU`,
`UNS`; central and local results are unioned into it, `docs/04` §2.17.2)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 21 | `LBSRC` | codelist | `LBSRC` | Yes | `CENTRAL` or `LOCAL`; a `constant` per union side |
| 22 | `LBDAT` | date | — | Yes | Collection date |
| 23 | `LBTIM` | time | — | No | Collection time |
| 24 | `LBCAT` | codelist | `LBCAT` | No | |
| 25 | `LBTESTCD` | codelist | `LBTESTCD` | Yes | Sequences follow the codelist order on ties (`docs/23` §2.2, step 3) |
| 26 | `LBORRES` | text(20) | — | No | Result as reported (numeric or text, e.g. urine colour) |
| 27 | `LBORRESU` | codelist | `LBUNIT` | No | |
| 28 | `LBORNRLO` | text(20) | — | No | |
| 29 | `LBORNRHI` | text(20) | — | No | |
| 30 | `LBNRIND` | codelist | `NRIND` | No | |
| 31 | `LBCLSIG` | codelist | `NY` | No | Clinically significant |
| 32 | `LBSTAT` | codelist | `ND` | No | Not done |
| 33 | `LBREASND` | text(200) | — | No | Reason not done |

**`AE` — Adverse Events** (log form, **repeating**; item group `AE` non-repeating; event `LOGS`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 34 | `AETERM` | text(200) | — | Yes | Verbatim term; **no** MedDRA coding (§9) |
| 35 | `AESTDAT` | date±UN | — | Yes | |
| 36 | `AEENDAT` | date±UN | — | No | |
| 37 | `AEONGO` | checkbox | — | No | |
| 38 | `AESEV` | codelist | `AESEV` | No | |
| 39 | `AESER` | codelist | `NY` | Yes | |
| 40 | `AESDTH` | checkbox | — | No | |
| 41 | `AESHOSP` | checkbox | — | No | |
| 42 | `AESLIFE` | checkbox | — | No | |
| 43 | `AESDISAB` | checkbox | — | No | |
| 44 | `AESCONG` | checkbox | — | No | |
| 45 | `AESMIE` | checkbox | — | No | |
| 46 | `AEREL` | codelist | `AEREL` | No | |
| 47 | `AEACN` | codelist | `ACN` | No | |
| 48 | `AEOUT` | codelist | `OUT` | No | |
| 49 | `AESPID` | integer(4) | — | No | Sponsor-defined identifier |

**`CM` — Concomitant Medications** (log form, **repeating**; item group `CM`; event `LOGS`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 50 | `CMTRT` | text(200) | — | Yes | Verbatim name; **no** WHODrug coding (§9) |
| 51 | `CMINDC` | text(200) | — | No | |
| 52 | `CMDOSE` | float(8,3) | — | No | |
| 53 | `CMDOSU` | codelist | `CMDOSU` | No | |
| 54 | `CMDOSFRQ` | codelist | `FREQ` | No | |
| 55 | `CMROUTE` | codelist | `ROUTE` | No | |
| 56 | `CMSTDAT` | date±UN | — | No | |
| 57 | `CMENDAT` | date±UN | — | No | |
| 58 | `CMONGO` | checkbox | — | No | |
| 59 | `CMPRIOR` | checkbox | — | No | Taken before the study |

**`EX` — Exposure** (log form, **repeating**; item group `EX`; event `LOGS`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 60 | `EXTRT` | codelist | `EXTRT` | Yes | |
| 61 | `EXDOSE` | float(6,1) | — | No | |
| 62 | `EXDOSU` | codelist | `EXDOSU` | No | |
| 63 | `EXDOSFRM` | codelist | `FRM` | No | |
| 64 | `EXDOSFRQ` | codelist | `FREQ` | No | |
| 65 | `EXROUTE` | codelist | `ROUTE` | No | |
| 66 | `EXSTDAT` | date | — | Yes | Unknown parts not allowed |
| 67 | `EXENDAT` | date | — | No | Unknown parts not allowed |

**`MH` — Medical History** (log form, **repeating**; item group `MH`; event `LOGS`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 68 | `MHTERM` | text(200) | — | Yes | Verbatim; **no** MedDRA coding |
| 69 | `MHCAT` | codelist | `MHCAT` | No | |
| 70 | `MHSTDAT` | date±UN | — | No | |
| 71 | `MHONGO` | checkbox | — | No | |

**`DS` — Disposition** (form non-repeating; item group `DS` **repeating**; event `EOT`)

| # | Item | Type | Codelist | Req | Notes |
| --- | --- | --- | --- | --- | --- |
| 72 | `DSCAT` | codelist | `DSCAT` | Yes | |
| 73 | `DSDECOD` | codelist | `DSDECOD` | Yes | |
| 74 | `DSTERM` | text(200) | — | No | |
| 75 | `DSSTDAT` | date | — | Yes | |

Event-level data (not items): event date (`date`), did-not-occur flag, did-not-occur reason (codelist
`DNOREASON`).

### 2.4 Codelists

Each codelist entry has a **code** (what is sent, `docs/23` §4.1), a **label** (what the CRF shows) and,
where the label is a CDISC CT term, its **CT submission value**. Codes match `[A-Z0-9_]{1,12}`. Codes are
the design's own (as in a real study design); CT gives labels and submission values only. The generator
fills the NCI concept code of each CT term from the pinned CT release (§7.1) and **fails** if a submission
value listed here is not in that release.

**Codelists whose entries are listed in full** (CT codelist codes ⚠️ to be verified against the pinned
release by the generator):

| Codelist | CT source | Entries: `code` = label (CT submission value when different from the label) |
| --- | --- | --- |
| `AGEU` | CT C66781 | `YEARS` = Years (`YEARS`) |
| `SEX` | CT C66731 | `M` = Male (`M`) · `F` = Female (`F`) · `U` = Unknown (`U`) |
| `RACE` | CT C74457 | `AIAN` = American Indian or Alaska Native (`AMERICAN INDIAN OR ALASKA NATIVE`) · `ASIAN` = Asian (`ASIAN`) · `BLACK` = Black or African American (`BLACK OR AFRICAN AMERICAN`) · `NHPI` = Native Hawaiian or Other Pacific Islander (`NATIVE HAWAIIAN OR OTHER PACIFIC ISLANDER`) · `WHITE` = White (`WHITE`) · `NOTREP` = Not Reported (`NOT REPORTED`) · `UNK` = Unknown (`UNKNOWN`) |
| `ETHNIC` | CT C66790 | `HISP` = Hispanic or Latino (`HISPANIC OR LATINO`) · `NOTHISP` = Not Hispanic or Latino (`NOT HISPANIC OR LATINO`) · `NOTREP` = Not Reported · `UNK` = Unknown |
| `COUNTRY` | ISO 3166-1 alpha-3 | `USA`, `CAN`, `GBR`, `DEU`, `ESP`, `POL` (label = English short name) |
| `ARMCD` | Sponsor | `PBO` = Placebo · `XANL` = Xanomeline Low Dose · `XANH` = Xanomeline High Dose · `SCRNFAIL` = Screen Failure |
| `NY` | CT C66742 | `Y` = Yes (`Y`) · `N` = No (`N`) |
| `VSPOS` | CT C71148 | `SUP` = Supine (`SUPINE`) · `STD` = Standing (`STANDING`) · `SIT` = Sitting (`SITTING`) |
| `VSTPT` | Sponsor | `SUP5` = After lying down for 5 minutes · `STD1` = After standing for 1 minute · `STD3` = After standing for 3 minutes |
| `LBSRC` | Sponsor | `CENTRAL` = Central laboratory · `LOCAL` = Local laboratory |
| `LBCAT` | Sponsor | `CHEM` = Chemistry · `HEMA` = Hematology · `URIN` = Urinalysis · `OTHER` = Other |
| `NRIND` | CT C78736 | `N` = Normal (`NORMAL`) · `L` = Low (`LOW`) · `H` = High (`HIGH`) · `ABN` = Abnormal (`ABNORMAL`) |
| `ND` | CT C66789 | `ND` = Not done (`NOT DONE`) |
| `AESEV` | CT C66769 | `MILD` = Mild (`MILD`) · `MOD` = Moderate (`MODERATE`) · `SEV` = Severe (`SEVERE`) |
| `AEREL` | Sponsor | `NONE` = Not related · `REM` = Remote · `POSS` = Possible · `PROB` = Probable · `DEF` = Definite |
| `ACN` | CT C66767 | `DNC` = Dose not changed (`DOSE NOT CHANGED`) · `RED` = Dose reduced (`DOSE REDUCED`) · `INT` = Drug interrupted (`DRUG INTERRUPTED`) · `WD` = Drug withdrawn (`DRUG WITHDRAWN`) · `NA` = Not applicable (`NOT APPLICABLE`) · `UNK` = Unknown (`UNKNOWN`) |
| `OUT` | CT C66768 | `REC` = Recovered/resolved (`RECOVERED/RESOLVED`) · `RECG` = Recovering/resolving (`RECOVERING/RESOLVING`) · `NREC` = Not recovered/not resolved (`NOT RECOVERED/NOT RESOLVED`) · `RECSEQ` = Recovered/resolved with sequelae (`RECOVERED/RESOLVED WITH SEQUELAE`) · `FATAL` = Fatal (`FATAL`) · `UNK` = Unknown (`UNKNOWN`) |
| `EXTRT` | Sponsor | `XAN` = Xanomeline · `PBO` = Placebo |
| `EXDOSU` | CT C71620 | `MG` = mg (`mg`) |
| `FRM` | CT C66726 | `PATCH` = Patch (`PATCH`) · `TABLET` = Tablet (`TABLET`) · `CAPSULE` = Capsule (`CAPSULE`) |
| `MHCAT` | Sponsor | `PRIM` = Primary diagnosis · `SIGPRE` = Significant pre-existing condition · `HIST` = Historical diagnosis |
| `DSCAT` | CT C74558 | `DISP` = Disposition event (`DISPOSITION EVENT`) · `MILE` = Protocol milestone (`PROTOCOL MILESTONE`) · `OTHER` = Other event (`OTHER EVENT`) |
| `DSDECOD` | CT C66727 + sponsor | `COMP` = Completed · `AE` = Adverse event · `SF` = Screen failure · `WBS` = Withdrawal by subject · `STS` = Study terminated by sponsor · `PV` = Protocol violation · `LOE` = Lack of efficacy · `DEATH` = Death · `PD` = Physician decision · `LTFU` = Lost to follow-up · `FLV` = Final lab visit · `FRV` = Final retrieval visit (submission values: the upper-case labels) |
| `DNOREASON` | Sponsor | `MISSED` = Subject missed the visit · `DISC` = Subject discontinued · `OTH` = Other |

**Codelists whose entries follow a rule** (listed in `cde.json` in full by the generator):

| Codelist | CT source | Entries |
| --- | --- | --- |
| `LBTESTCD` | CT C65047 (subset) | The **43** test codes of the CDISC pilot, in this order (= design order): `ALB` `ALP` `ALT` `ANISO` `AST` `BASO` `BILI` `BUN` `CA` `CHOL` `CK` `CL` `COLOR` `CREAT` `EOS` `GGT` `GLUC` `HBA1C` `HCT` `HGB` `K` `KETONES` `LYM` `MACROCY` `MCH` `MCHC` `MCV` `MICROCY` `MONO` `PH` `PHOS` `PLAT` `POIKILO` `POLYCHR` `PROT` `RBC` `SODIUM` `SPGRAV` `TSH` `URATE` `UROBIL` `VITB12` `WBC`. Code = CT submission value; label = CT test name |
| `LBUNIT` | CT C71620 (subset) | `G_DL` = g/dL · `U_L` = U/L · `MG_DL` = mg/dL · `MEQ_L` = mEq/L · `PCT` = % · `E3_UL` = 10^3/uL · `E6_UL` = 10^6/uL · `PG` = pg · `FL` = fL · `PG_ML` = pg/mL · `UIU_ML` = uIU/mL. Label = CT submission value. **No** `mmol/L` in version 1: B_poor `BP-22` adds `MMOL_L` through a codelist-extension design change (H-249) |
| `CMDOSU` | CT C71620 (subset) | 20 units: `MG` `TAB` (TABLET) `IU` `PCT` (%) `GTT` `VIAL` `CAP` (CAPSULE) `TBSP` `TSP` `PUFF` `UG` `CM` `G` `IN` `SPRAY` `ML` `MEQ` `PCTVV` (% (v/v)) `OZ` `NG`; label = the pilot's value |
| `FREQ` | CT C71113 (subset) + sponsor | The 18 non-empty `CMDOSFRQ` values of the pilot; code = value with spaces removed and truncated to 12 (`EVERY MORNING` → `QAM`, `EVERY NIGHT` → `QPM`, `OTHER` → `OTH`); non-CT values (`Q4S`, `QS`, `TIS`, `TWICE`) are sponsor entries |
| `ROUTE` | CT C66729 (subset) | `ORAL` `TOPICAL` `OPHTHALMIC` `INHAL` (RESPIRATORY (INHALATION)) `IM` (INTRAMUSCULAR) `TD` (TRANSDERMAL) `SC` (SUBCUTANEOUS) `NASAL` `VAGINAL` `SL` (SUBLINGUAL) `IV` (INTRAVENOUS) `OTIC` (AURICULAR (OTIC)) `RECTAL` |

### 2.5 Unit codelists

Unit-codelist items carry a **value and a unit code** (`docs/23` §4.1). A unit not in the item's unit
codelist is `CODELIST_CODE_UNKNOWN`; a convertible unit is converted only by a declared `normalize_unit`
with the exact factors of `docs/13` §5.1.

| Unit codelist | Units: `code` = label | Default |
| --- | --- | --- |
| `UNIT_BP` | `MMHG` = mmHg | `MMHG` |
| `UNIT_PULSE` | `BPM` = beats/min | `BPM` |
| `UNIT_TEMP` | `C` = °C · `F` = °F | none (both valid) |
| `UNIT_WEIGHT` | `KG` = kg | `KG` |
| `UNIT_HEIGHT` | `CM` = cm | `CM` |

### 2.6 Rules (for rule-effect tests)

The rules exist so that readback shows **rule effects** that are not migration differences (H-229,
`docs/23` §9). **CRUCIBLE never executes them**; only the test double `vaultsim` (§2.9) does. Each rule is
a **closed function with parameters**, not an expression language.

| Id | Kind | Target | Function and parameters | Effect in vaultsim |
| --- | --- | --- | --- | --- |
| `R01` | Derivation | `DM.AGE` | `age_years(from=BRTHDAT, to=RFICDAT)`: whole years, only when both dates are complete | Overwrites `AGE` |
| `R02` | Derivation | `VS.VSORRES_BMI` | `bmi(weight=VSORRES_WEIGHT, height=VSORRES_HEIGHT, scale=1, rounding=HALF_UP)` within the same item-group record; weight in kg, height in cm | Writes `VSORRES_BMI` |
| `R03` | Edit check | `VS.VSORRES_SYSBP` | `gt(VSORRES_SYSBP, VSORRES_DIABP)` | Opens a system query "SYSBP must be greater than DIABP" when false |
| `R04` | Edit check | `AE.AEENDAT` | `date_ge(AEENDAT, AESTDAT)`, complete dates only | System query when false |
| `R05` | Edit check | `VS.VSORRES_TEMP` | `range_by_unit(C=[35.0, 42.0], F=[95.0, 107.6])` | System query when outside |
| `R06` | Edit check | `DS.DSSTDAT` | `date_ge(DSSTDAT, DM.RFICDAT)` (cross-form, same subject) | System query when false |

The rule list is in `cde.json` (`rules[]`) and in the SDS sheet `Rules.csv`. Variant
`V_vault/variants/no_sds/` has no SDS: every rule effect must then be **flagged for review**, never
accepted (`docs/23` §9).

### 2.7 Sites and pre-existing casebooks

- **Sites.** 48 XP-301 sites `001`–`048` (`docs/23` §2.1), each with a country (`COUNTRY` codelist: USA 16,
  CAN 4, GBR 6, DEU 8, ESP 8, POL 6) and an IANA time zone (pinned tz database, `docs/21` §0.4.2). Sites
  must exist before a load (`docs/23` §2.1); `sites.csv` lists them. A_control's sites `701`–`718` are
  **registered in the resident vault** before its migration (`vaultsim add-sites`, §2.9), as a study team
  would; there is no separate A_control vault (H-253).
- **20 pre-existing casebooks.** Sites `001`–`004`, five each, subjects `XP301-<site>-9001` …
  `XP301-<site>-9005`. No generator of B_poor or C_massive produces subject numbers ≥ 9000 **except** the two
  deliberate collisions of B_poor (`BP-31`).
- **Disjoint subject ranges (H-253).** So that the three sets can live in one resident vault, subject ids
  never collide except in `BP-31`: A_control keeps the pilot's `01-7nn-nnnn` ids at sites `701`–`718`;
  B_poor uses `XP301-<site>-8001` … `8999`; C_massive uses `nnnn` in `0001`–`7999`.

| Casebooks | Content | Purpose |
| --- | --- | --- |
| All 20 | `DM`; events `SCR` and `BL` with dates; `VS` and `LB` (the 18 XP-301 central tests) in both events; entered by site users, no migration provenance | "Only in V" data that readback must list and never compare (`docs/23` §8.4) |
| `XP301-001-9001`, `XP301-001-9002` | As above | **Collisions** with B_poor subjects of the same key → `DEST_COLLISION` (`docs/23` §2.5) |
| 8 casebooks of sites `003`–`004` | `SDV` and `FREEZE` attributes on `SCR` forms; 2 of them `LOCK` | Attribute counts of readback (`docs/23` §8.3, step 5) |
| `XP301-002-9003` | One open site query on `VS.VSORRES_PULSE` at `BL` | Query counts separate migrated, system and pre-existing queries |

### 2.8 Output files

```text
testdata/V_vault/
  cde.json            CRUCIBLE's CDE-like design (contract source, docs/23 §3.1)
  sds/                SDS-like sheets as UTF-8 CSV (one file per sheet)
    Study.csv  Schedule.csv  Forms.csv  ItemGroups.csv  Items.csv
    Codelists.csv  UnitCodelists.csv  Rules.csv
  sites.csv           site, name, country, time zone
  vault.db            SQLite vault: study XP-301 with the 20 casebooks = the resident vault (H-253);
                      committed state, never changed in place: the harness works on copies
  variants/no_sds/    cde.json only (rule effects must be flagged for review)
  MANIFEST.json  EXPECTED.json  seed.json
```

**Design versions in the resident (H-249, H-253).** A design change applied by `vaultsim
apply-design-change` writes a new casebook version into the copy it runs on (its `cde.json` and its
`vault.db` `meta`), never into the committed files. Each applied design change publishes **one** casebook
version (H-254). In the resident run the versions accumulate in order, as generated in
`RESIDENT_EXPECTED.json` (§8.4): **1 → 2** with A_control's `DC-A-01` (form `QS`: items `QSCAT`, `QSTESTCD`,
`QSORRES`; `QSDAT` is `REDUNDANT`, and `DTHFL` is `REDUNDANT`, so no `DC-A-02`), **2 → 7** with B_poor's five
(`DC-B_poor-01` item `AECONTRT` of `BP-41`, `DC-B_poor-02` form `SC` of `BP-27`, `DC-B_poor-03` code `MMOL_L`
of `BP-22`, `DC-B_poor-04` the `DMSUPP` form of H-265 and `DC-B_poor-05` the supplemental forms of H-266),
**7 → 8** with C_massive's `DC-C-01` (item `ETHOTH`). In standalone mode each set starts from version 1:
A_control ends at version 2, B_poor at 6, and C_massive's change gives version 2, the label `docs/10` §0.3
uses (H-255). Every later migration maps against the resident version it finds; a design
addition of an earlier migration is then an existing item for it.

**`cde.json` (Design).** UTF-8, keys in the order below, arrays in design order, no floating-point numbers
(all numbers are integers or decimal strings). `contract_hash` is computed by CRUCIBLE over its canonical
form (`docs/23` §3.1); `EXPECTED.json` records the SHA-256 of the canonical form (JCS) so that a change of
the design is visible as a hash change.

```json
{
  "format": "crucible-cde-like",
  "format_version": 1,
  "study": { "name": "XP-301", "casebook_version": "1", "label": "Synthetic phase III study (test data)" },
  "event_groups": [
    { "name": "WK08", "label": "Week 8", "order": 5, "repeating": false,
      "events": [ { "name": "WK08", "label": "Week 8", "order": 1, "has_date": true,
                    "window": { "target_day": 57, "minus": 5, "plus": 5 },
                    "forms": ["VS", "LB"] } ] }
  ],
  "forms": [
    { "name": "VS", "label": "Vital Signs", "repeating": false,
      "item_groups": [ { "name": "VS", "label": "Vital Signs", "repeating": true,
        "items": [
          { "name": "VSORRES_WEIGHT", "label": "Weight", "type": "unit", "length": 4, "precision": 1,
            "unit_codelist": "UNIT_WEIGHT", "required": false, "derived_by": null },
          { "name": "VSORRES_BMI", "label": "BMI", "type": "float", "length": 4, "precision": 1,
            "required": false, "derived_by": "R02" } ] } ] }
  ],
  "codelists": [
    { "name": "SEX", "source": { "kind": "cdisc_ct", "codelist_code": "C66731", "release": "<pinned>" },
      "entries": [ { "code": "M", "label": "Male", "ct_submission_value": "M", "nci_code": "<from CT>",
                     "order": 1 } ] }
  ],
  "unit_codelists": [
    { "name": "UNIT_TEMP", "units": [ { "code": "C", "label": "°C" }, { "code": "F", "label": "°F" } ],
      "default": null }
  ],
  "rules": [
    { "id": "R02", "kind": "derivation", "target": { "form": "VS", "item_group": "VS",
      "item": "VSORRES_BMI" }, "function": "bmi",
      "params": { "weight": "VSORRES_WEIGHT", "height": "VSORRES_HEIGHT", "scale": 1,
                  "rounding": "HALF_UP" } }
  ]
}
```

Item `type` values: `text`, `integer`, `float`, `unit`, `date`, `datetime`, `time`, `checkbox`, `codelist`.
Dates carry `"allow_unknown": ["day", "month"]` or `[]`. Unknown keys are a reader error (`docs/23` §3.1).

**`vault.db` (Design).** SQLite, one table per level of the casebook hierarchy, all keys as text,
sequences as integers. It is the **readback target** of the test double, not a model of the vendor's storage.

| Table | Key | Other columns |
| --- | --- | --- |
| `meta` | `key` | `value` (study, casebook version, `cde_sha256`, fixed generation time; after `apply-design-change`, the new version and the hash of each applied `crucible.design_change.v1`, H-249) |
| `site` | `site` | `name`, `country`, `tz` |
| `subject` | `site`, `subject` | `status`, provenance (`source_system`, `source_id`, `source_user`, `source_type`, `source_created`) |
| `event_group` | + `event_group`, `event_group_seq` | — |
| `event` | + `event` | `event_date`, `did_not_occur`, `dno_reason` |
| `form` | + `form`, `form_seq` | `status` (`in_progress`, `submitted`), provenance |
| `item_group` | + `item_group`, `item_group_seq` | — |
| `item` | + `item` | `value`, `unit`, `written_by` (`site`, `migration`, `rule:<id>`), provenance |
| `attribute` | level key + `attribute` | `value` (`ILB`, `ILB_REASON`, `DMR`, `SDV`, `FREEZE`, `LOCK`, `ESIG`) |
| `query` | `query_id` | level, structural key, `status`, `origin` (`migrated`, `system`, `site`), `rule_id` |
| `query_message` | `query_id`, `seq` | `status`, `text`, `time_local`, `user` |
| `vault_audit` | `seq` | `time`, `user`, object key, `action`, `old`, `new`, `reason` (feeds the audit-trail-export double) |
| `load_log` | `load_no` | `package_hash`, counts, bytes, `migration` (the study migration the load belongs to; added on first use). Loads and volume are counted **per migration** against 7 loads / 100 GB (`docs/23` §10, H-253, H-255) |

Provenance values follow the rule of `docs/23` §6.4 (H-263): an item takes the provenance of its package row; a
subject and a form take that of their **earliest created** row of the package (`source_created` compared as an
instant, then the smallest `source_id`), so the result does not depend on row order. The oracles compute the
rows' provenance with `gen/crucible_testdata/provenance.py`, from the written `package.json` and `odm.xml` only.

### 2.9 `vaultsim`: the test double of the target

`testdata/vaultsim/` (Python, same pinned environment as §7) simulates **only behaviour the public
documentation states**, so that the MVP can reconcile values without a vendor system (`docs/15` §1):

| Command | Behaviour | Public basis |
| --- | --- | --- |
| `vaultsim init --design cde.json --sites sites.csv --study <s> --out <db>` | Creates an empty vault instance for a study | — |
| `vaultsim load-package <pkg> --db <db> [--rules on\|off] [--inject <file>] [--migration <id>]` | Loads a `sink_edc_migrator_package` package (`docs/23` §5.1) through the **same versioned template schema** CRUCIBLE writes with (I16). Partial hierarchies are **dropped silently** and appear only in an `Orphaned` listing; a value not valid for its item is rejected (`Failed_Skipped`); children of a rejected form are `Failed-Parent`. Writes provenance fields. With `--rules on`, runs §2.6 after the load (rules are off during load and reactivated after it). **S11 budget per study migration** (H-253): the migration id is `--migration`, else the package manifest's `migration_id`, else the vault's `meta.migration` (`set-migration`); the load is stored with it in `load_log.migration` and an 8th load or more than 100 GB **of that migration** is refused (exit code 2); without any id every load of the vault counts. **Corrective loads:** a form already in the vault accepts new item-group records (a corrective child run adding item groups to an existing form, H-250); a record whose (form, item group, sequence) key already exists is refused `Failed_Skipped` `ALREADY_EXISTS` (no upsert) | `docs/23` §2.3, §5.1 (S7, S11, S12, S13) |
| `vaultsim report <db> --load <n>` | Writes the report sheets as CSV with the public sheet names (`Completion_Times`, `Task_Type_Status_Count`, `Attributes`, `Failed_Skipped`, `Orphaned`, `Failed-Parent`, `Repaired_Objects`, `Error Stats`), **counts and listings capped at 10,000 rows** | S12 |
| `vaultsim extract <db> --out <dir>` | Study-data-extract double: one CSV per form with the full structural key, plus `events.csv`, `queries.csv`, `attributes.csv`, and `audit_export.csv` | S15 (job types); layout ⚠️ CRUCIBLE's own |
| `vaultsim edit <db> --key <k> --value <v>` | A site user edits a value after the load (for `DEST_MODIFIED_SINCE_LOAD`, test 71) | — |
| `vaultsim apply-design-change <change.json> --db <db> --design <cde.json> --out-design <cde.json>` | **Design sink of the test sets (H-249).** Reads an approved `crucible.design_change.v1` (`docs/20` §11.7) and publishes a **new casebook version**: adds exactly its approved items, new forms (with their item group and the events that hold them) and new codelist codes to the design, writes the new `cde.json` and records the version in `vault.db`. It **refuses** (exit code 2, nothing written) a change whose base version is not the current one, a change with an item not approved or without the sponsor's sign-off reference, and any change that would **remove or alter** an existing event, form, item group, item, codelist code or unit (name, type, length, precision, codelist, required flag). Existing casebooks are not touched; they are moved to the new version as the vendor's procedure would do (`docs/23` §3.6), which here only changes the version label | — (the vendor's design tool is not modelled) |
| `vaultsim set-migration <db> --id <migration id>` | Names the study migration the next loads of this vault count against (`meta.migration`; `--id ""` clears it). The resident run sets `MIG-A_control`, `MIG-B_poor`, `MIG-C_massive` before each step, so each migration has its own 7-load budget (H-253, H-255) | S11 |
| `vaultsim add-sites <db> --sites <csv>` | Registers sites in an existing vault (A_control's `701`–`718` in the resident, H-253) | `docs/23` §2.1 |
| `vaultsim snapshot <db> --out <hashes.json>` | **Per-casebook hash snapshot (H-253):** one SHA-256 per casebook over its canonical dump (subject, events, forms, item groups, items, attributes, queries, in key order; `docs/25` §7.3 rules), plus the design version. Taken before and after each migration of the resident run; every casebook not written by that migration must have the same hash | — |

- **Inject files** make the double misbehave on purpose: `reject` (reject listed forms), `mutate` (change
  a stored value silently), `drop_unlisted` (lose an item group without listing it). Each set lists its
  inject files in `EXPECTED.json`.
- In the fidelity matrix (§2.10) `apply-design-change` is **CRUCIBLE's own model**: the vendor applies a
  design change in its design tool under the sponsor's change control; only the resulting design export is
  what CRUCIBLE checks (`docs/23` §3.6). (H-249)
- `vaultsim` never claims to reproduce the vendor's loader. A difference between `vaultsim` and the real
  loader is found in the rehearsal (`docs/04` GATE 4.5) and fixed in `vaultsim`, not in CRUCIBLE's
  reconciliation.

### 2.10 What `vaultsim` proves and what it does not (H-246)

`vaultsim` is a **test double**, written from public documentation by the same author as CRUCIBLE. A
result against it proves that CRUCIBLE is internally consistent with **its own reading** of the target. It
does not prove compatibility with Vault EDC. The plan keeps that difference visible in three ways.

**1. Fidelity matrix.** What the double models, and on which basis:

| Behaviour | Modelled | Basis |
| --- | --- | --- |
| Casebook hierarchy, structural keys, sequences | Yes | Public casebook model (`docs/23` §2) |
| Partial hierarchies dropped and listed as `Orphaned` | Yes | Public Migrator documentation (S7, S12) |
| Invalid value rejected (`Failed_Skipped`); children of a rejected form `Failed-Parent` | Yes | S12 |
| Value formats per item type (codes, `UN` dates, UTC date-times) | Yes | S1, S3, S8 |
| Rules off during load, on after it (R01–R06 only) | Yes, simplified | S7; the rule engine is **not** modelled, only six fixed rules |
| Report sheet names and the 10,000-row listing cap | Yes | S12 |
| Migrator CSV column schemas, YAML details | **CRUCIBLE's own template schema** (I16) | Not public in full (#39) |
| Provenance field input | **CRUCIBLE's own fields** (I17) | Not public (#40) |
| Study data extract and audit export layout | **CRUCIBLE's own layout** | Job types public (S15), layout not (#43) |
| Design change application (`apply-design-change`): exact additions, refusal of removals and alterations | **CRUCIBLE's own model** (H-249) | The vendor's design tool and change procedure are not public in detail |
| Performance, load budget enforcement, concurrency, authentication, sessions, data-quality checks beyond item types, casebook migration between versions, freeze and lock workflows, site user permissions | **No** | — |

**2. Labelling.** Every run and report records the kind of target it ran against: `target_kind` =
`simulated` (`vaultsim`), `vendor_test` or `vendor_production` (`docs/20` §6). A run against `simulated`:

- carries on the report cover: **"Simulated target. This is not evidence of compatibility with Veeva Vault
  EDC."**;
- can never be the run of a close act with `target_kind = vendor_production`, and its readback evidence
  can never be attached to a run with another `target_kind` (exit code 2).

**3. Conformance kit for the vendor.** The tests that run against `vaultsim` (84, 85, 98, and the load and
reconciliation tests of Phase 7) take the target as a parameter. The same tests, with the same EXPECTED
outcomes, can be run by the vendor's technicians against a **vendor test environment** they control,
using packages built from A_control and B_poor: the package is loaded by the vendor's own Migrator, and the
extract files are given back to CRUCIBLE for readback. Every difference between `vaultsim` and the real
target found this way is fixed **in `vaultsim` and in the template schema**, never by loosening a
reconciliation check (§2.9), and is recorded as the answer to the matching spike item (`docs/09` §9).
CRUCIBLE's author never runs this kit against a vendor system (H-242).

---

## 2B. V_ist

A Vault EDC **target design of its own for the real IST-1 data** (R_ist, §5D). It replaces, for R_ist only, the
XP-301 design of V_vault (§2): R_ist is a trial of 19,435 stroke patients, not a drug study with visits, vitals and
laboratory tests, so forcing it into XP-301 would need design changes for every column. V_ist is the design that the
ODM metadata of R_ist implies, in the same CDE-like and SDS-like formats (§2.8) and with an **empty** simulated vault: a
new Vault study that receives the migration. V_vault and every other set are untouched. Seed 2503 (nothing is random; the
seed only fills `seed.json`). Generator: `gen/crucible_testdata/sets/v_ist.py`
(`python -m crucible_testdata V_ist`; `python -m crucible_testdata.sets.v_ist` also writes the R_ist mapping, §2B.6).

### 2B.1 Contents at a glance

| Part | Content |
| --- | --- |
| Study | `IST-1`, casebook version `1`, label "International Stroke Trial (IST-1): Vault EDC target design (test data on the public IST-1 dataset)" |
| Event groups / events | 4 / 4, none repeating, **`has_date` false for all**: RAND, D14, M6, ANL |
| Forms / item groups / items | 9 / 9 / **112** (one item per ODM ItemDef; item name = ItemOID without the form prefix) |
| Items by type | codelist 57, unit 18, integer 26, float 3, text 7, date 1 |
| Codelists | 8 (YN 3 codes, YNC 3, SEX 2, CONSC 3, STYPE 5, RXHEP 4, PLACE 6, DCAUSE 9), source kind `study` |
| Unit codelists | 4: `UNIT_AGE` years, `UNIT_HOURS` hours, `UNIT_BP` mmHg, `UNIT_DAYS` days |
| Rules | 2 edit checks (`range_by_unit` on RSBP and AGE); no derivation |
| Sites | 25, one per R_ist `LocationOID` `SITE.<HOSPNUM>`; site id = hospital number |
| Vault | `vault.db`, study IST-1, 25 sites, **0 casebooks** |

### 2B.2 Schedule and forms

The schedule is the one of the R_ist ODM, one event per event group (name = event = ODM StudyEventOID):

| Group / event | Label | Forms |
| --- | --- | --- |
| RAND | Randomisation | DM, RAND, ALLOC |
| D14 | Day 14 / discharge | TRT14, EVT14, DX14, DISCH |
| M6 | Six-month follow-up | FU6 |
| ANL | Analysis variables | DERIV (a non-visit form for the derived and analysis-only variables) |

`has_date` is false everywhere and no window is declared: the source has **no calendar date**, only the year-month of
randomisation and day offsets from randomisation. Both are items, not event dates (no date is invented). Items per form:
DM 5, RAND 18, ALLOC 6, TRT14 16, EVT14 14, DX14 5, DISCH 9, FU6 11, DERIV 28. Hospital, country and country number stay
items of DM; no IST column is dropped.

### 2B.3 Types, lengths, codelists, units

* ODM `integer` → `integer`, or `unit` with precision 0 when the item has a unit; `float` → `float` with precision 4 (the
  decimals the data carries, length 6); `partialDate` (RDATE) → `date` with `allow_unknown = ["day"]` (the value reads
  `1993-03-UN`); `text` with a CodeList → `codelist`; free text → `text` (comments length 100, COUNTRY and NCCODE 10).
  Integer lengths are the digits measured on the data plus one spare (clock parts and one-digit indicators are fixed).
  The generator asserts that every value of R_ist fits its item; the lengths were also checked once against the full
  19,435-row file.
* Codelists keep the ODM codes and the pilot codes (RXHEP `H` "Medium dose (pilot coding)", no recoding) with clean labels.
  **Two deviations from a straight reading of the ODM**, both forced by the data:
  `YN` has a third code `U` "Unknown" (IST writes U in 31 of its Y/N columns; the ODM declares only Y and N);
  `DERIV.NCCODE` is `text` (the ODM says integer; the data carries `11A` and `14F`).
* Units: AGE years, RDELAY hours, RSBP mmHg, ONDRUG days, TD days and the 13 "days elapsed from randomisation" items days.
  The unit of an item is a constant of the template (the source carries none).

### 2B.4 Rules

`sds/Rules.csv` holds the two rules that `vaultsim` can evaluate and that make sense for IST: R01 `range_by_unit` on
RAND.RSBP (mmHg 40 to 300) and R02 on DM.AGE (years 0 to 120). The ranges are wide on purpose and checked against the data:
no rule opens a query on R_ist. The XP-301 rules (age and BMI derivations, SYSBP > DIABP, date order) have no IST
counterpart.

### 2B.5 Sites

25 sites from the 25 hospitals of R_ist. Site id = the hospital number as text (`77`, not `SITE.77`): the template strips
the prefix (`regex_extract`), so the id is what a Vault site number looks like. Name `IST hospital <HOSPNUM>`; country ISO
3166-1 alpha-3 from the IST country code (UK→GBR, SOUT→ZAF, SRI→LKA, SLOV→SVN, ...); `tz` = IANA zone of the country's
capital (Australia: Sydney for Canberra; Switzerland: Zurich for Bern; Brazil: Sao Paulo for Brasilia).

### 2B.6 The mapping of R_ist onto V_ist

* Template `R_ist/template/r_ist_rave.json` (`crucible.mapping_template.v1`, `r_ist_rave`, version 1, profile `rave`,
  form set `IST-1`, rulepack `r_ist@1`): one `structure` entry per Rave object (dataset = ItemGroupOID → the form of the
  same name), site from `LocationOID`, subject from `SubjectKey`, event from `StudyEventOID`; one entry per item column
  (the Rave reader names it by its field OID, the ItemOID after its last `.`: `DM.SEX` is the column `SEX` of the object `DM`, because the engine addresses a column as `<object>.<column>`) and one constant entry per unit. Codelist items go through one enum
  table per codelist (`ist_yn_to_code`, ...; the lower-case y, n, u that the full file carries map to the upper-case code).
* Rulepack `R_ist/rulepack/` (`r_ist`, version 1): `date-ym-un` reads the ODM year-month as a partial date with an unknown
  day (`partial = un`, no imputation) and `text-trim` reports surrounding whitespace. Sentinels, units and ranges are empty;
  IST's `99` = unknown local time is left to triage. `subject_shapes.toml` declares the two legitimate subject shapes
  (`IST-###-#####` and `IST-##-#####`, one-digit site codes in the real data; `docs/13` §3.4).
* These files are written by `write_r_ist_mapping()` of `v_ist.py`; they are **not** part of the R_ist manifest.

### 2B.7 Output files

`README`, `cde.json`, `sds/{Study,Schedule,Forms,ItemGroups,Items,Codelists,UnitCodelists,Rules}.csv`, `sites.csv`,
`vault.db`, `variants/no_sds/cde.json`, `seed.json`, `EXPECTED.json` (facts only: design counts, items by form and type,
codelist sizes, unit items, sites by country, codes of the data outside a codelist (none), an empty vault), `MANIFEST.json`.
Attribution of the IST-1 dataset (ODC-By v1.0) is kept in the README and in §9.

## 3. A_control

### 3.1 Source and licence

- **Input:** the SDTM datasets of the **CDISC SDTM/ADaM Pilot Project, study CDISCPILOT01**, as published
  in the PHUSE **`phuse-scripts`** repository (repository under the MIT licence; the data themselves under
  CDISC's terms, which require attribution and do not allow redistribution of altered copies, §9).
- **Used unmodified as input.** The generator **downloads** the pinned upstream files (pinned repository
  commit and SHA-256 per file in `testdata/A_control/UPSTREAM.lock.json`) and refuses any file whose hash
  differs. The upstream files are **not committed**: the pilot `AE` and `MH` datasets contain MedDRA-coded
  columns, and committing them would redistribute MedDRA content (§9).
- **The derived package is not committed either** (it is an altered form of CDISC data). It is regenerated
  locally by one command (§7.4); `MANIFEST.json` and `EXPECTED.json`, which are committed, let anyone check
  that they regenerated the same bytes. ⚠️ This reading of the CDISC terms must be confirmed by the owner.
- **No coded dictionary content is carried:** MedDRA columns (`AELLT`, `AELLTCD`, `AEDECOD`, `AEPTCD`,
  `AEHLT`, `AEHLTCD`, `AEHLGT`, `AEHLGTCD`, `AEBODSYS`, `AEBDSYCD`, `AESOC`, `AESOCCD`, `MHLLT`, `MHDECOD`,
  `MHHLT`, `MHHLGT`, `MHBODSYS`) and possibly WHODrug-derived columns (`CMDECOD`, `CMCLAS`) are dropped by
  the converter. Coding is not part of a casebook load; any test that needs a dictionary uses the
  **placeholder dictionary** of §9.

### 3.2 Conversion to a legacy-EDC export package (Design)

The converter re-expresses the SDTM data as the **`generic_odm` legacy export** of §6.2: one XPT per CRF
dataset with structural columns, an `odm.xml` with the CRF data and its synthetic history, `queries.csv` and
`attributes.csv`. It is a pure function of the upstream files and the seed.

| Pilot dataset | Input rows | Export dataset | What the converter does |
| --- | --- | --- | --- |
| `DM` | 306 | `DM` (CRF) | Subject = `USUBJID`; site = `SITEID`. Carries `RFICDTC` → `RFICDAT`, `AGE`, `AGEU`, `SEX`, `RACE`, `ETHNIC`, `COUNTRY`, `ARMCD`; carries `DTHFL` (no target item in version 1, kept on purpose to exercise the triage, §3.6). Other SDTM derivations (`RF*DTC` except `RFICDTC`, `ACTARM*`, `DMDY`…) are not carried |
| `SV` | 3,559 | `SV` (CRF) | One row per visit: event by the visit map (§3.3), legacy repeat key, `SVSTDTC` → `SVSTDAT` |
| `VS` | 29,643 | `VS` (CRF) | **Pivoted** to one row per (subject, visit, time point): `VSTESTCD` values become the six result columns with their unit columns; `VSPOS`, `VSTPT` carried; tests without a position (temperature, weight, height) attach to the first row of the visit by (`VSTPTNUM`, `VSPOS`). `VSLOC`, `VSSTAT` and the `VSSTRES*` columns are not carried |
| `LB` | 59,580 | `LB` (central-lab transfer, not CRF) | Long, one row per test, as a lab transfer file (§6.2): `VISIT` text, `LBDTC` → SAS numeric datetime `LBDTM`, `LBCAT`, `LBTESTCD`, `LBORRES`, `LBORRESU`, `LBORNRLO`, `LBORNRHI`, `LBNRIND`. No audit history (external data) |
| `AE` | 1,191 | `AE` (CRF, log) | `AETERM`, dates, `AESEV`, `AESER`, the six seriousness flags, `AEREL`, `AEACN`, `AEOUT`; MedDRA columns dropped |
| `CM` | 7,510 | `CM` (CRF, log) | `CMTRT`, `CMINDC`, `CMDOSE`, `CMDOSU`, `CMDOSFRQ`, `CMROUTE`, dates; `CMDECOD`, `CMCLAS` dropped |
| `EX` | 591 | `EX` (CRF, log) | All exposure columns of §2.3 |
| `MH` | 1,818 | `MH` (CRF, log) | `MHTERM`, `MHCAT`, `MHSTDTC` → `MHSTDAT`; MedDRA columns dropped |
| `DS` | 596 | `DS` (CRF) | `DSCAT`, `DSDECOD`, `DSTERM`, `DSSTDAT`; every record goes to event `EOT` |
| `QS` | 121,749 | `QS` (CRF) | Carried long: export columns `QSCAT`, `QSTESTCD`, `QSORRES`, `QSDAT` (from `QSDTC`, else the visit date) after the structural columns. **V_vault version 1 has no questionnaire form**: every `QS` column is `NO_TARGET_ITEM`. `QSCAT`, `QSTESTCD`, `QSORRES` → triage `CLINICAL` → a **new-form design change** (§3.6, H-249); `QSDAT` equals the visit date (`SV.SVSTDAT`, mapped to the event date) of the same subject and legacy event on every row → triage `REDUNDANT`, not proposed (H-255) |

- **Dates as entered.** ISO 8601 `--DTC` values are written as CRF text `DD MON YYYY`; unknown parts become
  `UN` (day) and `UNK` (month): `2010` → `UN UNK 2010`, `2011-05` → `UN MAY 2011`.
- **Values as entered.** Codelist values stay as the pilot has them (CT submission values, e.g.
  `BLACK OR AFRICAN AMERICAN`, `Xan_Hi`, `THOU/uL`); resolving them to design codes is the mapping's job
  (§3.6). The converter never maps to codes.
- **Sites** `701`–`718` and the subject keys of the pilot are kept.

### 3.3 Visit map (pilot visit → V_vault event)

The visit map is part of A_control's **mapping template** (`docs/24` §4.3), not of the converter: the
export keeps the pilot's visit names in `SV.VISIT` and in the lab transfer, and the template maps them.

| Pilot visit | Event | Pilot visit | Event |
| --- | --- | --- | --- |
| `SCREENING 1` | `SCR` | `WEEK 16` | `WK16` |
| `BASELINE` | `BL` | `WEEK 20` | `WK20` |
| `WEEK 2` | `WK02` | `WEEK 24` | `WK24` |
| `WEEK 4` | `WK04` | `WEEK 26` | `EOT` |
| `WEEK 8` | `WK08` | `AE FOLLOW-UP` | `FU` |
| `WEEK 12` | `WK12` | **every other visit** (`SCREENING 2`, `WEEK 6`, `WEEK 10 (T)`, `AMBUL ECG …`, `RETRIEVAL`, `UNSCHEDULED x.y`…) | `UNS`, `event_group_seq` by (visit date, `VISITNUM`) |

Scheduled events with no pilot visit (for example the 52 screen failures after `SCR`) are left **absent**,
not marked did-not-occur (decision recorded in `decisions.json`, §4.3).

### 3.4 Synthetic additions (by script, seeded)

The pilot has no EDC history. The converter adds a small, deterministic one:

| Addition | Rule |
| --- | --- |
| Users | Role identifiers only, no names: `site<id>.crc1`, `site<id>.crc2`, `site<id>.pi`, `dm.reviewer1` |
| Audit trail | One `Insert` `AuditRecord` per non-empty CRF item value (time = record date 09:00 site time + seeded minutes); plus **3,000** `Update` records on seeded values, each with a reason for change and the previous value kept as an earlier transaction |
| Signatures | One `Signature` per subject at `SubjectData` level by `site<id>.pi`, dated on the subject's last `DS` date, for subjects with a `DS` record |
| Attributes | `SDV` on every `DM` and `AE` form; `FREEZE` on subjects with a `COMPLETED` disposition; `LOCK` on none |
| Queries | **400** query threads on seeded CRF items (1–4 messages each, statuses Open → Answered → Closed); **12** of them are **form-level** (→ `QUERY_NOT_TRANSFERABLE`) |
| Vault | **No own vault instance** (`vault_a.db` is dropped, H-253). A_control migrates into the resident vault (§1 rule 2) after `vaultsim add-sites` registers sites `701`–`718`; in standalone mode into a fresh copy of `vault.db` with the same sites added. Its subjects keep the pilot ids, which never collide with XP-301 ids |

### 3.5 Row counts

| Dataset | `DM` | `SV` | `VS` | `LB` | `AE` | `CM` | `EX` | `MH` | `DS` | `QS` | **Total** |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Pilot input rows | 306 | 3,559 | 29,643 | 59,580 | 1,191 | 7,510 | 591 | 1,818 | 596 | 121,749 | **226,543** |

The nine datasets other than `QS` total 104,794 rows; `QS` brings the set to the "≈ 225k rows" of the
round-5 case. Export row counts equal input counts except `VS` (pivoted); the exact export counts are in
`EXPECTED.json`.

### 3.6 Known findings (what "control" means)

A_control must run end to end with **no finding other than these**. Any other finding is a defect of
CRUCIBLE, of the converter, or of the template, and is investigated, not accepted.

| # | Finding | Expected outcome |
| --- | --- | --- |
| A-F1 | `QS` has no target form | `NO_TARGET_ITEM` → triage per column (H-249, H-255). `QSDAT`: **`REDUNDANT`** — declared function "`QSDAT` = `SV.SVSTDAT` of the same subject and legacy event (`EVENTOID`, `EVENTSEQ`)", the visit date that is mapped to the event date; checked on **121,749 of 121,749** rows, 0 counter-examples → `NO_INFORMATION`, one register entry with its proof, not proposed. `QSCAT`, `QSTESTCD`, `QSORRES`: `CLINICAL` → exhaustive search finds no form → **design change `DC-A-01`, `kind = new_form`**: one repeating form `QS`, one repeating item group `QS` with the long-format items `QSCAT` (sponsor codelist of the 6 observed instruments), `QSTESTCD` (text, 8), `QSORRES` (text, 20) (types, lengths and codelists from the observed values, CDISC CT where a codelist matches; `required = false`; no rules), placed in the events where the pilot recorded `QS` plus `UNS`. Scripted in `decisions.json` (`A-D01`): proposed by the Operator, approved item by item by the Supervisor, sponsor's sign-off attached, applied by `vaultsim apply-design-change` (casebook version 2); re-baseline and GATE 2 again. **121,749 rows carried**; no `ARCHIVED_ONLY` |
| A-F2 | `DM.DTHFL` has no target item | `NO_TARGET_ITEM` → triage (H-249). **Rule:** `REDUNDANT` if, on **every** row, `DTHFL = Y` exactly when the subject has a `DS` record with `DSDECOD = DEATH` (declared function of the mapped `DS` disposition, empty otherwise) → `NO_INFORMATION`, one register entry with its proof; if one row breaks it, `CLINICAL` → one more item proposed in a design change on form `DM` (`DTHFL`, codelist `NY`), approved and applied like A-F1. The generator does not alter the pilot data: the oracle (§8.1) evaluates the rule on the pilot rows and writes the outcome to `EXPECTED.json` |
| A-F3 | CT submission values and pilot arm codes instead of design codes | Resolved by the template's `map_enum` (`docs/21` §1); no `CODELIST_CODE_UNKNOWN` |
| A-F4 | Lab units `THOU/uL`, `MILL/uL` (synonyms of `10^3/uL`, `10^6/uL`) and `NO UNITS` | `map_enum` to `E3_UL`, `E6_UL`; `NO UNITS` → empty unit by a declared sentinel rule |
| A-F5 | Weight in `LB`, height in `IN` | `normalize_unit` to `KG`, `CM` (exact factors, `docs/13` §5.1) |
| A-F6 | Partial dates (`CM`, `MH`, year or year-month only) | Loaded as `yyyy-UN-UN` / `yyyy-MM-UN`; no T5 |
| A-F7 | Visits outside the XP-301 schedule | Placed in `UNS` with deterministic sequences (§3.3) |
| A-F8 | 12 form-level queries | `QUERY_NOT_TRANSFERABLE`, exclusion register (non-data item; full history in the archive); 388 carried |
| A-F9 | Signatures | Every `ESIG` gets the exclusion-register entry for original signer and date (`docs/23` §7.2) |
| A-F10 | Audit trail | Every `AuditRecord` archived with its join key (`docs/23` §6.1) |

Expected design gap: 3 items (A-F1) + 1 if A-F2 is `CLINICAL`, below `max_new_items_per_study` = 10 (H-255:
`QSDAT` is `REDUNDANT`, so it is not an item).
Expected `SPONSOR_DECLINED`: none. (H-249)

Expected T5 rows: **none known**. The oracle (§8.1) computes T5 independently; if it finds any (for example
a pilot value longer than its item), they are listed in `EXPECTED.json` with their source address and this
table is updated.

---

## 4. B_poor

B_poor is a **small synthetic study on the XP-301 design**, built clean and then injected with the defects
of §4.1. Every injected defect sits on a **different source row** (the generator enforces it), so each
expected outcome is exact. Subject `XP301-003-8016` (`BP-11`) and the collision subjects (`BP-31`) receive
no other defect. Subject numbers are `8001`–`8999` except the two collision subjects (§2.7, H-253).

**Base study (before injection):**

| Item | Value |
| --- | --- |
| Sites | `001` (18 subjects, including the collision subjects `XP301-001-9001` and `XP301-001-9002`), `002` (16), `003` (16) |
| Subjects | 50 |
| Scheduled events | 550 (50 × 11): 530 occurred, 20 did not occur (declared by the plan) |
| `SV` | 530 rows |
| `VS` | 530 rows (one per occurred event, the six results of XP-301) |
| `LB` (central transfer) | 9,540 rows (530 × 18 tests) |
| `LBLOC` (local-lab CRF) | 120 rows (sites `002` and `003` only) |
| `AE` | 150 rows |
| `CM` | 200 rows |
| `DM` | 50 rows, plus column `ETHOTH` (`BP-26`) |
| `SC` (subject characteristics, no target form in version 1) | 50 rows (`BP-27`) |
| Extra columns for the triage (H-249) | `CM.CMDOSTXT` (`BP-38`), `AE.AESERDEC` (`BP-39`), `VS.LSTCHGDT` (`BP-40`), `AE.AECONTRT` (`BP-41`) |
| Legacy queries | 120 threads |
| Date conventions | Site `002` writes `LBLOC` dates `dd/mm/yyyy`; site `003` writes `mm/dd/yyyy` |

Injected rows (duplicates, orphans, extra visits) add to these counts; the final counts are in
`EXPECTED.json`. The scripted human decisions are in `decisions.json` (§4.3).

### 4.1 Defect catalogue

Columns: **Where** = dataset and column (or file) in the source package; **How many** = injected cases;
**Expected** = `reason_code`, profile (`docs/03` §6) and outcome after the scripted decisions. "Register" = an
entry in `crucible.loss_register.v1` (`docs/23` §7; key `exclusion_register` of `EXPECTED.json`). Since H-249 and H-250 no catalogue row ends as a
person's accepted loss of source data: a row or column leaves the target only as `NO_INFORMATION` (with
its proof) or `SPONSOR_DECLINED` (with the sponsor's external sign-off scripted in `decisions.json`), and
`SKIP` is used only for `NO_INFORMATION` rows. Rows marked *variant* live in their own package under
`B_poor/variants/` because they stop the run (§4.2).

| Id | Defect | Where | How many | Expected `reason_code` / profile / outcome |
| --- | --- | --- | --- | --- |
| `BP-01` | XPT file cut in the middle of a record | *variant* `truncated_xpt`: `VS.xpt` loses its last 100 bytes | 1 file | GATE 1 stops, `EXTRACT_ABORTED`, `defect_class = structural`, exit code 2; no extract is kept |
| `BP-02` | XPT file cut at a record boundary | *variant* `truncated_rows`: last 5 rows removed from `AE.xpt`, `odm.xml` intact | 5 rows | The XPT/ODM consistency check of the source profile finds 5 ODM records with no XPT row → GATE 1 stops, `EXTRACT_MISMATCH` |
| `BP-03` | Non-UTF-8 bytes (Windows-1252 `0x96`, `0xE9`) in a source declared UTF-8 | `CM.CMTRT` | 4 cells | `ENCODING_INVALID`, RAW `ERROR`, **T5** → `CORRECT` ×4 |
| `BP-04` | Unicode hyphens U+2010, U+2011, U+2013, U+2212 | `AE.AETERM` ×4, `CM.CMTRT` ×4 | 8 cells | Rulepack rule `ascii_hyphen` (declared in B_poor's rulepack) → **T2**; only U+002D in the package; each replacement reported. Without the rule the package lint stops the sink (`docs/23` §5.1, Encoding) |
| `BP-05` | Exact duplicate rows | `VS` | 2 rows | `DUPLICATE_ROW` (GATE 1); the second copy **T5** → `SKIP` ×2 → `NOT_SENT`; `NO_INFORMATION` (identical on every cell to a loaded row), register entry with the proof (H-250) |
| `BP-06` | Same structural key, different values | `LB` (subject, visit, test) | 3 pairs (6 rows) | `KEY_CONFLICT`, **T5** ×6 → 2 pairs: `CORRECT` of the test code of one row (the site confirms a transcription error), both rows loaded; 1 pair: `CORRECT` one row, the other **`LOAD_SUPPLEMENTAL`** (the sponsor confirms it is an invalid repeat sample; external sign-off `SPN-02` scripted, H-266) → loaded whole into `LBSUPP` with `SUPPREASON = KEY_CONFLICT (SPN-02)` and its source key, final status `LOADED_CREATED`; no `ARCHIVED_ONLY`, no register entry |
| `BP-07` | Subject not in `DM` | `AE.SUBJID` | 2 rows | `ORPHAN_REFERENCE`, **T5** → `CORRECT` ×2 of the subject key (the site names the right subject) → loaded (H-250) |
| `BP-08` | Visit with no event record for that subject | `LBLOC` | 3 rows | `HIERARCHY_INCOMPLETE`, **T5** → policy `CHANGE_OPS` → **`assign_unscheduled`** ×2 (placed in event group `UNS`, original visit kept in the RAW shadow and the archive) + `CORRECT` ×1 (same shape as XP-301's 35 + 2, `docs/21`, H-250) |
| `BP-09` | Event key missing | `VS.EVENTOID` empty | 2 rows | `HIERARCHY_INCOMPLETE`, **T5** → `CORRECT` ×2 (event taken from the visit date) |
| `BP-10` | Event not in the design | `SV.EVENTOID = WK06`, with its `VS` row and 18 `LB` rows each | 4 `SV` rows (+ 4 `VS` + 72 `LB`) | `SV` rows `HIERARCHY_INCOMPLETE`, **T5** ×4; their 76 children wait for the parent decision (H-183) → policy `CHANGE_OPS` → **`assign_unscheduled`** ×4: each visit becomes an occurrence of `UNS` and its 76 children follow it; **80 rows loaded**, none in the register (H-250) |
| `BP-11` | Quarantined subject cascades | `DM` row of `XP301-003-8016` (its `SEX` is empty, counted in `BP-12`) | 1 subject | `QUARANTINE` of the `DM` row while the site is asked → every child row of the subject (`SV`, `VS`, `LB`, `LBLOC`, `AE`, `CM`) **`PARENT_QUARANTINED`**, listed grouped by parent; the site's answer arrives before sign-off 2: `CORRECT` of `SEX` + `RELEASE_QUARANTINE` → the subject and all its rows loaded. Quarantine left at sign-off 2: **0** (H-250); **236** child rows: `SV` 11, `VS` 11, `LB` 198, `LBLOC` 7, `AE` 4, `CM` 4, `SC` 1 (H-254) |
| `BP-12` | Required value missing | `DM.SEX` ×2, `AE.AETERM` ×1, `SV.SVSTDAT` (occurred event) ×2 | 5 cells | `REQUIRED_MISSING`, **T5** → `CORRECT` ×5 (one of them after the quarantine of `BP-11`) (H-250) |
| `BP-13` | Text in a numeric item | `VS` pulse `72 bpm`, pulse `seventy`, systolic `120/80` | 3 cells | `TYPE_MISMATCH`, **T5** → `CORRECT` ×3 |
| `BP-14` | Impossible date | `AE.AESTDAT = 31 FEB 2025` | 2 cells | `OUT_OF_RANGE`, value `ERROR`, **T5** → `CORRECT` ×2 |
| `BP-15` | Partial date where allowed (`UN`) — **control** | `AE.AESTDAT` `UN JAN 2025` ×6; `CM.CMSTDAT` `UN UNK 2019` ×8 | 14 cells | No finding: **T1**, wire values `2025-01-UN`, `2019-UN-UN` |
| `BP-16` | Partial date where not allowed | `DM.RFICDAT = UN MAR 2025` | 2 cells | `TYPE_MISMATCH`, **T5** → `CORRECT` ×2 |
| `BP-17` | Ambiguous date format `dd/mm` vs `mm/dd` | `LBLOC.LBDAT` (both parts ≤ 12, day ≠ month) | 14 cells (+ 3 with day = month, not counted) | `AMBIGUOUS_FORMAT`; the signed per-site policy resolves them → **T3**. *Variant* `no_date_policy`: 14 **T5**, `manual_review_count` = 59 > 50 (H-249: 45 + 14) → GATE 2 does not pass (`docs/04` §2.16) |
| `BP-18` | Text longer than the item | `AE.AETERM` 230 characters | 2 cells | `LENGTH_EXCEEDED`, **T5**, never truncated (H-221) → `CORRECT` ×2 |
| `BP-19` | More decimals than the item's precision | `VS` temperature `37.25` | 2 cells | `TYPE_MISMATCH`, **T5** → `CORRECT` ×2 (no silent rounding) |
| `BP-20` | Value outside a declared soft range | `VS` systolic 300, 310; pulse 0, 250; weight 350 kg | 5 cells | `OUT_OF_RANGE`, **T4**, one pattern → amendment `ACCEPT` → **T2** |
| `BP-21` | Convertible unit mismatch | `VS` weight in `LB`, height in `IN`, all of site `003` | 161 `VS` rows of site `003`, 322 cells (H-254) | `normalize_unit` lb → kg, in → cm → **T2** (same shape as XP-301's `P-024`); not a loss (`docs/23` §7.2) |
| `BP-22` | Unit not in the unit codelist | `VS` temperature unit `K` ×2; `LBLOC` glucose in `mmol/L` ×3 | 5 cells | `CODELIST_CODE_UNKNOWN`. Temperature: **T5** → `CORRECT` ×2. Glucose: no existing code has the same meaning and no exact conversion exists → **codelist extension** design change `DC-B_poor-03` (`kind = codelist_extension`): code `MMOL_L` = mmol/L added to `LBUNIT` (CDISC CT unit), approved, applied by `vaultsim apply-design-change` before sign-off 1; after the re-baseline the 3 cells resolve by `map_enum` (**T2**), not T5 (H-249) |
| `BP-23` | Code not in the codelist | `DM.RACE = CAUCASIAN` ×2; `AE.AESEV = 4` ×2 | 4 cells | `CODELIST_CODE_UNKNOWN`, **T5** → `CORRECT` ×4 |
| `BP-24` | Labels instead of codes | `DM.SEX` `Male`/`Female` at site `002` (16); `AE.AESEV` `Mild`/`Moderate` (12) | 28 cells | The template's label → code `map_enum` resolves them; no T5. *Variant* `no_label_lookup`: 28 **T5** `CODELIST_CODE_UNKNOWN` in two patterns; `manual_review_count` = 73 > 50 (H-249: 45 + 28) → GATE 2 does not pass |
| `BP-25` | Sentinels in a result | `LBLOC.LBORRES` `ND` ×3, `-99` ×2 | 5 cells | Rulepack sentinels → `MAP_NULL` → **T2** |
| `BP-26` | Clinical column with no casebook item | `DM.ETHOTH` (ODM item `ETHNIC_OTHER_TEXT`, §6.2) | 6 non-empty cells | `NO_TARGET_ITEM` → triage **`CLINICAL`** → search finds no item → **design change `DC-B_poor-04`** adds the repeating supplemental form `DMSUPP` with `ETHOTH` (RAW-exact; no edit checks), approved and applied; every DM row has a `DMSUPP` row (6 cells carry `ETHOTH`), outcome **`NEW_ITEM`**. No source column is declined (H-265). `DC-B_poor-05` extends `DMSUPP` with every DM column plus `SUPPREASON` and `SUPSRCKEY` for the decided rows (H-266) |
| `BP-27` | Dataset with no target form | `SC` (one row per subject: `SCEDU` education level, `SCHAND` handedness) | 50 rows | `NO_TARGET_ITEM` → triage **`CLINICAL`** → **design change `DC-B_poor-02`, `kind = new_form`**: form `SC` in event `SCR`, one item group `SC`, items `SCEDU` and `SCHAND` (study codelists from the observed closed sets); approved, applied, re-baselined; **48 rows carried** in `SC`; the 2 rows of the `BP-31` collision subjects are loaded whole in `SCSUPP` (H-266); no row is `ARCHIVED_ONLY` because of the design (H-249, H-254) |
| `BP-28` | Legacy queries that cannot be carried | `queries.csv` | 13 of 120 | `QUERY_NOT_TRANSFERABLE` ×13: form-level 6, subject-level 1, message > 500 characters 2, status `DELETED` 2, first message not Open 1, two Answered in a row 1. Exclusion register; full history archived. **Control:** 2 queries with 64-character ids are carried with a deterministic short id (`docs/23` §6.2). Carried: 107 |
| `BP-29` | Value changes with no audit record | `odm.xml` vs XPT | 7 values | 4 values whose XPT value differs from the last ODM transaction; 3 `ItemData` with no `AuditRecord`. The audit archive completeness check (`docs/23` §6.1) lists 7 gaps with `SUSPECT_EVIDENCE`; the XPT value is migrated; the gaps are shown at sign-off 2 |
| `BP-30` | Attribute on an object that does not exist | `attributes.csv`, `LOCK` on a missing form | 2 rows | `ORPHAN_REFERENCE`; not carried; exclusion register |
| `BP-31` | Subject already exists in the target | Subjects `XP301-001-9001`, `XP301-001-9002` (also in `vault.db`, §2.7) | 2 subjects | The **461** rows (231 + 230) are decided **`LOAD_SUPPLEMENTAL`** with reason `DEST_COLLISION` and the sponsor's external sign-off `SPN-03` (H-266): the site-entered casebooks are never overwritten; the rows are loaded whole into the dataset's supplemental forms (`SVSUPP` 22, `VSSUPP` 22, `LBSUPP` 396, `AESUPP` 4, `CMSUPP` 13, `SCSUPP` 2, `DMSUPP` 2) beside the existing subject, each with `SUPPREASON = DEST_COLLISION (SPN-03)` and its source key. Final status `LOADED_CREATED`, no `ARCHIVED_ONLY`, no register entry; the site's forms are untouched (H-253) |
| `BP-32` | Target rejects a form | `vaultsim` inject `reject` (first load only): `VS` form of `XP301-002-8004` at `WK08` | 1 form | `DEST_REJECTED`; `vaultsim`'s report lists 1 `Failed-Parent` item group (the form's own `VS` item group); the 18 `LB` item groups of that event that the plan declares dependent are not sent: `HELD` with `PARENT_NOT_LOADED` (same shape as XP-301's 6 / 23; H-254); all 19 loaded by the corrective child run before close (H-250) |
| `BP-33` | Target alters or loses data silently | *variant* run with `vaultsim` inject `mutate` (2 values changed) and `drop_unlisted` (1 item group lost, not listed) | 3 | GATE 5.5 `READBACK_MISMATCH` ×3 (2 migration differences, 1 "missing, not reported", `docs/23` §8.4). With no inject: **0** |
| `BP-34` | Study rules change data after the load | `vaultsim --rules on` | `R01` on 3 subjects (source `AGE` ≠ computed); `R02` on every loaded `VS` record with weight and height (512, summed over loads 1 and 3: 511 + 1; H-254); `R03` on 3 `VS` records (systolic ≤ diastolic) | `RULE_EFFECT`, matched to the SDS rule list; 3 system queries counted apart from migrated queries. With `V_vault/variants/no_sds/`: all flagged for review, none accepted |
| `BP-35` | PHI canaries | `AE.AETERM` with canary tokens `CANARY-<hex>` | 3 cells | **T1** (valid text); test 59: never in logs, events, errors or dumps |
| `BP-36` | Later extract for cutover | *variant* `delta`: same study 2 weeks later — 2 subjects added (site `003`), 12 item values changed, 1 `AE` form removed; after the first load, `vaultsim edit` changes 1 loaded value | 2 / 12 / 1 / 1 | Extract diff `ADDED` 2 subjects' rows, `CHANGED` 12, `REMOVED` 1 (`docs/22` §4); the edited value is held with `DEST_MODIFIED_SINCE_LOAD` at the corrective reload |
| `BP-37` | Source changed after the declared freeze | *variant* `changed_after_freeze`: one byte of `CM.xpt` changed after `source_freeze_ref` | 1 file | GATE 5.1 `EXTRACT_MISMATCH` after `SOURCE_FINGERPRINT_CHECKED` (`docs/04` §1.0.3) |
| `BP-38` | Column never used | `CM.CMDOSTXT` (dose as free text, empty on every row) | 200 cells, all empty | `NO_TARGET_ITEM` → triage **`EMPTY`** → `NO_INFORMATION`; column `dropped` (`INTENTIONAL_DROP`); register entry with the proof (200 of 200 cells null or blank) (H-249) |
| `BP-39` | Decode of a mapped code | `AE.AESERDEC` = `Yes` / `No`, the decode of mapped `AE.AESER` | 152 cells (150 base rows + 2 added `AE` rows, H-254) | `NO_TARGET_ITEM` → triage **`REDUNDANT`**: declared function `decode(NY, AESER)` holds on 152 of 152 rows, 0 counter-examples → `NO_INFORMATION`; register entry with the proof (H-249) |
| `BP-40` | Legacy system metadata | `VS.LSTCHGDT` (legacy last-change timestamp), in the `generic_odm` profile's technical list (§6.2) | 536 cells (530 base rows + 6 added `VS` rows, H-254) | `NO_TARGET_ITEM` → triage **`TECHNICAL`** → `NO_INFORMATION` (the value is in the audit archive); register entry (H-249) |
| `BP-41` | Clinical column with no item, approved | `AE.AECONTRT` ("treatment given for the event", `Y`/`N`) | 152 cells | `NO_TARGET_ITEM` → triage **`CLINICAL`** → the five closest items rejected (evidence in the proposal) → design change `DC-B_poor-01`: item `AECONTRT` on form `AE`, codelist `NY` (existing, CDISC CT), `required = false`; proposed by the Operator, approved by a **different** Supervisor identity with re-authentication (a self-approval attempt is refused, `CAPABILITY_DENIED`), sponsor's sign-off attached, applied by `vaultsim apply-design-change`, verification `EXACT`, re-baseline, GATE 2 and sign-off 1 again; **152 cells carried** (H-249, H-254) |
| `BP-42` | Design gap too large | *variant* `design_gap`: 8 more `CLINICAL` columns added to `CM` (`CMX01`–`CMX08`) | 8 columns | Proposed items 4 (main package: `BP-26` 1, `BP-27` 2, `BP-41` 1) + 8 = **12 > 10** (`max_new_items_per_study`) → study `BLOCKED` with **`DESIGN_GAP_TOO_LARGE`**; no proposal can be submitted (H-249) |

**Totals in the main package** (no variant): T5 rows not inherited = 4 (`BP-03`) + 2 (`BP-05`) + 6 (`BP-06`)

- 2 (`BP-07`) + 3 (`BP-08`) + 2 (`BP-09`) + 4 (`BP-10`) + 5 (`BP-12`) + 3 (`BP-13`) + 2 (`BP-14`) + 2 (`BP-16`)
- 2 (`BP-18`) + 2 (`BP-19`) + 2 (`BP-22`, temperature only: the 3 glucose cells resolve after the codelist
extension, H-249) + 4 (`BP-23`) = **45 ≤ 50** (`max_manual_review_records`; B_poor's project config sets it
to 50 explicitly). The catalogue has **42 rows** (`BP-01`–`BP-42`).

**Source outcomes in the main package (H-249, H-250, H-255):** columns `NO_INFORMATION` 11 (`BP-38` `EMPTY`,
`BP-39` `REDUNDANT`, `BP-40` `TECHNICAL`, and the other closed-list columns of §6.2, `TECHNICAL` with no
seeded defect: `RECORDID` in the 7 CRF datasets and `LB.ACCSNUM`); 82 columns triaged or mapped, 67
structural-key columns; `NEW_ITEM` 4 columns (`BP-26` in `DMSUPP` `DC-B_poor-04`, `BP-27` ×2 in `SC`
`DC-B_poor-02`, `BP-41` in `AE` `DC-B_poor-01`) plus the codelist code `BP-22` `MMOL_L` in `DC-B_poor-03`;
`DC-B_poor-05` extends `DMSUPP` and creates `SVSUPP`, `VSSUPP`, `LBSUPP`, `AESUPP`, `CMSUPP` and `SCSUPP` (H-266);
`SPONSOR_DECLINED` columns 0, rows 0; rows `NO_INFORMATION` 2 (`BP-05`); rows `LOADED` 11,258, of which the
**462** rows decided `LOAD_SUPPLEMENTAL` (`BP-06` 1 copy and the 461 `BP-31` rows) are loaded whole in the
supplemental forms (`LBSUPP` 397, `SVSUPP` 22, `VSSUPP` 22, `AESUPP` 4, `CMSUPP` 13, `SCSUPP` 2, `DMSUPP` 2),
beside the 48 `DMSUPP` rows that carry `DM.ETHOTH` for every DM row; rows placed by `assign_unscheduled` 82
(`BP-08` 2, `BP-10` 80); quarantined rows at sign-off 2: 0; no row or column is `ARCHIVED_ONLY`. The register
(`exclusion_register`) holds **31 entries** (H-254, H-255, H-266): 11 `NO_INFORMATION` columns, 2 duplicate rows,
13 queries, 2 attributes, the audit trail, the signatures and the query authorship; each is listed with its
count in `EXPECTED.json`.

> **Names used.** `KEY_CONFLICT`, `SUSPECT_EVIDENCE`, `EXTRACT_ABORTED` and `EXTRACT_MISMATCH` are existing
> codes of `docs/03` §5 used for the closest meaning: `EXTRACT_MISMATCH` here also covers two files of one
> source package that disagree (`BP-02`), and `SUSPECT_EVIDENCE` a value whose legacy history is incomplete
> (`BP-29`). If `docs/03` later adds a dedicated code, this table follows it.

### 4.2 Variants

| Variant | Based on | Change | Used by |
| --- | --- | --- | --- |
| `truncated_xpt` | Main package | `BP-01` | Tests 80, 99 |
| `truncated_rows` | Main package | `BP-02` | Tests 80, 99 |
| `no_date_policy` | Main package + decisions | Per-site date policy removed (`BP-17`): `manual_review_count` = 59 > 50 | Tests 10, 99 |
| `no_label_lookup` | Main package + template | Label lookups removed (`BP-24`): `manual_review_count` = 73 > 50 | Tests 97, 99 |
| `mutate` | Main package, `vaultsim` inject | `BP-33` | Tests 85, 99 |
| `delta` | Main package, later extract | `BP-36` | Tests 55, 69, 71 |
| `changed_after_freeze` | Main package | `BP-37` | Test 70 |
| `design_gap` | Main package + 8 `CM` columns | `BP-42` (H-249) | Tests 99, 107 |
| `no_sponsor_signoff` | Main package + decisions | The sponsor's sign-off of `BP-26` removed: sign-off 2 refused while the decision is pending (H-249) | Tests 99, 108 |

A variant is stored as a **patch over the main package** (`variant.json`: the files it replaces, each with
its hash) plus the replaced files, so a variant never duplicates the whole package.

### 4.3 Scripted decisions

Human decisions are part of the expected outcome, so they are **data**: `B_poor/decisions.json` lists, per
defect id, the decision (`CORRECT` with the corrected value, `SKIP` of a `NO_INFORMATION` row, a temporary
`QUARANTINE` and its release, policy including `assign_unscheduled`, amendment `ACCEPT`, `INTENTIONAL_DROP`
with its triage proof, each design change step — proposal, per-item review, sponsor's sign-off reference,
application — and each `SPONSOR_DECLINED` with its sponsor's sign-off reference) and the role or identity
that takes it (H-249, H-250). The test harness applies them through the normal
commands (`crucible review-rows`, `intervene`, policies; `docs/11`) as the named test identities, so
capabilities and re-authentication are exercised (`docs/03` §12); the design change steps use
`crucible design-change propose`, `review`, `export` and `verify`, and `vaultsim apply-design-change` plays
the study designer. A_control and C_massive ship their own `decisions.json`.

---

## 5. C_massive

C_massive **is study XP-301**, the reference case (`docs/10` §0.3 restates the figures; other documents
cite it). It is synthetic, of **medium quality** (defect rate 1–3 %), and its distributions are **learned
from A_control** (§5.2). Every figure below is **constructed exactly** by the generator, not sampled and
hoped for: the generator draws *which* rows carry a property with the seed, but the *count* is fixed and
asserted at the end of generation. In the resident run (§1 rule 2) C_massive is the **third** migration into
the resident vault, after A_control and B_poor; its figures below are the same in both modes except the
casebook version labels (§2.8) (H-253).

### 5.1 Fixed figures (binding; must equal `docs/10` §0.3)

| Item | Value |
| --- | --- |
| Study, design | XP-301 on V_vault (§2); source profile `generic_odm` + SAS datasets |
| Sites | 48 (`001`–`048`, countries as in §2.7) |
| Subjects (casebooks) | 6,000; ids `XP301-<site>-<nnnn>` with `nnnn` in `0001`–`7999` (disjoint from B_poor, H-253); at least 40 per site |
| Scheduled events per subject | 11 (`SCR`, `BL`, `WK02`, `WK04`, `WK08`, `WK12`, `WK16`, `WK20`, `WK24`, `EOT`, `FU`) |
| Event records | 61,212 occurred + 4,788 did not occur = 66,000 (did-not-occur declared by the plan for scheduled events with no `SV` row, `docs/04` §2.17.3) |
| Source datasets and rows | `DM` 6,000 · `SV` 61,212 · `VS` 61,212 (6 result items each) · `LB` central-lab transfer 1,101,816 (= 61,212 × 18 tests) · `LBLOC` local-lab CRF 12,480 · `AE` 14,950 · `CM` 21,330 · **total 1,279,000** |
| Central-lab tests (18) | `ALB` `ALP` `ALT` `AST` `BILI` `BUN` `CA` `CHOL` `CREAT` `GLUC` `HCT` `HGB` `K` `PLAT` `RBC` `SODIUM` `URATE` `WBC` |
| Target forms | `DM`, `VS`, `LB` (`LB` ∪ `LBLOC` with `union_tag`), `AE`, `CM` (`EX`, `MH`, `DS` stay empty) |
| Item values | The non-empty values sent in B, per pair and in total, as `docs/10` §0.3.1 states them (H-249, H-250, H-254) |
| Orphans | 37 `LBLOC` rows whose visit has no `SV` row → T5 `HIERARCHY_INCOMPLETE`; decisions **2 `CORRECT`** (the two rows of `docs/10` §0.3.3) + **35 placed in event group `UNS`** by pattern **`P-026`**, a policy `CHANGE_OPS` → `assign_unscheduled` decided in GATE 3 and applied in amendment `amd_1` (v3 → v4) with `P-024` and `P-025`; **no `SKIP`**; all 12,480 `LBLOC` rows reach B. The `UNS` event occurrences, `LB` forms and item groups this creates are those of `docs/10` §0.3.1 (H-250, H-254) |
| `P-017` | 4,104 `LBLOC` collection dates ambiguous `dd/mm` vs `mm/dd` (both parts ≤ 12, day ≠ month), resolved by a per-site date policy (T3) |
| `P-024` | `VS` weight recorded in pounds (`LB` unit) at **3 sites** chosen by the seed; resolved by `normalize_unit` in an amendment |
| `P-025` | 9 `VS` weight cells outside [20, 300] kg (soft range, T4), resolved in the same amendment |
| Legacy queries | 9,870 threads; 312 form-level → `QUERY_NOT_TRANSFERABLE`; 9,558 carried |
| Legacy audit records | 2,904,118, archived with join keys (`docs/23` §6.1) |
| No target item (H-249) | `DM.ETHNIC_OTHER_TEXT` (XPT column `ETHOTH`, §6.2; 214 non-empty of 6,000) → `NO_TARGET_ITEM` → triage `CLINICAL` → design change **`DC-C-01`**: item `ETHOTH`, "Ethnicity, other, specify", text, form `DM`, item group `DM`, `required = false`, no rules; length from the observed values (`docs/10` §0.3.1); scripted as proposed (`DOM\jbolado`), approved (`DOM\asanz`), sponsor's sign-off `DM-XP301-04-DC1`, applied by `vaultsim apply-design-change` as **casebook version 2** (standalone; the resident version is in `RESIDENT_EXPECTED.json`, §2.8); verification `EXACT`; the column is **carried** |
| `DM.AGE` (H-249) | Triage **`REDUNDANT`** → `NO_INFORMATION`: the generator writes legacy `AGE` = age in completed years at the `SCR` event date from `BRTHDAT` on **every** row (0 counter-examples; every birth date complete), so the declared function holds; Vault's `R01` (at informed consent) differs on 12 subjects, which are rule effects (`docs/10` §0.3.5) |
| Loss and exclusion register (H-249, H-250, H-254) | One entry per source column proven `NO_INFORMATION` (`EMPTY`, `REDUNDANT` with `DM.AGE` among them, `TECHNICAL`), plus the form-level queries, the legacy audit trail, the original signatures and the authorship of the carried queries; entries and counts as `docs/10` §0.3.4 states them. `SPONSOR_DECLINED`: 0 |
| Rejected at load | `vaultsim` inject `reject` (first production load only) lists **6 `VS` forms**; the generator places them so that exactly **23 `LB` item groups** depend on them (the XP-301 plan declares each post-Baseline `LB` item group with `LBTESTCD = CREAT` dependent on the Baseline `VS` form, `docs/23` §2.3; the 6 subjects left early: 5 + 4 + 4 + 4 + 3 + 3 = 23, `docs/10` §0.3) → `DEST_REJECTED` ×6, `HELD` (`PARENT_NOT_LOADED`) ×23; **all 29 loaded by the corrective child run `run_3`** before the close act (H-250) |
| T5 rows | **Only the 37 orphans**: every background defect (§5.3) is resolvable by the template, the rulepack or a pattern decision, so `manual_review_count` = 37 ≤ 50 |
| Design gap | 1 proposed item (`ETHOTH`) ≤ `max_new_items_per_study` = 10 (H-249) |

### 5.2 Generation model (learned from A_control)

`C_massive/marginals.json` holds **aggregates only**, computed once from the A_control input by
`learn_marginals` and committed (no row-level pilot data; attribution in §9):

| Aggregate | Used for |
| --- | --- |
| Age distribution (histogram by year), sex, race and ethnicity proportions, arm proportions | `DM` |
| Visit attendance per scheduled visit (survival curve from the pilot's `SV`) | Which events occur; the curve is rescaled so that exactly 61,212 occur |
| Per test and sex: mean and standard deviation of each vital sign; per lab test: log-normal parameters, units, normal range | `VS`, `LB`, `LBLOC` values |
| Adverse events and medications per subject (count histogram), severity, seriousness, relatedness, outcome, route and frequency proportions | `AE`, `CM`; totals rescaled to 14,950 and 21,330 exactly |
| Partial-date rates per date item | `AE`, `CM` dates |

- **Free text** (`AETERM`, `CMTRT`, `CMINDC`) comes from hand-written lists in the generator
  (`terms_ae.txt`: plain-language symptom phrases; `terms_cm.txt`: WHO International Nonproprietary Names).
  They are **not** MedDRA or WHODrug terms and carry no codes (§9).
- **Timeline.** First subject in 2024-03-01, enrolment over 12 months, source freeze 2025-11-15; event dates
  inside the windows of §2.2.
- **Users and history.** Role identifiers as in §3.4. Audit records are built in two parts: one `Insert` per
  non-empty CRF value (event dates included), then seeded `Update`s and form status records until the total
  is exactly 2,904,118 (the generator asserts that the inserts alone do not exceed it).
- **Queries.** 9,870 threads on seeded CRF items and forms; 312 are form-level; message counts, statuses and
  times follow A_control's synthetic distribution (§3.4).

### 5.3 Background defects (1–3 %)

Besides the binding patterns of §5.1, the generator injects background defects that **never produce T5**.
Target rates (share of rows of the dataset; exact counts in `EXPECTED.json`):

| Defect | Where | Rate | Resolution (no T5) |
| --- | --- | --- | --- |
| Lab unit written as a synonym (`mg/dl`, `THOU/uL`) | `LB` | 1.0 % | Template `map_enum` |
| Result sentinel (`ND`, `-99`) | `LB`, `LBLOC` | 0.2 % | Rulepack sentinel → `MAP_NULL` (T2) |
| Labels instead of codes for `SEX`, `RACE` | `DM`, 2 sites (all their subjects) | ≈ 2 % of `DM` | Template label → code `map_enum` |
| `AESEV` labels (`Mild`) | `AE` | 2 % | Template `map_enum` |
| Partial dates (`UN`) | `AE`, `CM` | 3 % | Allowed by the design (T1) |
| Unicode hyphens | `AE.AETERM`, `CM.CMTRT` | 0.5 % | Rulepack `ascii_hyphen` (T2) |

**Acceptance:** rows carrying any defect (binding or background) ÷ 1,279,000 is between **1 % and 3 %**; the
generator computes the ratio and fails outside the band.

---

## 5A. N_nhanes

N_nhanes is a **source set built from real public data**: the National Health and Nutrition Examination Survey
(NHANES) 2017-2018 public-use files of the CDC's National Center for Health Statistics. It follows A_control's
pattern for its upstream (pinned URL and SHA-256, a download step, a converter that writes a `generic_odm`
package, §3.1) and B_poor's pattern for seeded errors (§4). Since the settlement of §5A.6 (H-265) it is mapped
onto the XP-301 design: `template/n_nhanes_generic_odm.json`, `rulepack/`, `decisions.json`,
`design_changes/DC-N_nhanes-01..04.json`, `TRIAGE.md` and `sites.csv` are committed with the set. It still has
**no oracle load**: `EXPECTED.json` states no engine outcome, and what the engine does with it is recorded from
a real run (`IMPLEMENTATION_NOTES.md`, Block 23; `delivery/RESULTS.md` §8), not asserted by the generator.

### 5A.1 Source and licence

- **Input:** seven files `https://wwwn.cdc.gov/Nchs/Data/Nhanes/Public/2017/DataFiles/<FILE>.xpt`, SAS XPORT v5,
  with the dataset of the package each one feeds: `DEMO_J` → `DM`; `BPX_J`, `BMX_J` → `VS`; `CBC_J`,
  `BIOPRO_J` → `LB`; `RXQ_RX_J` → `CM`; `MCQ_J` → `MH`. URL, size and SHA-256 of each file are pinned in
  `testdata/N_nhanes/UPSTREAM.lock.json`. The CDC address has no version in it, so the lock pins the **bytes**: a
  file whose hash differs is refused (deleted and fetched again once; a second mismatch is an error).
- **Licence:** NHANES data are a work of the US federal government and are in the public domain. The NCHS **Data
  User Agreement** applies by use: statistical use only, no attempt to identify any participant, no linkage to
  other data to do so. Sources: `https://wwwn.cdc.gov/nchs/nhanes/` and
  `https://www.cdc.gov/nchs/policy/data-user-agreement.html`. N_nhanes is a software test of a migration engine
  and does neither.
- **Not committed:** the downloaded files (`upstream/`), the package derived from them (`source/`,
  `variants/seeded_defects/source/`) and both `inspect.db` stay local, as in A_control, although the licence
  would allow it: one rule for every set whose input comes from outside. Committed: lock, README, seed,
  `MANIFEST.json`, `EXPECTED.json`, `variants/seeded_defects/defects.json`, `template/`, `rulepack/`,
  `decisions.json`, `design_changes/DC-N_nhanes-01..04.json`, `TRIAGE.md`, `sites.csv`.
- **No coded dictionary is added.** The drug names and codes of `CM` are carried exactly as the CDC file publishes
  them (⚠️ the owner may want to confirm that carrying the published generic names is acceptable under §9's
  "no WHODrug" rule: they are not WHODrug, and nothing is redistributed because the file is not committed).
  ICD-10-CM codes are a US public code set.
- The request to the CDC server carries a generic client name and nothing else.

### 5A.2 Conversion (Design)

A pure function of the upstream files and of the synthetic visit dates (`n_nhanes/convert.py`). The subjects are
the **first 300 ascending `SEQN` that appear in `DEMO_J`, `BPX_J` and `CBC_J`** (`SEQN` is the subject key). The
**site** is a pseudo-site `SDMVSTRA-SDMVPSU` (the masked variance units, 30 sites `134-1` … `148-2`; NHANES hides
the real geography).

| Package dataset | Source file(s) | Shape |
| --- | --- | --- |
| `DM` (CRF, one row per subject) | `DEMO_J` | all 45 columns except `SEQN`, plus the synthetic `RFICDAT` |
| `SV` (CRF) | none (synthetic) | two visits per subject, `SCREENING` and `EXAM` |
| `VS` (CRF, event `EXAM`, one **wide** row per subject) | `BPX_J` + `BMX_J` | all columns of both except `SEQN`; readings 1-4 stay columns (`BPXSY1`..`BPXSY4`, `BPXDI1`..`BPXDI4`); no unit column |
| `LB` (lab transfer, **long**, not in the ODM) | `CBC_J` + `BIOPRO_J` | `LBCAT` (`CBC`, `BIOCHEM`), `LBTESTCD` = NHANES variable name, `LBTEST` = its label, `LBORRES` the value as text, `LBORRESU` the unit parsed from the label's trailing parenthesis (NHANES gives units only there); one row per non-missing value |
| `CM` (CRF, log form) | `RXQ_RX_J` | one row per drug, all columns except `SEQN` |
| `MH` (CRF, log form, one **wide** row per subject) | `MCQ_J` | all 75 columns except `SEQN`. The design's `MH` form is a list of terms; MCQ is a yes/no questionnaire, so the dataset is named `MH` as specified but is **not** reshaped into terms: a derivation would drop every "No" and every sentinel. Mapping it is the template's job |

**Values as published.** A numeric becomes the text a site would have typed (`%.15g`: `120.0` → `120`); a character
value is unchanged; items keep the NHANES variable names and labels (cut at 40 characters). The converter keeps
the real mess on purpose (and `EXPECTED.json`, `real_mess`, counts it from the written files): sentinel codes
mixed with values (7/77/777 refused, 9/99/999 don't know, 55555/77777/99999 in the drug file), age top-coded at 80,
every categorical a bare numeric code, structural missingness (columns empty because the question did not apply,
three `VS` columns empty for every one of the 300 subjects), repeated readings as columns, the same test published in two units
(13 `LB` tests in conventional and SI units), free-text drug names.

### 5A.3 Synthetic additions (by script, seeded)

NHANES has **one examination per person and no calendar date**. Everything below is invented by
`n_nhanes/history.py` from the fixed seed `2518` (named streams, §7.2); the measured values are never touched.
README, `EXPECTED.json` (`synthetic_additions`) and this table say so.

| Addition | Rule |
| --- | --- |
| Visit dates | Screening date inside the six-month period the **real** `RIDEXMON` names (1 = November-April, 2 = May-October; the years 2017/2018 are chosen here), exam date 1-28 days later. `DM.RFICDAT` = the screening date; `LB.LBDTM` = the exam date plus a deterministic time 08:00-10:59 |
| Users, time zones | Role identifiers only (`site<id>.crc1`, `.crc2`, `.pi`, `dm.reviewer1`, `cra.monitor1`); one US time zone per pseudo-site, assigned in site order |
| Audit trail | One `Insert` per non-empty CRF value, plus **500** `Update` records on seeded values, each with a reason for change and the previous value kept as the earlier transaction |
| Signatures | One per signed subject (a seeded share, 70 % nominal), `SubjectData` level by `site<id>.pi` |
| Attributes | `SDV` on every `DM` form; `FREEZE` on signed subjects |
| Queries | **60** threads (1-4 messages, Open → Answered → Closed), 3 of them form-level |

### 5A.4 Variants and seeded defects

| Variant | Where | What |
| --- | --- | --- |
| `real` | `source/` | The real data as it comes, with the synthetic layer of §5A.3. No defect is injected: `gate1.stops = []`, `duplicate_rows = 0` |
| `seeded_defects` | `variants/seeded_defects/source/` (not committed), `defects.json` (committed) | The same package plus the defects below. Every case has its cell coordinates (`dataset`, `xpt_row`, `column`) and its expected `reason_code`, profile and decision, in the vocabulary of §4.1 |

B_poor's injectors are methods of its own study model and cannot act on a package converted from other data, so
the **catalogue is reused, the code is not**. Each defect sits on a different cell (checked); rows a defect *adds*
go to the end of their XPT; the ODM holds a duplicated record once (as `BP-05`).

| Id | Defect | Where | Cases | Expected |
| --- | --- | --- | --- | --- |
| `NN-01` | Exact duplicate rows | `VS` ×2, `CM` ×2 | 4 rows | `DUPLICATE_ROW`, T5 → `SKIP` → `NOT_SENT` (as `BP-05`) |
| `NN-02` | One site writes its dates `MM/DD/YYYY` instead of `DD MON YYYY` | `DM.RFICDAT`, `SV.SVSTDAT` of one site | 33 cells (11 ambiguous: day and month both ≤ 12 and different) | `AMBIGUOUS_FORMAT`, T3 by a signed per-site policy (as `BP-17`) |
| `NN-03` | One site reports hemoglobin (`LBXHGB`) and MCHC (`LBXMC`) in g/L instead of g/dL | `LB.LBORRES` ×10, `LB.LBORRESU` | 22 results (44 cells) | T2 `normalize_unit` g/L → g/dL, exact factor 1/10 (as `BP-21`) |
| `NN-04` | Records of a subject key that is not in `DM` (two digits transposed) | `CM.SUBJID` | 2 rows | `ORPHAN_REFERENCE`, T5 → `CORRECT` the subject (as `BP-07`) |
| `NN-05` | Surrounding whitespace in free text | `CM.RXDDRUG` ×6, `CM.RXDRSD1` ×2 | 8 cells | none: carried as written; T2 by a `trim` rule. Measured: the engine trims the values with the template's closed `trim` operation and records no rule effect (F-4, §5A.6). **Trailing** whitespace is a **tab**: XPT v5 pads every character value with spaces, so a trailing space cannot exist in the file |
| `NN-06` | Same (subject, visit, test) with another result | `LB` | 2 pairs | `KEY_CONFLICT`, T5 → `CORRECT` one row of each pair (as `BP-06`) |

### 5A.5 Row counts and expectations

| Dataset | `DM` | `SV` | `VS` | `LB` | `CM` | `MH` | Input rows (7 files) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `real` | 300 | 600 | 300 | 14,431 | 646 | 300 | 69,969 (all rows of the files, before the selection) |
| `seeded_defects` | 300 | 600 | 302 | 14,433 | 650 | 300 | |

`real` ODM: 300 subjects, 30,692 `ItemData` with 30,692 audit records
(30,192 `Insert`, 500 `Update`), 225 signatures. `EXPECTED.json` holds
the facts of the package (computed from the written files), `real_mess`, `synthetic_additions` and `variants`.
**It states no engine outcome** (no `pairs`, no `readback`, no register): the generator cannot run the engine and
a golden result computed by the engine would be circular (§1 rule 3). The package is read by the `generic_odm`
profile as A_control's is (same `package.json` contract, same roles); the measured figures of the runs through
the host are in §5A.6 and `delivery/RESULTS.md` §8.

Command: `python -m crucible_testdata N_nhanes` (needs the network the first time); `verify N_nhanes` regenerates into
a temporary folder and compares with `MANIFEST.json`. Tests: `testdata/tests/test_n_nhanes.py`.

### 5A.6 Settlement on the XP-301 design (H-265) and measured outcomes

`TRIAGE.md` lists the 157 source columns that have no casebook item: 1 class `a` (mapped), 119 class `b`
(new item or new form) and 37 class `s — supplemental` (H-265, docs/23 §3.7). No column is declined. The four
design changes are committed in `design_changes/` and applied by the host run (`EXACT` each):

| Change | Content | Casebook version |
| --- | --- | --- |
| `DC-N_nhanes-01` | 25 codelist extensions: 18 `LBTESTCD` codes (15 of them terms of CDISC C65047 with their NCI code) and 7 `LBUNIT` codes of C71620 | 1 → 2 |
| `DC-N_nhanes-02` | new form `MHQ` with the 69 questionnaire items of `MH` | 2 → 3 |
| `DC-N_nhanes-03` | 50 new items: 6 on `CM`, 25 on `DM`, 19 on `VS` | 3 → 4 |
| `DC-N_nhanes-04` | 37 supplemental items in the five supplemental forms: `CMSUPP` 4, `DMSUPP` 17, `LBSUPP` 2, `SVSUPP` 1, `VSSUPP` 13 (each form labelled "Supplemental data: source columns with no casebook item (H-265); no edit checks") | 4 → 5 |

`decisions.json` (real) has the four sponsor approvals `SPN-DC-NN-01..04`, 162 row decisions `SKIP` in the form
`CM` (`REQUIRED_MISSING`, `NO_INFORMATION`: participants who take no medicine; their only non-empty column,
`RXDUSE = 2`, is loaded RAW-exact in `CMSUPP.RXDUSE`) and three `CORRECT` of `CM.RXDDRUG` `99999` to
`CMTRT = UNKNOWN`. There is no column decision and no `SPONSOR_DECLINED`. `variants/seeded_defects/decisions.json`
adds the two site-144-1 date policies (`DM.RFICDAT` 11 cells, `SV.SVSTDAT` 22 cells), the amendment `AMD-NN-03`,
the two `ACCEPT` of the cells that break a soft rule (`AMD-NN-03-ACCEPT`, the 22 results in g/L; `AMD-NN-05-ACCEPT`,
the eight cells with surrounding spaces: sign-off 2 waits for them since 2026-12-15),
the rulepack rule `NN-05`, the four `SKIP` `DUPLICATE_ROW` row decisions (NN-01), the two `CORRECT`
`ORPHAN_REFERENCE` (NN-04) and the two `CORRECT` `KEY_CONFLICT` (NN-06).

The template has 10 pairs; the rows loaded in each (measured through the host, 2026-12-14):

| Pair | Real | Seeded |
| --- | --- | --- |
| `DM→DM` | 300 | 300 |
| `DM→DMSUPP` | 300 | 300 |
| `SV→SVSUPP` | 600 | 600 |
| `VS→VS` | 300 | 300 |
| `VS→VSSUPP` | 300 | 300 |
| `LB→LB` | 14 431 | 14 433 |
| `LB→LBSUPP` | 14 431 | 14 433 |
| `CM→CM` | 484 | 486 |
| `CM→CMSUPP` | 646 | 648 |
| `MH→MHQ` | 300 | 300 |

Measured, real package: `stage CLOSED`, `b_rows` 32 092, `b_cells` 160 620, 600 events with 600 event dates,
`held_rows` 0, `REHEARSED`/`VERIFIED` `equal` 160 620, `readback_mismatch` = `missing_in_v` = `unexpected_in_v`
= 0, `design_check_defects` 0, 300 casebooks written (20 before, 320 after). Loss and exclusion register: 58
entries — 51 `data_item` `NOT_SENT` (structural, technical and empty columns, each once), one `data_row`
`NOT_SENT` (the 162 `CM` rows above), six non-data archival entries (three form-level `query`, `query_authorship`,
`audit_trail`, `signature`); no `data_item` `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`.

Measured, `variants/seeded_defects`: `stage CLOSED`, the same ten pairs with the seeded rows (`VS→VS` 300
loaded of 302, `CM→CMSUPP` 648 of 650 with the two skipped duplicates); `b_rows` 32 100, `b_cells` 160 654,
`equal` 160 654, `held_rows` 0, 0 mismatches; the register adds the 4 `DUPLICATE_ROW` rows `NOT_SENT`
`NO_INFORMATION`; no `data_item` `ARCHIVED_ONLY`, no `SPONSOR_DECLINED`.

What the engine does with the seeded defects. The second column is the variant transformed **with no decision
signed** (`worklist.json`); the third, the closed run with its decisions (`IMPLEMENTATION_NOTES.md`, Block 23 and
"Third blind audit"):

| Defect | Reported before any decision | After the signed decisions |
| --- | --- | --- |
| NN-01 | `DUPLICATE_ROW`, 4 rows held (VS ×2, CM ×2) | `SKIP` → `NOT_SENT`; `VS→VS` 300 loaded of 302, `CM→CMSUPP` 648 of 650 |
| NN-02 | `AMBIGUOUS_FORMAT`, the 11 dates that can be read two ways are held | the per-site policy reads them as month first (`01/04/2018` → `2018-01-04`); the rows are T1 (F-1) |
| NN-03 | `OUT_OF_RANGE`, 22 results, soft (T4) | accepted and loaded as written with the unit code `LBUNIT.G_L`; no conversion, because `LBORRES` is text (F-2) |
| NN-04 | `ORPHAN_REFERENCE`, 2 rows held | `CORRECT`: loaded under the right subject (the shadow keeps the raw `93179`, `90429`) |
| NN-05 | `TYPE_MISMATCH`, 8 cells, soft (T4) | accepted; the template's `trim` removes the spaces, with no rule effect recorded (F-4) |
| NN-06 | `KEY_CONFLICT`, every row of the two pairs held | `CORRECT` of the added row of each pair; both rows load as two item-group instances |

Also measured: `PLANNED.new_items` is 0 on the re-plan (finding F-6, corrected 2026-12-15; it was 99); `plan.json` maps, drops or consumes as structural key every
source column and `undecided_columns.json` is 0. The did-not-occur rule declares 0 events because it covers
only event groups that some dataset feeds, so the 2,700 scheduled events of event groups `WK02`…`FU` that
N_nhanes never feeds are not flagged. The final run on the corrected build, its duration per gate and its
memory peak: to be measured in the final run.

---

## 5B. R_rave

**Purpose.** A small synthetic source in the shape of a **Medidata Rave** clinical-data extract, for the
`rave` source profile (W3). It is **not** a Rave product file and **no real Medidata or patient data is
included**: the generator invents every site, subject, value, user, query and signature from the set's
fixed seed (`seeds.py`: master seed 23260, streams `study`, `values`, `queries`, `audit`, `query-1..6`).

**Source and attribution.** Built from public information only. The element sources are collected in
`source/CITATIONS.json` (one entry per element/attribute, each with title, public URL and the status
**`unverified against a real export`**). The shapes follow Medidata's public open-source `rwslib`
builders (`rwslib/builders/clinicaldata.py`, MIT), cited nominatively and without copying any vendor file,
schema or data:

| Element / attribute | Public source |
| --- | --- |
| ODM 1.3.2 document (`ODM`, `AdminData`, `ClinicalData`, hierarchy, `AuditRecord`, `Signature`, `MetaDataVersion`/`ItemGroupDef`/`ItemRef`, `IsNull`, `TransactionType`) | CDISC ODM XML v1.3.2 specification (`https://www.cdisc.org/standards/data-exchange/odm-xml/odm-xml-v1-3-2`) |
| Rave ODM shapes: `FORM.FIELD` item OIDs, `mdsol:` extensions, `Signature` on the form, `MdsolQuery` | Medidata `rwslib`, `rwslib/builders/clinicaldata.py` (`https://github.com/mdsol/rwslib`) |
| `xmlns:mdsol` (`http://www.mdsol.com/ns/odm/metadata`), `mdsol:SubjectKeyType`, `mdsol:RecordId` | same `rwslib` (`clinicaldata.py`) |
| `mdsol:Verify`, `mdsol:Freeze`, `mdsol:Lock`, `mdsol:SpecifyValue` on `ItemData` | same `rwslib` (`clinicaldata.py`) |
| `mdsol:Query` with **unprefixed** attributes `Value`, `QueryRepeatKey`, `Recipient`, `Status` (`Open\|Answered\|Closed\|Cancelled\|Forwarded`), `RequiresResponse`, `Response`; no child elements | same `rwslib` (`MdsolQuery` in `clinicaldata.py`) |
| ODM `Signature` with `UserRef`, `LocationRef`, `SignatureRef`, `DateTimeStamp` | CDISC ODM 1.3.2 and `rwslib` (`clinicaldata.py`) |

⚠️ The namespace URI, element names and nesting come from public documentation and open-source builders
only and were **not checked against a real Rave export**; a customer export may differ and must be checked
before a migration.

**Contents.** 12 synthetic subjects (sites 101 and 102, six each; all subjects `RAVE-<site>-<nnn>`), events
`SCR` (DM and VS forms), `WK02` (VS) and `EOT` (repeating AE form, 0–2 rows; the EOT event exists when the
AE form has rows). Forms: DM 12, VS 24, AE 9 = **45**. Item OIDs are `FORM.FIELD`: DM.SEX, DM.AGE,
DM.RACE, DM.ETHNIC, DM.ARM, DM.RFICDAT; VS.VSDAT, VS.SYSBP, VS.DIABP, VS.PULSE, VS.VSPOS; AE.AETERM,
AE.AESEV, AE.AESER, AE.AESTDAT; the ODM `MetaDataVersion` carries three `ItemGroupDef` and 15 `ItemRef` in
CRF order. Item data: **232 transactions** (228 `Insert` + 4 `Update` with a `ReasonForChange`; the Insert
keeps the first value and the Update the final one), **one `IsNull="Yes"`** item (DM.RACE of one subject,
no `Value`) and **228 final item positions** (`item_values`; 227 non-null values,
`item_values_non_null`). Every transaction has its **ODM `AuditRecord` only** (232; no
`mdsol:AuditRecord` duplicate). Item flags: `mdsol:Verify="Yes"` on 36 items (DM.SEX ×12, VS.VSDAT ×24),
`mdsol:Freeze="Yes"` on 12 (DM.AGE), `mdsol:Lock="Yes"` on 12 (DM.ARM); `mdsol:SpecifyValue` on the
DM.RACE items with value `OTHER` (2). **6 query threads**, all item-level, one `mdsol:Query` with
unprefixed attributes per thread (statuses: Open 2, Answered 1, Closed 1, Cancelled 1, Forwarded 1; two
answers, so 8 messages). **12 ODM `Signature`** elements, one per subject on the DM form (`UserRef`,
`LocationRef`, `SignatureRef` `SD.PI`, `DateTimeStamp`), ESIG at FORM level. Codelists are the study's own
(`SEX`, `RACE`, `ETHNIC`, `ARM`, `VSPOS`, `AESEV`, `NY`), no licensed dictionary is involved.

**Files (all committed, the set is small).**

```text
testdata/R_rave/
  source/odm.xml           ODM 1.3.2 snapshot with the mdsol: extensions
  source/CITATIONS.json    public source of every element/attribute, all marked unverified
  source/package.json      package description (profile rave, study XP-RAVE-SYN-01)
  EXPECTED.json            facts of the generated package (counts read from the XML, no engine result)
  seed.json  MANIFEST.json  README
```

**EXPECTED.json.** Facts only: sites, subjects, events by type, forms by name, item transactions
(including `item_data_is_null`), audit records, queries/messages/statuses/responses, signatures, side-stream
attribute counts (`attributes_side_stream`: SDV, FREEZE, LOCK, ESIG), `specify_values`/`specify_items`,
item OIDs, metadata counts, codelists and the XML counts; `design_sha256` is `null`, `pairs`/`variants` are
empty, `package.per_level` is zero and `profile_status` says no host run yet (the Rave profile run is
**to be executed**). There is no oracle load and no target mapping: the set is mapped onto XP-301 only when
a reader and a template for it exist (other lane).

---

## 5C. I_inform

**Purpose.** A small synthetic source in the shape of an **Oracle InForm** data export, for the `inform`
source profile (W3): CDISC ODM 1.3.2 plus one CSV dataset per form, a data dictionary and codelists. It is
**not** an InForm product file and **no real Oracle or patient data is included**: everything is invented
from the fixed seed (master seed 23261, streams `values`).

**Source and attribution.** Built from public information only; every element and file is cited in
`source/CITATIONS.json` with title, public URL and status **`unverified against a real export`**. Public
references used nominatively (no Oracle file, schema or data copied):

| Element / file | Public source |
| --- | --- |
| `source/odm.xml` (ODM 1.3.2 snapshot, casebook hierarchy, standard `AuditRecord`) | Oracle Health Sciences InForm public documentation — data export / CDISC ODM (`https://docs.oracle.com/en/industries/health-sciences/clinical-one/inform/`) and CDISC ODM v1.3.2 specification |
| `source/data/DM.csv`, `VS.csv`, `AE.csv` | Oracle InForm public documentation — data export datasets (one file per form, one row per form instance) |
| `source/dictionary.csv` | Oracle InForm public documentation — data dictionary export |
| `source/codelists.csv` | Oracle InForm public documentation — codelists |

⚠️ File names, column order and dictionary columns are a documented synthetic layout, **not checked against
a real InForm export**.

**Contents.** 10 synthetic subjects (sites 201 and 202, five each; subjects `INF-<site>-<nnn>`), 4 events
per subject (`SCR` DM, `BL` VS, `WK4` VS, `EOT` repeating AE 0–2 rows) = **40 forms** (DM 10, VS 20, AE 10).
Items: DM = SEX, AGE, RACE, ETHNIC, COUNTRY, RFICDAT; VS = VSDAT, SYSBP, DIABP, PULSE, TEMP, WEIGHT,
HEIGHT; AE = AETERM, AESEV, AESER, AESTDAT. ODM: **240 ItemData**, each with an `AuditRecord`. CSV datasets:
`DM` 10 rows × 15 columns, `VS` 20 × 16, `AE` 10 × 13; **44 dictionary variables** (structural keys and
items) and **21 codelist codes** in 6 codelists (`SEX`, `RACE`, `ETHNIC`, `COUNTRY`, `AESEV`, `NY`). Dates
are ISO `YYYY-MM-DD`; decimals carry one decimal place. CSV and ODM carry the same values (checked by the
test).

**Files (all committed, the set is small).**

```text
testdata/I_inform/
  source/odm.xml            ODM 1.3.2 snapshot
  source/data/DM.csv  VS.csv  AE.csv   one dataset per form
  source/dictionary.csv     dataset, variable, label, type, length, codelist, role, origin, citations
  source/codelists.csv      codelist, code, decode
  source/CITATIONS.json     public source of every element/file, all marked unverified
  source/package.json       package description (profile inform, study XP-INFORM-SYN-01)
  EXPECTED.json             facts of the generated package (counts read from XML and CSV)
  seed.json  MANIFEST.json  README
```

**EXPECTED.json.** Facts only: sites, subjects, events, forms, ODM counts, dataset rows/columns, dictionary
variables, codelists and XML counts; no engine result (`design_sha256` is `null`, `pairs`/`variants` empty,
`profile_status` says the InForm reader/host run is **to be executed**). No oracle load and no target
mapping.

---

## 5D. R_ist

**Purpose.** A **real** public clinical-trial dataset in the shape of a **Medidata Rave** snapshot export, for the
`rave` source reader (`crates/crucible-pipeline/src/source/rave.rs`, package format `crucible.rave_like_odm.v1`).
The participant values are the International Stroke Trial (IST-1) data, **version 2** (Edinburgh DataShare,
doi:10.7488/ds/104, licence **ODC-By**: attribution required, redistribution allowed; the attribution text is in
`R_ist/README` and `EXPECTED.json`). Companion of the synthetic R_rave (§5B); as N_nhanes (§5A) it is real data
with a synthetic layer. Not a Medidata product file: the `mdsol:` shapes follow the public `rwslib` builders and
stay **unverified against a real export** (`source/CITATIONS.json`).

**Source (§5D.1).** Four files, SHA-256-locked in the generator (`upstream.py`, mirrored in `UPSTREAM.lock.json`),
downloaded into `R_ist/upstream/` (git-ignored; a file whose digest differs is refused): the corrected CSV (v2, the
values used), the original CSV (first release, Trials 2011 supplementary, CC BY 2.0), the variables dictionary and
the v2 commentary. Real: all 112 columns as published (oddities included), hospital and country. Synthetic, seeded
(master 19911, one stream per patient and per hospital): the calendar (IST's year-month + a day of the month
matching the recorded weekday, at the recorded local time), users per hospital (crc, cra, pi), entry timestamps,
SDV/freeze/lock flags, signatures (forms RAND, DISCH, FU6) and 34 extra queries.

**Conversion (§5D.2).** Events `RAND` (forms DM, RAND, ALLOC), `D14` (TRT14, EVT14, DX14, DISCH), `M6` (FU6) and
`ANL` (DERIV: the derived and analysis-only variables). Every CSV column is an ItemData `FORM.COLUMN`; the full
variable -> form table is `R_ist/MAPPING.md`, generated from one table in `common.py`. Missing values the CRF asks
for are `IsNull="Yes"`; conditional ones (dates, comments) are not entered. `SubjectKey = IST-<HOSPNUM>-<row>`
(`<row>` = 1-based data row of the corrected CSV, which has no patient id), `LocationOID = SITE.<HOSPNUM>`.

**Real audit trail (§5D.3).** The two CSVs have the same 19,435 rows; they differ in 13 date-of-event columns (days
elapsed from randomisation) that version 2 re-derived. Each differing cell is an `Insert` of the original value and
an `Update` of the corrected one with a `ReasonForChange` and a `Closed` query. Committed subset: 1,474
(1,454 value-to-value, 20 blank-to-empty); full dataset: 36,195. `RDATE` differs everywhere only through a
Polish-locale month spelling and is stored as ISO year-month without history (README, MAPPING.md).

**Size and subset (§5D.4).** `source/odm.xml` (committed; `R_ist/.gitignore` un-ignores `source/` against the root
rule) holds **759 patients of 25 whole hospitals, one per country**, 19.9 MB, 72,177 ItemData (70,703 Insert +
1,474 Update), 1,508 queries (1,474 Closed v2 + 34 extra), 1,656 signatures. The deterministic selection rule is in
`EXPECTED.json` (`selection`). All 19,435 patients (466 hospitals, about 510 MB, 1.84 million ItemData) are rebuilt
with `python -m crucible_testdata.sets.r_ist --full [--out DIR]` into a non-committed folder
(default `testdata/work/R_ist_full`).

**EXPECTED.json and tests (§5D.5).** Facts only (subjects, sites, events, forms, item groups per form, item data by
transaction, audit records, queries by status, signatures, attributes by kind, corrections by kind and column,
selection); no engine result. `tests/test_r_ist.py` recomputes them from `odm.xml`, checks that every non-empty
corrected value is the final ItemData and every differing original value the Insert before it, the package and ODM
shape, and byte-identical regeneration.

**Other real sources checked and not used (§5D.6).** NIDA CTN Data Share (access paused / committee review),
PRO-ACT and Project Data Sphere (redistribution forbidden), CRASH freeBIRD (no redistribution), MIMIC demo (an
EHR demo, not a trial).

---

## 6. Formats and layout under `testdata/`

### 6.1 Tree

```text
testdata/
  README.txt                    how to regenerate; licences in one paragraph (text of §9)
  RESIDENT_EXPECTED.json        resident-vault state after each migration (§8.4, H-253) (committed)
  work/                         resident run: resident.db, snapshots, design versions (NOT committed, H-253)
  gen/                          generators (Python package crucible_testdata, §7)
  vaultsim/                     the target test double (§2.9)
  requirements.lock             pinned dependencies with hashes (§7.1)
  V_vault/                      §2.8 (committed)
  A_control/
    UPSTREAM.lock.json          pinned upstream URLs, commit and SHA-256 (committed)
    upstream/                   downloaded pilot files (NOT committed)
    source/                     legacy-EDC export package (NOT committed, §3.1)
    inspect.db                  (NOT committed)
    template/                   mapping template for the pilot (committed)
    decisions.json  seed.json  MANIFEST.json  EXPECTED.json   (committed)
  B_poor/
    source/                     package (committed)
    variants/<name>/            variant.json + replaced files (committed)
    template/  rulepack/  decisions.json  defects.json
    inspect.db  seed.json  MANIFEST.json  EXPECTED.json        (committed)
  C_massive/
    marginals.json  template/  rulepack/  decisions.json  inject/reject.json
    seed.json  MANIFEST.json  EXPECTED.json                    (committed)
    source/  inspect.db                                        (NOT committed: regenerated)
  N_nhanes/                     §5A (real data; template, rulepack, design changes, decisions, TRIAGE.md)
    UPSTREAM.lock.json  README  seed.json  MANIFEST.json  EXPECTED.json  sites.csv  TRIAGE.md (committed)
    template/  rulepack/  decisions.json  design_changes/DC-N_nhanes-01..04.json  (committed)
    variants/seeded_defects/decisions.json  variants/seeded_defects/defects.json (committed)
    upstream/  source/  inspect.db                             (NOT committed)
    variants/seeded_defects/source/  inspect.db                (NOT committed)
  R_rave/                       §5B (synthetic Rave-shaped source)
    source/odm.xml  source/CITATIONS.json  source/package.json
    README  seed.json  MANIFEST.json  EXPECTED.json            (committed)
  I_inform/                     §5C (synthetic InForm-shaped source)
    source/odm.xml  source/data/DM.csv  VS.csv  AE.csv
    source/dictionary.csv  source/codelists.csv
    source/CITATIONS.json  source/package.json
    README  seed.json  MANIFEST.json  EXPECTED.json            (committed)
```

What is committed and what is regenerated:

| Set | Committed | Regenerated only |
| --- | --- | --- |
| V_vault | Everything (small) | — |
| A_control | Lock file, template, decisions, seed, `MANIFEST.json`, `EXPECTED.json` | Upstream files, `source/`, `inspect.db` (licence, §3.1); `vault_a.db` no longer exists (H-253) |
| Resident run (H-253) | `RESIDENT_EXPECTED.json` | `work/` (copies of `vault.db` and `cde.json`, per-casebook snapshots) |
| B_poor | Everything (small) | — |
| C_massive | Marginals, template, rulepack, decisions, inject files, seed, `MANIFEST.json`, `EXPECTED.json` | `source/`, `inspect.db` (size; H-237: the generator and its seed are the source of truth) |
| N_nhanes | Lock file, README, seed, `MANIFEST.json`, `EXPECTED.json`, `template/`, `rulepack/`, `decisions.json`, `design_changes/`, `TRIAGE.md`, `sites.csv`, `variants/seeded_defects/decisions.json`, `variants/seeded_defects/defects.json` | Upstream files, `source/`, `inspect.db`, `variants/seeded_defects/source/` and its `inspect.db` (the downloaded data and everything derived from it, as A_control) |
| R_rave | Everything (small synthetic source, §5B) | — |
| I_inform | Everything (small synthetic source, §5C) | — |

The repository's anti-data hooks (`docs/14` §3) treat `testdata/` as the only place where data files may
be committed, and only the files listed in a set's `MANIFEST.json` (`docs/14` §4, H-237).

### 6.2 The source package (`source/`, profile `generic_odm`)

The package is **CRUCIBLE's own generic legacy-EDC export**, read by the `generic_odm` source profile
(`docs/04` §1.8). It does **not** claim to be a Rave or InForm layout (those are ⚠️ I19). The same layout is
used by A_control, B_poor and C_massive. The Rave-shaped and InForm-shaped sets (§5B, §5C) do **not** use
this layout: they are separate synthetic source profiles (`rave`, `inform`) and every element is marked
unverified against a real export.

```text
source/
  <DATASET>.xpt      SAS XPORT v5, one file per dataset (DM, SV, VS, LB, LBLOC, AE, CM, ... )
  odm.xml            CDISC ODM 1.3.2, FileType="Transactional", CRF data with history
  queries.csv        legacy queries, one row per message
  attributes.csv     legacy attributes (SDV, freeze, lock, signature, review, left blank)
  package.json       package description: study, datasets, which file supplies each dataset (docs/04 §1.8)
```

**XPT datasets.**

- XPT **v5** limits apply: dataset and variable names ≤ 8 characters, labels ≤ 40, character values ≤ 200
  bytes. A source item whose legacy name is longer keeps its full name as the ODM `ItemOID` and the XPT
  **label**, with a short XPT name (`ETHNIC_OTHER_TEXT` → `ETHOTH`); `package.json` maps one to the other.
- **CRF datasets** (`DM`, `SV`, `VS`, `LBLOC`, `AE`, `CM`, `EX`, `MH`, `DS`, `SC`, `QS`) start with the
  structural columns, then the item columns:

| Column | Type | Content |
| --- | --- | --- |
| `STUDYID` | char | Study |
| `SITEID` | char | Site |
| `SUBJID` | char | Subject key |
| `EVENTOID` | char | Legacy event (`SV`, `VS`, `LBLOC`, `DS`); empty for log forms |
| `EVENTSEQ` | num | Legacy event repeat key |
| `FORMOID`, `FORMSEQ` | char, num | Legacy form and repeat key |
| `IGOID`, `IGSEQ` | char, num | Legacy item group and repeat key |
| `RECORDID` | char | Legacy record id; joins the row to its ODM `ItemGroupData` (attribute `xcr:RecordID`) |
| item columns | char | **Value as entered**, as text (dates `DD MON YYYY` with `UN`/`UNK`; local-lab dates as the site wrote them) |

- Item columns use the legacy short names (for `VS`: `VSPERF`, `VSTIM`, `VSPOS`, `VSTPT`, `SYSBP`, `DIABP`,
  `PULSE`, `TEMP`, `WEIGHT`, `HEIGHT`). A measurement with a unit has a value column and a unit column with
  suffix `U` (`WEIGHT`, `WEIGHTU`); the unit is as entered (`kg`, `LB`, `F`).

- **Lab transfer** (`LB`): no CRF structure. Columns `STUDYID`, `SITEID`, `SUBJID`, `VISIT` (text),
  `LBDTM` (SAS **numeric** datetime, seconds since 1960-01-01, captured as a serial in the RAW layer,
  `docs/04` §1.8), `LBTESTCD`, `LBORRES`, `LBORRESU`, `LBORNRLO`, `LBORNRHI`, `LBNRIND`, `ACCSNUM`. It has no
  ODM history (external data).
- Legacy repeat keys are **kept as data** for the join index; target sequences are derived by CRUCIBLE
  (`docs/23` §2.2), never copied.
- **Technical closed list of `generic_odm` (H-254, H-255).** The triage class `TECHNICAL` (`docs/23` §3.5)
  applies only to the columns of this list: `LSTCHGDT` and `LSTCHGBY` (legacy last-change stamp and user),
  `FRMSTAT` (legacy form status), `SIGNFL` and `LOCKFL` (legacy signature and lock flags), `RECORDID`
  (legacy record id: provenance `source_id`, archive join key) and `ACCSNUM` (central-lab accession number:
  provenance `source_id` of the `LB` item group). The list is defined **once**, in
  `gen/crucible_testdata/profiles.py` (`GENERIC_ODM_TECHNICAL`), and every set reads it from there; a
  column not on it is never `TECHNICAL`. Every other column without an item is triaged `EMPTY`,
  `REDUNDANT` or `CLINICAL`. In the generated sets: A_control `RECORDID` in its 9 CRF datasets (its
  constant `STUDYID` is `REDUNDANT`, proven against the package's declared study); B_poor `VS.LSTCHGDT`
  (`BP-40`), `RECORDID` in its 7 CRF datasets and `LB.ACCSNUM`; C_massive `RECORDID` in its 6 CRF datasets
  and `LB.ACCSNUM` (`docs/10` §0.3.4).
- **Row order** in each XPT is the generator's canonical order (site, subject, event, form, repeat keys,
  `RECORDID`); a test may shuffle a copy to prove order independence (test 2).

**`odm.xml` (ODM 1.3.2).**

- `ODM` root with `FileType="Transactional"`, `Granularity="All"`, `ODMVersion="1.3.2"`, fixed `FileOID`
  and `CreationDateTime` (§7.3), and `AdminData` with `User`, `Location` and `SignatureDef` elements.
- `ClinicalData` › `SubjectData` › `StudyEventData` (`StudyEventRepeatKey`) › `FormData`
  (`FormRepeatKey`) › `ItemGroupData` (`ItemGroupRepeatKey`, `xcr:RecordID`) › `ItemData`, for **CRF data
  only**.
- **History:** each value change is one `ItemData` with `TransactionType` (`Insert` first, then `Update`;
  `Remove` for deletions) and one `AuditRecord` (`UserRef`, `LocationRef`, `DateTimeStamp`,
  `ReasonForChange` on updates, `SourceID` = `RECORDID`). The last transaction equals the XPT value, except
  where `BP-29` breaks it on purpose.
- **Signatures:** `Signature` elements (`UserRef`, `LocationRef`, `SignatureRef`, `DateTimeStamp`) at the
  level signed (subject in A_control; form in B_poor and C_massive).
- **Extensions** use the namespace `urn:crucible:testdata:legacy` (prefix `xcr`), to exercise "vendor
  extensions kept as they came" (`docs/23` §6.1). ODM 1.3.2 has no query element (`docs/23` §6.1); queries
  are in `queries.csv`.

**`queries.csv`** (UTF-8, comma, RFC 4180 quoting, LF): `QUERYID`, `SITEID`, `SUBJID`, `EVENTOID`,
`EVENTSEQ`, `FORMOID`, `FORMSEQ`, `IGOID`, `IGSEQ`, `ITEMOID`, `LEVEL` (`SUBJECT`, `EVENT`, `FORM`,
`ITEMGROUP`, `ITEM`), `MSGSEQ`, `STATUS` (`OPEN`, `ANSWERED`, `CLOSED`, `CANCELLED`, `DELETED`), `MSGTEXT`,
`USER`, `DATETIME_LOCAL`, `TZ`. Legacy statuses are mapped to the target's by a declared `map_enum`
(`docs/23` §6.2).

**`attributes.csv`**: the structural key down to the level the attribute applies to, then `ATTRIBUTE`
(`SDV`, `FREEZE`, `LOCK`, `ESIG`, `DMR`, `ILB`), `VALUE`, `REASON`, `USER`, `DATETIME_LOCAL`.

### 6.3 `inspect.db`

A SQLite copy of the package for people: one table per XPT dataset (all columns as text, plus
`xpt_row`), and tables `odm_itemdata`, `odm_audit`, `odm_signature`, `queries`, `attributes`; B_poor adds
`defects` (one row per injected case, from `defects.json`) and C_massive `injections`. It is **never** the
input of an expected outcome; a test may use it as a SQLite source to exercise that adapter (`docs/15`
Phase 2).

### 6.4 `MANIFEST.json`

```json
{
  "set": "B_poor",
  "generator": { "package": "crucible_testdata", "version": "1.0.0", "lock_sha256": "<requirements.lock>" },
  "seed": 20250,
  "generated_at": "2026-01-01T00:00:00Z",
  "files": [
    { "path": "source/VS.xpt", "bytes": 0, "sha256": "<hex>", "rows": 0 },
    { "path": "inspect.db", "bytes": 0, "sha256_canonical_dump": "<hex>" }
  ],
  "upstream": null
}
```

- `sha256` is over the file bytes. SQLite files are not byte-stable across library versions: their entry
  carries `sha256_canonical_dump` (§7.3) instead.
- `generated_at` is the fixed generation time, not the wall clock.
- For A_control, `upstream` lists the pilot files with their pinned SHA-256 (§3.1).

### 6.5 `EXPECTED.json`

The golden outcomes of the set; structure in §8.2.

---

## 7. Generators and seeds

### 7.1 Environment (pinned)

| Component | Licence | Use |
| --- | --- | --- |
| CPython 3.12.x (exact patch pinned) | PSF | Runtime; `random.Random` streams are only used through `random()` and `getrandbits()`, whose output is stable for a fixed seed |
| `pyreadstat` | Apache-2.0 | Write and read back XPT v5 |
| `Faker` | MIT | Site names and free-text filler only (no person names; users are role ids, §3.4). Faker output depends on its version: pinned exactly |
| `odmlib` | MIT | Build ODM 1.3.2 for V_vault examples, A_control and B_poor; read-back check of C_massive's first subjects |
| `lxml` | BSD-3-Clause | Streaming ODM writer for C_massive (`xmlfile`); XSD validation |
| `blake3` | CC0-1.0 OR Apache-2.0 | Short query id of the B_poor oracle: `QH-` and the first 18 hex digits of the plain BLAKE3 digest of the legacy id, the same rule as the engine (docs/23 §6.2) |
| `sqlite3` (standard library) | Public domain (SQLite) | `vault.db`, `inspect.db` |

- Exact versions and hashes are in `testdata/requirements.lock` (installed with `pip --require-hashes`).
  Upgrading any of them is a **reviewed change**: it must regenerate every set and either keep all
  `MANIFEST.json` hashes or update them with a reason (§7.3).
- **CDISC CT** is read from a pinned NCI EVS release file, fetched at generation time and not committed.
  The pin (`gen/ct.lock.json`: release `2026-09-25`, size, SHA-256) is the **dated archive URL** of the
  release (`…/ftp1/CDISC/SDTM/Archive/SDTM/SDTM%20Terminology%202026-09-25.txt`), not the "current"
  file, so the pin does not break when NCI EVS publishes the next quarter; the "current" URL is kept in the
  lock only as a note (checked byte-identical on 2026-12-07). A file whose SHA-256 differs is refused;
  re-pinning is a reviewed change that regenerates V_vault (H-255). The ODM 1.3.2 XSD is fetched the same way (⚠️ the licence of
  committing the CDISC schema files has not been checked, so they are fetched).

### 7.2 Seeds

| Set | `seed.json` master seed |
| --- | --- |
| V_vault | 2501 |
| A_control | 2502 |
| B_poor | 20250 |
| C_massive | 301301 |
| R_rave | 23260 |
| I_inform | 23261 |

Each named stream (for example `C_massive/LB/values`) gets its own `random.Random` seeded with the first 8
bytes of `SHA-256("<master>:<set>:<stream>")`, so adding a stream never shifts another. Faker is seeded per
stream the same way. No code path depends on `PYTHONHASHSEED`, dictionary order of unsorted keys, the clock,
the locale or the number of CPU cores.

### 7.3 Determinism rules

1. **Fixed time.** Every timestamp the formats require (XPT header created/modified, ODM
   `CreationDateTime`, `generated_at`) is `2026-01-01T00:00:00Z`. After writing an XPT with `pyreadstat`,
   the generator overwrites the header date-time fields with that value and re-reads the file to check it
   (⚠️ if a `pyreadstat` version gives no stable way to do this, the fallback is an in-house XPT v5 writer of
   the same output, checked byte for byte against `pyreadstat` on the B_poor files).
2. **Fixed order.** Rows, XML elements, JSON keys and CSV rows are written in a declared canonical order.
3. **SQLite.** Files are written once with `VACUUM`; their manifest hash is SHA-256 of a canonical dump:
   tables in name order, rows in primary-key order, values as UTF-8 text with `NULL` explicit.
4. **Text.** UTF-8 without BOM, LF line endings — except where a defect requires otherwise (`BP-03`).
5. **Check.** `python -m crucible_testdata verify` regenerates into a temporary folder and compares with
   every `MANIFEST.json`; test 78 runs it twice, with different `PYTHONHASHSEED` values.

### 7.4 One command

```text
python -m crucible_testdata all            fetch (A_control upstream, CT, XSD) → V_vault → A_control
                                           → B_poor → C_massive → verify
python -m crucible_testdata <set>          one set (V_vault, A_control, B_poor, C_massive, N_nhanes,
                                           R_rave, I_inform)
python -m crucible_testdata verify         regenerate and compare with MANIFEST.json
python -m crucible_testdata resident       (harness, H-253) copy vault.db to work/resident.db, then for
                                           A_control, B_poor, C_massive in order: snapshot → migrate
                                           (full lifecycle) → snapshot → compare with RESIDENT_EXPECTED.json
python -m crucible_testdata learn-marginals  rebuild C_massive/marginals.json from A_control (reviewed change)
```

Generation runs on a **development machine**, never on the data machine: the fetch step needs the
network (`docs/14` §7).

### 7.5 Runtime targets (measured, reference laptop: 8 cores, 32 GB, SSD)

| Set | Time | Peak memory | Disk |
| --- | --- | --- | --- |
| V_vault | ≤ 10 s | ≤ 200 MB | < 5 MB |
| A_control | ≤ 3 min after the fetch | ≤ 1 GB | ≈ 300 MB (⚠️ estimate) |
| B_poor (with variants) | ≤ 60 s | ≤ 300 MB | < 30 MB |
| C_massive | ≤ 45 min, single process, streaming | ≤ 4 GB | ≈ 4 GB, of which `odm.xml` ≈ 2.5 GB (⚠️ estimate) |

A target missed is recorded, not a blocker: the figure is a measurement (`docs/15` §5).

---

## 8. Expected outcomes (golden results)

### 8.1 Who computes them

| Set | Producer of `EXPECTED.json` |
| --- | --- |
| V_vault | The generator: design counts, canonical `cde.json` hash, casebook counts per level in `vault.db` |
| A_control | An **oracle script** (`gen/crucible_testdata/sets/a_control/oracle.py`) that applies the converter's knowledge, the template and the design rules **independently of CRUCIBLE's code** (no shared library), as `verifier-py` does for transformations (`docs/08`); it also evaluates the triage rules (`DTHFL`, A-F2; `QSDAT`, A-F1) on every row and fails if the design changes propose a column it does not find `CLINICAL`, and lists the items of the `QS` new-form proposal (H-249, H-255) |
| B_poor | The generator, from `defects.json` (what it injected) and `decisions.json` |
| C_massive | The generator, from its injection log and `decisions.json` |
| Resident run (`RESIDENT_EXPECTED.json`, H-253) | The generator, from the three sets' expectations in resident mode and the committed `vault.db` |
| R_rave | The generator, from the model and from the written XML (counts re-read from the file); facts only, no engine result and no oracle load (§5B) |
| I_inform | The generator, from the model and from the written XML and CSV files (counts re-read from the files); facts only, no engine result and no oracle load (§5C) |

A disagreement between CRUCIBLE and `EXPECTED.json` is investigated in both directions; the oracle or the
generator can be wrong. A fix to either is a reviewed change of the set.

### 8.2 Structure of `EXPECTED.json`

```json
{
  "set": "B_poor", "design_sha256": "<canonical cde.json>",
  "source": { "datasets": { "VS": { "rows": 0 } }, "odm": { "item_data": 0, "audit_records": 0,
              "signatures": 0 }, "queries": { "threads": 120, "messages": 0 }, "attributes": 0 },
  "gate1": { "stops": [], "duplicate_rows": 2 },
  "pairs": [ { "source": "VS", "form": "VS", "rows": 0,
               "profile": { "T1": 0, "T2": 0, "T3": 0, "T4": 0, "T5": 0 }, "t6": 0,
               "final_row_status": { "LOADED_CREATED": 0, "HELD": 0, "DEST_REJECTED": 0, "NOT_SENT": 0,
                                     "ARCHIVED_ONLY": 0 } } ],
  "source_outcomes": {                                   // H-249, H-250: per column, dataset, codelist value and row
    "columns": [ { "dataset": "CM", "column": "CMDOSTXT", "outcome": "NO_INFORMATION", "triage": "EMPTY",
                   "rows_checked": 200, "counter_examples": 0 },
                 { "dataset": "DM", "column": "ETHOTH", "outcome": "NEW_ITEM", "triage": "CLINICAL",
                   "form": "DMSUPP" } ],
    "totals": { "MAPPED": 0, "NO_INFORMATION": 11, "NEW_ITEM": 4, "SPONSOR_DECLINED": 0 },
    "rows": { "loaded": 11258, "assign_unscheduled": 82, "NO_INFORMATION": 2, "SPONSOR_DECLINED": 0,
              "quarantined_at_signoff2": 0 } },
  "design_changes": [ { "change_id": "DC-B_poor-01", "dataset": "AE", "kind": "new_items",
                        "base_version": "1", "applied_version": "2",
                        "items": [ { "form": "AE", "item": "AECONTRT", "type": "codelist", "codelist": "NY",
                                     "decision": "APPROVED", "proposer": "operator", "approver": "supervisor" } ],
                        "sponsor_signoff": true, "verification": "EXACT", "rejected_self_approval": 1 } ],
  "design_gap": { "proposed_items": 4, "max_new_items_per_study": 10, "blocked": false },
  "manual_review_count": 45,
  "patterns": [ { "defect": "BP-20", "reason_code": "OUT_OF_RANGE", "cells": 5 } ],
  "defects": [ { "id": "BP-13", "cells": [ { "dataset": "VS", "xpt_row": 0, "column": "PULSE" } ],
                 "reason_code": "TYPE_MISMATCH", "profile": "T5", "decision": "CORRECT",
                 "final_row_status": "LOADED_CREATED" } ],
  "exclusion_register": { "entries": 31, "by_reason": { "INTENTIONAL_DROP": 11, "DUPLICATE_ROW": 2,
                          "SPONSOR_DECLINED": 0, "QUERY_NOT_TRANSFERABLE": 13, "ORPHAN_REFERENCE": 2 },
                          "by_source_outcome": { "NO_INFORMATION": 13, "SPONSOR_DECLINED": 0 } },
  "queries": { "carried": 107, "not_transferable": 13 },
  "audit_archive": { "audit_records": 0, "gaps": 7 },
  "package": { "per_level": { "subjects": 0, "events_occurred": 0, "events_dno": 0, "forms": 0,
                               "item_groups": 0, "item_values": 0 } },
  "readback": { "equal": 0, "READBACK_MISMATCH": 0, "RULE_EFFECT": 0, "DEST_REJECTED": 0, "HELD": 0,
                "only_in_v": 0, "system_queries": 0 },
  "variants": { "no_date_policy": { "manual_review_count": 59, "gate2": "NOT_PASSED" },
                "no_label_lookup": { "manual_review_count": 73, "gate2": "NOT_PASSED" },
                "design_gap": { "proposed_items": 12, "study_state": "BLOCKED", "reason_code": "DESIGN_GAP_TOO_LARGE" } },
  "modes": {                                             // H-253: the same set run alone or inside the resident run
    "standalone": { "base_casebook_version": "1", "final_casebook_version": "4" },
    "resident":   { "step": 2, "base_casebook_version": "2", "final_casebook_version": "5",
                    "casebooks_written": 48 } }
}
```

- Cells are identified by **dataset, XPT row and column**, the generator's own coordinates. The test
  harness converts them to CRUCIBLE cell addresses through the extract's keymap (`docs/02`); the generator
  does not reimplement addressing.
- Counts are **per (source dataset, form) pair** (`docs/23` §2.1), like the coverage invariants.
- **Source outcomes and design changes (H-249, H-250).** `source_outcomes` lists every source column that is
  not plainly mapped, with its outcome and, for `NO_INFORMATION`, its triage class and proof counts; its
  totals balance with the column count of the source. `design_changes` lists each change with its items, the
  scripted review decisions (by role), the sponsor's sign-off, the casebook versions and the expected
  verification result. Numbers shown in the sample are B_poor's where §4.1 fixes them, `0` where the
  generator writes them.
- **Key names (H-254, H-255).** In every set's `EXPECTED.json` the register is under **`exclusion_register`**
  (the content of the artifact `crucible.loss_register.v1`, `docs/23` §7: `NO_INFORMATION` columns and rows
  with their proof, `SPONSOR_DECLINED` data, and the **non-data archived items** — untransferable queries,
  orphan attributes, the pre-migration audit trail, the original signatures and the original query
  authorship), and the two modes under **`modes.standalone`** and **`modes.resident`**. There is no
  `loss_register` or `mode_alone` key; a test checks it for the three sets.
- **Both modes (H-253).** `modes.standalone` is the outcome against a fresh copy of `vault.db`;
  `modes.resident` the outcome as step 1, 2 or 3 of the resident run (§8.4). Only the casebook version labels
  and the resident counts may differ between the two.
- Every count that `docs/10` §0.3 states for XP-301 is checked against C_massive's `EXPECTED.json` by test
  100; a difference is an error in one of the two.

### 8.3 Headline expectations per set

| Set | Must hold |
| --- | --- |
| V_vault | `cde.json` reads with no error; 8 forms, 75 items, 29 + 5 codelists, 6 rules; `vault.db` holds 20 casebooks (20 `DM`, 40 events, 40 `VS`, 720 `LB` item groups); `variants/no_sds` differs only by the missing SDS |
| A_control | Findings exactly as §3.6; `QS` carried through its new-form design change (verification `EXACT`); `READBACK_MISMATCH` = 0 with `vaultsim` (no inject); every audit record archived with a join key; `exclusion_register`: **33 `NO_INFORMATION` columns** with their proof (`EMPTY` 12, `REDUNDANT` 12 — `QS.QSDAT` (A-F1), `DM.DTHFL` (A-F2) and the constant `STUDYID` of the 10 datasets —, `TECHNICAL` 9 — `RECORDID` of the 9 CRF datasets) and **4 non-data archived items** (form-level queries A-F8, pre-migration audit trail A-F10, original signatures A-F9, query authorship); `SPONSOR_DECLINED` 0; design gap 3 items (H-249, H-255) |
| B_poor | Every catalogue row of §4.1 produces its expected code, profile and outcome (detection matrix 42 / 42); `manual_review_count` = 45 (variants 59 and 73, §4.2); `exclusion_register` 35 entries (§4.1); `R02` 512 over loads 1 and 3; casebook version 1 → 4 alone (H-254); every source outcome present (§4.1 totals); no row `SKIP` except `NO_INFORMATION`; quarantine 0 at sign-off 2; variants as §4.2 (H-249, H-250) |
| C_massive | §5.1 figures reproduced exactly; T5 = 37 (2 `CORRECT` + 35 `assign_unscheduled`, no `SKIP`); design change `DC-C-01` applied `EXACT`; register entries as `docs/10` §0.3.4 (H-254); defect ratio within 1–3 %; with `vaultsim` (inject `reject` only): `DEST_REJECTED` 6 and `HELD` 23 after `run_2`, all loaded by `run_3`; `READBACK_MISMATCH` 0 (H-249, H-250) |
| Resident run | `RESIDENT_EXPECTED.json` holds after each step; every casebook not written by a step keeps its hash (H-253) |

### 8.4 `RESIDENT_EXPECTED.json` (H-253)

The state of the resident vault after each migration of the resident run (§1 rule 2), written by the
generator. The harness compares it after each step; a casebook whose hash changes without being written by
that step is a **non-regression failure** of the step, whatever its own reconciliation says.

```json
{
  "resident_base": { "vault_db_sha256_canonical": "<hex>", "casebook_version": "1", "casebooks": 20 },
  "steps": [
    { "step": 1, "set": "A_control", "sites_added": ["701", "…", "718"],
      "migration_id": "MIG-A_control", "loads": [1], "loads_this_migration": 1,
      "design": { "casebook_version_before": "1", "casebook_version_after": "2", "design_changes": ["DC-A-01"] },
      "casebooks": { "written": 306, "unchanged": 20, "total_after": 326 },
      "unchanged_hashes": "<sha256 of the sorted list of (casebook, hash) not written by this step>",
      "readback": { "equal": 1079604, "READBACK_MISMATCH": 0, "only_in_v": 254 } },
    { "step": 2, "set": "B_poor",
      "migration_id": "MIG-B_poor", "loads": [2, 3, 4], "loads_this_migration": 3,
      "design": { "casebook_version_before": "2", "casebook_version_after": "5",
                  "design_changes": ["DC-B_poor-01", "DC-B_poor-02", "DC-B_poor-03"] },
      "casebooks": { "written": 48, "unchanged": 326, "total_after": 374 } },
    { "step": 3, "set": "C_massive",
      "migration_id": "MIG-C_massive", "loads": [5, 6, 7, 8], "loads_this_migration": 4,
      "design": { "casebook_version_before": "5", "casebook_version_after": "6", "design_changes": ["DC-C-01"] },
      "casebooks": { "written": 6000, "unchanged": 374, "total_after": 6374 },
      "readback": { "equal": 10818150, "READBACK_MISMATCH": 0 } }
  ]
}
```

- Casebook counts above follow from the sets' subjects: A_control 306, B_poor 50 of which 2 are the held
  collisions with existing casebooks (so 48 written), C_massive 6,000; the exact figures, including any
  A_control subject without data that writes no casebook, come from the generator.
- The `unchanged` set of a step is every casebook in the resident before the step that the step's ledger did
  not write; the 2 `BP-31` casebooks keep their site forms untouched and receive only the supplemental forms
  (H-266).
- **Generated figures (H-255, H-266).** Casebook versions **1 → 2 → 7 → 8**. Step 1 (A_control, with `DC-A-01`
  holding 3 items): 306 casebooks written, 20 unchanged, 326 after; 1,079,604 item values written by the
  migration (plus 274 `R02` values: 254 on A_control's records, 20 already in V_vault) and read back equal;
  2,618 `QS` forms. Step 2 (B_poor, with `DC-B_poor-01`–`05`): 50 casebooks written (48 new, 2 existing
  topped up with their supplemental forms), 324 unchanged, 374 after; 99,335 values read back equal. Step 3
  (C_massive): 6,000 written, 374 unchanged, 6,374 after; 10,818,150 values read back equal, 0 mismatches.
  Every step passes the non-regression check.
- **S11 budget per migration.** Each step runs under its own migration id (`vaultsim set-migration`), so
  loads are counted per migration: A_control 1, B_poor 3, C_massive 4 (vault loads 1, 2–4, 5–8). C_massive
  therefore uses its plan's four loads (L1–L3 and the corrective L4) in the resident run exactly as alone;
  its oracle counts this migration's loads only (`load_log.migration`), never every load of the vault.

---

## 9. Licences and attribution

| Material | Licence or terms | What the test sets do |
| --- | --- | --- |
| CDISCPILOT01 SDTM data, via PHUSE `phuse-scripts` | Repository: MIT. Data: CDISC's terms — attribution required, no redistribution of altered copies | Fetched at a pinned commit, verified by hash, used **unmodified** as input; neither the upstream files nor the derived package are committed (§3.1); only aggregates (`marginals.json`) and expectations are committed, with attribution. ⚠️ Owner to confirm this reading |
| CDISC Controlled Terminology (published by NCI EVS) | CC BY 4.0 (as recorded in round 5) ⚠️ confirm for the pinned release | Labels and submission values in V_vault codelists, with attribution and the release id (`2026-09-25`) in `cde.json`; fetched from the release's dated NCI EVS archive URL pinned with its SHA-256 in `gen/ct.lock.json` (§7.1), never committed |
| CDASH naming conventions | CDISC standard, cited | Item names follow CDASH style; no CDISC document is copied |
| ISO 3166-1 alpha-3 country codes | Public code list | Six codes in `COUNTRY` |
| MedDRA | Licensed dictionary | **Not used.** Pilot MedDRA columns are dropped; terms in B_poor and C_massive are hand-written plain language with no codes |
| WHODrug | Licensed dictionary | **Not used.** Medication names are WHO INNs from a hand-written list; no WHODrug codes or hierarchy |
| UCUM, LOINC | Their own notices | **Not used.** Unit codes are the design's own, labelled with CDISC CT unit submission values. If a later version adds UCUM or LOINC content, its notice is added here first |
| Pilot `QS` (questionnaire items) | Part of the pilot data; instruments may carry their own copyright | Only in the regenerated, uncommitted A_control package; never shown in documentation |
| NHANES 2017-2018 public-use files (CDC NCHS) | Work of the US federal government, public domain; the NCHS **Data User Agreement** applies by use (statistical use only, no attempt to identify a participant, no linkage) | Fetched at pinned URLs, verified by SHA-256, used unmodified as input to N_nhanes (§5A); neither the files nor the derived packages are committed. Sources: `https://wwwn.cdc.gov/nchs/nhanes/`, `https://www.cdc.gov/nchs/policy/data-user-agreement.html` |
| ICD-10-CM codes and descriptions in NHANES `RXQ_RX_J` | US public code set, published inside the NHANES file | Carried unchanged in `CM.RXDRSC*`/`RXDRSD*` of the uncommitted N_nhanes package |
| `pyreadstat`, `Faker`, `odmlib`, `lxml`, `blake3` | Apache-2.0, MIT, MIT, BSD-3-Clause, CC0-1.0 OR Apache-2.0 | Pinned dependencies of the generators; not redistributed in the repository |
| Medidata `rwslib` (public open-source library, MIT) and its `builders/clinicaldata.py` | MIT (public source, cited nominatively) | R_rave (§5B) is a synthetic, small source set in the Rave ODM shapes those builders produce; no Medidata file, schema or data is copied or redistributed, and every element is marked `unverified against a real export` |
| Oracle InForm public documentation (data export, ODM, data dictionary) | Public vendor documentation, cited nominatively | I_inform (§5C) is a synthetic, small source set in that shape; no Oracle file, schema or data is copied or redistributed, and every element is marked `unverified against a real export` |

**Placeholder dictionary.** Where a test needs a coded term (for example to check that coding columns are
never sent), it uses `PLACEHOLDER-DICT`: codes `PH00001`…`PH00200`, terms `Placeholder term 00001`…, made up
by the generator.

**Attribution text** (copied into `testdata/README.txt` and into every report built from A_control or
C_massive):

> This test data is synthetic or derived from open sources and contains no real patient data.
> A_control is built locally from the CDISC SDTM/ADaM Pilot Project (study CDISCPILOT01) data, © CDISC, as
> published in the PHUSE `phuse-scripts` repository; the pilot files are used unmodified as input and no
> altered copy is redistributed. C_massive's distributions are aggregates learned from the same data.
> Codelist labels are taken from CDISC Controlled Terminology, published by NCI EVS, release 2026-09-25.
> No MedDRA or WHODrug content is included.

**N_nhanes attribution** (copied into `testdata/README.txt` and into every report built from N_nhanes):

> N_nhanes is built locally from the National Health and Nutrition Examination Survey (NHANES) 2017-2018
> public-use data files, CDC National Center for Health Statistics (<https://wwwn.cdc.gov/nchs/nhanes/>): real,
> de-identified survey data, a work of the US federal government in the public domain. The NCHS Data User
> Agreement applies by use (<https://www.cdc.gov/nchs/policy/data-user-agreement.html>): statistical use only, no
> attempt to identify any participant, no linkage. The measured values are the published ones, unchanged; visit
> dates, the audit trail, signatures, attributes and queries are synthetic and marked as such. The downloaded
> files and the packages derived from them are not committed.

---

## 10. Use in tests

Test numbers are those of `docs/15` §4. "—" = the set is not used.

| Test | V_vault | A_control | B_poor | C_massive |
| --- | --- | --- | --- | --- |
| 2 Reproducibility | — | Yes | Yes | — |
| 10 Tens threshold | Yes | Yes (clean side) | `no_date_policy` (back to GATE 2) | — |
| 21 Detection matrix | Yes | — | Yes (catalogue rows that GATE 3 detects) | — |
| 26 Packed coverage at 10⁹ | — | — | — | — (generic `scale` profile, `docs/15` Phase 0.5) |
| 38 Source dialect | — | — | `inspect.db` as SQLite source; `BP-03` | — |
| 39 Order without a key | — | — | `BP-05` | — |
| 50 `object_union` | Yes | — | `LB` ∪ `LBLOC` | `LB` ∪ `LBLOC` |
| 53 `review-rows` | Yes | — | 45 T5 rows, batch decisions | 37 orphans (2 `CORRECT`; 35 by `P-026`) |
| 54 Amendments | Yes | — | `BP-20`, `assign_unscheduled` policies of `BP-08` and `BP-10` | `P-024`, `P-025`, `P-026` |
| 55 Re-extraction | Yes | — | `delta` | — |
| 59 PHI canaries | — | — | `BP-35` | — |
| 69 Delta load | Yes | — | `delta` | — |
| 70 Source fingerprint | — | — | `changed_after_freeze` | — |
| 71 `DEST_MODIFIED_SINCE_LOAD` | Yes | — | `delta` (`vaultsim edit`) | — |
| 72 Cascade inheritance | Yes | — | `BP-10` (children wait, then follow the parent into `UNS`), `BP-11` (`PARENT_QUARANTINED`, released) | — |
| 78 Test-set generation | Yes | Yes | Yes | Yes |
| 79 CDE contract | Yes (`cde.json`, `no_sds`; versions written by `apply-design-change`) | — | — | — |
| 80 `generic_odm` adapter | — | Yes | Yes, `BP-01`, `BP-02`, `BP-03` | — |
| 81 Hierarchy and sequences | Yes | Yes (`UNS`) | `BP-08`–`BP-11` (`UNS` by `assign_unscheduled`) | 37 orphans (35 in `UNS`) |
| 82 EDC value formats | Yes | Yes | `BP-04`, `BP-13`–`BP-25` | — |
| 83 Loss register | Yes | A-F1 (`QSDAT` `REDUNDANT`), A-F2 (if `REDUNDANT`), A-F8, A-F9, A-F10; `STUDYID` `REDUNDANT`, `RECORDID` `TECHNICAL` | `BP-05`, `BP-06`, `BP-26`, `BP-28`, `BP-30`, `BP-31`, `BP-38`–`BP-40`; `RECORDID`, `LB.ACCSNUM` `TECHNICAL` | One entry per `NO_INFORMATION` column (`DM.AGE` among them), 312 queries, audit trail, signatures, query authorship (`docs/10` §0.3.4, H-254) |
| 84 `sink_edc_migrator_package` | Yes | Yes | Yes | Yes (file-size and load-budget checks) |
| 85 Value-level reconciliation | `vault.db` (one copy per standalone set; `work/resident.db` in the resident run, H-253) | Yes | `BP-31`–`BP-33` | Yes |
| 86 Rule effects | Yes, `no_sds` | — | `BP-34` | — |
| 87 Legacy audit archive | — | Yes | `BP-29` | 2,904,118 records |
| 88 Query transformation | — | A-F8 | `BP-28` | 9,870 / 312 |
| 89 Attributes | `vault.db` attributes | Yes | `BP-30` | — |
| 90 `sink_edc_api` | Yes | — | Yes (small load, top-up) | — |
| 93–96, 101 Portfolio | Yes | Yes (one study) | Yes (several copies, as separate studies) | Yes (one large study) |
| 97 Mapping templates | Yes | `template/` | `no_label_lookup` | `template/` |
| 98 A_control end to end | Yes | Yes | — | — |
| 99 B_poor detection matrix | Yes | — | Yes, all variants (42 rows) | — |
| 100 C_massive at scale | Yes | — | — | Yes |
| 102 Triage | — | A-F1, A-F2 | `BP-26`, `BP-27`, `BP-38`–`BP-41` | `ETHNIC_OTHER_TEXT`, `DM.AGE` |
| 103 Exhaustive search evidence | Yes | A-F1 | `BP-26`, `BP-41` | `DC-C-01` |
| 104 Proposal content | Yes | `QS` new form | `BP-27`, `BP-41`, `BP-22` (codelist extension) | `ETHOTH` |
| 105 Segregation (proposer ≠ approver) | — | — | `BP-41` (self-approval refused) | `DC-C-01` |
| 106 Exact additions after apply | `apply-design-change` (refuses removals and alterations) | A-F1 | `BP-22`, `BP-27`, `BP-41` | `DC-C-01` |
| 107 `DESIGN_GAP_TOO_LARGE` | — | — | `design_gap` (`BP-42`) | — |
| 108 Sign-off 2 blocking | — | — | `no_sponsor_signoff` (`BP-26`) | — |
| 109 `design_change_spec` delivery | — | `QS` | `BP-41` | `DC-C-01` |
| 110–112 Rows without loss (H-250) | — | — | `BP-05`–`BP-12`, `BP-22`, `BP-31`, `BP-32` | 37 orphans, 6 + 23 loaded by `run_3` |
| 113–114 Lineage closures (H-251) | `vault.db` or `work/resident.db`; `mutate` | Yes | Yes | Yes (scale) |
| 115–117 Resident run (H-253) | `vault.db` as resident; `snapshot` | Step 1 | Step 2 (`BP-31` collisions unchanged) | Step 3 |
| 118 Delivery package (H-252) | Yes | Yes | Yes | Yes |

**R_rave and I_inform (W3).** Test 78 (test-set generation) now also covers R_rave and I_inform: the
pytest modules `testdata/tests/test_r_rave.py` and `testdata/tests/test_i_inform.py` check the committed
`MANIFEST.json`, an identical rebuild in a temporary folder, the XML/CSV counts against `EXPECTED.json`,
the coverage of every element by `source/CITATIONS.json` and the `unverified against a real export` mark.
Their source profiles have no reader yet and no numbered acceptance test in the `docs/15` §4 table; the
Rave/InForm acceptance runs (for example tests 80–83, 87–90 once templates exist) are **to be executed**
and are tracked in `delivery/validation/TRACEABILITY_MATRIX.md`.
---

## 11. Random realistic defects (injector)

`python -m crucible_testdata.inject` builds a **deterministic random defect variant** of any
`generic_odm` source package (A_control, B_poor, C_massive, N_nhanes and any other package with
`package.json` format `crucible-generic-odm-package`, profile `generic_odm`). It copies the
package's `source/` tree to `<out>/source/`, injects realistic data-management defects into XPT
rows (and patches `odm.xml` / `queries.csv` / `attributes.csv` when the defect requires it) and
writes `<out>/INJECTED.json`. The package is Python-only (`testdata/gen/crucible_testdata/inject/`)
and does not build or run the Rust engine.

```text
python -m crucible_testdata.inject --set <set dir> --seed <int> --rate <fraction> \
    [--kinds k1,k2] [--weights k1=w1,k2=w2] --out <dir>
python -m crucible_testdata.inject.score --injected <out>/INJECTED.json --run <run dir> \
    [--source <injected source dir>] [--out <dir>]
```

- `--rate` is the fraction of source rows sampled for defects: the target total is
  `round(rate * total_rows)`; it is split among the selected kinds by weight (each selected kind
  with candidates gets at least one when the rate is positive). Site/subject-wide defects
  (`date_format_site`, `subject_id_format`) produce one entry per changed cell of the chosen
  site/subject and can exceed their nominal share; each kind's `summary.by_kind` reports the real
  count.
- **Determinism:** all draws come from named streams of `crucible_testdata.seeds.Seeds`
  (`Seeds("inject", master=seed)`, `inject/<kind>/<purpose>`), cells are applied in canonical
  `(dataset, xpt_row, column)` order, XPTs are rewritten with the shared `writers.xpt.write_xpt`
  (fixed header times) and JSON with `determinism.write_text`. Same `(set, seed, rate, kinds,
  weights)` gives byte-identical `<out>/source/` and `INJECTED.json`. `INJECTED.json` records
  `input_hash` = SHA-256 over the sorted `(relative path, file SHA-256)` pairs of the input source
  package.
- **No cell receives two defects:** one global `(dataset, xpt_row, column)` set is enforced;
  multi-cell defects (`unit_swap` value + unit, `subject_id_format` SUBJID across datasets) mark
  every touched cell. Row-adding kinds only copy clean rows, and never stack on an added row. The
  subject key of `DM` is never touched except by `subject_id_format`, which renames one subject
  consistently in every dataset, in the ODM `SubjectData/@SubjectKey` and in the legacy CSVs.
- **Package integrity:** changed XPTs keep the same columns, XPT types and labels (only widths can
  grow for longer text); `package.json` `rows` is updated for added rows; for a modified CRF item
  cell a new last `ItemData` transaction (`Update`, or `Remove`/`IsNull="Yes"` when cleared) with
  an `AuditRecord` is appended inside the matching `ItemGroupData` of `odm.xml` (streaming patch,
  works at the 272 MB A_control / 1.3 GB C_massive ODM sizes). A CRF duplicate keeps the same
  `RECORDID` and the ODM holds the record once (`xpt_without_odm`); an added CRF orphan row has a
  new `RECORDID` and is counted as `xpt_without_odm` (allowed by the `generic_odm` record check,
  which only refuses ODM records with no XPT row). Lab-transfer rows (`LB`) have no ODM history.
- **Formats:** R_rave (`crucible.rave_like_odm.v1`, profile `rave`) and I_inform
  (`crucible.inform_like_export.v1`, profile `inform`) are not `generic_odm` packages and are
  refused with a clear message; supporting them would need format-specific adapters.

### 11.1 Catalogue (20 kinds, weights configurable)

Every kind discovers its candidate columns **semantically**, never from a per-set column list and
never from the shape of a value alone. ODM metadata is read when the package carries it
(`MetaDataVersion` / `ItemDef/@DataType`, `CodeListRef`, `MeasurementUnitRef`); the `generic_odm`
export of §6.2 has no Define-XML section (only `ClinicalData` with history), so when those
elements are absent the semantic layer uses `package.json` metadata (XPT column names, labels,
`item_oid`/`role`, `kind`, `in_odm`), the XPT type, the row's **unit column** (paired
`<NAME>`/`<NAME>U`, a unit role/label or an embedded unit in the label) and a physiological range
per known measurement category. Numeric coded responses and counts (yes/no codes, household
counts, questionnaire items) are never treated as measurements and never receive codelist or
range defects. The exact per-dataset candidates found for an injection are written to
`INJECTED.json` under `candidate_columns` and summarised in the catalogue below.

| Kind | Candidate columns (discovered per dataset) | Default weight | Expected (docs/03) |
| --- | --- | ---: | --- |
| `subject_id_format` | `SUBJID` columns of every dataset whose DM keys have `-` separators or digit segments with leading zeros; the subject with the fewest rows is renamed in all datasets | 0.5 | no reason code (`none_in_taxonomy`); consistent key loads silently |
| `date_format_site` | char columns whose values match `DD MON YYYY` (dates) in datasets with `SITEID`; the whole site with the fewest eligible cells is converted to `MM/DD/YYYY` or `DD/MM/YYYY` | 1.0 | `AMBIGUOUS_FORMAT`, T3 (day ≤ 12 and differs from month); site date policy |
| `partial_date` | the same char date columns (complete dates), rewritten as `UN-UNK-YYYY`, `YYYY-MM` or `UNK` | 1.0 | `TYPE_MISMATCH`, T5 pending_decision (or T1 where partial dates are allowed) |
| `impossible_date` | char date columns, rewritten as `30 FEB`, `31 APR`, year 1900 or 2099 | 1.0 | `OUT_OF_RANGE`, T5 pending_decision |
| `future_date` | char date columns; extraction reference is the latest complete date found in the source package before injection; injected year is cutoff + 2 (at least 2027) | 1.0 | `OUT_OF_RANGE`, T5 pending_decision when a date range rejects it |
| `unit_swap` | value/unit pairs from metadata, labels and units: weight (`WEIGHT`/`WEIGHTU`, `BMXWT`), height (`HEIGHT`/`HEIGHTU`, `BMXHT`), temperature (`TEMP`/`TEMPU`), and lab results `LBORRES`/`LBORRESU` for glucose or cholesterol tests (`LBTESTCD`/`LBTEST` values). The **same row's unit column** is changed together with the value; a dataset without a unit column is not used. Exact factors: 1 kg = 2.2046226218 lb, 1 in = 2.54 cm, C = (F−32)×5/9, glucose 1 mmol/L = 18.01559 mg/dL, cholesterol 1 mmol/L = 38.67 mg/dL | 1.0 | no reason code; T2 `normalize_unit` exact conversion |
| `decimal_shift` | semantic numeric measurements only — weight, height, systolic, diastolic, pulse, temperature, age, BMI, body measures and lab `LBORRES` by test — never response codes or counts; ×10 or ÷10 chosen so the result is clearly outside the plausible range (for a lab test, half the observed minimum or twice the observed maximum; comment-code pseudo-results excluded) | 1.0 | `OUT_OF_RANGE`, T2/T5 |
| `decimal_comma` | semantic numeric measurement columns with a decimal point in values (`TEMP`, `WEIGHT`, `HEIGHT`, `LBORRES`, body measures, …; lab comment codes excluded) | 1.0 | `TYPE_MISMATCH`, T5 pending_decision |
| `out_of_range` | semantic measurements only, by label/name and unit: weight (700 kg / 1500 lb), height (300 cm / 120 in), systolic (400), diastolic (250), pulse (400), temperature (60 °C / 140 °F), DM age (−5); never response codes or counts | 1.0 | `OUT_OF_RANGE`, T5 pending_decision or T2 |
| `codelist_typo` | **text-coded** char columns only: 2–12 distinct text codes (`SEX`, `RACE`, `LBTESTCD`, `LBCAT`, `VSPOS`, `AESEV`, …), or code-labelled test-code columns with up to 100 text codes; numeric codes/counts excluded; lower/upper/case/leading-space/misspelling/synonym variants | 1.0 | `CODELIST_CODE_UNKNOWN`, T5 pending_decision |
| `whitespace` | non-empty free-text char columns (label terms/names/descriptions/medication/drug/event/etc.): leading spaces, trailing tab (XPT v5 pads trailing spaces), leading tab, trailing/embedded U+00A0 | 0.8 | no reason code; T1 carried as written or T2 trim |
| `mojibake` | non-empty free-text char columns: cells with non-ASCII characters first (UTF-8 read strictly as cp1252: `José` → `JosÃ©`, `µg` → `Âµg`); for ASCII cells a plausible accented character is inserted (`Medication` → `MedicÃ©tion`) or `µg`/`José` if no accented character is possible; the result must differ from the original and contain no replacement character | 0.8 | no reason code; valid UTF-8 mojibake carried as written |
| `truncated_text` | non-empty free-text char columns longer than 8 characters; cut to 8 or 20 characters | 0.8 | no reason code; loaded silently truncated |
| `missing_required` | non-structural item columns (`is_item`, not key/unit/continuation) non-empty in ≥ 80 % of rows whose label/name looks required (consent/date/sex/gender/age/term/result/name/dose/visit/status/race/ethnicity) | 1.0 | `REQUIRED_MISSING`, T5 pending_decision |
| `visit_mislabel` | `VISIT` column of lab-transfer datasets first (fallback any char `VISIT`), replaced by `Visit 2b` / `UNSCHED` | 0.8 | `HIERARCHY_INCOMPLETE`, T5 pending_decision (or `assign_unscheduled` to UNS) |
| `censored_lab` | result columns of lab-transfer datasets (`LBORRES`/Result), excluding comment-code pseudo-results: lower censor only when the original value is < 1 (`<0.5` or `<1.0`, limit just above the value); upper censor only when the original is ≥ 100 (`>10^floor(log10(value))`, e.g. 1250 → `>1000`, 142 → `>100`); low and high candidates are sampled together when both exist | 0.8 | no reason code; T2 rulepack censor/sentinel or T5 `TYPE_MISMATCH` if numeric |
| `timezone_shift` | numeric SAS datetime columns labelled date-time (`LBDTM`) and char `HH:MM` time columns (`VSTIM`); each site keeps one deterministic ±1 h offset | 0.8 | no reason code; T1 shifted timestamp |
| `exact_duplicate` | any clean row of any dataset copied verbatim at the end of its XPT (same `RECORDID` for CRF; ODM record held once; `package.json` rows incremented) | 1.0 | `DUPLICATE_ROW`, T5 → signed `SKIP` → `NOT_SENT` |
| `key_conflict` | lab-transfer datasets with `SUBJID`, `VISIT`, `LBTESTCD` and numeric-like `LBORRES`/Result; a copy row is appended with the result nudged | 0.8 | `KEY_CONFLICT`, T5 pending_decision → CORRECT one row |
| `orphan_record` | rows of datasets with `SUBJID` (lab-transfer preferred, CRF fallback): a copy is appended under a transposed subject key not present in DM (new `RECORDID` for CRF) | 1.0 | `ORPHAN_REFERENCE`, T5 pending_decision → CORRECT subject |

`INJECTED.json` structure (`schema: crucible.injected_defects.v1`): `set`, `input_hash`, `seed`,
`rate`, `kinds`, `weights`, `catalogue` (the table above), `candidate_columns` (actual
per-dataset candidates discovered for that run), `skipped_kinds` (kind + reason when no candidate
exists, e.g. `subject_id_format` on N_nhanes whose SEQN keys have no leading zeros or separators),
`instances` and `summary`. Each instance has `id`, `kind`, `dataset`, `xpt_row` (1-based),
`column` (`*` for a whole-row duplicate), `site`, `subject`, `raw_original`, `raw_injected`,
`expected_reason_codes` (empty with `expected_detection: none_in_taxonomy` when docs/03 has no
code for the case), `expected_detection`, `expected_profile`, `expected_outcome` and case-specific
fields (`ambiguous`, `unit_column`/`unit_original`/`unit_injected`, `original_xpt_row`, `record_id`,
…).

Verification runs (`--seed 7 --rate 0.01`, environment of this branch):

| Kind | N_nhanes | A_control |
| --- | ---: | ---: |
| `subject_id_format` | 0 (skipped: no leading zeros/separators) | 57 |
| `date_format_site` | 9 | 447 |
| `partial_date` | 9 | 113 |
| `impossible_date` | 9 | 113 |
| `future_date` | 9 | 113 |
| `unit_swap` | 9 | 113 |
| `decimal_shift` | 9 | 113 |
| `decimal_comma` | 9 | 113 |
| `out_of_range` | 9 | 113 |
| `codelist_typo` | 9 | 113 |
| `whitespace` | 7 | 91 |
| `mojibake` | 7 | 91 |
| `truncated_text` | 7 | 91 |
| `missing_required` | 9 | 113 |
| `visit_mislabel` | 7 | 91 |
| `censored_lab` | 7 | 91 |
| `timezone_shift` | 7 | 91 |
| `exact_duplicate` | 9 | 113 |
| `key_conflict` | 7 | 91 |
| `orphan_record` | 9 | 113 |
| **total** | **157** | **2384** |

Observed candidate columns (examples from those two runs; the full map is in each `INJECTED.json`):
N_nhanes dates `DM.RFICDAT`, `SV.SVSTDAT`; unit swap `LB.LBORRES`/`LBORRESU` (LBXSGL/LBXSCH/LBDSGLSI/
LBDSCHSI); measurements `VS.BMXWT`, `VS.BMXHT`, `VS.BPXSY*`, `DM.RIDAGEYR`, `LB.LBORRES` (comment
codes such as `LBDSATLC` excluded), and **not** `MH.MCQ*` response codes or survey weights
(`DM.WTINT2YR`); free text `CM.RXDDRUG`, `CM.RXDRSD1`, `LB.LBTEST`; text codes `LB.LBCAT`,
`LB.LBTESTCD` (numeric codes `DM.RIAGENDR`, `DM.RIDRETH1`, `DM.DMDHHSZE` excluded); visit `LB.VISIT`;
time `LB.LBDTM`; required `DM.RFICDAT`, `DM.RIAGENDR`, `SV.SVSTDAT`, `VS.BMDSTATS`.
A_control adds `AE.AESTDAT`/`CM.CMSTDAT`/`QS.QSDAT` dates, `VS.TEMP/WEIGHT/HEIGHT` unit pairs with
`TEMPU`/`WEIGHTU`/`HEIGHTU`, text codes `DM.SEX/RACE/ARMCD`, `AE.AESEV/AESER`, `CM.CMROUTE`,
`LB.LBCAT/LBNRIND`, free text `CM.CMTRT/CMINDC`, `AE.AETERM`, `DS.DSTERM`,
`MH.MHTERM`, etc. Observed examples (original → injected): `DM.RFICDAT 01 MAY 2018 → 01/05/2018`
(date_format_site), `LB.LBORRES 5.22 mmol/L → 94.04 mg/dL` (unit_swap, same row LBORRESU
`mmol/L → mg/dL`), `VS.BMXWT 74.9 → 700` (out_of_range), `LB.LBTESTCD LBXSCK → Lbxsck`
(codelist_typo), `LB.LBORRES 0.1 → <0.5` (censored_lab), `LB.LBTEST Segmented neutrophils num →
Segmented neutrophils Ã±um` (mojibake), `DM.RFICDAT 14 MAY 2018 → 30 FEB 2018` (impossible_date),
`VS.BMXHT 165.3 → 1653.0` (decimal_shift), `VS.BMXARMC 28.6 → 28,6` (decimal_comma),
`SV.SVSTDAT 26 JUN 2014 → 15 JAN 2027` (future_date), `DM.SUBJID 01-701-1057 → 1-701-1057`
(subject_id_format), `LB.LBORRES 0 → 2` (key_conflict added row), `LB.SUBJID 93719 → 93179`
(orphan_record added row).

### 11.2 Scorer

`python -m crucible_testdata.inject.score --injected <out>/INJECTED.json --run <run dir>` reads
(read-only) the plaintext artifacts of an engine run directory
(`projects/<project>/runs/<run>/`), as written by `crates/crucible-engine/src/gates.rs` and
`gate3/transform.rs` / `events.rs`:

- `b/outcomes.json` — JSON array of `PairOutcome`: `pair` (`<table>→<target>`), `rows` (`BRow`:
  `b_id` = `<target>#<source>:<row_ordinal>.<idx>`, `key`, `items`, `profile`, `shadow`, `defects`
  with `{column: "<dataset>.<column>", reason}`), `held` (`HeldRow`: `row_ordinal`, `held`,
  `defects`), `skipped` (`SkippedRow`: `row_ordinal`, `outcome`, `reason`);
- `b/events.json` — `EventTable.defects` (`EventDefect`: `source`, `row_ordinal`, `reason`);
- `report.json` — stage `counts` (`rule_effect` / `rule_effects` per stage);
- the project's `archive/loss_register.json` (found by walking up from the run directory;
  aggregate `entries`, categories and `data_row` reason codes);
- `decisions.json` is read as run context only (counts), never as engine detection evidence.

Run artifacts address rows by the extract's 0-based `row_ordinal` (sorted by declared key or
canonical RAW bytes of the whole row, docs/04 §1.0.2), **not** by the 1-based physical XPT row.
The scorer rebuilds that total order from the injected package (`<out>/source`) and maps
`row_ordinal → xpt_row` exactly (validated against the real `N_nhanes/variants/seeded_defects`
run: skipped row ordinals 98/173 map to XPT rows 301/302, matching the signed decisions); if no
source package is found it falls back to `row_ordinal + 1` and records a warning. Detection is
crossed by `(dataset, xpt_row, column)` (a row-level `*` instance matches any defect on the row).
For each instance the status is one of:

- `detected_expected` — a defect/skip/held/event reason code matches `expected_reason_codes`;
- `detected_other` — a reason code is reported but not the expected one (also when the injection
  expected `none_in_taxonomy`);
- `loaded_silently_with_altered_value` — the row loaded in B and the injected RAW value is found
  in its `shadow` (`__src_<column letters>`, hex of `raw_encode`) or key/items, with no matching
  reason code;
- `not_detected` — no matching reason code and the altered value did not reach a loaded row
  (held without defects, absent, or transformed away).

It writes `<out>/SCORE.json` (per-kind counts of injected / expected / other / not detected /
loaded silently, matched and other reason codes, per-instance verdicts, run context, warnings) and
`<out>/SCORE.md` (summary tables). Tests: `testdata/tests/test_inject.py` (determinism, every kind
applied and registered, no double cell, XPT schema preserved, ODM last transaction, scorer on a
synthetic run matching the `outcomes.json`/`events.json` schema); the scorer was also run manually
against the real N_nhanes seeded-defect run artifacts (`tests` date 2026-12-15) with the expected
NN-01 `DUPLICATE_ROW` detected and the findings F-1..F-5 reproduced as loaded
silently/not detected.

### 11.3 Engine detection results (W2, 2026-12-15)

A set was run through the host (`injected_variant_runs_from_the_host`) and scored with `python -m crucible_testdata.inject.score`. Cells are `detected_expected / detected_other / not_detected / loaded_silently_with_altered_value`. `before` is the baseline measured with the engine as it was before W2 (seed 7); `after 7` and `after 11` are the final engine on the two seeds. Seed 11 was the hold-out check.

**A_control** — 2384 injected cells (seed 7 and 11, rate 0.01)

| kind | injected | before (seed 7) E/O/N/S | after (seed 7) E/O/N/S | after (seed 11) E/O/N/S |
| --- | ---: | --- | --- | --- |
| `subject_id_format` | 57 | 0/0/19/38 | 0/57/0/0 | 0/57/0/0 |
| `date_format_site` | 447 | 0/32/415/0 | 0/447/0/0 | 0/447/0/0 |
| `partial_date` | 113 | 10/0/103/0 | 113/0/0/0 | 113/0/0/0 |
| `impossible_date` | 113 | 0/0/111/2 | 113/0/0/0 | 113/0/0/0 |
| `future_date` | 113 | 0/0/109/4 | 113/0/0/0 | 113/0/0/0 |
| `unit_swap` | 113 | 0/82/1/30 | 0/82/1/30 | 0/79/1/33 |
| `decimal_shift` | 113 | 0/0/0/113 | 113/0/0/0 | 113/0/0/0 |
| `decimal_comma` | 113 | 16/0/0/97 | 113/0/0/0 | 113/0/0/0 |
| `out_of_range` | 113 | 0/0/0/113 | 113/0/0/0 | 113/0/0/0 |
| `codelist_typo` | 113 | 0/89/0/24 | 87/26/0/0 | 86/27/0/0 |
| `whitespace` | 91 | 0/7/0/84 | 0/91/0/0 | 0/91/0/0 |
| `mojibake` | 91 | 0/78/0/13 | 0/91/0/0 | 0/91/0/0 |
| `truncated_text` | 91 | 0/89/0/2 | 0/89/0/2 | 0/86/0/5 |
| `missing_required` | 113 | 3/0/30/80 | 70/0/0/43 | 73/0/1/39 |
| `visit_mislabel` | 91 | 91/0/0/0 | 91/0/0/0 | 91/0/0/0 |
| `censored_lab` | 91 | 0/0/0/91 | 0/0/0/91 | 0/0/0/91 |
| `timezone_shift` | 91 | 0/0/0/91 | 0/0/0/91 | 0/0/0/91 |
| `exact_duplicate` | 113 | 2/0/0/111 | 113/0/0/0 | 113/0/0/0 |
| `key_conflict` | 91 | 0/0/0/91 | 91/0/0/0 | 91/0/0/0 |
| `orphan_record` | 113 | 0/113/0/0 | 113/0/0/0 | 113/0/0/0 |
| **total** | **2384** | **122/490/788/984** | **1243/883/1/257** | **1245/878/2/259** |

**N_nhanes** — 157 injected cells (seed 7 and 11, rate 0.01)

| kind | injected | before (seed 7) E/O/N/S | after (seed 7) E/O/N/S | after (seed 11) E/O/N/S |
| --- | ---: | --- | --- | --- |
| `date_format_site` | 9 | 3/0/6/0 | 6/0/3/0 | 6/0/3/0 |
| `partial_date` | 9 | 4/0/5/0 | 9/0/0/0 | 9/0/0/0 |
| `impossible_date` | 9 | 4/0/3/2 | 9/0/0/0 | 9/0/0/0 |
| `future_date` | 9 | 0/0/7/2 | 9/0/0/0 | 9/0/0/0 |
| `unit_swap` | 9 | 0/0/0/9 | 0/9/0/0 | 0/9/0/0 |
| `decimal_shift` | 9 | 0/0/0/9 | 9/0/0/0 | 8/0/0/1 |
| `decimal_comma` | 9 | 0/0/0/9 | 9/0/0/0 | 9/0/0/0 |
| `out_of_range` | 9 | 0/0/0/9 | 9/0/0/0 | 9/0/0/0 |
| `codelist_typo` | 9 | 0/8/0/1 | 8/1/0/0 | 8/1/0/0 |
| `whitespace` | 7 | 0/0/0/7 | 0/7/0/0 | 0/7/0/0 |
| `mojibake` | 7 | 0/0/0/7 | 0/7/0/0 | 0/7/0/0 |
| `truncated_text` | 7 | 0/0/0/7 | 0/0/0/7 | 0/0/0/7 |
| `missing_required` | 9 | 2/0/0/7 | 8/0/0/1 | 6/0/0/3 |
| `visit_mislabel` | 7 | 7/0/0/0 | 7/0/0/0 | 7/0/0/0 |
| `censored_lab` | 7 | 0/0/1/6 | 0/0/1/6 | 0/0/0/7 |
| `timezone_shift` | 7 | 0/0/0/7 | 0/0/0/7 | 0/0/0/7 |
| `exact_duplicate` | 9 | 1/0/0/8 | 9/0/0/0 | 9/0/0/0 |
| `key_conflict` | 7 | 0/0/0/7 | 7/0/0/0 | 7/0/0/0 |
| `orphan_record` | 9 | 0/9/0/0 | 9/0/0/0 | 9/0/0/0 |
| **total** | **157** | **21/17/22/97** | **108/24/4/21** | **105/24/3/25** |

**What the engine checks (all mirrored in `verifier-py`).** GATE 3 applies the declared soft ranges
(`ranges.toml`, numeric or ISO-date bounds, optional `when` test-code condition and unit) to mapped values and
reports a violation as a T4 soft defect on the loaded row (`OUT_OF_RANGE`; merged into the held row when
another defect holds it; a signed `ACCEPT` amendment resolves the cells it names, as B_poor BP-20 does).
Declared required columns (`required.toml`) hold an empty row with `REQUIRED_MISSING`; syntactic text checks
report surrounding whitespace/control characters and decimal commas as `TYPE_MISMATCH` and mojibake as
`ENCODING_INVALID` (soft, T4); event dates report parse/ambiguity/range defects and required-empty dates as
`EventDefect`s; exact duplicate RAW rows beyond the first are `DUPLICATE_ROW` (in pairs and in event sources);
undecided rows sharing the natural key (without the accession number of the laboratory: a repeated sample has
another one) and the RAW sequence order-by values, with different content, are **all** `KEY_CONFLICT`; a subject key whose shape differs from the dominant shape is `TYPE_MISMATCH`; a form row whose
subject has no event instance is `ORPHAN_REFERENCE`, the log forms included (they belong to no visit); a `map_enum` miss on a codelist/unit field is
`CODELIST_CODE_UNKNOWN`. The N_nhanes LB natural key is the site, subject, visit and test code (not the result
`LBORRES`). The A_control rulepack seed expands `template/ranges.toml` and `template/required.toml` next to it;
N_nhanes carries `rulepack/ranges.toml` and `rulepack/required.toml`. The date rules of a signed per-site date
policy are honoured by the raw date validation too.

**Residuals and declared limits.** The remaining `loaded_silently_with_altered_value` cells are the classes
that cannot be told from valid data without external knowledge: `timezone_shift` (±1 h valid timestamp),
`truncated_text` in free text (no dictionary), `censored_lab` in a text result (A_control's clean `GLUC`/`BILI`
carry `<40` and `<0.2`), `missing_required` on optional columns that already have real missing values
(`QS.QSORRES`, `CM.CMDOSE`, `CM.CMSTDAT`, `N_nhanes DM.FIALANG`/`DMDHRMAZ`; declared required columns are held),
and `unit_swap` where both units are allowed and the converted value is plausible (A_control `VS.TEMP` between
`F` and `C`; N_nhanes LB unit swaps are caught by the per-test ranges). `date_format_site` unambiguous cells
(`21/05/2018`) are expected T1 once a site order is known; ambiguous cells are reported (`AMBIGUOUS_FORMAT`
where the configured date rules accept both orders, otherwise `TYPE_MISMATCH`). `subject_id_format` is caught
through the dominant key shape; a study that legitimately mixes key shapes would need a declared subject-id
pattern. The single N_nhanes seed 11 `decimal_shift` residual is a diastolic value `78 -> 7.8` on a column
whose clean NHANES data legitimately contains `0` (the declared range starts at 0). The one (seed 7) or two
(seed 11) A_control `not_detected` cells are a `unit_swap` on `VS.TEMP` whose row is held by another reason
(not loaded) and, in seed 11, one optional `QS.QSORRES` blank; N_nhanes `not_detected` is the three
unambiguous `date_format_site` SV cells (seed 7 adds one `censored_lab` cell whose row coincides with a held
defect).
