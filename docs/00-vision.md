# 00 — Vision, scope and context

## 1. The problem

Clinical studies live in **legacy EDC systems** (Medidata Rave, Oracle InForm, others exported as CDISC
ODM, SAS or CSV). Many of them are **live studies** that have to be moved into **Vault EDC**, a regulated
(GxP) cloud system whose study design is the **contract**: the migration cannot open new forms, items or
codelist values by itself (H-222, H-226); it can only propose them, with proof, as a design change that the
sponsor approves and the study designer applies (H-249). The team that does this faces a **backlog of about 170 studies**, today handled
with per-study bespoke tooling (H-232).

The information is extremely sensitive:

- The unit of value is not the table, it is **the cell**. One line can be a clinical finding.
- Losing the smallest bit of precision in a laboratory decimal can invalidate a result.
- A badly done migration is hard or impossible to undo in the destination, and it leaves a trace in its
  audit trail.

Previous attempts: study-specific Python scripts, and dbt as a more global layer. **They do not attack the
root of the problem**, which is that migrating is not writing a script: it is a **verifiable process**
with states, evidence and human control. And with a backlog, it must be a **repeatable** process: the same
quality for every study, run by few people (H-232).

Regulators expect the legacy audit trail, queries and signatures to be handled, not dropped: the EMA
guideline on computerised systems and electronic data in clinical trials (2023, §6.10 and §6.12) and the FDA
Q&A on electronic systems (2024, Q5 and Q8) (H-228; sources in `docs/23` §11).

## 2. The vision

A **self-contained, deterministic and auditable** program in which one can:

1. **Plug in** a legacy database.
2. **Index it** completely, cell by cell.
3. **Propose** a column mapping **by context, never by name**.
4. **Approve it** with a minimal but effective human review.
5. **Transform it** in verifiable blocks.
6. **Audit it** with two independent verifiers.
7. **Load it** into the destination with full traceability.
8. **Reconcile it** value by value after the load, and **archive** what Vault does not carry (H-228, H-230).

And, at any point, it must be possible to **open the code, understand it and audit it**.

### 2.1 The migration factory (round 5)

CRUCIBLE is a **deterministic, auditable migration factory** for legacy EDC studies into Vault EDC (H-223,
H-232). It is the end-to-end system **around the load**: source ingest, normalisation, mapping,
pre-validation against the study design, transformation, load packaging or loading, value-level
reconciliation, legacy audit archive and evidence.

| Element | What it means | Where |
| --- | --- | --- |
| **Source profiles** | One per legacy system (`rave`, `inform`, `generic_odm`, `generic_csv`): adapter, default rulepack and mapping template. Vendor layouts are configuration, never hard-coded (H-224) | `docs/24` §4, `docs/13` |
| **Mapping templates** | Mapping is proposed from a versioned template first; sign-off 1 reviews the diff against it (H-227) | `docs/24` §4, `docs/04` GATE 2 |
| **Study design as contract** | The Casebook Design Export (CDE) and optionally the SDS; never changed silently or by CRUCIBLE itself (H-226). A new item exists only as an approved design change applied through a design sink, then re-baselined (H-249) | `docs/23` §3 |
| **Pluggable sinks** | `sink_edc_migrator_package` (the Migrator loader package, so the existing load operation keeps working), `sink_edc_api` (public Clinical Data API, small loads and top-ups), `sink_edc_internal` (interface only), `sink_vault_objects` (secondary) (H-223, H-240) | `docs/23` §5 |
| **Value-level reconciliation** | Readback of the study data extract and audit trail export, compared item by item; differences classified as migration differences or rule effects (H-229, H-230) | `docs/23` §8, §9 |
| **Legacy audit archive and loss register** | Certified ODM 1.3.2 archive with join keys; a signed loss and exclusion register (H-228) with the proof of every `NO_INFORMATION` column and every `SPONSOR_DECLINED` decision (H-249) | `docs/23` §6, §7 |
| **Design change path** (H-249) | Triage of unmatched source data, exhaustive search, design change proposal `crucible.design_change.v1`, one-by-one review (`APPROVE_DESIGN_CHANGE` plus the sponsor's external sign-off), design sinks | `docs/23` §3.3–§3.6 |
| **Portfolio** | Several studies in parallel under a capacity scheduler; study state machine; exception-based dashboard; green-lane batch sign-off (H-232, H-233) | `docs/24` |
| **Test sets** | V_vault, A_control, B_poor, C_massive, under `testdata/` (H-236, H-237) | `docs/25` |

**Declared honestly (H-223, H-234, H-239).** The plan uses **public information only** and is not a vendor
product. Fully replacing the vendor's loader would need internal capabilities that public documentation does
not expose (rule deactivation during load, provenance fields; `docs/23` §10). One operator can **run** the
whole portfolio, but GxP sign-offs need at least **one other named identity per study** (`docs/24` §7).
Efficiency targets are **measured, not promised** (H-235, `docs/24` §9).

### 2.2 The reference case (round 5)

The reference case is the synthetic study **XP-301**: a phase III study (48 sites, 6,000 subjects) migrated
from a legacy EDC export (source profile `generic_odm` + SAS datasets) into a Vault EDC study design. It is
exactly what the C_massive generator produces (`docs/25` §5), so every number is reproducible. The full
numbers are in `docs/10` §0.3; other documents cite them there. The earlier case (legacy tables mapped to
Vault objects `subject`, `visit`, `lab_result`) is **retired** (H-222).

## 3. Veeva context (the real case)

The reference destination is **Vault EDC** (Veeva Vault CDMS): casebook data of a study whose design was
built in Vault's study designer (H-222). This shapes the design in the following points. Vault behaviour
confirmed against public documentation cites its source (`docs/09` §0.1, `docs/23`); the rest stays
`⚠️ unverified` until the spike (`docs/23` §12).

| Condition | Consequence for the design |
| --- | --- |
| Vault is **cloud**, not a local database | Before loading, B is compared with the **contract**, with a **read-only sample** (for profiling only) and with an **exhaustive search** of what already exists in V (GATE 2 and 4); afterwards, with the loaded **content** (GATE 5.5). Only one process, the egress-broker, talks to the network |
| Vault is **GxP** | Every write leaves a trace in its audit trail. A bad load is costly, and deletions in V are hard or impossible to undo (H-64, H-218) |
| **Casebook hierarchy** (H-222, H-225) | Data lives in **Site > Subject (casebook) > Event Group > Event > Form > Item Group > Item**, with sequence numbers for repeating event groups, forms and item groups. Mapping is source dataset/column → Vault item definition; sequence numbers are derived deterministically. A record with an incomplete hierarchy is T5 `HIERARCHY_INCOMPLETE`, because the vendor loader silently drops partial hierarchies (`docs/23` §2) |
| **The study design is the contract; it changes only through an approved design change** (H-226, H-249) | The contract is the Casebook Design Export (CDE, JSON) at a casebook version, optionally with the SDS; `contract_hash` is computed over the canonical CDE. CRUCIBLE never adds forms, items or codelist values silently or as a side effect of a load. Source data with no target item (`NO_TARGET_ITEM`) is triaged: proven `NO_INFORMATION`, or a `NEW_ITEM` proposed as a design change, reviewed one by one, applied through a design sink and re-baselined, or `SPONSOR_DECLINED` by the sponsor's signed decision (`docs/23` §3.3–§3.6) |
| **Codelists send codes, with fixed value formats** (H-226) | Codelist **codes**, not labels (`CODELIST_CODE_UNKNOWN` otherwise); unit codelists as value + unit code; dates `yyyy-MM-dd` with `UN` for unknown parts; DateTime `…Z`; Time `HH:mm`; checkbox `true`/`false` (`docs/23` §4) |
| **Vault rules run after the load** (H-229) | Edit checks and derivations create queries or derived values that are not migration differences. Reconciliation classifies them as `RULE_EFFECT` from the SDS rule list; without it they are flagged for review. CRUCIBLE does not execute Vault rules (`docs/23` §9) |
| **The pre-migration audit trail is not migrated into Vault** (H-228) | The full legacy audit trail is kept as a certified archive (`crucible.audit_archive.v1`, ODM 1.3.2 with join keys). Queries are transformed to the documented target rules; what cannot be carried is `QUERY_NOT_TRANSFERABLE`. Signatures, freeze, lock, SDV and DMR are carried as attributes; original signer and date stay in the archive (`docs/23` §6) |
| **The vendor's migration reports give counts only** (H-230) | CRUCIBLE reads back the study data extract and audit trail export and reconciles **item by item** (`docs/23` §8) |
| **Load paths** (H-223, H-240) | The vendor's EDC Migrator, fed by a package written by `sink_edc_migrator_package`; or the public Clinical Data API (`sink_edc_api`) within its documented limits. Rule deactivation during load and provenance fields are documented only for the Migrator path (`docs/23` §5, §10) |
| **Live studies need mid-study cutover** (H-186, H-231) | Per study: site data-entry freeze, final extract, delta load (`--scope delta`), go/no-go and cutover (`docs/22` §9), inside a portfolio wave (`docs/24` §8) |
| **Secondary: Vault object records** (H-55, H-212, H-240) | Non-casebook Vault objects go through the secondary sink `sink_vault_objects` (`/vobjects`). Record Migration Mode, `/vobjects` bulk, `idempotency_field` checks and VQL readback apply to that sink only (`docs/09`, I14) |
| ~~EDC/CDMS casebook out of scope (H-219)~~ | *Superseded by H-222: the casebook is the primary target.* |

But **the architecture is not Veeva's**. Vault EDC is reached through **sinks**, which are adapters. The core
works with files and with SQL from v1, and with Vault from v2. See `docs/05-contract-and-sink.md`,
`docs/09-veeva.md` and `docs/23-vault-edc-target.md`.

## 4. Scope

### In scope (v1)

- Sources: Parquet, CSV and SQLite first (MVP); then Excel and SQL over ODBC (SQL Server, Oracle,
  PostgreSQL and MySQL). Each source has its phase in `docs/15` §2 (H-92).
- Destinations: file (Parquet/CSV), SQL, and **declared generic contract** (the wildcard).
- Transformations: the closed vocabulary of `docs/04-gate-protocol.md`, with normative semantics in
  `docs/21`.
- Verification: bidirectional coverage and two auditors (implemented). 11-level reconciliation is a
  design objective, not implemented in this delivery (see `delivery/statements/KNOWN_LIMITATIONS.md`).
- Reading V read-only (contract, profiling sample and exhaustive search) in GATE 2 and GATE 4.
- **Project with several runs** (`docs/22`): ledger of what was written in each identity of V, full
  re-extraction, corrective reload as a child run (`docs/04` §5.8) and the project's **close act**.
- **Delta load at cutover** (H-186): a run with `--scope delta` sends only the `ADDED` and `CHANGED` keys of
  the extract diff (`docs/22` §4); `UNCHANGED` keys count as *not_resent*. Cutover runbook with legacy freeze,
  source fingerprint and go/no-go (`docs/22` §9, H-187, H-189).
- Tauri 2 UI: connection, explorer, rulepack, mapping, step editor, sign-offs, board, decision queue,
  inspector, intervention, load and report (`docs/10`). The product is **English only** (H-238).
- **Source adapters** for legacy EDC exports: CDISC ODM 1.3.2 ClinicalData (with `AuditRecord`, `Signature`,
  `Annotation` and vendor query extensions), SAS (XPT v5/v8, sas7bdat) and CSV; source profiles `rave`,
  `inform`, `generic_odm`, `generic_csv` (H-224).
- **Test sets** V_vault, A_control, B_poor and C_massive, generated by scripts in the repository under
  `testdata/` (H-236, H-237, `docs/25`).

### In scope (v2)

- **Vault EDC target** (primary, H-222): the study design (CDE, optionally SDS) as contract; mapping onto
  the casebook hierarchy with mapping templates (H-225–H-227); sinks `sink_edc_migrator_package` and
  `sink_edc_api`, plus the `sink_edc_internal` interface (H-223); value-level reconciliation with rule-effect
  classification (H-229, H-230) (`docs/23`).
- **Legacy audit trail, queries, signatures and statuses** (H-228): the audit trail as a certified archive
  with join keys; queries transformed to the target rules; signatures, freeze, lock, SDV and DMR as
  attributes; the loss and exclusion register, signed at sign-off 2 (`docs/23` §6, §7).
- **Portfolio (migration factory)** (H-232–H-235): several studies in parallel under a capacity scheduler,
  study state machine, template library, exception-based dashboard, green-lane batch sign-off, waves and
  per-study cutover (H-231), portfolio report (`docs/24`).
- **Secondary Vault objects sink** `sink_vault_objects` (contract through the Metadata API, REST bulk
  `/vobjects`; Vault Loader is not used by the engine, H-213, H-240).

### Out of scope, declared explicitly

| Does not do | Why | Where it would be covered |
| --- | --- | --- |
| **Clinical judgement** (a weight of 300 kg, a lethal dose) | Requires medical knowledge | Range rules **declared by the human** in the rulepack |
| **Correcting the source data** | A is untouchable ("Original" principle) | Defect register → human policy |
| **Interpreting free text** | No AI, by requirement | The text is migrated as it is |
| **Incremental migration** (continuous sync of A into V) | The design is an absolute snapshot. Re-extracting A is possible, but **always complete** (`docs/22` §4, H-106). The **delta load at cutover is in scope** (H-186): it sends the delta of two complete extracts, with snapshot semantics unchanged; anything beyond that stays out | The `extract_hash`, stable keys and the per-key extract diff |
| **High availability** | It is not a service | It is a correct local binary, not a distributed system |
| **Vault documents and attachments** | The core migrates **data** (casebook items, attributes, queries; object fields on the secondary sink); binary files with their document lifecycle are another problem. Legacy attachments **are not migrated** and the report says so | Future adapter; `Object.kind = Document` stays reserved |
| **Vault system metadata outside Record Migration Mode** (secondary sink `sink_vault_objects` only, H-240) | Without migration mode the destination sets them at load time (H-61). Under Record Migration Mode they are settable (H-212) | Objects without migration mode: the report lists them as not migratable. Objects with migration mode: mapped to `created_by__v`, `created_date__v`, `modified_by__v`, `modified_date__v`. For casebook data, provenance is I17 (`docs/17`) |
| ~~**Legacy audit-history migration** (H-218)~~ | *Superseded by H-228:* the legacy audit trail is **in scope as a certified archive** with join keys; it is **not replayed** into Vault (the public docs say the pre-migration audit trail is not migrated) | `docs/23` §6 |
| ~~**EDC/CDMS casebook data as the target** (H-219)~~ | *Superseded by H-222:* casebook data is the **primary target** | `docs/23` |
| **Changing the study design by itself** (H-226, narrowed by H-249) | The design is the contract; CRUCIBLE never changes it silently or as a side effect. It **proposes** a design change with evidence when clinical source data has no item; the Supervisor and the sponsor's data owner or study designer approve it, and the designer applies it (`design_change_spec`) | `docs/23` §3.3–§3.6; CRUCIBLE checks the new design snapshot and re-baselines |
| **Executing Vault rules** (H-229) | Rules run in Vault after the load | Their effects are classified (`RULE_EFFECT`) in reconciliation |
| **Replacing the vendor's loader in full** (H-223) | Needs internal capabilities not in public documentation (rule deactivation, provenance fields) | `sink_edc_migrator_package` keeps the existing load operation; `sink_edc_internal` is an interface the vendor may implement |
| **Hard-coded vendor export layouts** (H-224) | Rave and InForm layouts are ⚠️ unverified | Declared as configuration in source profiles (I19) |
| **Choosing the destination's Vault application** | It is a decision of the destination owner, not of the tool | Closed by H-222 (I13): Vault EDC casebook; the exact environment is confirmed per study at intake (`docs/24` §2) |
| **Personal electronic signature** in the MVP | The MVP identifies the actor by their Windows account | Target model in `docs/14` §1.3 |

## 5. Design principles

| # | Principle | What it prevents |
| --- | --- | --- |
| **D1** | Every artifact is immutable and content-addressed | Silent overwrites |
| **D2** | Nothing reads the clock or an unseeded RNG; non-determinism is limited to time | Data non-determinism |
| **D3** | Zero floats in decisions and zero floats for business values. (The earlier exception for SPC statistics computed in float, `docs/08` §5.0, H-94, no longer applies: SPC and the statistical discriminator were removed from scope, H-210e) | Loss of clinical precision |
| **D4** | One file per tranche, sealed per block; every write is atomic (`docs/04` §3.2) | Mass loss on a failure |
| **D5** | `ORDER BY` on a total key before every output | Parallel aggregation destroys order |
| **D6** | **Keyed** digests, key held off the volume | A plain low-entropy digest is reversed by enumeration |
| **D7** | Every cell of A has an address; **every cell of B has an origin** | Something escaping in either direction |
| **D8** | Defects accumulate and do not block | A migration stopped by dirty data |
| **D9** | The human decides **policies**, never rows | Intervention that does not scale |
| **D10** | Ambiguity is never resolved by guessing | Silent corruption |
| **D11** | **NULL, empty string and sentinel are three different things** | Collapsing "no data" with "empty data" |
| **D12** | Source encoding and time zone **are declared**, never guessed | Mojibake and offsets |
| **D13** | Decimals are handled as **exact decimals**, never f64 | Loss of precision |
| **D14** | The human can intervene at **any point**, and every intervention is recorded | Automation hijacking control (see `docs/11`) |
| **D15** | **What was in A and what it means in B are two different layers.** A is encoded losslessly and independently of the rulepack; the interpretation lives in B | Changing a rule changing the evidence of A (see `docs/02`) |
| **D16** | **No source information is lost, and no item is added without proof** (H-249). Every source column, dataset and codelist value ends in exactly one outcome: `MAPPED`, `NO_INFORMATION` (proven on 100 % of rows), `NEW_ITEM` (approved and applied design change, in the casebook or in the dataset's **supplemental form**, H-265) or `SPONSOR_DECLINED` (only by the sponsor's explicit signed decision, never a default). Every column with information reaches the vault (`docs/23` §3.3, §3.7) | A dropped column holding the medical finding; a careless addition polluting the design |

## 6. The central commitment

> **Every cell of A ends up in exactly one place: consumed into B, dropped with a reason, rejected with a
> reason or quarantined with a reason. "Deferred" only exists until sign-off 1 and "pending decision" only
> until sign-off 2. And every cell of B has a declared origin.**

This is not a promise: it is an **invariant checked at every gate**, with a hard failure. It is called the
**bidirectional coverage matrix**. See `docs/04-gate-protocol.md` §7 and the exact partition in
`docs/03` §2.1.

- **Quarantine is not a hold (H-90).** Quarantine is a decision about a **row of A** (before sign-off 1 or
  through an intervention), and releasing it (`RELEASE_QUARANTINE`, H-182) is a corrective reload. At load
  time, what is not sent because of the **state of V** (collision, missing parent) is a **hold**
  (`load_hold`), not a quarantine.
- **No row is rejected without someone looking at it (H-100).** A T5 row stays `pending_decision` until a
  human decides (`crucible review-rows`, in batch); sign-off 2 is not signed with pending rows.
- **The commitment reaches V.** After the load, every row has a final state (`final_row_status`) and the
  project's close act records it (`docs/22` §6).
- **Every row with information reaches the vault (H-266).** A row the casebook cannot take (ruled invalid by
  the sponsor, or colliding with a casebook the site already entered) is loaded whole into the supplemental
  form of its dataset with its reason, never overwriting what is in the target; if the design lacks that form,
  the design is expanded by a design change (`docs/23` §3.7).
- **What Vault cannot hold is archived, never lost (H-228).** Everything that does not reach the target as it
  was is kept in the legacy archive and listed in the **loss and exclusion register**, which is signed item
  by item at sign-off 2 (`docs/23` §7).
- **No clinical source information is dropped (D16, H-249).** Source data with no target item is triaged:
  proven `NO_INFORMATION`, or carried through an approved and applied design change (`NEW_ITEM`), into the
  casebook or, when it does not belong there, into the dataset's **supplemental form** (H-265, `docs/23` §3.7):
  every column with information is loaded. Only the sponsor's explicit signed decision (`SPONSOR_DECLINED`)
  could leave clinical data in the archive only (`ARCHIVED_ONLY`); it is never a default.
- **The commitment is per study, across the portfolio (H-232).** Each study keeps its own evidence and
  signatures; a batch sign-off never merges them (`docs/24` §6).

## 7. The quality metric of GATE 2

A rule of the original brief that has become the system's thermometer:

> **If the list of records that need manual review is not in the tens, the problem is not the data: it is
> that GATE 2 was not done well.**

From this it follows that the transformation must be **practically total** (design target: coverage
≥ 99.9995 % at 10⁷ cells; this target is **not implemented or measured in this delivery**, see
`delivery/statements/KNOWN_LIMITATIONS.md`) and that the tool must **predict that volume exactly
before transforming**.
