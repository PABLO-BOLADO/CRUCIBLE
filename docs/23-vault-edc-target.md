# 23 — Vault EDC target: casebook model, contract, sinks and evidence

> **Status.** Normative. New in round 5. It describes the **primary target** of CRUCIBLE: casebook data of a
> study in **Vault EDC** (part of Vault CDMS) whose design was built in the vendor's study designer (H-222).
> It applies H-222, H-223, H-225, H-226, H-228, H-229, H-230, H-240 and H-249 (`docs/19` §12).
>
> **Markers used in this document.**
>
> - ✅ **CONFIRMED (Sn)** — stated in the public documentation listed in §1.1; `Sn` is the source item.
> - ⚠️ **UNVERIFIED** — not found in public documentation, or inferred. Never used in a deliverable without
>   the spike of §12.
> - **Design** — a CRUCIBLE decision. It does not claim anything about the vendor.
>
> **Reference case.** Examples use study **XP-301** (synthetic, produced by the C_massive generator,
> `docs/25` §5). Its figures are stated only in `docs/10` §0.3; this document cites them.

---

## 1. Scope and transparency statement

### 1.0 What CRUCIBLE does for a Vault EDC study (H-223)

CRUCIBLE is the **end-to-end migration system around the load**. For one study it does:

| Step | What CRUCIBLE does | Where |
| --- | --- | --- |
| Source ingest | Reads the legacy EDC export through a source adapter (CDISC ODM 1.3.2, SAS XPT/sas7bdat, CSV) under a source profile (`rave`, `inform`, `generic_odm`, `generic_csv`) | `docs/04` GATE 1, `docs/03` §14.2 |
| Normalisation | Canonical RAW and INTERP layers, cell by cell | `docs/02` |
| Mapping | Source dataset/column → item definition of the study design, from a mapping template first | §2, `docs/04` GATE 2, `docs/24` §4 |
| Pre-validation | Every value checked against the design (codes, formats, lengths, precision, hierarchy) **before** anything is loaded | §3, §4 |
| Transformation | The closed set of operations | `docs/21` |
| Load packaging or loading | Through one pluggable **sink** | §5 |
| Value-level reconciliation | Readback of what the target holds and item-by-item comparison | §8 |
| Legacy audit archive | Certified archive of the legacy audit trail, queries and signatures, with a join key to the target | §6 |
| Evidence | Loss and exclusion register, reports, signed hashes | §7, `docs/20` |

The load step itself is a **sink** (§5). The primary sink writes the package that the vendor's EDC Migrator
loads, so the vendor's load operation keeps working unchanged. CRUCIBLE adds what that operation does not
give: pre-validation against the design, deterministic transformation, value-level reconciliation, the
legacy audit archive and the loss register.

### 1.1 Public sources

Every vendor fact in this document comes from these public pages. Each URL is cited here only; the text
cites the item number. The same items are listed in `docs/09` §0.1.

| Item | Topic | Public source |
| --- | --- | --- |
| S1 | Clinical Data API reference, release 26.1 (subjects, events, forms, queries, "Setting Data by Item Type", rate limits) | <https://developer-cdms.veevavault.com/api/26.1> |
| S2 | EDC Migrator overview | <https://migrationvault.veevavault.help/en/gr/getting-started/overview/> |
| S3 | EDC Migrator: extract and package setup | <https://migrationvault.veevavault.help/en/gr/setup/extract/> |
| S4 | EDC Migrator: users (Migration User) | <https://migrationvault.veevavault.help/en/gr/setup/users/> |
| S5 | EDC Migrator: transformation YAML reference | <https://migrationvault.veevavault.help/en/gr/reference/transformation-yaml/> |
| S6 | EDC Migrator: source data exclusions | <https://migrationvault.veevavault.help/en/gr/migresources/source-data-exclusions/> |
| S7 | EDC Migrator: workflow progress table (pipeline steps) | <https://migrationvault.veevavault.help/en/gr/projects/workflow-progress-table/> |
| S8 | EDC Migrator: migrating data | <https://migrationvault.veevavault.help/en/gr/projects/migrating-data/> |
| S9 | EDC Migrator: migrating data attributes | <https://migrationvault.veevavault.help/en/gr/projects/migrating-data-attributes/> |
| S10 | EDC Migrator: migrating queries | <https://migrationvault.veevavault.help/en/gr/projects/migrating-queries/> |
| S11 | EDC Migrator: load limits | <https://migrationvault.veevavault.help/en/gr/migresources/load-limits/> |
| S12 | EDC Migrator: migration reports | <https://migrationvault.veevavault.help/en/gr/reporting/veeva-migration-reports/> |
| S13 | Vault CDMS audit trail reference (provenance fields "set during migration") | <https://clinicaldata.veevavault.help/en/gr/sites/audit-trail-reference/> |
| S14 | Clinical DataBase third-party data import (not a casebook load) | <https://clinicaldata.veevavault.help/en/gr/monitors/cdb/importing-third-party-data> |
| S15 | Job types (study data extract, audit trail export) | <https://clinicaldata.veevavault.help/en/gr/study-administrators/job-types/> |
| S16 | CQL reference | <https://cdmshelp.veeva.com/gr/monitors/cdb/cql-reference/> |
| S17 | Study file format | <https://cdmshelp.veeva.com/gr/monitors/cdb/study-file-format/> |
| S18 | Study documentation (Casebook Design Export, Study Design Specification) | <https://clinicaldata.veevavault.help/en/gr/study-designers/study-documentation/> |
| S19 | Legacy ODM design import/export (not maintained since 19R3) | <https://clinicaldata.veevavault.help/en/gr/study-designers/import-and-export> |
| S20 | CDISC ODM 1.3.2 | <https://www.cdisc.org/standards/data-exchange/odm-xml/odm-xml-v1-3-2> |
| S21 | CDISC ODM v2.0 | <https://www.cdisc.org/standards/data-exchange/odm-xml/odm-v2-0> |
| S22 | CDISC CDASH | <https://www.cdisc.org/standards/foundational/cdash> |
| S23 | CDISC SDTM | <https://www.cdisc.org/standards/foundational/sdtm> |
| S24 | EMA guideline on computerised systems and electronic data in clinical trials (EMA/INS/GCP/112288/2023) | <https://www.ema.europa.eu/en/documents/regulatory-procedural-guideline/guideline-computerised-systems-and-electronic-data-clinical-trials_en.pdf> |
| S25 | FDA, Electronic Systems, Electronic Records, and Electronic Signatures in Clinical Investigations: Questions and Answers (October 2024, Rev. 1) | <https://www.fda.gov/media/166215/download> |
| S26 | Vendor press release on completed study migrations to Vault EDC | <https://prnewswire.com/news-releases/veeva-completes-study-migrations-to-veeva-vault-edc-for-top-biopharma-302036877.html> |

### 1.2 Transparency statement (H-239)

This statement is part of every delivery of CRUCIBLE and is repeated in the README.

1. **Public documentation only.** Everything this document says about Vault EDC, Vault CDMS, the Clinical
   Data API and the EDC Migrator comes from the public pages of §1.1. No proprietary vendor data, formats,
   source code, internal documentation, customer data or credentials were used to design CRUCIBLE.
2. **Not a vendor product.** CRUCIBLE is an independent tool. It is not made, endorsed or supported by the
   vendor. Product names are used only to describe the target it works with.
3. **What is unverified.** Every vendor behaviour that the public pages do not state is marked ⚠️ and listed
   in §12. In particular the column schemas of the Migrator CSV templates, how the Migrator receives the
   provenance fields, and the detailed schema of the Casebook Design Export are **not public in full**.
   CRUCIBLE declares them as configuration; it never hard-codes a guess.
4. **What needs internal capabilities.** Some things cannot be done with public interfaces alone. They are
   declared, not worked around:

   | Capability | Public path | What is missing |
   | --- | --- | --- |
   | Run the Migrator load (rule deactivation, load, rule reactivation) | Documented as a workflow run by the vendor's migration operation (S2, S7) | CRUCIBLE writes the package (§5.1); it does not run the load |
   | Set migration provenance (Source System, Source ID, Source User, Source Type, Source System Created Date) | Documented only for the Migrator path (S13) | The public API has no original-user or original-date fields on data endpoints (S1). Input path ⚠️ (§12) |
   | Deactivate study rules during a load | Documented only as a Migrator pipeline step (S7) | No public API for it (S1) |
   | Sign, freeze or lock casebook data | Migrator `attributes.csv` (S9) | No sign, freeze or lock endpoints in the public API (S1) |
   | Replay the legacy audit trail into the target | None: pre-migration audit trail is not migrated (S13, S10) | CRUCIBLE archives it instead (§6.1) |
   | Replace the vendor's loader entirely | None | Interface only: `sink_edc_internal` (§5.3) |

5. **Out of scope.** Building or changing the study design (forms, items, codelists, rules); coding
   (dictionary coding of AEs and medications); Clinical DataBase third-party imports (S14) as a casebook path;
   running vendor jobs on behalf of the vendor.
6. **Plan, not delivery documentation.** The documents under `docs/` are the plan. Delivery documentation
   will be rewritten from them (H-239).
7. **Non-interference (H-242).** CRUCIBLE is a **non-commercial, not-for-profit showcase** prepared for
   Veeva by an independent candidate. It does **not** connect to, load into, scrape or probe any real Vault
   or any other vendor system. Every sink is exercised only against the local test double `vaultsim` and
   the V_vault test set (`docs/25` §2.9, §2). Any use against a real environment would be decided and run
   by the vendor, under its own procedures. No vendor trademarks are used beyond naming the products that
   the public documentation describes.

---

## 2. Casebook model

### 2.1 Hierarchy and keys (H-222, H-225)

The casebook data of a study form a strict hierarchy (✅ CONFIRMED S1, S8):

**Site > Subject (casebook) > Event Group > Event > Form > Item Group > Item**

Repeating event groups, forms and item groups carry a **sequence number** (`eventgroup_sequence`,
`form_sequence`, `itemgroup_sequence` in the vendor's terms; S1, S8). The item-group sequence is **required
even when the item group does not repeat** (✅ CONFIRMED S8).

In CRUCIBLE every item value of B has the **structural key**:

```text
(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)
```

| Level | Key part(s) | Sequence | Other data at this level | XP-301 example |
| --- | --- | --- | --- | --- |
| Site | `site` | — | Must already exist in the target study (created by the study team, not by CRUCIBLE) | `014` (one of 48 sites) |
| Subject (casebook) | `subject` | — | Subject status | `XP301-014-0237` |
| Event group | `event_group`, `event_group_seq` | Only for repeating event groups; `1` otherwise | — | `WK08`, `1` |
| Event | `event` | — | Event date, or did-not-occur | `WK08`, date `2025-03-14` |
| Form | `form`, `form_seq` | Repeating forms (log forms) | Form attributes (§6.3) | `VS`, `1`; `AE`, `1`…`n` |
| Item group | `item_group`, `item_group_seq` | Always present; `1` if not repeating | — | `LB` result group, `1`…`18` |
| Item | `item` | — | Value, unit, item attributes | `VSORRES_WEIGHT` = `72.4`, unit `kg` |

- The **stable idempotency key** of `docs/04` §5.3 is computed over the study and the structural key. It
  never contains a Vault record ID (H-214 keeps applying in spirit: IDs differ per environment).
- **Coverage invariants** (`docs/04` §7) are counted **per (source dataset, form) pair** (H-225). In XP-301,
  `LB` and `LBLOC` are two pairs onto the same form `LB`, kept apart by `union_tag`.
- Item names in examples follow CDASH naming (S22); the real names are those of the target design (§3).

### 2.2 Sequence numbers are derived deterministically (H-225)

Legacy systems number repeats in their own way. CRUCIBLE never copies a legacy repeat key into a target
sequence without a rule. For each parent key, it assigns sequences as follows:

1. Collect the records under one parent (for example all `AE` forms of one subject in the log event group).
2. Sort them by the **source order key** declared in the mapping (for example `AE`: start date, sponsor
   identifier), ending with `row_ordinal` (`docs/04` §1.0.2) so the order is total.
3. Break any remaining tie by the **design order** of the target (for example the order of lab tests in the
   item group or codelist of the design).
4. Number them `1…n`.

The legacy repeat key (ODM `StudyEventRepeatKey`, `FormRepeatKey`, `ItemGroupRepeatKey`, S20) is kept in the
join index of the audit archive (§6.1), so legacy and target positions can always be re-joined.

**Stability across runs (Design).** Sequences already written to an identity are **frozen in the ledger**
(`docs/22` §3). A delta extract at cutover gives new records the next free sequence under their parent and
never renumbers loaded ones. A source change that would reorder already loaded sequences is
`NATURAL_KEY_CHANGED` and goes to the human queue (`docs/07` §2).

### 2.3 Incomplete hierarchies (H-225)

The Migrator **drops partial hierarchies silently** (a record whose parent is missing does not load; S12
lists them only as "Orphaned"). CRUCIBLE therefore checks the whole path **before** the load:

- A record whose path cannot be completed (no subject, no event in the schedule, no event record for that
  visit, a form not allowed in that event) is **T5 `HIERARCHY_INCOMPLETE`** (`docs/03` §5.2). It is never
  sent.
- XP-301: 37 `LBLOC` rows whose visit does not exist in `SV` are `HIERARCHY_INCOMPLETE`; the signed
  resolution is 35 rows placed by `assign_unscheduled` into the design's unscheduled event group `UNS`
  (pattern P-026, `docs/21` §0.7) and 2 `CORRECT` (`docs/10` §0.3). No row is skipped (H-250): `SKIP` is
  only for rows proven `NO_INFORMATION` (`docs/03` §2.5).
- A child whose parent was **rejected at load** is held with `PARENT_NOT_LOADED` (`docs/03` §6.2). XP-301:
  6 `VS` forms rejected, 23 dependent `LB` item groups held; both are corrected and loaded by `run_3`
  (H-250: a held or rejected row is never left behind without the sponsor's sign-off, §7.2).
- **Declared load dependencies (Design, H-243).** Besides the hierarchy itself (subject ◄ event ◄ form ◄
  item group), the plan may declare that a record depends on another record of the same subject; the
  dependent is then held when that record is rejected, and the load order puts the parent in an earlier
  load. A declared dependency is a **plan decision** signed at sign-off 1, not a rule of the design and not
  a vendor behaviour. **XP-301 declares one:** every post-Baseline `LB` item group with `LBTESTCD = CREAT`
  depends on the subject's Baseline (`BL`) `VS` form, because the sponsor reviews creatinine together with
  the Baseline weight (creatinine clearance) and does not want creatinine results loaded for a subject
  whose Baseline weight is missing. This is the dependency behind the 23 held item groups (`docs/10`
  §0.3.5; generated by C_massive as `docs/25` §5.1 states). V_vault has no rule on it (`docs/25` §2.6).

### 2.4 Events: dates and did-not-occur

- An event occurs with a date or is marked **did not occur** (S1, S5: `didNotOccur`). XP-301 has 61,212
  occurred and 4,788 did-not-occur event records (`docs/10` §0.3).
- Through the API, creating a subject creates its first event group and event, **but not their dates**; the
  date is set separately (✅ CONFIRMED S1). Setting the date fails for events with a visit method; those need
  the event update call (✅ CONFIRMED S1).

### 2.5 Existing casebooks

A target study may already hold casebooks (in V_vault, 20 pre-loaded casebooks, `docs/25` §2). Before the
load, GATE 4 reads which subjects and events exist (`docs/04` §4.6). A structural key that already exists
in V is held as `DEST_COLLISION` unless the plan declares a top-up for that study (§5.2).

---

## 3. Contract: CDE and SDS

### 3.1 The study design is the contract (H-226)

The contract of V is the **study design at one casebook version**:

| Source | What it is | Use in CRUCIBLE | Status |
| --- | --- | --- | --- |
| **Casebook Design Export (CDE)**, JSON | Export of the study design, available from the study designer and through the API | **Required.** Stored as the contract source `cde.json`; `contract_hash` is computed over it | ✅ CONFIRMED that it exists and how it is obtained (S18); detailed schema ⚠️ (I18) |
| **Study Design Specification (SDS)**, Excel workbook | Human-readable specification of the design, including rules | **Optional.** Gives the **rule list** used to classify rule effects (§9) | ✅ CONFIRMED (S18); sheet layout ⚠️ |
| ODM design export | Legacy design import/export | **Not used**: not maintained since 19R3 | ✅ CONFIRMED (S19) |

- **`contract_hash` (Design).** BLAKE3 over the canonical form of `cde.json` (keys sorted, numbers and
  strings in canonical form, `docs/20` §0.1), concatenated with the declared casebook version, the pinned API
  version (`Identity.api_version`, `docs/05` §1.1) and, when declared, the hash of the SDS file. It is
  computed **per identity** (`test`, `prod`); the `test ↔ prod` contract diff (`docs/05` §1.0) must be empty
  before sign-off 2.
- **A new casebook version is a contract change.** It follows the re-baseline flow (`docs/04` §2.14).
- **CDE reader (I18).** The reader accepts the documented subset in §3.2 and **rejects** any construct it
  does not know (compile error), rather than ignoring it.

### 3.2 What CRUCIBLE reads from the design

| Design element | What CRUCIBLE takes | Used for |
| --- | --- | --- |
| Event groups, events, schedule | Names, repeating flag, which forms each event holds | Hierarchy completeness (§2.3), sequences (§2.2) |
| Forms | Name, repeating flag (log form), item groups | Mapping targets; one CSV per form definition (§5.1) |
| Item groups | Name, repeating flag, items | `item_group_seq` (§2.1) |
| Items | Name, data type, length, numeric precision, required flag, codelist or unit codelist, date partial-unknown allowance (⚠️ I18) | Value checks (§4) |
| Codelists | **Codes** and labels | Codes are sent; labels only help map source labels to codes |
| Unit codelists | Unit codes per item | Value + unit code (§4) |
| Rules (SDS) | Rule identity, target item, kind (derivation, edit check) | Rule effects (§9) |

In the generic contract model (`docs/05` §1.2), a **form** (with its item groups) plays the role of an
object and an **item** the role of a field. Codelists play the role of picklists, with one difference: CRUCIBLE never
changes them by itself; a new code exists only through an approved design change (§3.3, H-249).

### 3.3 The design changes only through an approved design change (H-249)

**Principle: no source information is lost, and no item is added without proof that it is needed.** Both
halves are enforced; neither is traded for the other (D16, `docs/00`).

- CRUCIBLE never changes the design **silently or by itself**. It writes **no** form, item or codelist value
  as a side effect of a load. A design addition exists only as an **approved design change** (§3.4), applied
  through a **design sink** (§3.6), after which the study re-baselines on the new casebook version.
- Every source column, dataset and codelist value ends in **exactly one** of these outcomes, decided by the
  triage of §3.5. There is no other exit:

| Outcome | Meaning | Data carried to the target? |
| --- | --- | --- |
| `MAPPED` | Carried by an **existing** item (directly or by a declared transformation, `docs/21`) | Yes |
| `NO_INFORMATION` | **Proven** on 100 % of rows to carry no information that is not already carried: `EMPTY`, `REDUNDANT` or `TECHNICAL` (§3.5) | Not needed: nothing is lost. Kept in the archive anyway |
| `NEW_ITEM` | Clinical information with no existing item → **design change proposal** (§3.4) | Yes, after the change is approved and applied |
| `SPONSOR_DECLINED` | The sponsor, as data owner, declined the proposed change in a signed external decision | No. Kept in the certified legacy archive (§6.1); listed in the register |

- **No CRUCIBLE role can drop clinical data.** `ACCEPT` as a loss is not available for a column classified
  as clinical information: only `SPONSOR_DECLINED`, which needs the sponsor's external sign-off
  (`ATTACH_SIGNOFF`, role `sponsor_data_owner`, H-202). While any column is `NEW_ITEM` without an applied
  change, or waiting for the sponsor, **sign-off 2 is blocked**.
- A source codelist value with no code in the item's codelist follows the same rule: a signed `map_enum` to
  an **existing** code when the meaning is the same (`docs/21` §1), otherwise a **codelist extension** as a
  design change (§3.4). The old `value_set_extension` of `docs/04` §2.14 is replaced, for EDC targets, by
  this path.

### 3.4 Opening a new item: the last-resort path (H-249, replaces H-241)

A new item (or a new form, when a whole source dataset has no target form) is proposed **only** when the
triage of §3.5 has classified the data as clinical information and the exhaustive search has found no
existing item. The path has five steps; the person who proposes never approves.

| Step | Who | What happens |
| --- | --- | --- |
| 1. Exhaustive search | CRUCIBLE | Every item of **every form** of the design (not only the forms already mapped, and including "other, specify" items) is scored against the column (`docs/04` §2.5), and every declared transformation that could carry it into an existing item is tried in the dry run (`docs/21`). The evidence lists the five closest items and the exact reason each was rejected (hard gate, score below `S_min_assign`, codelist, length, form, cardinality) |
| 2. Proposal | CRUCIBLE drafts, Operator submits | A **design change proposal** (`crucible.design_change.v1`, `docs/20` §11) per source dataset, grouping all its new items into one change: placement (the form that already carries the dataset's mapped columns, or a new form with one item group for a whole dataset), item name following the design's naming convention and CDASH, checked for collisions with every existing name; data type, length and precision from the observed values; a codelist only if the values form a closed set (mapped to CDISC Controlled Terminology when a matching codelist exists, otherwise a study codelist with only the observed values); label; `required = false`; no rules or edit checks (those belong to the designer). Event `DESIGN_CHANGE_PROPOSED` |
| 3. Review | Supervisor (`APPROVE_DESIGN_CHANGE`, re-authentication) **and** the sponsor's data owner or study designer (external sign-off) | Each proposed item is reviewed **one by one** with its evidence: values and counts (values only under `READ_PHI`), subjects and forms affected, the search result of step 1, and why it is clinical information. Never batched, never in the green lane (`docs/24` §6). Each item is approved, edited (name, placement, type) or rejected. Event `DESIGN_CHANGE_APPROVED` |
| 4. Apply | Design sink (§3.6) | The approved change is applied as a **new casebook version**: by the study designer in the vendor's design tool from the generated change specification, or by an internal design interface if the vendor provides one. CRUCIBLE takes the new design snapshot, checks that it contains **exactly** the approved additions with the approved properties (no more, no less) and re-baselines (`CONTRACT_DRIFT` → `CONTRACT_REBASELINED`, `docs/04` §2.14). Event `DESIGN_CHANGE_APPLIED` |
| 5. Re-map | CRUCIBLE, then Supervisor | GATE 2 re-runs; the approved pairs are fixed as claimed pairs; **sign-off 1** is given again over the diff |

**If an item is rejected** at step 3: the reviewers must state where the data goes instead (an existing item
they name, which then goes back to step 1 as a claimed pair, or the dataset's **supplemental form**
(§3.7, the default, H-265). `SPONSOR_DECLINED` with the sponsor's external sign-off remains the sponsor's
legal right, never a default. A rejection with no destination is refused by the host.

**Against sloppy additions (the guard rails):**

- Nothing is proposed before the triage proves the column is not `EMPTY`, `REDUNDANT` or `TECHNICAL` (§3.5).
- One change per source dataset; duplicate proposals for the same information (same values on every row)
  are merged before review.
- **`max_new_items_per_study`** (default 10). Above it the study is `BLOCKED` with `DESIGN_GAP_TOO_LARGE`:
  the gap usually means the wrong design version, the wrong mapping template or a wrong table-to-form
  mapping, and a person must review that first.
- Every proposed, approved, rejected and applied item is counted in the portfolio report (`docs/24` §9)
  and shown as an exception on the dashboard. An approved addition is recorded in the template library as
  a **design addition seen**, so later studies from the same source system can ask the designer for it
  before the study is built.
- CRUCIBLE's author never applies a design change to a real vendor system (H-242); in the test sets the
  design sink is `vaultsim` (`docs/25` §2.9).

### 3.5 Triage of unmatched source data (H-249)

After the GATE 2 assignment, every source column that is not `MAPPED` is classified by deterministic checks
over **100 % of its rows** (never a sample), in this order. The first check that holds decides:

| Class | Proven when | Example |
| --- | --- | --- |
| `EMPTY` | Every cell is null, empty or whitespace (`docs/02` INTERP classes) | A column created in the legacy EDC and never used |
| `REDUNDANT` | On every row the column equals a **declared deterministic function** of columns that are `MAPPED` (a copy, the decode of a mapped code, a value derivable by a closed operation such as BMI from mapped weight and height, or a flag derivable from a mapped dataset). The function is part of the plan and is verified on every row; one counter-example and the column is not redundant | `SEX_DECODE` = decode of mapped `SEX` |
| `TECHNICAL` | The column is in the source profile's **closed list** of system metadata that CRUCIBLE carries by another path: legacy record ids, audit user and dates, form status, signature and lock flags (they go to the legacy audit archive, provenance fields and attributes, §6) | `RecordId`, `LastChangeDate` |
| `CLINICAL` | None of the above | `DM.ETHNIC_OTHER_TEXT`, a questionnaire dataset |

- `EMPTY`, `REDUNDANT` and `TECHNICAL` end as `NO_INFORMATION`: listed in the exclusion register with their
  proof (`docs/20` §11) and signed at sign-off 2. Their cells are in the legacy archive in any case.
- `CLINICAL` goes to the exhaustive search and, if nothing fits, to a proposal (§3.4).
- A `CLINICAL` column that does not belong in the casebook (an interview flag, a questionnaire
  administration field, a free-text decode the reviewers do not want as a casebook item) goes to the
  **supplemental form** of its dataset (§3.7). It is loaded, never archive-only (H-265).
- A person can **reclassify** a column only towards `CLINICAL` (more protection), never away from it: a
  column the checks call `CLINICAL` cannot be declared redundant or technical by hand.

### 3.6 Design sinks (H-249)

Design changes reach the target through a **design sink**, separate from the data sinks (§5):

| Design sink | What it does | Status |
| --- | --- | --- |
| `design_change_spec` | **Primary, always available.** Writes the approved change as a human-readable specification and a machine-readable file (`crucible.design_change.v1`). The study designer applies it in the vendor's design tool under the sponsor's change control; CRUCIBLE then reads the new design export and checks it | Phase 7 |
| `design_sink_internal` | Interface only, for a design import the vendor may provide internally | ⚠️ unverified; not used by the author |
| `vaultsim` | `vaultsim apply-design-change` applies the change to the test design and publishes a new casebook version | Test sets (`docs/25` §2.9) |

Adding items to a study that already has casebooks also needs those casebooks moved to the new casebook
version. That is part of the vendor's design change procedure; CRUCIBLE checks the result in the new
design snapshot and in the readback, and does not perform it.

### 3.7 Supplemental forms: every column reaches the vault (H-265)

**Rule.** Every source column that holds at least one non-empty value ends in the target, either as a
casebook item (`MAPPED`, or `NEW_ITEM` in the casebook) or as an item of its dataset's **supplemental
form**. Nothing with information stays in the legacy archive only.

| Property | Supplemental form `<FORM>SUPP` |
| --- | --- |
| What it holds | One item per source column without a casebook item, named after the source column, labelled with the source label |
| Value | The RAW-exact source text (`docs/02` RAW layer), so no conversion can lose a digit, a code or a character |
| Keys | The same subject, event and repeat keys as the source row; a repeating source dataset gives a repeating supplemental form aligned record by record |
| Design path | The same design-change path as any item (§3.4): one proposal per dataset, reviewed item by item, outcome `NEW_ITEM` |
| Casebook rules | Marked non-casebook by the `SUPP` suffix and its form description; the design change gives it no edit checks, and the study team sets no queries or SDV on it |
| The cap | `max_new_items_per_study` still blocks the **automatic** proposal above the cap (§3.4), because a large gap usually means the wrong design version or template; once a person has checked that, the change that places the items in the supplemental form is written and reviewed as any other. The cap never makes a column archive-only |
| Evidence | Listed in the coverage matrix and the register like any loaded item; readback and value-level reconciliation (§8) cover it |

**Rows as well as columns (H-266).** A source **row** that cannot go into the casebook is loaded whole into
the supplemental form of its dataset: every source column as RAW-exact text, plus `SUPPREASON` (the decision
and its reference, for example the sponsor's sign-off that the sample is an invalid repeat) and `SUPPSRCKEY`
(the row's source key). Two cases in the test sets:

| Case | Before H-266 | Now |
| --- | --- | --- |
| The sponsor rules a row out of the casebook (an invalid repeat sample, a key conflict settled against it) | `SPONSOR_DECLINED`, `ARCHIVED_ONLY` | Loaded into `<FORM>SUPP` with its reason; the casebook form keeps only the valid row, so analyses are not contaminated |
| The subject already has site-entered casebooks in the target (`DEST_COLLISION`, §2.5) | Held, then `SPONSOR_DECLINED` at close, `ARCHIVED_ONLY` | The site's casebooks are **never overwritten**; the legacy rows are added to that subject as new supplemental form instances (a top-up of the supplemental forms only, §5.2), so both versions are in the vault side by side for the data manager to reconcile with queries |

If the design has no supplemental form for the dataset, the design change that creates it is the
remedy: **the design is expanded rather than a datum lost**. `ARCHIVED_ONLY` is then reached by no
source datum with information; the legacy archive remains the certified copy of everything, loaded or not.

**Why the target can hold it.** In Veeva's own product line, CDB imports third-party data so that, apart from
the key columns, every column is a data item, and "Workbench treats all unmapped columns in the row as
items" (public CDMS help, *Importing 3rd Party Data*). The supplemental form is CRUCIBLE's equivalent inside
the study: the data reach the vault, kept apart from the casebook so that they do not pollute it.
⚠️ How a sponsor routes such data in a real Vault study (an EDC supplemental form or a CDB import) is the
sponsor's and study designer's choice; CRUCIBLE produces either from the same design change.

**Across studies.** Each supplemental item is recorded in the template library as a **supplemental column
seen** (`docs/24` §4.3). When the same source column has gone to the supplemental form in three studies of
the same source profile (the maturity rule of `docs/24` §4.5), the library proposes it to the study designers
as a **standard casebook item** for the next studies: small branch (a study) → larger branch (the template
library of a source profile) → trunk (the resident vault and its standard forms).

---

## 4. Value formats

### 4.1 Format per item type (H-226)

The target accepts values only in the formats of the public API rules (✅ CONFIRMED S1, "Setting Data by Item
Type"; the Migrator `transformations.yaml` types `BOOLEAN`, `DATE`, `INTEGER`, `FLOAT`, `TIME`, `CODELIST`
are the same families, S5). `wire_encode` and `readback_normalize` (`docs/21` §2) follow this table for EDC
targets.

| Item type | Wire format | INTERP type in B | Checked before the load | `readback_normalize` | XP-301 example |
| --- | --- | --- | --- | --- | --- |
| Codelist | The **code**, never the label | `TEXT` (code) | Code exists in the item's codelist, else `CODELIST_CODE_UNKNOWN` | Compare codes; a label read back is a mismatch | Source `Male` → code `M` by `map_enum` |
| Unit codelist | Value + **unit code** in its own field (field name ⚠️ I18, #45) | `DECIMAL` + `TEXT` | Unit code exists in the item's unit codelist; conversion only by a declared `normalize_unit` | Value as Number; unit as code | Weight in pounds at 3 sites (pattern `P-024`) → `kg` |
| Date | `yyyy-MM-dd`; unknown day or month written `UN` | `DATE`, or partial date with unknown parts | Partial date only if the item allows unknown parts (⚠️ I18); ambiguous formats resolved by policy (T3) | Parse `UN` parts as unknown, compare part by part | `--/03/2019` → `2019-03-UN`; 4,104 ambiguous `LBLOC` dates, pattern `P-017` |
| DateTime | ISO 8601 in UTC with `Z` | `INSTANT` | Precision reduced only by a declared `cast` (`docs/21` §3) | Parse as offset 0 | `2025-03-14T09:30:00Z` |
| Time | `HH:mm` | `TEXT` in canonical `HH:mm` | Seconds present → declared `cast`, never silent truncation | Canonical `HH:mm` | `09:30` |
| Checkbox | `true` / `false` | `BOOLEAN` | Only these two values | Lowercase booleans | — |
| Number (integer, float) | Canonical decimal text | `INTEGER` / `DECIMAL` | Digits and decimals within the item's precision, else the plan does not compile (`docs/04` §2.9) | Parse with the item's scale | Weight `72.40` → `72.4` with scale 1 |
| Text | UTF-8 text | `TEXT` | Length ≤ the item's length, else T5 `LENGTH_EXCEEDED` (`docs/21` §2.2) | Same `trim` as sent | — |

**Rules common to all items (✅ CONFIRMED S3, S8 unless marked).**

- Files are **UTF-8**. Only the ASCII **hyphen-minus** is accepted where a hyphen is meant; the target's
  data-quality checks reject Unicode hyphens. CRUCIBLE replaces them only by a declared `map_enum` or rulepack
  rule, never silently, and reports each replacement.
- A range check (for example weight in `[20, 300]` kg) is a **rule** of the design, not a format. CRUCIBLE
  enforces it before the load only as a declared policy. XP-301: pattern `P-025`, 9 weight cells out of range
  (`docs/10` §0.3).
- Query message times are **local times of the site's time zone**, in ISO form (S10).

---

## 5. Sinks

The load step is a **pluggable sink** (H-223; `docs/03` §14.1). A project declares exactly one sink per
destination identity. All sinks implement the `Sink` contract of `docs/05` §2; what each one can do differs:

| | `sink_edc_migrator_package` | `sink_edc_api` | `sink_edc_internal` | `sink_vault_objects` |
| --- | --- | --- | --- | --- |
| Role | **Primary** EDC sink | EDC sink: small loads, top-ups, corrections | Interface only | **Secondary**: non-casebook Vault objects |
| What it produces | A Migrator package on disk | Calls to the public Clinical Data API | — | Calls to `/vobjects` |
| Who loads | The vendor's Migrator operation | CRUCIBLE (egress-broker) | An internal loader | CRUCIBLE (egress-broker) |
| Rule deactivation during load | Yes, a Migrator step (S7) | No | Declared by the implementation | Not applicable |
| Migration provenance fields | Yes, set during migration (S13); input path ⚠️ I17 | **No** (S1) | Declared | Record Migration Mode (`docs/09` §3.3) |
| Attributes (sign, freeze, lock, SDV, DMR) | Yes, `attributes.csv` (S9) | **No** endpoints (S1) | Declared | Not applicable |
| Queries | Yes, `queries.csv` (S10) | Yes, query endpoints (S1) | Declared | Not applicable |
| Per-record result | Counts and capped listings in the reports (S12) | Per-call response | Declared | Per-record status in input order |
| Readback | Study data extract + audit trail export (§8) | Same, or retrieve endpoints | Same | VQL (`docs/09` §5.1.1) |

### 5.1 `sink_edc_migrator_package`

**What it does.** It writes, for one study and one identity, the loader package that the public EDC
Migrator help documents (S2, S3, S5, S8–S10), plus CRUCIBLE's manifest. It **does not load**. The load is run
by the vendor's migration operation, which keeps working unchanged. Event `PACKAGE_WRITTEN`.

**Public facts about the Migrator (✅ CONFIRMED).**

| Fact | Source |
| --- | --- |
| Moves **execution data only**; the study must already be built in the study designer | S2 |
| Source systems named: Rave, InForm, Vault | S2 |
| Runs under a dedicated **Migration User** security profile; migrated queries and messages are attributed to the CDMS Migration User | S4, S10 |
| One **UTF-8 CSV per form definition**, each file **< 4 GB**; an **events CSV**; `queries.csv`; `attributes.csv` | S3, S8–S10 |
| YAML mapping: `*header.yml` (`columnSettings`, `defaultTargets`, `identities`), `transformations.yaml` (`BOOLEAN`, `DATE`, `INTEGER`, `FLOAT`, `TIME`, `CODELIST`), `global.yaml`, and one YAML per dataset (`eventGroups` > `events` > `forms` > `itemGroups` > `items`, with `veevaDef`, `repeating`, `permutations`, `didNotOccur`) | S5 |
| A **13-step pipeline** that includes **Deactivate Rules** before the load and **Reactivate Rules** after it | S7 |
| Forms and items deleted in the source are flagged `DELETEDFORM` / `DELETEDITEM` and excluded | S6 |
| Per study: at most **7 loads** and **100 GB** | S11 |
| A production load requires the operator to type `MIGRATE`; loads can be scheduled up to 14 days ahead | S8 |
| Reports give **counts**, not value-level comparison; listings are capped at **10,000 rows**; sheets `Completion_Times`, `Task_Type_Status_Count`, `Attributes`, `Failed_Skipped`, `Orphaned`, `Failed-Parent`, `Repaired_Objects`, `Error Stats` | S12 |

**Package layout (Design).** Folder and file names inside `data/` and `mapping/` follow the Migrator
conventions above; the manifest is CRUCIBLE's own.

```text
<package>/                                 one study, one identity, one load
  crucible_manifest.json                   crucible.migrator_package.v1 (below)
  data/
    DM.csv  VS.csv  LB.csv  AE.csv  CM.csv  one UTF-8 CSV per form definition (XP-301)
    events.csv                             event dates and did-not-occur
    queries.csv                            carried queries (§6.2)
    attributes.csv                         ILB, ILB_REASON, DMR, SDV, FREEZE, LOCK, ESIG (§6.3)
  mapping/
    <study>header.yml                      columnSettings, defaultTargets, identities
    transformations.yaml                   BOOLEAN, DATE, INTEGER, FLOAT, TIME, CODELIST
    global.yaml
    DM.yaml  VS.yaml  LB.yaml  AE.yaml  CM.yaml   per dataset: eventGroups > events > forms > itemGroups > items
```

Because CRUCIBLE already transforms every value into the target format (§4), the generated
`transformations.yaml` declares **identity** transformations wherever the Migrator allows it (Design;
⚠️ whether an identity transformation is expressible for each type is part of I16). The values in `data/`
are therefore exactly the values of B, and readback compares against B directly.

**Column schemas (⚠️ UNVERIFIED, I16).** The public pages point to downloadable templates; their exact
columns, order and header rules are not public. CRUCIBLE holds them as a **versioned template schema** in
configuration and validates every file against it. The logical content CRUCIBLE must place in each file is:

| File | Logical content (CRUCIBLE) | Template column names |
| --- | --- | --- |
| `<FORM>.csv` | `site`, `subject`, `event_group`, `event_group_seq`, `event`, `form`, `form_seq`, `item_group`, `item_group_seq`, one column per item (value), unit code where the item has a unit codelist, provenance fields (Source System, Source ID, Source User, Source Type, Source System Created Date) | ⚠️ I16, I17 |
| `events.csv` | `site`, `subject`, `event_group`, `event_group_seq`, `event`, event date, did-not-occur flag and reason | ⚠️ I16 |
| `queries.csv` | Query id (1–50 characters), level (event or item) and its structural key, message sequence, status (`1` Open, `2` Answered, `3` Closed), message text (≤ 500 characters), message time (site local, ISO) | ⚠️ I16 (rules ✅ S10) |
| `attributes.csv` | Structural key down to the level the attribute applies to, attribute (`ILB`, `ILB_REASON`, `DMR`, `SDV`, `FREEZE`, `LOCK`, `ESIG`), value | ⚠️ I16 (attribute names ✅ S9) |

**Manifest `crucible.migrator_package.v1` (Design).** The normative field list is in `docs/20` §11. It must
contain at least:

| Field | Content |
| --- | --- |
| `schema` | `crucible.migrator_package.v1` |
| `project`, `run_id`, `study`, `identity` | Which study and environment the package is for (`test` or `prod`) |
| `contract_hash`, `plan_hash`, `policy_hash`, `exec_hash` | The contract and plan it was built from (`docs/04` §3.6) |
| `template_schema` | Version and hash of the template schema used (I16) |
| `files[]` | Per file: path, role (`form_data`, `events`, `queries`, `attributes`, `mapping`), form definition, row count, bytes, BLAKE3 hash |
| `counts` | Per hierarchy level: sites, subjects, event groups, events (occurred, did not occur), forms, item groups, item values; queries by status; attributes by kind |
| `limits` | Largest file vs 4 GB; this load's number vs 7 per study; cumulative volume vs 100 GB per study (from the ledger) |
| `lint` | Results of the checks below |
| `loss_register`, `audit_archive` | Hashes of the `crucible.loss_register.v1` and `crucible.audit_archive.v1` the package goes with |

**Checks before the package is written (Design).** Any failure stops the sink; nothing is handed over.

| Check | Rule |
| --- | --- |
| Encoding | UTF-8, no byte-order-mark issues, ASCII hyphen-minus only |
| File size | Every file < 4 GB. A form file that would exceed it stops the sink (whether one form may be split is ⚠️ I16) |
| Hierarchy | No partial path (§2.3); `item_group_seq` present on every row |
| Values | Every value in the format of §4 and within the design (§3) |
| Queries | Every query satisfies the rules of §6.2 |
| Load budget | Load count and volume per study within S11 limits, counting every package already handed over for the study (ledger) |
| Template | Every file valid against the template schema (I16) |
| Determinism | Re-writing the package from the same B gives byte-identical files |

**Handover and results (Design).** The package and its manifest hash are handed to the Migrator operation;
the hand-over is recorded with the operator's confirmation of which study and environment it was loaded into
(GATE 0 assertions that need a session do not apply, `docs/04` GATE 0). The Migrator reports (S12) are
imported **as evidence files with their hash**. Because they give counts and capped listings only, **the
final status of each row comes from readback (§8)**, not from the reports. Rows listed in `Failed_Skipped`,
`Orphaned` or `Failed-Parent` and absent in readback are `DEST_REJECTED`; rows absent in readback and not
listed (the listing may be capped) are `READBACK_MISMATCH` until explained.

**What the cutover checklist records for this sink** (`docs/22` §9): rules deactivated and reactivated by the
Migrator run (time of each step from the workflow progress table, S7); the load number for the study; the
production confirmation done by the operator.

### 5.2 `sink_edc_api`

**What it does.** It loads casebook data directly through the **public Clinical Data API** (S1), through the
egress-broker (`docs/01` §6.3, `docs/09` §7.7). It is meant for **small loads, top-ups, delta loads at
cutover and corrections**, not for the bulk load of a full study (throughput ⚠️ I21).

**Calls used and their public limits (✅ CONFIRMED S1).**

| Operation | Limit per call | Notes |
| --- | --- | --- |
| Create subjects | 100 subjects | Creates the first event group and event, not their dates |
| Set event dates | 100 events | Fails for events with a visit method → use the event update call |
| Mark events did not occur | 100 events | — |
| Set form data | 25 forms × 100 items | `externally_owned` defaults to `true`; carries `change_reason` |
| Combination update of form data | 1 form, 100 item groups, 500 items | — |
| Submit form | — | Equivalent to the on-screen Complete; **runs the study rules** (§9) |
| Subject status | 1 subject | — |
| Queries | Open 100 (500 by id), answer 100, close 500, reopen 100 | Accept `source_*` provenance fields (for example `source_type` `external__v`) |
| Retrieve | 1,000 records per page | — |
| Job status | 1 call per 10 s | — |
| Rate | Burst limit 2,000 calls per 5-minute window; 20 logins per minute | — |

**What it cannot do (✅ CONFIRMED S1; declared, H-223).**

- **No original user or original date** on data endpoints: data written through the API carry the
  integration user and the load time in the target audit trail. The legacy author and time stay in the audit
  archive (§6.1) and the report says so.
- **No rule deactivation**: every submitted form runs the study rules; their effects are classified (§9).
- **No sign, freeze or lock** endpoints: those attributes cannot be carried by this sink. They go to the loss
  register (§7) when this sink is used, unless the package sink carries them.
- **Upsert reports `SUCCESS:UPDATED` even when nothing changed.** The response therefore cannot give
  `LOADED_UNCHANGED`. The sink reads the current values first (`Sink::exists`, `docs/05` §2) and does not
  send a value that is already equal after `readback_normalize`; such keys count as *not_resent*
  (`docs/04` GATE 5.5).

**Design rules.**

- `externally_owned` and `change_reason` are declared in the plan per form and shown at sign-off 1; the sink
  never relies on the default.
- Whether the Clinical Data API returns the same rate headers as the platform API (`docs/09` §6) is
  ⚠️ (#45). The broker reads them when present and otherwise counts calls against the documented burst limit.
- Authentication and the session follow `docs/09` §2 (⚠️ that the Clinical Data API uses the same session
  model, #45).

### 5.3 `sink_edc_internal`

**Interface only (H-223).** CRUCIBLE ships no implementation. It exists so that an internal loader, which only
the vendor can build, can be plugged in without changing the core.

- Input: the same B and the same package content as §5.1 (the manifest `crucible.migrator_package.v1`
  describes it).
- It implements the `Sink` contract of `docs/05` §2 and declares in its capabilities what it can do among
  the rows of the table in §5 (rule deactivation, provenance, attributes, per-record results).
- Readback, reconciliation, the loss register and the archive stay CRUCIBLE's (§6–§8), whatever the sink.

### 5.4 `sink_vault_objects`

The secondary sink for **non-casebook Vault object records** through `/vobjects` (renamed from the earlier
Veeva sink; H-240). It is described in `docs/09` §3–§7. H-212 (Record Migration Mode), H-213 (`/vobjects`
bulk), H-214 (`external_id` checks) and H-216 (VQL readback) apply **only** to this sink. It is not used for
casebook data and is no longer the reference case.

---

## 6. Legacy audit trail, queries, signatures and attributes

H-228 supersedes H-218: these are no longer out of scope. Each one is either **carried** under the target's
public rules, or **archived** and listed in the loss register (§7). Nothing is dropped silently.

### 6.1 Legacy audit archive (`crucible.audit_archive.v1`)

The public documentation says that the **pre-migration audit trail is not migrated** into the target (S13;
for queries, S10). CRUCIBLE therefore keeps the full legacy audit trail as a **certified dynamic archive**
(EMA §6.12, §11) and never replays it into Vault. Event `AUDIT_ARCHIVED`.

**Content (Design).**

| Part | Format | Content |
| --- | --- | --- |
| Clinical data with history | **CDISC ODM 1.3.2** `ClinicalData` (S20), split into files of bounded size | Every item value with its `AuditRecord`s (user, location, date-time, reason for change, source ID), `Signature`s and `Annotation`s; vendor query extensions kept as they came, in their own namespace |
| Join key index | Parquet (`docs/20` §10) | One row per legacy data point: legacy ODM path (`StudyOID`, `SubjectKey`, `StudyEventOID` + `StudyEventRepeatKey`, `FormOID` + `FormRepeatKey`, `ItemGroupOID` + `ItemGroupRepeatKey`, `ItemOID`) ↔ target structural key (§2.1) ↔ idempotency key; `final_row_status`; number of audit records; first and last audit time |
| Legacy queries | Parquet | Full history of every legacy query and message, carried or not (§6.2) |
| Signatures | Parquet | Original signer, meaning, date and time per signed object (§6.3) |
| Manifest | `crucible.audit_archive.v1` (normative fields in `docs/20` §11) | File list with BLAKE3 hashes and Merkle root (`docs/20` §1.2), counts, source extract hash, study, identity of the target, the join index hash |

- **Re-joinable.** The join key lets anyone re-join any target data point with its legacy history, and any
  legacy data point with where it ended up (loaded, held, archived only).
- **Open formats.** ODM 1.3.2 and Parquet can be read without CRUCIBLE. ODM 1.3.2 is chosen for archive and
  interchange; ODM v2.0 (S21) adds queries and JSON and may be offered later as a second rendering.
- **Certified.** The archive is hashed, its root is part of the run's evidence and of the close act
  (`docs/22` §6). The archive is checked complete against the source: every `AuditRecord` of the extract is
  in it (count and hash).
- XP-301: 2,904,118 legacy audit records archived with join keys (`docs/10` §0.3).

### 6.2 Queries

The target accepts migrated queries under these rules (✅ CONFIRMED S10): carried by `queries.csv` (package
sink) or by the query endpoints (API sink, S1).

| Rule | What CRUCIBLE does |
| --- | --- |
| Queries exist at **event or item level only** | A form-level, subject-level or site-level legacy query is **`QUERY_NOT_TRANSFERABLE`** (XP-301: 312 form-level queries) |
| The **first message must be Open** | A legacy thread whose first message is not an opening one is not transferable |
| Statuses: `1` Open, `2` Answered, `3` Closed; `4` Deleted is **not supported** | Legacy statuses are mapped by a declared `map_enum`; a deleted query is not transferable |
| **No two Answered messages in a row** | A thread that breaks it is not transferable as it stands |
| Message text **≤ 500 characters** | A longer message is not transferable; CRUCIBLE never truncates query text |
| Query id **1–50 characters** | A longer legacy id gets a deterministic short id: `QH-` and the first 18 hexadecimal digits of the plain BLAKE3 digest of the legacy id; the mapping is in the join index |
| Message times in the **site's local time**, ISO form | Converted with the site time zone declared in the plan (`docs/21` §0.4.2 pins the zone database) |
| Messages are attributed to the **CDMS Migration User**; the pre-migration query audit trail is not migrated | Original authors and times stay in the archive (§6.1) |

Every query that is not transferable goes to the loss register with its reason, and its full history stays
in the archive. A non-transferable pattern can be resolved by a signed policy only through the target's own
rules (for example carrying a form-level query on a declared item of that form), never by inventing content.

### 6.3 Signatures, freeze, lock, SDV, DMR and intentionally left blank

These states are carried as **attributes** through `attributes.csv` (✅ CONFIRMED S9):

| Attribute | Meaning |
| --- | --- |
| `ILB`, `ILB_REASON` | Intentionally left blank, and why |
| `DMR` | Data management review |
| `SDV` | Source data verification |
| `FREEZE` | Frozen |
| `LOCK` | Locked |
| `ESIG` | Electronic signature |

- Attributes **propagate downward** in the hierarchy, and `ESIG` forces the form to Submitted (✅ CONFIRMED
  S9). CRUCIBLE writes each attribute at the **highest level that is true in the source** and checks that
  propagation does not mark anything the source did not mark (Design).
- **The original signer and date are not documented as carried** (S9). They are kept in the archive
  (signatures part, §6.1), shown in the evidence, and the gap is a loss-register entry for every signed
  object.
- `sink_edc_api` cannot carry attributes (§5.2).

### 6.4 Migration provenance fields

The audit trail reference lists **Source System, Source ID, Source User, Source Type and Source System Created
Date** as fields **set during migration** (✅ CONFIRMED S13). CRUCIBLE carries them in B for every record:

The values are a function of the **source package alone** (`package.json` and the ODM), never of knowledge
outside it, so any engine and any oracle compute the same five values (H-263):

| Field | Value from CRUCIBLE |
| --- | --- |
| Source System | `source_system` of the source package's `package.json`, verbatim (else the source profile's system name declared at intake) |
| Source ID | The legacy record id of the record (`xcr:RecordID` / `RECORDID`, the archive join key of §6.1); for a row with no record id, its accession number (`ACCSNUM`, central-lab transfer); else null |
| Source User | `LoginName` (`AdminData/User`) of the user of the **latest** `AuditRecord` over the record's `ItemData`: greatest instant, on a tie the last in document order. Null if the record has no `AuditRecord` (external data such as the central lab) |
| Source Type | Declared per project (`migration` in the test projects) |
| Source System Created Date | The `DateTimeStamp` of the **earliest** `AuditRecord` of the record, text unchanged (offset kept). Null if none |

Time stamps are compared as **instants**, never as text: a legacy export may carry the offset of each site.

**Events** (`events.csv`) carry the same five fields:

- a scheduled event that occurred takes the provenance of the visit record that dates it (the `SV` record;
  for an end-of-treatment event dated by disposition, the `DS` record);
- an unscheduled instance (`assign_unscheduled`, `docs/21` §0.7) takes that of the visit record that dates
  it, or, when no visit record dates it, of the **earliest created** record placed in it (on a tie, the
  smallest record id);
- an event no source record created (did not occur, `LOGS`) carries Source System and Source Type only.

A subject and a form, when the destination records provenance at those levels, take that of their
earliest created row of the package (then the smallest Source ID), independently of row order.

How the Migrator receives them is ⚠️ (I17). If the path is not confirmed, they stay in the archive with the
join key and the report declares them **not set in Vault**.

---

## 7. Loss and exclusion register

### 7.1 Purpose (H-228)

The loss and exclusion register (`crucible.loss_register.v1`) is a **mandatory artifact** of every study. It
lists **everything from the source that does not reach the target as it was**, why, and where it is kept
instead. It is shown **item by item** (grouped by pattern, but every entry is listable) and **signed at
sign-off 2** (`docs/04` §4.5.1). Sign-off 2 cannot be signed without it. Event `LOSS_REGISTER_SIGNED`. A new
entry after sign-off 2 (for example from a delta) invalidates it (`docs/07` §10.3).

### 7.2 What goes in it

| Category | `reason_code` / source | Kept where | XP-301 |
| --- | --- | --- | --- |
| Source data proven to carry no information (H-249) | Triage class `EMPTY`, `REDUNDANT` or `TECHNICAL` (§3.5), outcome `NO_INFORMATION`, with its proof | Archive | Per study (from C_massive `EXPECTED.json`) |
| Clinical source data the sponsor declined to add (H-249) | Outcome `SPONSOR_DECLINED`; rows `ARCHIVED_ONLY`; external sign-off of `sponsor_data_owner` | Archive | — (`DM.ETHNIC_OTHER_TEXT` is carried through design change `ETHOTH`) |
| Rows skipped as proven `NO_INFORMATION` (H-250) | `SKIP` with the proof of `docs/03` §2.5 (empty, exact duplicate, technical row) | Archive | — (the 35 `LBLOC` rows go to `UNS`, H-250) |
| Queries that cannot be carried | `QUERY_NOT_TRANSFERABLE` | Archive (queries part) | 312 form-level queries |
| Legacy audit trail | Not migrated by the target (S13) | Archive | 2,904,118 audit records |
| Original signer and date of signatures | Not documented as carried (S9) | Archive (signatures part) | Every `ESIG` |
| Original query authors and times | Attributed to the Migration User (S10) | Archive | Every carried query |
| Provenance fields not set | Input path unconfirmed (I17) | Archive | Only if I17 is not confirmed |
| Source deletions | `DELETEDFORM` / `DELETEDITEM` excluded by the Migrator (S6) | Archive | — |
| Attributes not carried by the sink | `sink_edc_api` has no endpoints (§5.2) | Archive | Only with the API sink |
| Rejected or held at load and not resolved by close | `DEST_REJECTED`, `HELD` (`docs/03` §6.3) | Ledger, archive | Only as `SPONSOR_DECLINED` with the sponsor's sign-off (`ACCEPT_UNLOADED`, H-250); XP-301: none, the 6 + 23 are loaded by `run_3` |
| Rows in quarantine | `QUARANTINE` (`docs/11`) | — | Never: quarantine must be empty at sign-off 2 and at the close act (H-250) |
| Source data waiting for a design change (§3.4) | Outcome `NEW_ITEM` not yet applied, or a sponsor decision pending | Not an entry: listed in the design change | None at sign-off 2: it **blocks** sign-off 2 (H-249) |

Values **changed** by a signed policy (for example pounds converted to kilograms) are **not** losses: the
original stays in the RAW shadow (`docs/02`) and in the archive, and the change is in the policy evidence.

### 7.3 Content of an entry (Design)

The normative field list is in `docs/20` §11. Each entry holds: entry id; category and `reason_code`; source
reference (dataset, column, legacy ODM path or query id); count; target (none, or the item it would have
gone to); archive reference (file and position in the archive); decision (`NO_INFORMATION` with its triage class and proof hash, `SPONSOR_DECLINED` with the
sponsor's sign-off reference and rows `ARCHIVED_ONLY`, skip of a row proven `NO_INFORMATION`, or accepted
unloaded as `SPONSOR_DECLINED` with the sponsor's sign-off, H-249, H-250). A column still waiting for a
design change is not an entry: it is a `NEW_ITEM` of the `crucible.design_change.v1` and blocks sign-off 2
(§7.2, `docs/20` §11.1); who decided and when; rationale. The register header holds the study, run, `contract_hash`,
`plan_hash`, totals per category and the hash of the archive it points to.

**No row loss (H-250).** A row of the source reaches the target or is `NO_INFORMATION` (proven) or
`SPONSOR_DECLINED` (signed by the sponsor). A row whose event is missing is placed in the design's
unscheduled event group by `assign_unscheduled` (`docs/21` §0.7); it is not skipped.

---

## 8. Readback and value-level reconciliation

### 8.1 Why (H-230)

The Migrator reports give counts (S12). **Value-level reconciliation is CRUCIBLE's core addition**: after the
load, CRUCIBLE reads back what the target holds and compares it **item by item** with B. It covers **100 %**
of the loaded keys at GATE 5.5 (H-208); intermediate rehearsals may sample, the final rehearsal before
sign-off 2 does not (`docs/04` §4.5).

### 8.2 Readback sources

| Source | What it gives | Status |
| --- | --- | --- |
| **Study data extract** job, CSV or SAS | All casebook data of the study | ✅ CONFIRMED job type (S15); file layout ⚠️ |
| **Audit trail export** job | Target audit trail, including the provenance fields of migrated records | ✅ CONFIRMED job type (S15, S13) |
| Retrieve endpoints of the Clinical Data API | Form data by subject, 1,000 per page | ✅ CONFIRMED (S1); used by `sink_edc_api` for small loads |
| Listings, CQL | Ad-hoc checks | ✅ CONFIRMED (S16, S17); not used as the evidence path |

Whether the extract jobs can be started and fetched through the API in every release is ⚠️ (I20). By
default the files are read **as files**: obtained by API, or downloaded by a person and imported with their
hash. The comparison is the same on both paths.

### 8.3 Procedure (Design)

1. **Ingest** the readback files read-only, hash them and record the hash in the run's evidence.
2. **Key** each read value by the structural key (§2.1).
3. **Normalise** with `readback_normalize` (§4): codes, partial dates with `UN`, numeric scale, booleans,
   `HH:mm`, UTC instants, trimming.
4. **Compare** item by item with `interp_encode(B)` (`docs/21` §2).
5. **Count** per hierarchy level: sites, subjects, event groups, events (occurred, did not occur), forms, item
   groups, item values; attributes (signed, frozen, locked, SDV, DMR, ILB); queries per status.
6. **Cross-check** the counts with the package manifest (§5.1) and the Migrator reports (S12).
7. **Check the audit trail export**: every loaded record has a creation entry by the migration identity and,
   on the package path, its provenance fields (when I17 is confirmed).
8. **Classify** every difference (§8.4) and close the invariants (`docs/04` GATE 5.5, §7), per (source
   dataset, form) pair.

### 8.4 Classification of each item value

| Outcome | Meaning | `final_row_status` / code |
| --- | --- | --- |
| Equal | Read value equals B after normalisation | `LOADED_CREATED` / `LOADED_UPDATED` / `LOADED_UNCHANGED` |
| Migration difference | Read value differs from B and no rule explains it | `READBACK_MISMATCH` → corrective path (`docs/04` §5.8) |
| Rule effect | Difference produced by a study rule (§9) | `RULE_EFFECT` |
| Missing, reported by the loader | Absent, listed in `Failed_Skipped`, `Orphaned` or `Failed-Parent` | `DEST_REJECTED` |
| Missing, not reported | Absent and not listed (listings are capped) | `READBACK_MISMATCH` until explained |
| Held | Not sent | `HELD` |
| Only in V | Data in the target that CRUCIBLE did not write (pre-existing casebooks, site entry after the freeze) | Listed; never compared against B |

XP-301: 6 `VS` forms rejected by the target are `DEST_REJECTED`; their 23 `LB` item groups are `HELD`
(`PARENT_NOT_LOADED`) (`docs/10` §0.3). Both are corrected and loaded by `run_3` (H-250).

**Lineage closures (H-251).** The value-level comparison of this section is part of the two lineage
closures of `docs/04`: the pre-load closure B ↔ A (`docs/04` §4.9, root `lineage_root_ab`, signed at
sign-off 2) and the final closure A → B → V (`docs/04` §5.13, root `lineage_root_abv`, required by the
close act). Both cover 100 % of cells and are computed by the engine and by `verifier-py` independently.

---

## 9. Rule effects

H-229. The study design contains **rules** (edit checks, derivations). They run after the Migrator
reactivates them (S7) and whenever a form is submitted through the API (S1). They can **create system
queries** and **derived values** that are not migration differences. **CRUCIBLE does not execute Vault
rules.**

| Step | Rule (Design) |
| --- | --- |
| Rule list | Taken from the SDS when declared (§3.1); each rule with its target item and kind |
| Candidate | A difference on an item that is the target of a derivation rule, or a query in V opened by the system on a loaded item |
| Matched | The candidate matches a rule of the list (same target item and kind): `RULE_EFFECT`, listed in the report with the rule identity |
| Not matched, or no SDS | Flagged **for review** as a pattern in the human queue (`docs/07` §2). **Never silently accepted** |
| Accepted | A reviewer accepts the pattern as a rule effect with a rationale; the acceptance is evidence |
| Repeated on reload | A difference that repeats after a reload is not a load failure; the item is declared server-managed by re-baseline (`docs/04` GATE 5.5, H-116) |

System queries opened by rules are counted separately from migrated queries, so the query counts of §8.3
balance.

---

## 10. Limits

All public limits that constrain an EDC migration, and where CRUCIBLE enforces them. The capacity scheduler
uses them across studies (`docs/24` §3).

| Limit | Value | Source | Enforced in CRUCIBLE |
| --- | --- | --- | --- |
| Migrator file size | < 4 GB per file | S3, S8 | Package lint (§5.1) |
| Migrator loads per study | 7 | S11 | Package lint, ledger count; scheduler |
| Migrator volume per study | 100 GB | S11 | Package lint, ledger total; scheduler |
| Migrator scheduling horizon | Up to 14 days ahead | S8 | Cutover plan (`docs/22` §9) |
| Migrator report listings | 10,000 rows | S12 | Readback is the authority (§5.1, §8) |
| API subjects per call | 100 | S1 | `sink_edc_api` batching |
| API event dates / did-not-occur per call | 100 | S1 | Same |
| API form data per call | 25 forms × 100 items | S1 | Same |
| API combination update | 1 form, 100 item groups, 500 items | S1 | Same |
| API subject status | 1 per call | S1 | Same |
| API queries | Open 100 (500 by id), answer 100, close 500, reopen 100 | S1 | Same |
| API retrieve | 1,000 per page | S1 | Readback paging |
| API job status polling | 1 per 10 s | S1 | Broker |
| API burst limit | 2,000 calls per 5 minutes | S1 | Broker and scheduler |
| API logins | 20 per minute | S1 | Broker (one session per identity) |
| Query message length | ≤ 500 characters | S10 | Query rules (§6.2) |
| Query id length | 1–50 characters | S10 | Query rules (§6.2) |

---

## 11. Regulatory alignment (EMA/FDA)

The two guidance documents below are the public sources for H-228. The summaries are the round-5
research's reading; the exact wording must be checked against S24 and S25 before it is quoted in a
deliverable (`docs/09` §10).

| Guidance | Expectation (summary) | CRUCIBLE artifact |
| --- | --- | --- |
| EMA guideline (S24) §6.10 **Data migration** | Migration is validated; data and metadata, including the audit trail, are preserved and their integrity verified; the process is documented | Signed plan (sign-off 1), rehearsal (GATE 4.5), value-level reconciliation (§8), loss register (§7), audit archive (§6.1), close act (`docs/22` §6) |
| EMA guideline (S24) §6.12 **Decommissioning** | When a system is decommissioned, data and audit trail remain available as a **dynamic certified copy** that keeps meaning and can be searched | `crucible.audit_archive.v1` in open formats with join keys and hashes (§6.1) |
| EMA guideline (S24) §6.5 **Certified copies** | A copy is verified to keep content and meaning, and the verification is documented | Archive completeness check, Merkle root, evidence chain (`docs/20` §1.2) |
| FDA Q&A (S25), Q5 and Q8 (cited by H-228) | Records moved between systems keep their content, meaning and audit trail, and remain available for inspection | Same artifacts: reconciliation, archive with join keys, loss register |
| FDA Q&A (S25), Q3 and Q12 | Listed by the research as relevant to electronic systems and records | ⚠️ Mapping to be confirmed when the text is checked |

Other regulatory references in the plan remain unverified (`docs/09` §10).

---

## 12. Unverified items and spikes

Everything below is ⚠️ until a spike closes it. None is assumed in a deliverable. The open decisions are in
`docs/17` (I16–I21); the spike items are in the single spike list of `docs/09` §9 (#39–#45).

| Item | What is not known | Default until closed | Open decision | Spike |
| --- | --- | --- | --- | --- |
| Migrator CSV template columns | Exact columns, order and header rules of the per-form CSV, `events.csv`, `queries.csv`, `attributes.csv`; YAML details; whether a form file may be split; identity transformations | Versioned template schema in configuration; files validated against it (§5.1) | I16 | #39 |
| Provenance input | How the Migrator receives Source System, Source ID, Source User, Source Type, Source System Created Date | Carried in B; kept in the archive; report says not set if unconfirmed (§6.4) | I17 | #40 |
| CDE JSON schema | Detailed schema, casebook version identification, partial-date allowance per item | Reader for the documented subset; unknown constructs rejected (§3) | I18 | #41 |
| Rave and InForm export layouts | ODM vendor extensions, SAS layouts, query and audit exports | Source profiles as configuration over `generic_odm` / `generic_csv` | I19 | #42 |
| Extract jobs through the API | Whether study data extract and audit trail export can be run and fetched by API in every release | Files imported with hash (§8.2) | I20 | #43 |
| Loader performance at portfolio scale | Throughput and parallel studies within the documented limits | One load per study at a time; conservative parallelism, raised from measurements (`docs/24` §3) | I21 | #44 |
| Clinical Data API details | Rate headers, session model, name of the unit field, behaviour on unchanged values beyond the documented `SUCCESS:UPDATED`, read-after-write consistency | Read current values before sending; count calls against the documented limits (§5.2) | — | #45 |

Also unverified, and checked in the same spikes: the file layout of the study data extract (§8.2), the SDS
sheet layout (§3.1), whether migration provenance fields appear in the audit trail export (§8.3), and the
exact meaning of `externally_owned` for site editing (§5.2).

### 12.1 Containment: a wrong guess costs one module, not the engine (H-245)

The unverified items cannot be closed without a vendor environment, which the author does not use (H-242).
The plan therefore limits what a wrong guess can break.

**1. Each unknown lives in one replaceable place.** The engine works only on internal, normalised models;
vendor formats are read or written at the edge, by one module each, driven by versioned configuration:

| Unknown | The only place it lives | If the guess is wrong | What does not change |
| --- | --- | --- | --- |
| CDE JSON schema (#41, I18) | The CDE reader, which produces the internal `TargetContract` (`docs/05` §1) | Write a new reader for the real export; `cde.json` stays as a test fixture | Mapping, scoring, transformation, auditors, reconciliation, every signature format |
| Migrator CSV columns and YAML (#39, I16) | The versioned **template schema** used by `sink_edc_migrator_package` and `vaultsim` | Publish a new schema version; old packages stay verifiable with theirs | B, the plan, the evidence model |
| Provenance input (#40, I17) | Sink configuration | Map the fields; until then the report says they were not set | The values, which are carried in B and the archive anyway |
| Extract and audit export layout (#43, I20) | The readback importer | New importer profile | The value-level comparison (`readback_normalize`) |
| Rave and InForm layouts (#42, I19) | Source profiles (configuration over `generic_odm` / `generic_csv`) | New profile version | The engine |
| API details (#45) | `sink_edc_api`, behind the egress-broker | Change the sink | Everything else; the API sink is not in the MVP |

**2. Fail closed.** A construct the reader does not know (an unknown CDE key, item type, or a template
column) **stops** the run with the construct named; it is never ignored or guessed (§3, §5.1).

**3. Every run says what it assumed.** The report lists, in section 9 (`docs/20` §6), each unverified item
the run relied on (spike number, open decision, the version of the configuration used), so a reader knows
which conclusions depend on it.

**4. A short verification session for the vendor.** The items are written so that a vendor technician
with a test environment can close the primary ones in one working session, without CRUCIBLE's author:

| # | What to do | Closed when |
| --- | --- | --- |
| 41 | Export the Casebook Design of the V_vault-like test study; take a contract snapshot of it (`contract.snapshot`) | The reader accepts it, or names every construct it does not know |
| 39 | Download the current Migrator templates; compare them with the template schema | Columns, order and headers match, or a new schema version is written |
| 40 | Load one A_control package with provenance fields through the Migrator | The provenance values appear on the loaded data as documented |
| 43 | Run a study data extract and an audit trail export after that load | CRUCIBLE's readback reconciles the extract with 0 migration differences |
| 44 | Time the same load at C_massive size in the test environment | Records per hour measured and entered in the capacity settings (`docs/24` §3) |

The conformance kit of `docs/25` §2.10 is the same session seen from the test side.
