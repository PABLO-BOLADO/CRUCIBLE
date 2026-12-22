# 09 — Veeva Vault adapter

> **How this information was obtained.** During the first three rounds, web access to the official
> documentation was **blocked** (`fetch_webpage` returned an account error). Those rounds read the
> **source code of Veeva's official repositories** (`vault-api-library`, `Vault-Toolbox`,
> `vault-toolbox-intellij`, `Vault-Direct-Data-API-Accelerators`), which is a primary source for the API
> surface.
>
> **Fourth round.** A research pass checked every claim of this document against **Veeva's public
> documentation** (official sources only; item IDs A1–K4, listed in §0.1). The legacy domain
> `developer.veevavault.com/api/...` now redirects to `general.veevavault.dev`; `limited.veevavault.dev`
> holds the 26.3 limited-release docs.
>
> **Every claim is marked:**
>
> - ✅ **VERIFIED** — read in the SDK or in official code.
> - ✅ **CONFIRMED (Xn)** — confirmed in Veeva's public documentation in round 4; `Xn` is the item in the
>   source table of §0.1, which gives the official page.
> - ⚠️ **UNVERIFIED** — inference or recollection, or not found in the documentation; **do not use in a
>   deliverable without checking it**.
>
> Nothing marked ⚠️ may enter regulatory documentation without validation against
> `general.veevavault.dev` or against a sandbox.
>
> **Second and third audit rounds.** Everything added for findings H-55 to H-67 and H-90 (§0, §2.1,
> §3.3–3.5, §7.6–7.7 and the spike list in §9) came **from the auditors' memory, without an official
> source**. Round 4 confirmed part of it, **refuted** some of it (corrected in place: §3.3, §5.1.1, §6, §7)
> and left the rest ⚠️ in the Phase 1 spike (`docs/15` §3, `docs/19` §11.6).
>
> **Fifth round (H-222, H-240).** The primary target is now **Vault EDC casebook data** (H-222). Its
> normative description (casebook model, CDE contract, value formats, EDC sinks, audit archive, loss register,
> readback) is `docs/23`. Round 5 added the public Vault CDMS sources (Clinical Data API, EDC Migrator help,
> CDISC, EMA, FDA; items S1–S26 in §0.1), marked ✅ **CONFIRMED (Sn)**. The `/vobjects` material of §3–§7 now
> describes the **secondary sink `sink_vault_objects`** (H-240); it is kept, not deleted.

---

## 0. Unknown no. 0: which Vault application and which objects (H-55, H-219, H-222)

> **Origin (H-222).** Round 4 (H-219) declared Vault EDC casebook data out of scope and targeted Vault
> object records through `/vobjects`. The intended use is the opposite: **live clinical studies migrated from
> legacy EDC systems (for example Medidata Rave, Oracle InForm) into Vault EDC casebooks**. **H-219 is
> superseded by H-222.** The round-4 table is replaced below; the `/vobjects` facts stay valid for the
> secondary sink.

The target is settled (H-222, H-240):

| Target application | Sink | Where it is described |
| --- | --- | --- |
| **Vault EDC / CDMS casebook data** (Site > Subject > Event Group > Event > Form > Item Group > Item) of a study whose design was built in the study designer | **Primary.** `sink_edc_migrator_package` (writes the package the vendor's EDC Migrator loads), `sink_edc_api` (public Clinical Data API, small loads and top-ups), `sink_edc_internal` (interface only) | `docs/23`; public facts summarised in §0.2 |
| Platform objects, Clinical Operations (CTMS, eTMF) or a custom application: non-casebook Vault object records | **Secondary.** `sink_vault_objects` through `/vobjects`, with **Study Migration Mode** as an option for Clinical Operations (✅ CONFIRMED I1) | §1–§7 of this document |

- **CRUCIBLE's primary target is Vault EDC casebook data** (H-222). The contract is the study design at a
  casebook version: the Casebook Design Export (`cde.json`) and optionally the SDS (`docs/23` §3, H-226).
  CRUCIBLE never changes the design.
- **CRUCIBLE's role (H-223)** is the end-to-end migration system around the load (ingest, normalisation,
  mapping, pre-validation, transformation, packaging or loading, value-level reconciliation, legacy audit
  archive, evidence). The load step is a pluggable sink (`docs/23` §5). Rule deactivation during the load and
  the migration provenance fields are documented **only for the Migrator path**; replacing the vendor's
  loader entirely would need internal capabilities that public documentation does not expose (`docs/23` §1.2).
- The **reference case** is study **XP-301** (`docs/10` §0.3), a synthetic legacy EDC study loaded into Vault
  EDC casebooks. The earlier case of custom objects (`subject`, `visit`, `lab_result`) is retired.
- The rest of this section applies to **`sink_vault_objects`** only (H-240).
- **Study Migration Mode** (`study_migration__v = m__v` on the study) hides that study's data from
  non-Admin users and bypasses product triggers during the load (✅ CONFIRMED I1). Whether to use it is
  declared by the destination owner, outside CRUCIBLE, and recorded in the cutover checklist (`docs/22` §9,
  §11 below).
- **Raw objects** (Veeva's current name for the former "high volume objects") have other limits, which the
  contract models with `ObjectCapabilities.high_volume` (`docs/05` §1.2). For large object loads they are
  likely (✅ CONFIRMED C10): up to 1 billion records, 500 fields, 10 unique fields, search over at most 1,000
  results, custom indexes for filtering, **a uniqueness error fails the whole batch**, **parent references
  must be by `id`** (resolved per identity from `v_lookup/`, H-213), and they are **locked from
  configuration changes during General Release week**.

The open decision **I13** (`docs/17`) is **closed by H-222**: the target is Vault EDC casebook data. The
client's exact environment (casebook version, Vault release, sink, study environments mapped to `test` and
`prod`, H-231) is confirmed per study at intake (`docs/24` §2). The core does not change.

### 0.1 Sources of rounds 4 and 5

Each confirmed claim in this document cites one of these items. Where the research report gave a page name
but no URL, the page is named as it appears in the Vault API reference at `general.veevavault.dev`.

**Round 4** (Vault platform API; applies to `sink_vault_objects`, H-240):

| Item | Topic | Official source |
| --- | --- | --- |
| A1 | Migration Best Practices | <https://limited.veevavault.dev/migrations/references/migration-best-practices/> |
| A2, A3, A7 | Record Migration Mode, permission, auto-number | <https://platform.veevavault.help/en/gr/761685/> |
| A4 | Migration mode header | <https://general.veevavault.dev/vault-api/api-reference/26.2/vault-objects/update-object-records/> |
| A5, B1–B3, C1, C2 | No Triggers; bulk create/upsert; object type; lifecycle state | <https://general.veevavault.dev/vault-api/api-reference/25.3/vault-objects/create-upsert-object-records/> |
| A6 | Document Migration Mode (out of scope) | <https://platform.veevavault.help/en/gr/54028/> |
| B5 | Vault Loader | <https://platform.veevavault.help/en/lr/26607/> |
| C3, C9 | Picklists; user references (data transformation) | <https://general.veevavault.dev/sitevault/migrations/references/data-transformation> |
| C6–C8 | Migration key fields; unique fields | Vault developer docs, "migration key fields" page |
| C10 | Raw objects | <https://platform.veevavault.help/en/gr/62987/> |
| D1 | VQL comparison operators | Vault developer docs, VQL "comparison operators" page |
| D2 | Query length | Vault developer docs, VQL "submitting a query" page |
| D3 | `PAGESIZE` | Vault developer docs, VQL "page size" page |
| D4 | Cursor expiry | Vault developer docs, "pagination best practices" page |
| D5 | VQL limits | <https://platform.veevavault.help/en/gr/776272/> |
| E1 | No recycle bin for object records | <https://medical.veevavault.help/en/gr/33784/> |
| E2 | Deletions endpoint | Vault API reference, "retrieve deleted object record ID" page |
| E3, H1, H2, J1, K1, K4 | Referenced deletes; configuration migration; sandbox IDs; audit trail; text sizes; Yes/No | Vault documentation (round-4 research report; page not recorded) |
| F1 | `/auth` response | Vault API reference, "authentication" page |
| F2 | OAuth / OIDC | Vault API reference, OAuth/OIDC session page (`login.veevavault.com`) |
| F3 | Session lifetime | Vault developer docs, "session management" page |
| F4 | Client ID | Vault developer docs, "client ID" page |
| G1, G2 | Burst limit; no daily limit | Vault developer docs, "API rate limits" page |
| I1 | Clinical Operations migrations | <https://general.veevavault.dev/clinical/migrations/guides/clinical> |
| I2 | EDC / CDMS legacy data (partial; superseded by S1–S26, H-222) | Veeva press release (S26); CDB import docs (S14) |

**Round 5** (Vault EDC / CDMS, CDISC and regulatory guidance; H-222). The same items, with the facts taken
from each, are in `docs/23` §1.1.

| Item | Topic | Public source |
| --- | --- | --- |
| S1 | Clinical Data API reference, release 26.1 | <https://developer-cdms.veevavault.com/api/26.1> |
| S2 | EDC Migrator overview | <https://migrationvault.veevavault.help/en/gr/getting-started/overview/> |
| S3 | EDC Migrator: extract and package setup | <https://migrationvault.veevavault.help/en/gr/setup/extract/> |
| S4 | EDC Migrator: users (Migration User) | <https://migrationvault.veevavault.help/en/gr/setup/users/> |
| S5 | EDC Migrator: transformation YAML reference | <https://migrationvault.veevavault.help/en/gr/reference/transformation-yaml/> |
| S6 | EDC Migrator: source data exclusions | <https://migrationvault.veevavault.help/en/gr/migresources/source-data-exclusions/> |
| S7 | EDC Migrator: workflow progress table | <https://migrationvault.veevavault.help/en/gr/projects/workflow-progress-table/> |
| S8 | EDC Migrator: migrating data | <https://migrationvault.veevavault.help/en/gr/projects/migrating-data/> |
| S9 | EDC Migrator: migrating data attributes | <https://migrationvault.veevavault.help/en/gr/projects/migrating-data-attributes/> |
| S10 | EDC Migrator: migrating queries | <https://migrationvault.veevavault.help/en/gr/projects/migrating-queries/> |
| S11 | EDC Migrator: load limits | <https://migrationvault.veevavault.help/en/gr/migresources/load-limits/> |
| S12 | EDC Migrator: migration reports | <https://migrationvault.veevavault.help/en/gr/reporting/veeva-migration-reports/> |
| S13 | Vault CDMS audit trail reference | <https://clinicaldata.veevavault.help/en/gr/sites/audit-trail-reference/> |
| S14 | Clinical DataBase third-party data import (not a casebook load) | <https://clinicaldata.veevavault.help/en/gr/monitors/cdb/importing-third-party-data> |
| S15 | Job types (study data extract, audit trail export) | <https://clinicaldata.veevavault.help/en/gr/study-administrators/job-types/> |
| S16 | CQL reference | <https://cdmshelp.veeva.com/gr/monitors/cdb/cql-reference/> |
| S17 | Study file format | <https://cdmshelp.veeva.com/gr/monitors/cdb/study-file-format/> |
| S18 | Study documentation (CDE, SDS) | <https://clinicaldata.veevavault.help/en/gr/study-designers/study-documentation/> |
| S19 | Legacy ODM design import/export (not maintained since 19R3) | <https://clinicaldata.veevavault.help/en/gr/study-designers/import-and-export> |
| S20 | CDISC ODM 1.3.2 | <https://www.cdisc.org/standards/data-exchange/odm-xml/odm-xml-v1-3-2> |
| S21 | CDISC ODM v2.0 | <https://www.cdisc.org/standards/data-exchange/odm-xml/odm-v2-0> |
| S22 | CDISC CDASH | <https://www.cdisc.org/standards/foundational/cdash> |
| S23 | CDISC SDTM | <https://www.cdisc.org/standards/foundational/sdtm> |
| S24 | EMA guideline on computerised systems and electronic data in clinical trials (EMA/INS/GCP/112288/2023) | <https://www.ema.europa.eu/en/documents/regulatory-procedural-guideline/guideline-computerised-systems-and-electronic-data-clinical-trials_en.pdf> |
| S25 | FDA Q&A on electronic systems, records and signatures in clinical investigations (October 2024, Rev. 1) | <https://www.fda.gov/media/166215/download> |
| S26 | Vendor press release on completed study migrations to Vault EDC | <https://prnewswire.com/news-releases/veeva-completes-study-migrations-to-veeva-vault-edc-for-top-biopharma-302036877.html> |

### 0.2 Vault EDC: public Clinical Data API and EDC Migrator (H-222, H-223, H-240)

A summary of the public facts that shape the EDC sinks. The normative description is `docs/23` (§5 sinks,
§10 limits); this section does not repeat it in full.

**Clinical Data API (✅ CONFIRMED S1).**

| Fact | Consequence (`docs/23`) |
| --- | --- |
| Create subjects: 100 per call; creates the first event group and event, not their dates | §2.4, §5.2 |
| Set event dates and did-not-occur: 100 per call; setting a date fails for events with a visit method (use the event update call) | §2.4 |
| Set form data: 25 forms × 100 items per call; `externally_owned` defaults to `true`; carries `change_reason`. Combination update: 1 form, 100 item groups, 500 items | §5.2 |
| Submit = the on-screen Complete; it **runs the study rules** | Rule effects, §9 |
| Upsert returns `SUCCESS:UPDATED` even when nothing changed | The sink reads current values first, §5.2 |
| **No original-user or original-date fields** on data endpoints; **no sign, freeze or lock endpoints**; subject status 1 per call | Declared limits, §1.2, §5.2 |
| Query endpoints (open 100, 500 by id; answer 100; close 500; reopen 100) accept `source_*` provenance | §6.2 |
| Retrieve 1,000 per page; job status 1 call per 10 s; burst limit 2,000 calls per 5 minutes; 20 logins per minute | §10 |
| Values: codelist **codes**; unit codelists as value + unit code; dates `yyyy-MM-dd` with `UN` for unknown parts; DateTime in UTC with `Z`; Time `HH:mm`; checkbox `true` / `false` | §4 |

**EDC Migrator (✅ CONFIRMED S2–S12).** Moves execution data only into a study already built in the study
designer; runs under a **Migration User** profile; takes one UTF-8 CSV per form definition (< 4 GB), an events
CSV, `queries.csv`, `attributes.csv` (`ILB`, `ILB_REASON`, `DMR`, `SDV`, `FREEZE`, `LOCK`, `ESIG`) and YAML
mapping files (`*header.yml`, `transformations.yaml`, `global.yaml`, one per dataset); runs a 13-step pipeline
including **Deactivate Rules** and **Reactivate Rules**; excludes forms and items flagged `DELETEDFORM` /
`DELETEDITEM`; allows 7 loads and 100 GB per study; a production load needs the operator to type `MIGRATE`;
reports give counts only, with listings capped at 10,000 rows. Migration provenance fields (Source System,
Source ID, Source User, Source Type, Source System Created Date) are **set during migration** (S13); the
pre-migration audit trail is **not migrated** (S13). CRUCIBLE's package sink and its manifest
`crucible.migrator_package.v1`: `docs/23` §5.1. Template column schemas are ⚠️ (I16, #39).

**Scope of the rest of this document after round 5 (H-240).**

| Section | Applies to |
| --- | --- |
| §1 Documentation domain, §1.1 releases | Platform API; release pinning and the calendar check apply to every sink that holds a session |
| §2 Authentication, §2.1 | `sink_vault_objects` and `sink_edc_api` (⚠️ that the Clinical Data API uses the same session model, #45) |
| §3 Metadata API, §4 Picklists, §5 VQL and Direct Data | **`sink_vault_objects` only**. The EDC contract is the CDE (`docs/23` §3) |
| §6 Rate limits | Platform burst limit: `sink_vault_objects`. EDC API limits: `docs/23` §10 |
| §7.1–§7.4, §7.6 Writing, Loader, audit trail, corrective reload | **`sink_vault_objects` only** |
| §7.5 Environments, §7.7 egress-broker | Every sink that talks to Vault |

---

## 1. Documentation domain (corrected)

| Era | URL |
| --- | --- |
| Legacy (now redirects) | `https://developer.veevavault.com/api/{version}/…` |
| **Current ✅** | `https://general.veevavault.dev/vault-api/api-reference/{version}/{section}/{slug}` |
| Limited release | `https://limited.veevavault.dev/…` (26.3) |

**Current version ✅:** **26.2** (SDK javadoc 26.2.1, 2026-08-26). Format `v{YY}.{N}`, three releases per
year (F5).
**Discovery:** `GET /api` returns the supported versions.

### 1.1 Platform releases during a project (H-203)

Vault ships a General Release about every four months, in two waves, with pre-release vaults first
(F5, partial). Old API versions are retired in steps; **no formal deprecation window was found** (⚠️).

| Measure | Rule |
| --- | --- |
| **API version pinned** | The adapter calls only the version declared in `Identity.api_version` (`docs/05` §1.1), and that version is part of `contract_hash`. Changing it is a contract change |
| **Calendar check** | The go/no-go avoids General Release week and the weekend after it (A1, C10; `docs/22` §9, H-189) |
| **Snapshot after a release** | A contract snapshot is taken automatically after a Vault release; a changed snapshot follows the re-baseline flow (`docs/04` §2.14) |
| **Regression run** | Before each General Release, a regression run on the pre-release vault (also H-220, §7.5) |

---

## 2. Authentication

| Fact | Status |
| --- | --- |
| Login at `/api/{version}/auth` | ✅ |
| The session goes in the **`Authorization: <sessionId>`** header, with no scheme | ✅ |
| `Authorization: Bearer <sessionId>` is also accepted | ✅ |
| It is **not** a `JSESSIONID` managed by the client | ✅ |
| `/keep-alive` exists (`POST /api/{v}/keep-alive`) | ✅ |
| Own headers: `X-VaultAPI-ClientID`, `X-VaultAPI-ReferenceId`, `X-VaultAPI-FilePartNumber`, `Content-MD5` | ✅ |
| `/auth` returns `sessionId`, `userId`, `vaultIds[]` and **`vaultId`**; with an invalid DNS name the session may open in a **different** Vault, so the caller must compare | ✅ CONFIRMED (F1) |
| OAuth / OIDC: `POST https://login.veevavault.com/auth/oauth/session/{profile_id}`; discovery at `login.veevavault.com/auth/discovery` | ✅ CONFIRMED (F2) |
| Session lifetime: inactivity timeout set per Vault (10 min – 8 h); **hard cap of 48 h** | ✅ CONFIRMED (F3) |
| `/auth` has its own 1-minute rate limit, and over it the call **fails** (unlike the burst limit, §6) | ✅ CONFIRMED (G1) |

> ⚠️ **CONFLICT to resolve in the spike:** the SDK labels the login as `GET /auth`; the internal
> Vault-Toolbox documentation says `POST /auth` with `username`+`password` in a form. Probably both are
> valid.
>
> ⚠️ **UNVERIFIED:** concurrent sessions, behaviour on 401.

### 2.1 Credentials, SSO, session vault and renewal (H-65, H-215)

| Topic | Design | Status |
| --- | --- | --- |
| **Where the credential lives** | Held with DPAPI of the account running the host, or wrapped with the KEK (`docs/14` §4.3). Never in config, in clear on disk or in the log. The broker unwraps it only while it lives | Design |
| **Who enters it** | The Connection screen asks for the user and secret once and hands them to the coordinator to hold; the UI does not keep them. The user is the **dedicated migration user** (§3.3, §11) | Design |
| **SSO / OAuth** | Login may go through another host. For Veeva OAuth/OIDC profiles that host is `login.veevavault.com`, which is added to `Identity.hosts` (`docs/05` §1.1) and so to the broker's allow-list (H-215) | ✅ CONFIRMED (F2); the organization's own IdP hosts are declared per project |
| **Session vault** | After `/auth` the broker reads `vaultId` and checks it against `Identity.remote_id`; GATE 0 (#10) and GATE 5 compare it with the declared vault. On a mismatch, `IDENTITY_MISMATCH` and **nothing is written** (H-215) | ✅ CONFIRMED (F1) |
| **Session expiry** | The broker sends keep-alive and **forces a re-authentication before the 48 h cap**. If a session still expires, it re-authenticates, checks that `remote_id` is unchanged, records `SESSION_EXPIRED` and resumes as in `docs/04` §5.5 (first querying what exists) | ✅ CONFIRMED (F3); ⚠️ error code on expiry, spike |
| **Client ID** | Every call sends `X-VaultAPI-ClientID`, a generic value per installation, e.g. `crucible-migration-client-<version>` (alphanumeric plus `. _ -`, at most 100 characters; without it the API Usage Log shows "unknown") (H-215) | ✅ CONFIRMED (F4) |
| **Concurrent sessions** | One session per identity and broker | ⚠️ target limit, spike |

---

## 3. Metadata API (the target contract)

> **Round 5 (H-240).** §3–§5 and §7.1–§7.4 describe the secondary sink **`sink_vault_objects`**. H-212
> (Record Migration Mode), H-213 (`/vobjects` bulk), H-214 (`external_id` checks) and H-216 (VQL readback)
> apply to it only. For Vault EDC casebook data the contract is the Casebook Design Export (`docs/23` §3).

| Endpoint | Response | Status |
| --- | --- | --- |
| `GET /api/{v}/metadata/vobjects` | `{ objects: [...] }` | ✅ |
| `GET /api/{v}/metadata/vobjects/{obj}` | `{ object: { fields: [...], relationships: [...] } }` | ✅ |
| `GET /api/{v}/metadata/vobjects/{obj}/fields/{field}` | single field | ✅ |
| `GET /api/{v}/metadata/vobjects/{obj}/page_layouts[/{layout}]` | layouts | ✅ |
| `GET /api/{v}/metadata/components` | component types | ✅ |

### 3.1 Three traps that would break the mapper (✅)

1. **A single call returns fields AND graph.** `object.fields[]` and `object.relationships[]` come in the
   same response. Parent-child edges are **not** a separate endpoint.
2. **There is a top-level `fields` fallback** besides `object.fields`. The parser must accept both or it
   will end up with **zero fields** in some versions.
3. **Parent fields report `type: 'Object'` + `relationship_type: 'parent'`, NOT `'ObjectParent'`.** The
   reliable signal is `relationship_type`. Also, `object_type__v` is an **unfetchable relationship
   target** (`UNFETCHABLE_RELATIONSHIP_TARGETS`).

### 3.2 Confirmed field properties (subset modelled by the SDK) ✅

| Key | Type | Use in the mapper |
| --- | --- | --- |
| `type` | String | hard type gate |
| `max_length` | Integer | length conformance; the contract's lengths come from this snapshot (H-221) |
| `required` | Boolean | "required + high null_rate" gate |
| `checkbox` | Boolean | boolean shape |
| `object_reference` | ObjectReference | lookup → inclusion dependencies |

> ⚠️ **Keys to confirm in the spike (inferred):** picklist name, lookup object and field,
> read-only/editable/system flags, default value, case, uniqueness, multi-value, decimals, currency,
> applicability per record type, field security.
>
> **Unique fields** (C8, partial): at most 25 per object (10 on raw objects), length ≤ 255, and in
> hierarchies uniqueness holds only per parent. ⚠️ Whether uniqueness is case-sensitive is not documented
> (VQL `WHERE` is case-sensitive by default).
>
> **Record types:** no `/metadata/vobjects/{obj}/types` endpoint was found. The type is set per record with
> `object_type__v` (by id) or `object_type__v.api_name__v`, and **changing** a record's type needs
> migration mode (✅ CONFIRMED C1).

### 3.3 Record Migration Mode (H-61, H-212)

> **Corrected in round 4 (H-212).** The previous text said that system fields such as `created_by__v`
> **cannot** be migrated "with or without migration mode". That was **refuted**: they **can** be set in
> Record Migration Mode (A3). The previous text also said that migration mode skips triggers; it does not,
> unless No Triggers is also set (A5).

Vault has a **Record Migration Mode** for loading historical data (✅ CONFIRMED A2–A5, A7):

| Aspect | Behaviour |
| --- | --- |
| **Permission** | The user needs **Vault Owner Actions: Record Migration** (documents use a separate *Document Migration* permission, out of scope, A6) |
| **Switching it on** | API header `X-VaultAPI-MigrationMode: true` on create, update and delete of object records (A4). (Vault Loader: `recordmigrationmode=true`; not used by the engine, §7.3) |
| **Validation** | Only data type, length and uniqueness are enforced; all other validation is bypassed |
| **Lifecycle state** | Records can be created in **any** lifecycle state, including inactive ones (`state__v` is accepted only in migration mode; without it, the initial state, C2). Omitted → initial state |
| **Inactive values** | Inactive picklist values, states and references are accepted |
| **Skipped** | Entry criteria, entry actions, event actions, **status cascade to children**, notifications |
| **System fields** | **Settable:** Created By, Last Modified By, Last Initiated By, Created Date, Last Modified Date (defaults: the caller and `Now()`) |
| **Record `id`** | A custom `id` can be set on create only (15 uppercase characters, object prefix, 4th character `Z`). CRUCIBLE does not set it: it never stores Vault record IDs (H-214) |
| **Formula fields** | Not settable |
| **Triggers** | **Still run**, unless **No Triggers** is also set: header `X-VaultAPI-NoTriggers`, only together with migration mode; it skips system, standard, SDK and Action triggers, and Veeva warns of unexpected consequences (A5) |
| **Auto-numbered names** | A custom name still advances the auto-number, and failed creates increment it; the Starting Number must be reset after the migration (A7) |

Without migration mode, each historical record is born in the initial state and goes through the
**current** business rules, which may reject or modify it.

| In CRUCIBLE | Rule |
| --- | --- |
| Contract and plan | `ObjectCapabilities.migration_mode` is a **declared, per-object plan choice** (`docs/05` §1.2), shown at sign-off 1 (H-212) |
| No Triggers | Separate flag `ObjectCapabilities.no_triggers`, **off by default**, valid only with `migration_mode`, and **approved explicitly** at sign-off 1 (H-212) |
| Permission | The migration user's Record Migration permission is checked at **run-level GATE 0** and again in the rehearsal (GATE 4.5) (H-212, `docs/04` GATE 0) |
| Rehearsal and load | **The same mode** at GATE 4.5 and GATE 5 (`docs/04` §4.5); if the permission is missing in one of the two identities, the `test ↔ prod` diff shows it before sign-off 2 |
| Inactive picklist values | Accepted only for an object loaded in migration mode (`docs/05` §1.2) |
| **Legacy authorship and dates** | Under migration mode they may map to `created_by__v`, `created_date__v`, `modified_by__v`, `modified_date__v` (user references by unique field, C9: the users must exist and be active). Without migration mode those fields are set by Vault (integration user, load date) and the report lists them as **not migrated** |
| **Declared post-load tasks** for the destination owner | Entry actions that were skipped; status cascade that did not happen; reset of auto-number Starting Numbers (A7). Listed in the load report and in the cutover checklist (`docs/22` §9) |

Whether the client grants the permission to the migration user is the open decision **I14** (`docs/17`);
GATE 0 checks it either way.

### 3.4 Type precision (H-62, H-221)

| Vault type | What is known | Consequence in CRUCIBLE |
| --- | --- | --- |
| Number | `min_value`, `max_value`, `scale`; VQL returns values **padded to the scale** (K2, partial). ⚠️ No documented maximum of digits (the earlier belief of "about **15 significant digits**" is unverified) | `Field.precision.significant_digits`; a value that does not fit is detected at compile time (D13), never rounded silently. `readback_normalize` pads the scale (H-216) |
| DateTime | **Stored in UTC**; wire format `YYYY-MM-DDTHH:MM:SS.sssZ` (K3, B5). ⚠️ Stored precision unclear (seconds or milliseconds?) | `Field.precision.time_unit`; reducing precision is explicit: `cast` to instant with `time_unit` and `rounding` (`docs/21` §3, H-110) |
| Date | No zone; `YYYY-MM-DD` (B5) | INTERP `DATE` |
| Text | Long Text up to 32,000 characters; Rich Text 32,000 plain / 64,000 with HTML (✅ CONFIRMED K1). Vault Loader trims leading and trailing whitespace and strips leading zeros from numbers (K1). ⚠️ Whether the **REST API** (not Loader) trims or truncates is a spike item. Empty and null are not distinguished | Lengths come from the snapshot; an over-long value is **T5** (`LENGTH_EXCEEDED`) before the load (H-221). `Field.distinguishes_empty = false`; `wire_encode` decides what is sent for `EMPTY` and `WHITESPACE`; `readback_normalize` trims (H-216) |
| Yes/No | Three states (true, false, empty); the API needs lowercase `true` / `false` (✅ CONFIRMED K4) | `wire_encode` sends lowercase; `readback_normalize` compares booleans (H-216) |

The send rule and the read-back comparison rule are `wire_encode` / `readback_normalize` per field type
(`docs/21` §2). Without them, GATE 5.5 would raise false `READBACK_MISMATCH`.

### 3.5 Multi-value picklists (H-63) ⚠️

- In B, a multi-value is the INTERP type **`LIST`**: elements canonically ordered by bytes, with lengths
  (`docs/02` §A.4). This gives a reproducible digest even if Vault returns another order.
- ⚠️ **Format on the wire** for object records (JSON: array? CSV: separator `,` or `;`?) and **order** on
  read-back: no explicit example found in the documentation (C4, partial); spike (#19).
  `readback_normalize` reorders before comparing.

---

## 4. Picklists — outside `/metadata`, with lazy values

| Endpoint | Use | Status |
| --- | --- | --- |
| `GET /api/{v}/objects/picklists` | inventory | ✅ |
| `GET /api/{v}/objects/picklists/{name}` | **the value set** | ✅ |
| `GET /api/{v}/objects/picklists/{name}/{value}` | single value | ✅ |
| `POST /api/{v}/objects/picklists/{name}` | **creates values** | ✅ |
| `PUT /api/{v}/objects/picklists/{name}` | updates a label | ✅ |

Values are sent by **name**, not label; names are **case-sensitive**; a picklist holds at most 3,000
values (✅ CONFIRMED C3). **Dependent picklists** are configuration (MDL `picklist_dependencies`), not
data (C5, partial).

### 4.1 Critical rule (L1)

The values **do NOT come inline** in the field metadata: they need a second call. Veeva's official
plugin loads them **lazily**, and its contract says that `valuesFor()` returns **empty when not loaded**.

> **Treat "empty" as UNKNOWN, never as "no values".**

### 4.2 Finding that changes the design (L3, H-217)

`POST /objects/picklists/{name}` **creates picklist values**. Therefore, if A contains a value that does
not exist in the target picklist, **extending the picklist is a GxP configuration change under change
control**, not a load row.

→ `value_set_extension` disposition, resolved **before GATE 5** (`docs/04` §2.14).

> **Not for Vault EDC (H-226, H-249).** EDC codelists belong to the study design and are never extended
> silently by CRUCIBLE: a source value without a code is `CODELIST_CODE_UNKNOWN`, resolved by a `map_enum` to
> an existing code or by a codelist extension proposed as a design change (`docs/23` §3.3–§3.4).
> `value_set_extension` applies to `sink_vault_objects` only.

**Who applies it (H-217).** Value-set extensions and reference data (for example the study record that
subjects reference) are applied by the **destination owner**, as a **VPK package under change control**,
not by CRUCIBLE. Veeva's own practice loads reference data and picklists first (A1, §11). Configuration
moves between vaults with VPK packages, **Vault Compare** and the **Package Component Comparison** XLSX
diff (✅ CONFIRMED H1). That XLSX may be attached as an `external_signoff` (`docs/22` §6) showing that the
sandbox configuration equals production's; the contract diff `test ↔ prod` (`docs/05` §1.0) stays the
engine's own check.

---

## 5. Reading data for profiling

### 5.1 VQL

- `GET|POST /api/{v}/query?q={VQL}` ✅
- **`X-VaultAPI-DescribeQuery: true`** returns field metadata alongside the rows ✅
- **Cursor pagination** (`next_page` / `page_url`) ✅. A cursor lives **up to 72 h and is not
  guaranteed** (✅ CONFIRMED D4). The profiler and the read-back resume **from the last key read**, never
  from a cursor (H-216).
- `PAGESIZE` is a keyword; Veeva's backend uses `SELECT id FROM x PAGESIZE 0` **to count** ✅. Default
  page size 1,000 for objects (D3); ⚠️ **no documented maximum**.
- **Query length:** at most **50,000 characters with POST**, 6,000 with GET (✅ CONFIRMED D2). CRUCIBLE
  sends its value-list queries by POST.
- **Limits:** **5 concurrent queries per user** per Vault; 30-minute timeout; a timed-out query cannot be
  retried for 24 h (✅ CONFIRMED D5). The broker runs at most 5 queries at once.

> **For a bounded deterministic sample: use VQL** (`ORDER BY` a total key + resume from the last key).

### 5.1.1 Uses of VQL in the protocol (all read-only, through the egress-broker)

The **value-list filter operator is `CONTAINS (…)`**: `CONTAINS ('a','b')` filters a field by a list of
values; `IN` is only for relationship subqueries (✅ CONFIRMED D1, H-216). This replaces the `<op_list>`
placeholder of round 3 (H-90): every `IN` used as a value list in the documentation becomes `CONTAINS`.
`<idem_field>` is the object's declared `idempotency_field` (H-214); nothing assumes `external_id__v`.

| Gate | Query | Purpose |
| --- | --- | --- |
| 2 | `SELECT <fields> FROM <obj> ORDER BY id PAGESIZE n` up to `v_sample_rows` | Target profile (`docs/04` §2.1). **Profiling only** |
| 2 | `SELECT id, <match_field> FROM <obj> WHERE <match_field> CONTAINS (…)` in batches | Exhaustive `Sink::lookup` of parents that already exist; frozen into `v_lookup/` (`docs/04` §2.7, H-103) |
| 4 | `SELECT id, <idem_field> FROM <obj> WHERE <idem_field> CONTAINS (…)` in batches | Collisions with records that already exist (`docs/04` §4.6) |
| 4.5 and 5 | Same as the `v_lookup/` query, against the identity in use | Re-verify parents; what does not match goes to `load_hold` |
| 5 | Same as GATE 4, only the batch in progress | Resume without blind resending (`docs/04` §5.5) |
| 4.5 and 5.5 | `SELECT <fields> FROM <obj> WHERE <idem_field> CONTAINS (…)` | Read-back by key (if Veeva does not support `aggregate_readback`, #15) |

**Batch size (H-216).** It is bounded by the 50,000-character POST limit. With 36-character keys
(`docs/04` §5.3), quoted and comma-separated (about 40 characters each), about 1,200 keys fit per query
after the query text; the value goes to `Capabilities.max_filter_values`. ⚠️ A cap on the number of
`CONTAINS` values is not documented (spike, #14).

**Read-back rules (H-208, H-216).**

- Batches of `CONTAINS`, at most 5 concurrent queries, resuming from the last key (never from a cursor).
- **GATE 5.5 read-back stays at 100 %**: it is the guarantee. GATE 4.5 may sample in intermediate
  rehearsals; the **final rehearsal before sign-off 2 is full**.
- ⚠️ **Read-after-write consistency** of VQL after bulk writes is not documented (D6). A mismatch is
  **retried with backoff** before it becomes `READBACK_MISMATCH`.

### 5.2 Direct Data API

- `GET /api/{v}/services/directdata/files` (with `start_time` / `stop_time`) ✅
- `GET /api/{v}/services/directdata/files/{name}` ✅
- Types: `full_directdata`, `incremental_directdata`, `log_directdata` ✅
- Multi-part files: `filepart_details` ✅

> **There is NO "request an extract" endpoint.** ✅ The files are produced by a **scheduled job**.
> **An object cannot be extracted with a field filter.**
>
> → Direct Data is an **asynchronous dump of a whole object over a time window**, not a sample.
> **Reserve it for GATE 5.5 reconciliation.** `log_directdata` is a candidate independent source for
> verifying the load.

---

## 6. Rate limits (H-208, H-215)

Headers ✅: `X-VaultAPI-BurstLimit` · `X-VaultAPI-BurstLimitRemaining` · `X-VaultAPI-ResponseDelay` ·
`X-VaultAPI-ExecutionId` · `X-VaultAPI-TruncatedSessionId` · `X-VaultAPI-SdkElapsedTime`.

| Fact | Status |
| --- | --- |
| **Burst limit**: a fixed 5-minute window, value set per Vault, reported in `X-VaultAPI-BurstLimit` / `X-VaultAPI-BurstLimitRemaining` | ✅ CONFIRMED (G1) |
| Over the burst limit, responses are **delayed, not rejected** (`X-VaultAPI-ResponseDelay`) | ✅ CONFIRMED (G1) |
| `/auth` has its own 1-minute limit, and over it the call fails | ✅ CONFIRMED (G1) |
| **No daily API limit** is enforced since v21.1 | ✅ CONFIRMED (G2) |
| Limits on concurrent bulk requests | ⚠️ spike (#2) |

> **Corrected in round 4.** The previous text said there was "probably a **daily limit**" and that the Load
> screen projected it. Refuted (G2): there is **no daily-quota model** (H-208).

**In CRUCIBLE:**

- **Record the six headers in the audit chain of every call**: they turn "we were throttled" into a
  receipt. (The previous version listed six and said "the five", H-93.)
- The broker reads `X-VaultAPI-BurstLimitRemaining` and `X-VaultAPI-ResponseDelay` and **backs off when
  about 10 % of the burst remains** (H-208). `BurstLimitRemaining` is a deterministic throttling signal.
- The API budget is time, not quota: the go/no-go shows the **measured API time** of the full rehearsal
  (`docs/22` §9, H-185, H-208).

---

## 7. Writing

### 7.1 The endpoints are `/vobjects/`, NOT `/objects/` (✅)

| Method | Endpoint |
| --- | --- |
| `GET` | `/api/{v}/vobjects/{obj}` (accepts `?offset=`) |
| `GET` | `/api/{v}/vobjects/{obj}/{record_id}` |
| `POST` | `/api/{v}/vobjects/{obj}` |
| `PUT` | `/api/{v}/vobjects/{obj}[/{record_id}]` |
| `DELETE` | `/api/{v}/vobjects/{obj}[/{record_id}]` (JSON array body) |

Also verified ✅: cascade delete (`POST .../actions/cascadedelete`), the
`GET /objects/deletions/vobjects/{obj}` endpoint, actions/lifecycle (`GET /vobjects/{obj}/{id}/actions`,
`POST /vobjects/{obj}/actions/{action}`), roles, merge, attachments.

> **No recycle bin for object records (H-64, H-218).** Round 3 had downgraded the old claim "deletes are
> recoverable" to ⚠️. Round 4 settled it: **there is no recycle bin for object records**; deleted records
> cannot be recovered (✅ CONFIRMED E1). `GET /api/{v}/objects/deletions/vobjects/{obj}` returns only the
> `id` and `date_deleted` of deleted records, for **30 days** (✅ CONFIRMED E2): it is a sync aid, not a
> restore. Therefore `Capabilities.deletes_recoverable = false` (`docs/05` §1.4), every delete in V
> (`purge-dest`, `reset-test`) is **irreversible**, and **the ledger is the only record of what was
> deleted** (`docs/22` §3).

### 7.2 Bulk writes and idempotency (L2, H-213, H-214)

**Bulk load path (✅ CONFIRMED B1–B3).** The broker writes with the REST bulk endpoints of `/vobjects`:

| Fact | In CRUCIBLE |
| --- | --- |
| **500 records** and **50 MB** per request, CSV or JSON | `Capabilities.max_batch_records = 500` (`docs/05` §1.4) |
| Idempotent upsert with `idParam={field}`, where the field is `unique: true` | `idParam` = the object's declared `idempotency_field` |
| **Duplicate `idParam` values in one batch fail the whole batch** | Pre-send assertion that the keys within a batch are unique |
| Request status `SUCCESS` / `WARNING` / `FAILURE`, plus a status **per record**, **in input order**, with `id_param_value` | Responses are mapped to rows by position and checked against `id_param_value` |
| Record `event` = `created__sys` / `updated__sys` | `LOADED_CREATED` / `LOADED_UPDATED` (`docs/03` §6.3) |
| Record status `WARNING` "No changes in values" = no-op | New `final_row_status` **`LOADED_UNCHANGED`** (`docs/03` §6.3) |
| On **raw objects**, a uniqueness error fails the whole batch; parent references must be by `id` | `docs/05` §1.2; the batch is retried only after the offending key is held |

**Keys (✅ CONFIRMED C6, C7; H2).**

- `idParam` = name of a unique field, e.g. `external_id__v` ✅.
- **`external_id__v` is not guaranteed on every object**, and other unique fields may exist (C7, partial;
  duplicate → `OPERATION_NOT_ALLOWED`). The contract snapshot **verifies per object** that the declared
  `idempotency_field` exists, is unique and holds at most 255 characters; otherwise the plan does not
  compile (H-214, `docs/05` §1.0).
- **References by unique field:** a reference is written as `<field>.<unique field of the parent>`, e.g.
  `visit__v.external_id__v` (recommended) or `visit__vr.external_id__v`; write-only; it fails if more
  than one record matches (C6). Exception: raw objects, by `id` (C10).
- **Record IDs differ between sandbox and production** (H2); CRUCIBLE never stores Vault record IDs across
  identities (H-214). Record IDs consumed by deleted records are never freed (E3).
- Vault Loader actions: `create`, `update`, `upsert`, `delete`, `create_attachments`,
  `delete_attachments` ✅ (not used by the engine, §7.3).
- ⚠️ **UNVERIFIED:** whether uniqueness is case-sensitive. It cannot create collisions: the idempotency
  key is lowercase base32 (`docs/04` §5.3, H-214).

> **Critical upsert gotcha ✅ (SDK).** `UnchangedFieldBehaviorType` has `AlwaysIgnore` and
> `IgnoreSetOnCreateOnly`. The javadoc says: *"read-only fields such as Object Type will fail even if the
> value has not changed"*. → **`AlwaysIgnore` is mandatory** for an idempotent loader. **Object Type is
> read-only.** ⚠️ The SDK gives only the enum, and the REST reference pages do not document it (B4, not
> found): the **name of the REST header or parameter** that carries it is a spike unknown (#33).

### 7.3 Vault Loader — not used by the engine (H-213)

Vault Loader is Veeva's file-based bulk tool. **CRUCIBLE does not use it**: the broker writes with REST
bulk `/vobjects` (§7.2), whose per-record results come back in input order. Facts kept for reference:

- `POST /api/{v}/services/loader/extract` · `POST /api/{v}/services/loader/...` ·
  `GET /api/{v}/services/loader` ✅
- `LoaderTask` has an `idparam` field ✅
- 🔴 **At most 10 loader tasks per request** ✅
- Batches of 500; Dates `YYYY-MM-DD`; DateTimes UTC `YYYY-MM-DDTHH:MM:SS.SSSZ`; **from API v26.2 Loader
  runs parallel chunks and the load order is not guaranteed** (✅ CONFIRMED B5) — incompatible with the
  topological load order of GATE 5.

Because Loader is not used, File Staging hosts are not needed in `Identity.hosts`, and the old spike items
on the Loader file format (#13) and File Staging (#29) are dropped.

### 7.4 Audit trail — confirms a load independently ✅

| Endpoint | Use |
| --- | --- |
| `GET /api/{v}/metadata/audittrail` | enumerate types |
| `GET /api/{v}/metadata/audittrail/{type}` | field metadata |
| **`GET /api/{v}/audittrail/{type}`** | **the actual entries**, paged with `next_page` |
| `GET /api/{v}/vobjects/{obj}/{record_id}/audittrail` | history of **one record** |

**Verified types:** `login_audit_trail` · `system_audit_trail` · `domain_audit_trail` ·
`document_audit_trail` · **`object_audit_trail`**.

`AuditDetailsResponse.Audit` models: `id`, `timestamp`, `user_name`, `full_name`,
`event_description`, `document_url`.

> **`object_audit_trail` + the per-record endpoint give an independent, Vault-side record of each
> write.** It supports the design of GATE 5.5.

**What it does not give (✅ CONFIRMED J1, H-218).** A **new record gets a single audit entry, not its field
values**. Field-value evidence therefore comes from **read-back** (§5.1.1), not from the audit trail.
Legacy audit trails can only be migrated into a custom raw object; **migrating legacy audit history is out
of scope in v1** (declared, `docs/00` §4).

> **Superseded by H-228 (round 5).** The legacy audit trail is no longer simply out of scope. It is **not
> replayed** into Vault (for EDC the public docs say the pre-migration audit trail is not migrated, S13), but
> it is kept as a **certified dynamic archive** (`crucible.audit_archive.v1`: ODM 1.3.2 with `AuditRecord`s
> plus a join-key index) and every gap is listed in the loss and exclusion register (`docs/23` §6–§7). This
> applies to every sink.

⚠️ **UNVERIFIED:** event names, filters by range, whether API writes are distinguished from UI writes,
retention.

### 7.5 Environments (H-220)

- **Sandbox:** `GET /api/{v}/objects/sandbox/{vault_id}` · `DELETE /api/{v}/objects/sandbox/{name}` →
  supports GATE 4.5 ✅
- The sandbox is the contract's `identity_test`; production is `identity_prod` (`docs/05` §1.1).
- What is written to each identity stays in the project's **ledger** (`docs/22` §3). To empty the sandbox
  between rehearsals there is `crucible reset-test` (capability `PURGE_TEST`), which acts only on
  `identity_test`.
- **Rehearse in a sandbox refreshed from production** (A1). A refresh copies configuration and
  configuration-data records, **not users**, and record IDs differ (✅ CONFIRMED H2). After a refresh the
  test ledger is stale: `crucible ledger reset --identity test --reason sandbox-refresh` (event
  `LEDGER_RESET`; form in `docs/14` §1) clears it, with a re-check of `remote_id` (H-220).
- Before each General Release, a regression run on the pre-release vault (§1.1, H-203).

### 7.6 Corrective reload in Veeva (`docs/04` §5.8)

- The correction is loaded with **`upsert` by the object's `idempotency_field`** (usually
  `external_id__v`, H-214) and `UnchangedFieldBehaviorType = AlwaysIgnore`: records are updated, not
  duplicated, and read-only fields do not break the batch. It is a **child run** (`--parent-run`,
  `docs/22` §2).
- Each update leaves a trace in Vault's audit trail: the correction report lists the records touched so
  the auditor can cross-check them with `object_audit_trail`.
- Deleting a record loaded by mistake uses `DELETE /vobjects/{obj}` (capability `PURGE_DEST`). **The
  delete is irreversible** (✅ CONFIRMED E1, H-218; this point once said "it stays in the recycle bin and is
  recoverable ✅", which was never verified). Deleting a record **referenced** by others is **blocked** by
  Vault; a cascade-delete endpoint exists (✅ CONFIRMED E3).
- ⚠️ **UNVERIFIED:** whether an update of a record in a given lifecycle state is allowed; it goes to the
  spike (#11).

### 7.7 Network: the egress-broker (H-66)

Every call to Vault is made by the **egress-broker** (`docs/01` §6.3). Control is split as follows
(`docs/04` GATE 0, `docs/14` §6–7):

- **Windows Firewall:** all CRUCIBLE executables except the broker have outbound traffic **fully
  blocked**. The broker is the only one with outbound traffic (port 443). The firewall filters by program,
  port and IP, **not by host name**, and Vault's IPs change: the previous version ("firewall only towards
  the vault host") could not be implemented.
- **Allow-list in the broker:** it connects only to the identity's `hosts` (`docs/05` §1.1): the vault's
  (`https://<vault>.veevavault.com`) and the login or SSO host (`login.veevavault.com` for OAuth/OIDC
  profiles, H-215). File Staging is not used (§7.3). It validates the **TLS certificate name** against the
  list (with optional pinning) and records each connection in its chain.
- **Corporate proxy:** the broker uses `CONNECT` and still validates the final target's certificate
  (⚠️ proxy behaviour, spike #16).
- **Credentials:** held as in §2.1; they live in the broker's memory only while it lives, never in clear on
  disk or in the log.

---

## 8. Corrections to initial assumptions

| Initial assumption | Verified reality |
| --- | --- |
| `developer.veevavault.com` is the portal | Legacy, now redirects → `general.veevavault.dev/vault-api/` |
| Login at `/api/v{version}/login` | `/api/{version}/auth` |
| Session by cookie / JSESSIONID | `Authorization: <sessionId>` header |
| `POST /api/{version}/objects/{object}` | **`POST /api/{version}/vobjects/{object}`** |
| `GET /api/v{major}/metadata/picklists` | **`GET /api/{version}/objects/picklists[/{name}]`** |
| `GET /api/v{major}/metadata/vobjects/{obj}/types` | **Not found**; the type is `object_type__v` (C1) |
| Direct Data extracts an object with a filter | **No** — only list and download |
| Deletes go to a recoverable recycle bin | **No recycle bin for object records** (E1, §7.1) |
| System fields (`created_by__v`, …) cannot be migrated | **They can, in Record Migration Mode** (A3, §3.3) |
| Migration mode skips triggers | **Triggers still run** unless No Triggers is set (A5) |
| The VQL value-list filter may be `IN` | **`CONTAINS`**; `IN` only for relationship subqueries (D1) |
| There is a daily API limit | **None since v21.1** (G2) |
| Over the burst limit calls are rejected | **They are delayed** (G1) |
| `external_id__v` exists on every object | **Not guaranteed**; verified per object (C7, H-214) |
| Vault Loader is the bulk path | REST bulk `/vobjects` is used; Loader does not guarantee order from v26.2 (B5, H-213) |
| Vault EDC casebook data are out of scope; no public bulk path (H-219) | **Primary target** (H-222). The EDC Migrator package format is publicly documented (S3, S5, S8–S10) and the Clinical Data API is public (S1); CRUCIBLE writes the package or loads through the API (`docs/23` §5) |
| Legacy audit trail, queries and signatures are out of scope (H-218) | Archived as a certified copy with join keys; queries and attributes carried under the public rules; gaps in the loss register (H-228, `docs/23` §6–§7) |
| The vendor's migration reports verify the load | They give counts only (S12); CRUCIBLE adds value-level reconciliation (H-230, `docs/23` §8) |

---

## 9. What ONLY a sandbox resolves (Phase 1 spike)

**Single, complete list** (H-67). `docs/15` §3 runs it in this order and keeps no other copy. The previous
version cited tasks `F-1.1 … F-1.27` that were not defined in any document (H-98): they are removed. Each
unknown says which part of the design waits for its answer.

**Round 4.** The research against Veeva's public documentation answered part of the list. The **Status**
column says which items are resolved (with the source item of §0.1), partly resolved, dropped, or still
open (⚠️). Numbers do not change. The items still open are those of `docs/19` §11.6.

| # | Unknown | What waits for the answer | Status (round 4) |
| --- | --- | --- | --- |
| **0** | **Which Vault application is the target (platform objects, CTMS, EDC/CDMS) and which objects receive the data; are they raw objects (formerly HVO)?** (§0) | **The whole adapter** (I13) | **Resolved by H-222 (round 5):** Vault EDC casebook data is the primary target (`docs/23`); `/vobjects` object records are the secondary sink `sink_vault_objects` (H-240). The round-4 status (H-219: `/vobjects` only, EDC out of scope) is superseded. The exact environment is confirmed per study at intake (I13 closed) |
| 1 | Max records per create/update/delete request | `Capabilities.max_batch_records` | Resolved: 500 records, 50 MB (B1) |
| 2 | Rate limits, concurrency, 429 semantics | Broker limiter (`docs/04` §5.6) | Burst limit resolved: delays, no rejection (G1). ⚠️ Bulk concurrency limits open |
| 3 | Maximum VQL `PAGESIZE` and hard row cap | Target profile, `v_lookup/` | ⚠️ Open (default 1,000, no documented maximum, D3) |
| 4 | Session duration and renewal; `GET` or `POST` on `/auth`? | §2.1 | Duration resolved: 48 h cap, keep-alive (F3). ⚠️ `GET`/`POST` conflict open |
| 5 | Full list of data types and exact JSON encoding (dates, zones) | `Field.type`, `wire_encode` | Partly: Date and DateTime wire formats (B5, K3). ⚠️ Full list open |
| 6 | REST names for required, read-only, unique, case, FLS | Contract reader | ⚠️ Open |
| 7 | Record types (endpoint or `object_type__v`) | `Object.record_types` | Resolved: `object_type__v` per record (C1) |
| 8 | Is `external_id__v` unique and writable? | `idempotency_unique`, `upsert` | Resolved: not guaranteed per object; the snapshot verifies the declared field (C7, H-214) |
| 9 | Audit trail types and event names | GATE 5.5 cross-check with `object_audit_trail` | Partly: one entry per new record, no field values (J1). ⚠️ Event names open |
| 10 | **Does Vault truncate or reject over-long strings?** (silent corruption) | Length conformance | ⚠️ Open for the REST API (Loader trims, K1). Mitigated: over-long values are T5 before the load (H-221) |
| 11 | Initial lifecycle state; read-only fields per state | `required_in_states`, corrective reload | Partly: `state__v` only in migration mode (C2). ⚠️ Updates per state open |
| 12 | Triggers and validation rules (discovered only by writing) | `server_managed`, GATE 5.5 | Partly: migration mode bypasses validation except type/length/uniqueness; triggers run unless No Triggers (A3, A5). ⚠️ Rules outside migration mode still discovered in the rehearsal |
| 13 | Vault Loader data and mapping file format | `sink_vault_objects` | Dropped: Loader is not used (H-213) |
| 14 | VQL filter by key list: **operator (`CONTAINS` or `IN`)**, syntax and maximum size (H-90) | §5.1.1, `max_filter_values` | Operator resolved: `CONTAINS` (D1). ⚠️ Cap on the number of values open |
| 15 | Does VQL support aggregates (`COUNT`, `SUM`) filtered by keys? If so, `aggregate_readback = true` | GATE 5.5 | ⚠️ Open |
| 16 | Does the broker with per-executable firewall work behind the corporate proxy (`CONNECT`, TLS validation)? | §7.7 | ⚠️ Open |
| 17 | **Migration mode:** header, permission, what it skips, whether it allows non-initial states and inactive values (H-61) | §3.3, I14 | Resolved (A2–A5, A7; H-212) |
| 18 | Object types: how they are assigned per record and which fields apply to each type | `applies_to_types` | Partly: assignment by `object_type__v` (C1). ⚠️ Fields per type open |
| 19 | Picklists: name versus label, inactive values, multi-value format in JSON and CSV (H-63) | §3.5 | Name, case-sensitive, inactive in migration mode resolved (C3, A3). ⚠️ Multi-value format for object records open (C4) |
| 20 | Reference by unique field (`field__r.external_id__v`) instead of id | `resolve_ref` at load (`docs/04` §2.7) | Resolved: `field__v.<unique field>`; raw objects by `id` (C6, C10) |
| 21 | Number precision (significant digits) and DateTime precision (unit, zone) (H-62) | §3.4, `Field.precision` | Zone resolved: UTC (K3). ⚠️ Number maximum digits and stored DateTime precision open |
| 22 | Whitespace and empty string: does it trim? does it distinguish `""` from null? | `distinguishes_empty`, `readback_normalize` | Partly: Loader trims (K1). ⚠️ REST API trimming open |
| 23 | Expiry of `page_url` cursors | Profiler resume (§5.1) | Resolved: 72 h, not guaranteed (D4); resume from the last key |
| 24 | Maximum length of a VQL query | §5.1.1 batch size | Resolved: 50,000 characters with POST (D2) |
| 25 | Case sensitivity of uniqueness and comparison | `case_sensitive`, idempotency key | ⚠️ Open (VQL `WHERE` case-sensitive by default, C8); harmless for the lowercase key (H-214) |
| 26 | **Daily** API limit, besides the burst limit | Load projection | Resolved: none since v21.1 (G2) |
| 27 | **Raw object** (formerly HVO) limits (fields, relations, VQL) (H-55) | `high_volume` | Resolved (C10) |
| 28 | Partial success and order of responses in a bulk load | `transactional_scope`, `docs/04` §5.5 | Resolved: per-record status in input order (B3) |
| 29 | File Staging for Vault Loader: hosts and ports | `Identity.hosts` | Dropped: Loader is not used (H-213) |
| 30 | VQL consistency right after writing (is what was just created read?) | GATE 5 resume and GATE 5.5 | ⚠️ Open (D6); mismatches retried with backoff (H-216) |
| 31 | Restrictions on deleting referenced records | `PURGE_DEST`, `reset-test` | Resolved: blocked; cascade delete exists (E3) |
| 32 | User references (`user__sys`): unique field to find them | `UserReference` (`docs/05` §1.2) | Resolved: by external IDs; users must be active (C9) |
| 33 | Name of the REST header or parameter for `UnchangedFieldBehavior` | §7.2 | ⚠️ Open (not on the REST pages, B4) |
| 34 | Is there an official OpenAPI for the API? | The mock if there is no sandbox | ⚠️ Open |
| 35 | Can a delete be undone? (recycle bin) (H-64) | `deletes_recoverable` | Resolved: no (E1) |
| 36 | Authentication: SSO/OAuth and its hosts, `vaultId` returned by `/auth`, concurrent sessions, response to 401 (H-65) | §2.1, `Identity.remote_id` | OAuth hosts and `vaultId` resolved (F1, F2). ⚠️ Concurrent sessions and 401 open |
| 37 | Formal API version deprecation window (H-203) | §1.1, pinning of `Identity.api_version` | ⚠️ Open (F5) |
| 38 | Host-side re-authentication with SSPI/Negotiate over the named pipe (H-198). A Windows item, not a Veeva one; listed here because the spike list is single (H-67) | `docs/14` §1.3 | ⚠️ Open |

**Round 5 (H-222, H-240; `docs/19` §12.5).** Items 1–33 and 35 concern the platform API and now matter only
for `sink_vault_objects`. The Vault EDC items below are added; each matches an open decision of `docs/17` and
an entry of `docs/23` §12.

| # | Unknown | What waits for the answer | Status (round 5) |
| --- | --- | --- | --- |
| 39 | **Column schemas of the EDC Migrator CSV templates** (per-form CSV, events CSV, `queries.csv`, `attributes.csv`), YAML details, whether one form file may be split, whether identity transformations are expressible | `sink_edc_migrator_package` template schema (`docs/23` §5.1), I16 | ⚠️ Open: the public pages point to downloadable templates (S3, S8–S10) |
| 40 | **How the Migrator receives the provenance fields** (Source System, Source ID, Source User, Source Type, Source System Created Date) | `docs/23` §6.4, I17 | ⚠️ Open: "set during migration" (S13), input path not documented |
| 41 | **The CDE JSON schema in detail** (casebook version, item properties, partial-date allowance, rules) | CDE reader, `contract_hash` (`docs/23` §3), I18 | ⚠️ Open: existence and how to obtain it confirmed (S18) |
| 42 | **Medidata Rave and Oracle InForm export layouts** (ODM vendor extensions, SAS layouts, query and audit exports). Not a Veeva item; listed here because the spike list is single (H-67) | Source profiles `rave`, `inform` (`docs/24` §4), I19 | ⚠️ Open: no access; layouts are configuration |
| 43 | **Study data extract and audit trail export jobs through the Clinical Data API in every release** | Automated readback (`docs/23` §8.2), I20 | ⚠️ Open: job types confirmed (S15); files imported with hash meanwhile |
| 44 | **Loader performance at portfolio scale** (throughput, parallel studies within 7 loads / 100 GB per study and the API burst limit) | Capacity scheduler (`docs/24` §3), I21 | ⚠️ Open: measured in the full rehearsal |
| 45 | **Clinical Data API details not in the public reference:** rate headers, session model (same as §2?), name of the unit field, read-after-write consistency, meaning of `externally_owned` for site editing | `sink_edc_api` (`docs/23` §5.2) | ⚠️ Open |

**The spike is the most urgent step before writing adapter code.** #0 is resolved (H-222); for the primary
target, **#39 and #41 are blocking** for `sink_edc_migrator_package` and the CDE reader. If the spike fails
or there is no test environment, a **mock** is built (from the OpenAPI if it exists, #34; otherwise from the
SDK fixtures for `sink_vault_objects` and from V_vault, `docs/25` §2, for the EDC sinks) and the limits stay
**provisional** until the rehearsal.

---

## 10. Regulatory: not verified

The references to **21 CFR Part 11**, **EU Annex 11**, **ALCOA+**, **ICH E6(R3)**, **GAMP 5**,
**WHO TRS 1033** and **PIC/S PI 041-1** that appear in the project **are not verified against the official
source**. They must not be cited in a regulatory deliverable until checked.

**Round 5 (H-228).** Two regulatory sources now have a public URL: the **EMA guideline on computerised
systems and electronic data in clinical trials** (S24; §6.10 data migration, §6.12 decommissioning, §6.5
certified copies) and the **FDA Q&A on electronic systems** (S25; Q5 and Q8 cited by H-228). Their mapping to
CRUCIBLE artifacts is in `docs/23` §11. Their exact wording must still be checked against the source before it
is quoted in a deliverable.

**Recommended source if web access is blocked:** the **in-application help of Vault itself**, which is the
most authoritative and current and can be reached from any login.

---

## 11. How CRUCIBLE fits the Veeva migration workflow

> **Round 5 (H-222, H-240).** The table below maps the platform **Migration Best Practices** and applies to
> the secondary sink `sink_vault_objects`. For the primary target, Vault EDC study migrations, see §11.1.

Veeva's **Migration Best Practices** (A1) describe how a data migration into Vault should run. This
section maps each of its steps to the CRUCIBLE gate or mechanism that carries it out or checks it, and
says who owns it. Steps owned by the destination owner happen **outside** CRUCIBLE; CRUCIBLE records them
as evidence or checks their effect.

| # | Veeva practice (A1) | In CRUCIBLE | Owner |
| --- | --- | --- | --- |
| 1 | **Load reference data and picklists first** | Value-set extensions and reference data (e.g. the study record) are applied by the destination owner as a **VPK package under change control** before GATE 5 (`value_set_extension`, `docs/04` §2.14; §4.2, H-217). GATE 2 freezes the parents that already exist in V into `v_lookup/`; the contract snapshot and the `test ↔ prod` diff show whether they are in place | Destination owner (load); CRUCIBLE (check) |
| 2 | **Dedicated migration user** with the **Record Migration** permission | The identity's credential is that user's (§2.1). Its Record Migration permission is checked at **run-level GATE 0** and in the rehearsal (§3.3, H-212). Migration mode and No Triggers are declared per object and approved at sign-off 1 | Destination owner (user, permission); CRUCIBLE (check) |
| 3 | **Set a client ID** | Every call sends `X-VaultAPI-ClientID` with a generic value per installation (§2.1, H-215) | CRUCIBLE (broker) |
| 4 | **Check rate limits on every call** | The broker records the rate headers of every call and backs off near 10 % of the burst remaining (§6, H-208) | CRUCIBLE (broker) |
| 5 | **Dry runs in a sandbox built from production** (full volume not needed) | GATE 4.5 rehearsal against `identity_test`, a sandbox **refreshed from production**; after a refresh, `crucible ledger reset --identity test --reason sandbox-refresh` (§7.5, H-220). Intermediate rehearsals may sample the read-back; the final one before sign-off 2 is full (H-208); an optional full rehearsal measures throughput (`docs/04` §4.5, H-185). The Vault Compare / Package Component Comparison XLSX may be attached as an `external_signoff` (H-217) | Release (rehearsal); destination owner (refresh) |
| 6 | **Migrate most data ahead in batches, then a delta run at cutover** | Bulk load in an early run, then `crucible run new --scope delta` at cutover: only `ADDED` and `CHANGED` keys of the extract diff are sent (`docs/22` §4, H-186), after a declared legacy freeze and a source-fingerprint check at GATE 5.1 (H-187) | Release |
| 7 | **Configuration Mode** (or **Study Migration Mode** for Clinical Operations) to keep non-Admin users out during the load | Declared by the destination owner, outside CRUCIBLE, and recorded in the **cutover** go/no-go checklist (`docs/22` §9, H-189; §0) | Destination owner; recorded by Release |
| 8 | **Avoid General Release week** and the weekend after it | Calendar check in the go/no-go (`docs/22` §9, H-189); raw objects are locked from configuration changes in that week (C10); pinned API version and regression on the pre-release vault (§1.1, H-203) | Release |
| 9 | **Verify counts, field values and lookups with VQL** (plus Loader's output log) | GATE 4.5 and **GATE 5.5 read-back by key with `CONTAINS`** at 100 % (§5.1.1, H-216), counts per pair and the ledger equations (`docs/04` GATE 5.5). The per-record REST responses stored in the ledger replace Loader's output log (§7.2, H-213) | CRUCIBLE (gates); Auditor |

Post-load tasks that Record Migration Mode leaves to the destination owner (skipped entry actions, status
cascade, reset of auto-number Starting Numbers, §3.3) are listed in the load report and in the cutover
checklist.

### 11.1 Vault EDC study migrations (H-222, H-223, H-228, H-230)

The public EDC Migrator help (S2–S12) describes how a legacy EDC study is migrated into Vault EDC. This
table maps each step to what CRUCIBLE does or checks. CRUCIBLE does not replace the vendor's load operation:
with `sink_edc_migrator_package` it prepares, checks and verifies around it (`docs/23` §1.0).

| # | Step of the EDC migration (public docs) | In CRUCIBLE | Owner |
| --- | --- | --- | --- |
| 1 | **Study built in the study designer first**; the Migrator moves execution data only (S2) | The study design at one casebook version is the **contract**: `cde.json` and optionally the SDS, hashed into `contract_hash` per identity (`docs/23` §3). CRUCIBLE never changes the design by itself (H-226); data with no target item (`NO_TARGET_ITEM`) are triaged: proven `NO_INFORMATION` in the register, or a design change proposed with evidence, approved item by item and applied by the study designer (H-249, `docs/23` §3.4). A new casebook version is a re-baseline (`docs/04` §2.14) | Study designer (design); CRUCIBLE (contract check) |
| 2 | **Migration User** security profile (S4) | Recorded in the cutover checklist (`docs/22` §9). With `sink_edc_api`, the identity's credential is a dedicated integration user (§2.1) and data carry that user, not the original one (`docs/23` §5.2) | Destination owner; recorded by Release |
| 3 | **Extract and mapping**: one UTF-8 CSV per form definition, events CSV, YAML mapping files (S3, S5, S8) | GATE 1–3 produce B; `sink_edc_migrator_package` writes the package and its manifest `crucible.migrator_package.v1`, checked before hand-over (encoding, hyphen-minus, file < 4 GB, complete hierarchy, codes, load budget, template schema) (`docs/23` §5.1). Mapping comes from a mapping template (`docs/24` §4) | CRUCIBLE |
| 4 | **Exclusions** of deleted forms and items (`DELETEDFORM` / `DELETEDITEM`, S6); partial hierarchies dropped silently | Pre-validated: `HIERARCHY_INCOMPLETE` is T5 before the load; source deletions and other exclusions are listed in the loss register (`docs/23` §2.3, §7) | CRUCIBLE |
| 5 | **Rule deactivation** before the load and **reactivation** after it (pipeline steps, S7) | Run by the Migrator, not by CRUCIBLE (no public API, `docs/23` §1.2). Their times are recorded in the cutover checklist; effects of reactivated rules are classified at GATE 5.5 as `RULE_EFFECT` (`docs/23` §9) | Vendor load operation; recorded and checked by CRUCIBLE |
| 6 | **Attributes** (`attributes.csv`: ILB, DMR, SDV, FREEZE, LOCK, ESIG) (S9) | Carried from the legacy states; the original signer and date are kept in the audit archive and listed in the loss register (`docs/23` §6.3). Not available with `sink_edc_api` | CRUCIBLE (package); vendor (load) |
| 7 | **Queries** (`queries.csv`, event or item level, statuses 1–3, first message Open, ≤ 500 characters) (S10) | Transformed under those rules; what cannot be carried is `QUERY_NOT_TRANSFERABLE` in the loss register, with full history in the archive (`docs/23` §6.2) | CRUCIBLE |
| 8 | **Legacy audit trail** not migrated (S13) | Certified dynamic archive `crucible.audit_archive.v1` (ODM 1.3.2 + join-key index), event `AUDIT_ARCHIVED` (`docs/23` §6.1; EMA §6.12, `docs/23` §11) | CRUCIBLE |
| 9 | **Load** in test, then production (the operator types `MIGRATE`); 7 loads and 100 GB per study (S8, S11) | Rehearsal at GATE 4.5 against the study's test environment (`identity_test`), production at GATE 5 (`identity_prod`, H-231); the load budget is counted in the ledger and enforced by the capacity scheduler (`docs/24` §3) | Vendor load operation; CRUCIBLE (budget, go/no-go) |
| 10 | **Migration reports**: counts and capped listings (S12) | Imported as evidence with their hash and cross-checked with the manifest counts (`docs/23` §5.1) | CRUCIBLE |
| 11 | — (not in the vendor's workflow) | **Value-level reconciliation, CRUCIBLE's addition (H-230):** readback of the study data extract and the audit trail export, item-by-item comparison with B at 100 %, counts per hierarchy level and per attribute, classification into migration differences and rule effects (`docs/23` §8–§9) | CRUCIBLE (GATE 5.5); Auditor |
| 12 | **Live study cutover** | Site data-entry freeze, final extract, delta, go/no-go and cutover per study inside a portfolio wave (`docs/22` §9, `docs/24` §8, H-231) | Release; sponsor (site freeze) |
