# 04 — Gate protocol

The nine gates, in order, with their entry and exit contracts. **The order is not negotiable**: each gate
reads artifacts from the previous one and produces new artifacts. The formats of those artifacts are
normative in `docs/20`.

The human touch points are **sign-off 1** (when GATE 2 closes) and **sign-off 2** (when GATE 4.5 closes,
on the evidence of GATE 4 and of the rehearsal). In addition, a person can intervene at any point
(`docs/11`).

## Target and reference case (round 5)

- **Target (H-222).** The primary destination is **Vault EDC casebook data** of a study whose design was
  built in Vault's study designer: Site > Subject (casebook) > Event Group > Event > Form > Item Group >
  Item, with sequence numbers for repeating event groups, forms and item groups (`docs/23` §2). In this
  document "object" and "field" of the generic protocol read as **form** (with its item groups) and
  **item** for the EDC target; "table of A" reads as **source dataset**. The earlier scope decision that
  kept casebook data out of scope (**H-219**) is **superseded** (H-222).
- **Contract (H-226).** The contract of V is the **study design at a casebook version**: the Casebook
  Design Export (`cde.json`) and optionally the SDS workbook (`docs/23` §3). CRUCIBLE never changes it
  silently or by itself; it changes only through an approved design change applied by a design sink,
  followed by a re-baseline (§2.17.5, H-249).
- **Sink (H-223, H-240).** The load step is a pluggable sink: `sink_edc_migrator_package` (primary),
  `sink_edc_api`, `sink_edc_internal` (interface only) and the secondary `sink_vault_objects` for
  non-casebook Vault objects through `/vobjects` (`docs/23` §5, `docs/03` §14.1). Text in this document that
  names `/vobjects`, Record Migration Mode, `external_id__v` or VQL readback applies **only** to
  `sink_vault_objects` (H-240).
- **Reference case.** Worked examples use study **XP-301** (synthetic; source profile `generic_odm` + SAS
  datasets; source datasets `DM`, `SV`, `VS`, `LB`, `LBLOC`, `AE`, `CM`; target forms `DM`, `VS`, `LB`, `AE`,
  `CM` of the **V_vault** design). Its figures are stated only in `docs/10` §0.3 and are produced by the
  C_massive generator (`docs/25` §5). The reference case of rounds 1–4 is
  retired (H-222; history in `docs/19`).
- **What is public.** The vendor facts used here (casebook model, value formats, Migrator package, API
  limits, query rules) come from public documentation (`docs/23` §1). Anything else about the vendor is
  marked ⚠️ unverified (`docs/23` §12).

## What is done with V at each gate

| Gate | Contract of V | Data of V |
| --- | --- | --- |
| 0 | Read and hashed **per identity** (rehearsal and production), in the run-level checks (H-178). For the EDC target: the CDE of the casebook version (H-226) | — |
| 2 | Profiled | **Read-only sample** to profile values (for EDC: existing casebooks); **exhaustive lookup** (`Sink::lookup`) for parents that already exist (for EDC: sites, existing casebooks), **frozen** in `v_lookup/` (§2.7) |
| 3 | — | **None**: GATE 3 and the auditors read `v_lookup/`, with no network (H-103) |
| 4 | Re-verified | **Read-only**: collisions and references to records that already exist |
| 4.5 | `test ↔ prod` diff | Write **only to the rehearsal identity** (for EDC: the study's test environment, H-231) |
| 5 | Re-verified | **Write** to production through the chosen sink (§5.11) |
| 5.5 | — | Readback (for EDC: study data extract + audit trail export, value by value, §5.12) |

> **The sample is for profiling; never for deciding whether a record exists (H-58).** A bounded sample
> would give false orphans: the parent may exist outside it. Existence is always asked with
> `Sink::lookup` / `Sink::exists`, which are exhaustive (`docs/05` §2).

> This closes a deviation from the original brief, which asked GATE 2 to read "the vault's background
> data" and GATE 4 to "compare B with V". The previous version forbade reading data of V before GATE 5
> (`docs/16` §3, D-7 and D-8). Every read of V goes through the **egress-broker** (`docs/01` §6.3).

---

## GATE 0 — Preconditions

**Goal:** do not start in dangerous conditions.

The following are checked and recorded as audit events:

| # | Assertion | If it fails |
| --- | --- | --- |
| 1 | The data root is **not** under a synced folder (OneDrive) | Does not start |
| 2 | The data volume is encrypted (BitLocker) | Does not start |
| 3 | The firewall rules exist: **full outbound block** for the engine host, CLI, UI and WebView2; the **egress-broker** is the only executable with outbound access, only to the ports declared in the identity (`docs/05` §1.1; normally 443, or the proxy's) (workers are threads inside the host, H-210c) | Does not start |
| 4 | The **Authenticode signature** of the executables is valid and from the expected publisher: the engine host checks the broker, CLI and UI with `WinVerifyTrust` **with no network revocation check** (`WTD_REVOKE_NONE`), plus the pinned publisher thumbprint and the hashes of the release manifest (H-204); the engine host itself is verified by the installer (registered hash) or by WDAC if present (H-132). The report declares that revocation was not checked online | Does not start (except with the `dev_unsigned` profile, see below) |
| 5 | Key `K` unwraps correctly (test with a known vector) | Does not start |
| 6 | The contract of **each identity** is present and its hash recorded, including the pinned Vault API version (`Identity.api_version`, part of `contract_hash`, H-203) | Does not start |
| 7 | No CRUCIBLE process has listening sockets | Does not start |
| 8 | The clock is synchronized (or the fact that it is not is recorded) | Warning |
| 9 | Exclusive `run.lock` obtained: **one active coordinator job per project** (H-178) | Does not start if another run of the project has an active coordinator job |
| 10 | `destination_identity` read and hashed, with the `remote_id` **read from the destination** (in Veeva, the vault of the session) equal to the declared one | Does not start |
| 11 | Crash dumps (Windows Error Reporting) are disabled for CRUCIBLE executables: a dump of the engine host contains PHI | Does not start |
| 12 | **Clipboard history** and its **cloud sync** are disabled by policy (H-149, ⚠️ unverified: exact name of the policy) | Does not start |
| 13 | **No pending system restart** (e.g. from Windows Update) and active hours configured (H-167, ⚠️ unverified: how it is read without privileges) | Pending restart: does not start. No active hours: warning |
| 14 | **Free space** on the data volume ≥ 4 × the estimated size of A: extract, sorted runs of GATE 1, index, profiles and B (H-126) | Does not start |
| 15 | **Release calendar (H-203).** The pinned `Identity.api_version` is still served by each identity, and the vault's release calendar is recorded: whether a Vault General Release (sandbox first, then production) falls before the planned load. The binding calendar check (General Release week and the weekend after) is part of the go/no-go (`docs/22` §9) | Warning |
| 16 | **Migration permission (H-212).** For every object whose plan declares `migration_mode`, the migration user of each identity holds the Vault "Record Migration" permission. **Only with `sink_vault_objects` (H-240)**; with the EDC sinks the assertion is not applicable and the report says so | Does not start |

**With the EDC sinks (H-223, H-226).** Assertion 6 hashes the **CDE of the declared casebook version** of
each identity (`docs/23` §3). Assertions 10 and 15 need a session with the destination: they apply to
`sink_edc_api` (and to `sink_vault_objects`). With `sink_edc_migrator_package` CRUCIBLE does not hold a load
session; the identity of the target study and environment is declared and recorded, and the load operation
that runs the package checks it on its side (⚠️ unverified how, `docs/23` §12).

### GATE 0 scope: project-level and run-level checks (H-178)

GATE 0 is split in two, because PHI must not be read from A before the egress checks have passed, and a
project can have several runs:

| Scope | Assertions | When they run |
| --- | --- | --- |
| **Project-level** | #1–5, 7, 8, 11–14 (including the firewall/egress check, #3) | Before **every** `crucible extract` of the project (and so before the first one, before GATE 1 reads A). Extraction is project-scoped (method `extract.start`, event `EXTRACT_WRITTEN`, H-177; signature in `docs/14` §1) |
| **Run-level** | #6, 9, 10, and the new #15 and #16 | At `run start` (`crucible run new --project <p> --extract <hash> …`, `docs/14` §1) |

- **`run.lock`** means **one active coordinator job per project**. It is not one run per project: a
  project can hold many runs (child runs, runs on a new extract), but only one of them has a coordinator
  job running at a time. The coordinator job is a task inside the engine host (`docs/01` §6, H-174).
- `crucible contract snapshot` takes **the contract only**. The read-only sample of V stays in GATE 2
  (§2.1).

**Why the firewall, and how far it reaches (H-66).** The Windows firewall filters by program, port and
IP, **not by host name**, and Veeva's IPs change. That is why the control is split like this:

- **Firewall (operating system):** every CRUCIBLE executable except the broker has outbound access
  **fully blocked**. This is a control with a receipt. The rules are created **once** by the installer
  (which runs with privileges); CRUCIBLE runs without privileges and only **checks** that they exist
  (`docs/14` §7).
- **Broker (code):** the identity's allow-list of **hosts** (`docs/05` §1.1) is enforced in the broker
  itself, which validates the **TLS certificate name** against it (with optional *pinning*) and records
  each connection. With a corporate proxy, the broker uses `CONNECT` and still validates the certificate
  of the final destination.
- **What is not promised:** counting sockets per process as evidence needs privileges (ETW) that the
  application does not have. Assertion 7 only checks that there are no **listening** sockets, which can
  be seen without privileges.

> **Assertion 4, formerly circular.** The previous version had the binary check its own hash against a
> manifest "that accompanies it": an altered binary skips the check. The second version said "the
> operating system checks it", but Windows does **not** check Authenticode when launching an executable
> unless WDAC or an equivalent policy is in place (H-132, ⚠️ unverified). Now:
>
> - The **engine host** verifies the other executables with `WinVerifyTrust` and the pinned publisher
>   thumbprint.
> - **No online revocation (H-204).** Behind a full outbound block, a CRL/OCSP lookup by `WinVerifyTrust`
>   would time out. The check therefore uses `WTD_REVOKE_NONE` and relies on the pinned publisher
>   thumbprint plus the hashes of the release manifest. The report declares it.
> - The **engine host** is verified by the installer (registered hash) or by WDAC, if the organization
>   uses it. The report says which of the two.
> - **`dev_unsigned`** profile: development builds pass assertion 4 unsigned, but the report is marked
>   "NOT VALID FOR PRODUCTION".
>
> The signed release manifest stays as evidence for the report. Buying the certificate and the signing
> flow are in `docs/14` §7 and `docs/15` (Phase 0).

**Assertions 12 and 13 (H-149, H-167).** The firewall does not stop what the operating system does: the
clipboard history (Win+V) and its sync would take a copied patient value off the machine. And a pending
Windows Update restart would kill an hours-long run or a half-done load. The UI measures (copy only
hashes and addresses, capture exclusion, warning at sign-out, `SetThreadExecutionState`) are in
`docs/10` and `docs/14` §6. For the load window, Windows Update is deferred (`docs/14` §11, H-203).

> Pinned `rust-toolchain.toml` and `Cargo.lock` are checked in **CI**, not at runtime: on a production
> machine there is no source code to check. What is checked at runtime is the binary (assertion 4).

Exit code if a blocking assertion fails: **8**.

---

## GATE 1 — Extract, index and profiles (one read of A, two phases)

**A is read only once**, but GATE 1 has **two phases** (H-126). The `row_ordinal`, the blocks, the
digests per column × block and the `first_row_ordinal` are known only after sorting the whole table by
total key (§1.0.2), so they do not fit in a single pass:

| Phase | What it does | What it writes |
| --- | --- | --- |
| **a. Read** | Reads A (once) and spills **sorted runs** by total key | `C:\CRUCIBLE-data\tmp\<extract>\` — **encrypted** runs (otherwise they are PHI in clear) |
| **b. Merge** | k-way merge of the runs; assigns `row_ordinal` and blocks | **At the same time**: extract, cell index, profiles, digests and pre-classification |

- **If the source engine sorts** (`ORDER BY` in SQL), phase a checks that the output is in the **byte
  order** of `raw_encode`. An `ORDER BY` in SQL Server or Oracle sorts by *collation*, not by bytes: if
  the order is not byte order, it is sorted locally anyway.
- `tmp\` is deleted when GATE 1 ends and is part of `purge` (`docs/14` §4).
- The required disk space is checked in GATE 0 (assertion 14). The SLO of GATE 1 is re-estimated with the
  two phases (`docs/15` §5).
- GATE 1 runs under `crucible extract`, which is **project-scoped** (H-177): an extract belongs to the
  project, and runs are created afterwards on top of it (`run new --extract <hash>`). The project-level
  checks of GATE 0 run first (H-178).

### 1.0 Source declaration and immutable extract

#### 1.0.1 What the user declares (never guessed, D12)

| Declaration | For which sources | Example |
| --- | --- | --- |
| Encoding | Text (CSV, old Excel, SQL `CHAR` columns) | `windows-1252` |
| Time zone | All | `Europe/Madrid` |
| CSV dialect | CSV | separator `;`, quotes `"`, escape `""`, header yes, line ending `CRLF` |
| Sheets and range | Excel | `Hoja1!A1:AZ*`; one sheet = one object |
| Date system | Excel | `1900` (with the non-existent day 1900-02-29) or `1904` |
| Isolation | SQL | `SNAPSHOT` / `REPEATABLE READ` in a single read transaction |
| Sort key | Optional | `DM: [USUBJID]` |
| Connector and type mapping | All | `odbc-sqlserver`: table source type → RAW type (`docs/02` §A.3.1); for a legacy-EDC package, the source adapter (§1.8) |
| Source profile (H-224) | Legacy-EDC packages | `generic_odm` (XP-301): adapter + default rulepack + mapping template (§1.8) |
| Source freeze | All | `source_freeze_ref`: who declared the freeze, when, and the reference (change ticket, e-mail) (§1.0.3, H-187) |

- **SQL:** the whole extraction happens inside **one read-only transaction** with snapshot isolation. If
  the engine does not support it, this is recorded as a risk in the extract manifest.
- **Excel:** dates are captured as a **serial number** in the RAW layer. Converting them is a plan
  operation (`parse_date(excel_serial_1900)`), which knows the 1900 bug.
- **A is read only once, read-only.** Everything else reads the extract.
- **GATE 1 is not resumable (H-115).** If the snapshot transaction is cut, a new read of A is another
  snapshot. A cut in GATE 1 **discards the partial extract** (and its `tmp\`), records `EXTRACT_ABORTED`
  and forces a **full re-extraction**, with a new `extract_hash`. Re-extracting in the middle of a
  project, with runs already done, follows `docs/22` §4: it is a new `crucible extract` of the project
  with `--previous <extract_hash>` (there is no separate `reextract` verb, H-177; signature in `docs/14`
  §1).

#### 1.0.2 Total order and `row_ordinal` (H-05)

The extract is materialized as local Parquet (encrypted, `docs/14` §4) **sorted by total key** (the order
is produced by the merge of phase b):

1. **Key declared** by the user, if it exists and is unique.
2. If there is no key or it is not unique: the **canonical RAW bytes** of the whole row (`raw_encode` of
   each cell, in column order), compared in byte order.
3. **Tie** (rows identical byte for byte): broken by `read_seq`, the physical order in which the engine
   delivered the rows, which is recorded. Each group of exact duplicates produces a `DUPLICATE_ROW`
   defect so that a human decides whether they are real duplicates or legitimate repeated records.

> **The extract is the keystone.** Because A is materialized once, the `row_ordinal` inside the extract
> is **stable forever**. That solves three problems at once: partitioning without a primary key,
> resumption, and late correction.

#### 1.0.3 Source freeze and source fingerprint (H-187)

Nothing else would detect that legacy A changed between the extract and the load.

- The extract manifest records the declared freeze **`source_freeze_ref`** (who, when, reference). It is
  a declaration by a person, not something CRUCIBLE can enforce on A.
- At extraction, GATE 1 also records a cheap **source fingerprint**: row counts per table and, where the
  source allows it, a maximum update stamp or a checksum query.
- GATE 5.1 re-takes the fingerprint through the read-only method `source.fingerprint` (event
  `SOURCE_FINGERPRINT_CHECKED`) and compares it with the one in the extract manifest. A mismatch stops the
  load with `EXTRACT_MISMATCH` and points to a new extract plus a delta run (`--scope delta`, §5.4;
  `docs/22` §4).

### 1.1 Blocks — by rows only (H-06)

- Partition into blocks of **exactly `rows_per_block` rows** (1 M by default), fixed per extract and
  recorded in its manifest. The last block may be shorter.
- **There is no cut by bytes.** A cut by compressed size would make the blocks depend on the version of
  the Parquet writer and would break `block = (row − 1) div rows_per_block` (`docs/02` §B.2). If a block
  exceeds `max_bytes_per_block`, a **warning** is emitted recommending a lower `rows_per_block` in the
  next extract.
- `block_id` = `<object>/b` + base-36 (`docs/02` §B.3).
- **Encryption per row group (H-200).** Each encrypted Parquet file (extract, B, held) is written as
  **one age stream per Parquet row group**, indexed in a sidecar (the row-group index of
  `crucible.parquet_layout.v1`, `docs/20` §10). A reader decrypts only the row groups it needs, never the
  whole file into memory (1 M rows × 50 text columns can exceed 1 GB per block). Admission control counts
  file bytes (`docs/14` §4.2).

### 1.2 Cell address

`CellAddr { object, row, col }`, a pure function, **without block** (`docs/02` §B.1).

- The row is the one of the **sorted extract** (§1.0.2), not the one of the original file. For Excel and
  CSV the **physical position** is also stored (`read_seq` and, in Excel, the original cell `Hoja1!C2`),
  which the Inspector shows alongside. Without that, `DM!C2` and cell C2 of the file would be
  confused (H-89). For an ODM source the physical position is the element path in `odm.xml` (§1.8).

### 1.3 Cell index

Per block, in Parquet:

| Field | Content |
| --- | --- |
| `row_ordinal` | Row index |
| `col_ordinal` | Column index |
| `raw_kind` | One of the 9 classes of `docs/03` §3 |
| `byte_len` | Length in bytes of the RAW value |

**No digest per cell.** An index is an *address*, not a hash. 8 bytes of digest at 10⁹ cells would give
a ~2.7 % probability of some collision.

### 1.4 Aggregate digests

- Per **column × block**, over the **RAW** layer, always **keyed** (`docs/02` §A.6).
- Per-row digests are computed **in a sidecar during GATE 3** (where the row is in memory) and **only
  those of failing blocks are kept**.

### 1.5 Profiling in the merge (phase b)

Per column: `n`, `n_null`, `null_rate`, lattice of RAW types, `min`/`max`, length distribution, character
classes, shape signature, token profile, quantiles and an **exact table of distinct values**.

> **Extremes and quantiles are PHI (H-59).** The `min` of a birth date is a patient's date. That is why
> the full profile lives in `profile/`, **encrypted**, and the manifests (which are not encrypted, are
> exported and are never deleted) carry only **counts and digests**, never values (`docs/20` §3).

#### 1.5.1 Exact table of distinct values (H-07)

Exact coverage (§8) needs **every distinct value with its count**, also in high-cardinality columns.
There is no cap that truncates it:

- Per column, `(raw_digest_of_value, count, first_row_ordinal)` is emitted.
- In memory up to `profile_mem_bytes`; above that it **spills to disk** (in `tmp\`, encrypted) in runs
  sorted by digest and is merged at the end (external sort). It is exact and its memory is bounded.
- The clear value of each distinct value is **not** stored in the profile (it would be PHI). It is
  recovered from the extract by `first_row_ordinal` when GATE 2 applies the rulepack.
- To avoid applying the rulepack 10⁸ times on a free-text column, a rule can be declared
  **`shape_total = true`** (its result depends only on the shape signature; e.g. "free text → TEXT").
  Only those rules are evaluated per shape; the rest, per distinct value.

### 1.6 Pre-classification (these are not tranches)

GATE 1 has no plan yet, so it **does not form tranches** (H-08). What it does is a per-row
**pre-classification** (`docs/03` §6.1: shape recognized, ambiguous, unknown, empty) used to **estimate**
the work of GATE 2 in the Explorer. Profiles T1–T6 are assigned in the dry run of GATE 2 and GATE 3
re-verifies them (§3.1, H-111).

### 1.7 Output

Extract manifest (declared source, `source_freeze_ref` and source fingerprint (H-187), `rows_per_block`,
Unicode version, `extract_hash`) + Merkle root + index + profiles + pre-classification + totality
invariants. For a legacy-EDC package, also the source profile and the hash of every package file (§1.8)
and the legacy audit archive with its counts (§1.9).

### 1.8 Source adapters and source profiles (H-224)

A legacy-EDC study arrives as a **source package**, not as a database. GATE 1 ingests it through a
**source adapter**, chosen by the project's **source profile** (`docs/03` §14.2; library in `docs/24` §4):

| Adapter | Input | What GATE 1 sees |
| --- | --- | --- |
| **CDISC ODM 1.3.2** | `odm.xml` ClinicalData: `SubjectData` › `StudyEventData` › `FormData` › `ItemGroupData` › `ItemData`, plus `AuditRecord`, `Signature`, `Annotation` and vendor query extensions | One source dataset per item group definition. Each row carries its structural columns from the ODM context (site, subject, study event and its repeat key, form and its repeat key, item group repeat key). Audit records, signatures, annotations and queries go to the archive and side streams of §1.9, not to the data datasets |
| **SAS** | XPT v5/v8 or `sas7bdat`, one file per dataset | One source dataset per file. SAS dates and datetimes are captured as their **numeric serial** in the RAW layer, like Excel serials (§1.0.1); converting them is a declared plan operation |
| **CSV** | Export files | One source dataset per file, with the CSV declaration of §1.0.1 |

- **The profile bundles** the adapter, a default rulepack (`docs/13`) and a mapping template (§2.17,
  H-227). Profiles: `rave`, `inform`, `generic_odm`, `generic_csv`. The export layouts of `rave` and
  `inform` are ⚠️ unverified (no access): they are **configuration** of the profile, never hard-coded.
- **One read of A still holds.** Every package file is hashed into the extract manifest; the ODM file is
  streamed once. When the same data exists in two files of the package (for example an XPT dataset and the
  same item group in `odm.xml`), the profile declares which file supplies the source dataset; the other is
  not read as data.
- **Queries file.** A package `queries.csv` (as in the `testdata/` packages, `docs/25` §6) is read as a
  side stream of §1.9.
- **XP-301** uses `generic_odm` + SAS datasets: source datasets `DM`, `SV`, `VS`, `LB`, `LBLOC`, `AE`, `CM`
  (row counts in `docs/10` §0.3).

### 1.9 Legacy audit trail, signatures and queries (H-228)

The legacy audit trail is **captured into the archive** in the same single read of A:

- **Audit archive.** GATE 1 writes **`crucible.audit_archive.v1`** (`docs/20` §11): the legacy
  `AuditRecord`s as ODM 1.3.2, plus a **join key index** from each source record ID to its structural key
  (H-225). The Vault identity of each record is added to the index after the load (§5.12), so audit trail
  and data can be re-joined at any time. Event `AUDIT_ARCHIVED`. It is encrypted (it is PHI) and its hash
  enters the extract manifest. It is a **certified dynamic archive** in the sense of the EMA guideline
  §6.10 and §6.12 (`docs/23` §6, §11).
- **It is not replayed into Vault.** The public documentation says the pre-migration audit trail is not
  migrated; CRUCIBLE does not try to.
- **Queries** (ODM vendor extensions or `queries.csv`) become a side stream that GATE 2 maps to the target's
  public query rules (§2.17); what cannot be carried is `QUERY_NOT_TRANSFERABLE` and goes to the loss
  register (§4.5.1).
- **Signatures, freeze, lock, SDV and DMR** become an **attribute** stream, carried as attributes at load
  time (`docs/23` §6). The original signer and date stay in the archive and in the evidence.
- The extract manifest carries **counts only** (audit records, queries, signatures per dataset), never
  values. XP-301 archives 2,904,118 audit records and 9,870 legacy queries (`docs/10` §0.3).

---

## GATE 2 — Evaluation → **SIGN-OFF 1**

**Goal:** propose the mapping and the transformations, with evidence, and obtain approval.

**Hard rule:** never map by name. **Weight of the name in the score = 0.**

### 2.0 Freeze and address

Hash of: schema of A · contract of each identity (restricted to what the plan uses, `docs/05` §1.0) ·
sample of V · `v_lookup/` (§2.7) · rulepack · config. For the EDC target the contract is the **CDE of the
declared casebook version** (`contract_hash` over the canonical CDE, H-226), and the hash of the **mapping
template version** used (H-227) also enters.

### 2.1 Destination profile (H-15)

Mapping "by context" needs something to compare with. The profile of each destination field is built
from these sources, **in this order**, declaring which ones were used:

1. **Contract:** type, length, required, read-only, allowed values, reference, case, uniqueness,
   decimals, time zone. For the EDC target, the **item definition** in the CDE: data type, length,
   precision, codelist (by **code**), unit codelist, required, and its place in the hierarchy (form, item
   group, repeating or not) (H-226, `docs/23` §3–§4).
2. **Sample of V (read-only):** if V already has records of the object (for EDC: casebooks already in the
   study, such as the pre-loaded casebooks of V_vault, `docs/25` §2), they are profiled as if they
   were a column of A (shapes, distribution, value set). Deterministic: `ORDER BY` total key + cursor, up
   to `v_sample_rows` per object (`docs/09` §5.1), read from **`identity_prod`** (the one that will
   receive the data). The sample is stored **encrypted** and its hash enters the plan. **It only
   profiles**: it never decides whether a parent exists (that is `Sink::lookup`, §2.7). The sample is
   taken here, not by `contract snapshot`, which takes the contract only (H-178).
3. **Allowed values** (picklists).
4. **Domain class** declared in the contract or in the rulepack (`birth_date`, `weight_kg`, …).
5. **Imported mapping specification** (optional, §2.15): a CSV from an analyst that says "this column goes
   to that field". It does not score: it enters as a batch override with
   `reason_code = MAPPING_SPEC_IMPORTED`, and each imported row is reviewed at sign-off.
6. **Mapping template** (EDC target, H-227): the approved template of the source profile and form set
   proposes the mapping **before** any scoring (§2.17).

If V is empty and the field has no picklist, the **value** component cannot be computed: the weights of
the available components are **renormalized** to 10 000 (§2.5), and the report says so.

### 2.2 Object-level mapping (H-17)

- Which table of A feeds which destination object, by **cardinality, keys and inclusion dependencies**
  (containment of the values of an FK of A in the candidate key of another table of A, or in the sample
  of V) — never by names.
- The destination graph is read from the contract, **never hard-coded**.
- Three forms, all declared in the plan:

| Form | Meaning | Example |
| --- | --- | --- |
| `table→object` | 1 table → 1 object (EDC: 1 source dataset → 1 form) | `DM` → form `DM` (XP-301) |
| `object_split` | 1 table → N objects (each row produces one record in each) | illustrative, not in XP-301: a legacy wide dataset `VSDM` → forms `DM` + `VS` |
| `object_union` | N tables → 1 object (with aligned columns and a constant that identifies the source) | `LB` (central-lab transfer) ∪ `LBLOC` (local-lab CRF) → form `LB` (XP-301) |

- **With `object_union` the source object is part of the identity (H-54).** Each united table declares a
  `union_tag` (by default, its name). It enters the idempotency key (§5.3), the path of the B files and
  the tranche id (`docs/06` §1), and the identity of the B row (`docs/02` §B.5). Without it, `LB` and
  `LBLOC` rows with the same key (subject `XP301-029-0122`, Week 12, test `HGB`) would produce the same
  record and the same file `LB/b0/T1`. In the casebook model the two rows become **two occurrences** of
  the repeating item group, with `item_group_seq` derived deterministically (§2.17, H-225).
- If the same real record appears in both tables (overlapping history), it is **not** deduplicated
  silently: the plan declares `union_dedupe = { by: <key>, prefer: <union_tag> }` and the discarded rows
  are rejected with reason `DUPLICATE_ROW`.

- **Assignment is hierarchical:** first table→object; then, for **each (table, object) pair**, an
  **independent** assignment problem of columns→fields.
- **Who proposes each form (H-118).** A 1:1 assignment cannot produce `LB ∪ LBLOC`, so (for the EDC
  target the mapping template proposes first, §2.17; what follows applies to what the template does not
  cover):
  - **`table→object` is automatic:** each (table, object) pair is scored by cardinality, keys and
    inclusion dependencies, and solved with the same **canonical assignment** of §2.6 (optimum,
    successive fixing by table order, tie-break by object name in byte order).
  - **`object_union` and `object_split` are a manual proposal by the Operator** (`PLAN_PROPOSE`), with the
    inclusion evidence in view, and are signed off like any mapping.
- With `object_union`, **each source table declares its own `natural_key`** (`docs/20` §2, H-124).

### 2.3 Atomic decomposition

Composite shapes are expanded **before** assigning:

- `120/80` → systolic / diastolic
- `Apellido, Nombre` (surname, given name) → two fields
- `1987-03-14T10:00+01:00` → date + time + zone
- `7.2 mmol/L` → value + unit

`concat` is declared by hand in v1 (automatic detection of complementarity is heuristic).

### 2.4 Fingerprints, sentinels and ambiguity

- Ordered rulepack, first match per value. **Ambiguities are reported**, never guessed:
  `03/04/1987` → `[dmy 0.62 · mdy 0.38]`.
- A column with **mixed formats** gets `parse_date` with an **ordered list** of rules
  (`["date-iso", "date-dmy"]`); exact semantics in `docs/21` §4.
- This is where the **approved sentinel list** (`docs/13` §4) is applied: it computes which RAW values
  will be `SENTINEL` in the interpreted layer.

### 2.5 Scoring (integers in basis points, H-18)

```text
S(a,v) = G(a,v) · ( Σ wₖ · sₖ(a,v) ) div 10 000          sₖ, wₖ, S ∈ [0, 10 000], integers
```

- `div` is **integer division rounding down**. The whole computation is integer.
- If a component cannot be computed (§2.1), its weight is shared among the others in proportion to their
  weights, with the same integer division; the remainder of the division goes to the component with the
  largest weight.

Hard gates `G` (0/1, applied first):

| Gate | Rule |
| --- | --- |
| type | conversion forbidden in the type matrix (`docs/05` §5) |
| required | V required and `null_rate(a)` > `max_null_rate_required` |
| claimed | field already fixed by an approved override |
| not-splittable | `v` does not admit split and `a` needs it |
| read-only | `v` is read-only |

Components (integer weights that add up to 10 000):

| Component | Weight |
| --- | --- |
| value (containment / Jaccard against the sample of V or picklist) | 3 500 |
| domain (fingerprint class) | 2 000 |
| type | 1 500 |
| pattern | 1 000 |
| distribution | 1 000 |
| cardinality | 500 |
| nulls | 500 |
| **name** | **0** |

### 2.6 Assignment

- **Jonker–Volgenant** over integers, with the matrix **padded to square** with dummy nodes: a column
  assigned to a dummy stays "without destination" and a field assigned to a dummy stays "without source".
  The cost of a dummy is `S_min_assign` (config): below that score, not assigning is better than
  assigning badly.
- **Canonical assignment (H-83).** A tie-break order on *pairs* is not enough: if there are two optimal
  assignments with the same sum, two implementations of Jonker–Volgenant can return either one. The
  canonical solution is defined like this:
  1. The optimum `S*` (maximum sum) is computed.
  2. The columns of A are walked by ascending `col_ordinal`. For each one, its candidate fields are tried
     in order (`S` desc → field name in byte order); the first one with which the remaining problem can
     still reach `S*` is **fixed**.
  3. The result is unique by construction. It costs `O(c)` solutions of a `c × c` problem, with `c` in the
     order of hundreds per table–object pair.

  The engine and `verifier-py` implement this identically, and there is a test vector with a tie.
- Margin: `S_best − S_second`, in **basis points** (also in the UI). Margin < `τ_auto` → `NEEDS_REVIEW`.
- **The name as a hint, not as a score (H-16).** With several columns of the same type and shape (birth
  date, visit date, consent date), the context can tie. The UI shows the name of the column of A and of
  the destination field side by side, so that the human resolves the tie at a glance; the engine does not
  use it.

### 2.7 References between objects (`resolve_ref`, H-03, H-58)

A destination `Reference` field is not filled with a value of A: it is filled with **the parent record**.
In the casebook model the references are the **hierarchy** itself: a form belongs to an event of a
subject of a site (H-225). Exact semantics in `docs/21` §16. In short:

1. **B stores the parent's key, never an id of V.** The value has INTERP kind `REFERENCE`
   (`parent_object`, `match_field`, key value). That way B is not tied to an identity: the ids of a
   sandbox are not those of production. For the EDC target the parent's key is its **structural key**
   (§2.17).
2. **`match = in_b`:** the FK of A (`LBLOC.EVENTOID` of subject `XP301-029-0122`, Week 12; H-254) is compared by
   **comparison form** (`docs/02` §A.9) with the parent's natural key in B (the event built from `SV`,
   H-195). If it exists, the load references it by its **idempotency key** (EDC: by its structural key).
3. **`match = in_v`:** the parent already exists in V (study, sites). It is looked up with
   **`Sink::lookup`**, which is exhaustive (not a sample), by a **declared unique field** of the parent
   (`match_field`, e.g. `name__v` or a site number; for EDC, the site number or an existing casebook's
   subject number). `in_v` is checked in GATE 2 against `identity_prod`
   and is **resolved again per identity** in GATE 4.5 (against the rehearsal one) and in GATE 5 (against
   the production one).
   - **Frozen lookup (H-103).** GATE 3 has no network, and Auditor 2 and `verifier-py` have to reproduce
     the result. That is why GATE 2 freezes the lookup in `v_lookup/<object>/<field>.parquet.age`
     (comparison form → number of matches), encrypted and with its hash in the plan's `inputs`. GATE 3
     and both auditors **read that artifact**, never V.
   - **Live re-verification.** GATE 4 (§4.6), GATE 4.5 and GATE 5 ask V again. If the result no longer
     matches `v_lookup/` (the parent was deleted, or now there are two), the row does **not** change
     profile: it is held with `load_hold = REF_UNRESOLVED_IN_V`.
3b. **`match = b_then_v` (H-121):** looked up first in B, as `in_b`. Only if there is no parent in B is it
   looked up in V by `match_field`, as `in_v` (and therefore in `v_lookup/`). It serves when part of the
   parents comes in the extract and part is already in V (new sites and old sites). If it appears in
   neither → `ORPHAN_REFERENCE`.
4. **Id resolution at load:** the batch references the parent by a unique field, written as
   `<field>.<unique field of the parent>` (with `sink_vault_objects`, e.g. `subject__v.external_id__v`,
   write-only; it fails if more than one record matches), so no id is needed (H-214, which applies only to
   `sink_vault_objects`, H-240). The EDC sinks address the parent by its structural key (site number,
   subject number, event and sequences), never by a Vault id (`docs/23` §5). CRUCIBLE never stores Vault record ids
   across identities: record ids differ between sandbox and production. **Exception, raw objects
   (H-213):** Vault requires the parent reference by `id`; the broker resolves it per identity from
   `v_lookup/` and `load/keymap/<identity>/`.
5. **No parent** → `ORPHAN_REFERENCE`, T5. **More than one parent** in V → `KEY_CONFLICT`, T5. For the EDC
   target, a record that cannot be placed in the **full** hierarchy is **`HIERARCHY_INCOMPLETE`**, T5
   (H-225): the vendor loader silently drops partial hierarchies, so CRUCIBLE catches them first. XP-301:
   the 37 `LBLOC` rows whose visit does not exist in `SV` (`docs/10` §0.3).

**Cascade (H-58e, H-183).** If the parent row in B ends up rejected or quarantined, its children are
**not** loaded as orphans, and they do **not** ask for a decision of their own: when profiles are assigned
(§2.10, §3.1) they **inherit** the parent's disposition automatically, with a pointer to the parent:

| Parent | Child |
| --- | --- |
| `rejected` | `rejected`, `reason_code = PARENT_REJECTED` |
| `quarantined` | `quarantined`, `reason_code = PARENT_QUARANTINED` |
| `pending_decision` | Waits for the parent's decision and then inherits it; it needs no decision of its own |

- Inherited rows **do not count** toward `manual_review_count` (§8.3). Without this, one quarantined
  XP-301 subject whose 11 events all occurred (11 `SV` rows, 11 `VS` rows and 11 × 18 = 198 `LB` rows)
  would put at least 11 + 11 + 198 = 220 rows in `pending_decision` and trip
  `max_manual_review_records`.
- Sign-off 2 lists the inherited rows **grouped by parent** (§4.5.1).
- If the **destination** rejects the parent in GATE 5, the children are held with
  `load_hold = PARENT_NOT_LOADED` (`docs/03` §6.2) and are not sent. XP-301: 6 `VS` forms rejected by the
  destination hold 23 dependent `LB` item groups (`docs/10` §0.3).

**The cascade imposes an order (H-104).** A child's profile depends on its parent's disposition. That is
why profiles are assigned in **topological order of objects**: a child object is not assigned until all
the blocks of its parents are assigned (`docs/06` §5). And the `exec_hash` of the child tranche includes
the digest of the dispositions of the parents it references (§3.6): a decision or an intervention on a
parent re-queues the tranches of its children.

`resolve_ref` also adds an ordering dependency at load time: the parent is loaded first (§5.2).

### 2.8 Plan self-consistency (hard failure at compile time)

- Two columns to the same field without `concat` → error.
- A `split` whose part is mapped elsewhere → error.
- A required field without a mapping or a `constant` → error.
- A read-only field with a mapping → error.
- A `resolve_ref` whose parent object does not exist in the contract, or with `in_v` without a unique
  `match_field` → error.
- A `value_set_extension` without approval (`APPROVE_EXTENSION`, §2.14) → error.
- A **reference cycle** between objects whose load mode is not `upsert` → error (§5.2, H-120).
- A `Formula`, `Lookup`, `System` or `server_managed` field with a mapping → error (`docs/05` §1.2).
- A field required **in the initial lifecycle state** or **in the assigned object type**, without a
  mapping → error.
- An object with several object types without a type assignment → warning (the `default` is used, and
  the report declares it).
- A combination of **dependent picklists** impossible according to the contract's dependencies → error.
- A picklist value mapped by **label** instead of by name, or to an inactive value → error.
- A value that can reach the end of the plan as `SENTINEL`, or as `EMPTY` towards a field that does not
  distinguish empty from null, without the conversion declared → error (`docs/21` §2).
- A field whose destination has **less precision** than B (numbers with more than 15 significant digits,
  instants with nanoseconds) without a declared `cast` → error.
- **An object whose declared `idempotency_field` is missing from the contract snapshot, is not unique, or
  is longer than 255 characters → error (H-214).** The contract snapshot verifies it per object; nothing
  assumes that `external_id__v` exists (`docs/05` §1).
- A mapping in `deferred` → the plan compiles, but **cannot be signed off**.
- **EDC target (H-226, H-249).** A mapping to a **form, item group, item or codelist code that does not
  exist in the CDE** of the declared casebook version → error. A plan never adds forms, items or codelist
  values: there is no "new item" operation in the plan. A new item exists only through an approved and
  applied **design change** (`docs/23` §3.4), after which it is in the CDE of the new casebook version and
  the plan maps to it like any other item.
- **EDC target (H-249).** A source column or dataset with **no target item** (`NO_TARGET_ITEM`) and no
  source outcome (`docs/03` §2.3) → the plan compiles but **cannot be signed off**. Its outcome is
  `NO_INFORMATION` (column `dropped` with its triage class and proof), `NEW_ITEM` (column `deferred` until
  the design change is applied: sign-off 1 waits for the re-baseline) or `SPONSOR_DECLINED` (column
  `dropped`, rows of a whole dataset `ARCHIVED_ONLY`) (§2.17.5, `docs/03` §6.3).
- **EDC target (H-225).** A form mapping whose structural key `(site, subject, event_group,
  event_group_seq, event, form, form_seq, item_group, item_group_seq, item)` is not fully determined by
  the plan (a missing component, or a sequence without a declared derivation) → error.
- **EDC target (H-226).** A value that cannot reach the format of its item type (codelist **code**, not
  label; unit as value + unit code; date `yyyy-MM-dd` with `UN` for unknown parts; DateTime `…Z`; Time
  `HH:mm`; checkbox `true`/`false`; precision and length from the design) without a declared operation →
  error (`docs/23` §4).

### 2.9 Contract verification (before transforming)

Lengths, required, value sets, decimals and time zone, on the **compiled plan**. It fails cheaply, before
touching data.

It is validated against the **contract plus the approved extensions** (`APPROVE_EXTENSION`, §2.14), even
if the destination owner has not yet applied them in V (H-117). An approved but unapplied extension does
not break the plan; what is not allowed is rehearsing or loading without it (§4.5, §5.1).

### 2.10 Exact coverage, dry run and `manual_review_count` (H-11, H-57)

See §8. GATE 2 runs the compiled plan in **count mode over the whole extract** (full dry run: it
transforms in memory, it does not write B) and obtains the **predicted** `manual_review_count` per row
(single definition in §8.3). **If it exceeds `max_manual_review_records`, GATE 2 does not pass.**

The dry run leaves two artifacts that are reused:

- **The T1–T6 profile assignment** of each row, in `tranches/assign/` (H-111). It is computed in
  topological order of objects (§2.7, cascade). It is what lets the tranches exist in `PLANNED` before
  transforming (`docs/06` §4); GATE 3 re-verifies it (§3.1).
- **A per-row bitmap** with `(category, pattern_id)` of each row that falls in one of the four categories
  of §8.3 (H-113). A new policy **recomputes only the rows of its pattern**: deciding 120 policies does not
  cost 120 dry runs. The prediction is **verified in full once**, with a whole dry run, before sign-off 1
  is signed (or before the amendment is applied, §8.3).

> The previous version derived it from distinct-value tables per column, which only give **cells**: two
> bad cells in one row counted twice, and orphans require crossing tables. The distinct-value tables are
> still used for **coverage** per cell (§8.2), which is cheap; the count of **records** needs the full
> pass. It costs like a GATE 3 without writing, and it is what makes "predicted = observed" a legitimate
> comparison.

### 2.11 Closed vocabulary of operations (SINGLE LIST)

This is the only list. Any other document cites it, it does not copy it.

| # | Operation | Input → output | Reversible | What it can lose |
| --- | --- | --- | --- | --- |
| 1 | `identity` | X → X | Yes | Nothing |
| 2 | `trim` | text → text | No | Edge whitespace (in shadow) |
| 3 | `cast` | type → type (matrix `docs/05` §5) | Depends on pair | Precision if it reduces scale (declared) |
| 4 | `parse_date` | text/serial → DATE | Yes, with format | Nothing if the format is total |
| 5 | `parse_timestamp` | text → INSTANT | Yes, with format | Nothing if zone declared |
| 6 | `normalize_case` | text → text | No | Original case |
| 7 | `map_enum` | value → picklist value | Yes if bijective | Collapsed synonyms |
| 8 | `null_map` | sentinel → NULL/SENTINEL | No | Which sentinel it was (in shadow) |
| 9 | `regex_extract` | text → text | No | What was not captured |
| 10 | `split` | 1 column → N fields | Yes | Separator |
| 11 | `concat` | N columns → 1 field | Yes with separator | Nothing |
| 12 | `normalize_unit` | (value, unit) → value in canonical unit | Yes | Original unit (in shadow); declared rounding |
| 13 | `to_json` | N columns → JSON | Yes | Nothing |
| 14 | `coalesce` | N columns → 1 | No | Which one supplied the value (in shadow) |
| 15 | `constant` | — → fixed value | — | — (origin `CONST:<mapping_id>`, derived from the plan) |
| 16 | `resolve_ref` | FK → parent id (§2.7) | Yes via keymap | Nothing |
| 17 | `explode` | 1 row → N rows of B (multiplexed) | Yes | Nothing (`SPLIT:<addr>:<i>`) |

- Each operation declares its **reversibility** and what it loses. A lossy op without a declaration does
  not compile (P1, §8.4).
- `explode` is the only one that changes the number of rows, and it is applied **at the end** of the batch
  (`docs/01` §7.1).
- **Round-5 parameters, not new operations (H-224, H-226).** `cast` takes `hyphens` (`keep` ·
  `to_hyphen_minus`, `docs/21` §3); `parse_date` takes `partial` (`error` · `un`, `docs/21` §4.1) and the
  rule `sas_date_1960` (`docs/21` §4); `parse_timestamp` takes the rule `sas_datetime_1960` (`docs/21` §5).
- **`assign_sequence` is not an 18th operation (H-225).** It is a **structural derivation** declared in the
  plan per (source dataset, form) pair, which numbers repeating event groups, forms and item groups
  deterministically (`docs/21` §0.6; §2.17.3). This table stays the single list of **value** operations.

### 2.12 Dispositions, overrides, re-resolution

- Dispositions per column: `docs/03` §2.
- Overrides are **append-only**, with `evidence_hash`: if the data changes, the override becomes stale.
- Re-resolution with the approved overrides fixed as gates.

### 2.13 Auto-approval

A mapping is **auto-approved** (`AUTO_APPROVED`, and recorded as such) if it meets all four:

1. margin ≥ `τ_auto` (in basis points)
2. no hard gate vetoed
3. expected conformance ≥ threshold
4. no declared ambiguity (ambiguity census, `docs/08` §6)

In a clean migration, the `NEEDS_REVIEW` queue can have **zero items**.

### 2.14 `value_set_extension` and contract re-baseline (H-13, H-71)

> **EDC target (H-249).** For the EDC sinks this section's `value_set_extension` is **replaced** by a
> codelist extension proposed as a **design change** (`docs/23` §3.3–§3.4, `docs/20` §11.7). The
> re-baseline steps 3–4 below apply unchanged to the new casebook version that an applied design change
> produces. `value_set_extension` and `APPROVE_EXTENSION` remain for the generic and Vault objects sinks.

If A has a value that does not exist in the destination's set, **it is not a load row: it is a
configuration change** of the destination, with its own change control and approval by the destination
owner.

Because the contract hash enters the sign-off, extending a picklist **changes the contract**. The flow is:

1. The plan lists the extensions needed, with their values and impact.
1b. **Approval (H-117).** Each extension is approved with the `APPROVE_EXTENSION` capability (Supervisor),
   which requires the **reference to the destination's change control** and produces the event
   `EXTENSION_APPROVED`. From then on the plan compiles (§2.8) and §2.9 validates against the contract
   plus the approved extensions.
2. The destination owner applies them in V (outside CRUCIBLE), **in both identities**: GATE 4.5 requires
   the contract of `identity_test` to contain them already (§4.5). **CRUCIBLE never applies them (H-217).**
   Value-set extensions and reference data are applied by the destination owner, in Veeva as a VPK package
   under change control; picklist values are sent by **name**, case-sensitive. The Vault Compare /
   Package Component Comparison XLSX may be attached as an `external_signoff` showing that the sandbox
   configuration equals production; the contract diff below stays the engine's own check.
3. `crucible contract rebaseline` reads the new contract of each identity and computes the **diff** against
   the approved one, **only on what the plan uses** (`docs/05` §1.0). The diff is classified:
   - **The approved extensions:** expected.
   - **Other changes that affect no mapping** (a new non-required field, a label): shown, and they can be
     accepted.
   - **Changes that affect a mapping** (type, length, required, picklist values used): they force the plan
     to be recompiled, and the new plan goes through a **sign-off 1 of the diff**.
4. The diff is signed (capability `CONTRACT_REBASELINE`) and the new contract hash replaces the previous
   one in the sign-off, with event `CONTRACT_REBASELINED` (`REBASELINED` is the tranche one, §3.2.6).

> Before, the re-baseline only admitted a diff **exactly** equal to the extensions. In a live vault (Veeva
> releases, other administrators) any unrelated change would have stopped it with no way out.

If the extensions are resolved **before** sign-off 1, there is no re-baseline: the contract already
arrives extended.

> **EDC target (H-226, H-249).** A source value with no code in the item's codelist is
> `CODELIST_CODE_UNKNOWN`. CRUCIBLE never extends the design by itself. The ways out are: a signed policy
> that maps the value to an **existing** code with the same meaning (`map_enum`, for example a label → its
> code); or a **codelist extension** proposed as a design change (`kind = codelist_extension`, `docs/20`
> §11.7), reviewed one by one, applied by the design sink as a new casebook version (`DESIGN_CHANGE_APPLIED`)
> and followed by the re-baseline above; or, only if the sponsor declines it, `SPONSOR_DECLINED` in the
> register. The value is never dropped by a CRUCIBLE role. `value_set_extension` is not used with the EDC
> sinks.

### 2.15 Importing a mapping specification

`crucible plan import-spec <file.csv>`: columns `source_object, column, target_object, field, ops`. Each
row becomes a `REPLACE_TARGET` override with `MAPPING_SPEC_IMPORTED`. It serves to reuse the work of an
analyst or of an earlier migration. It does not replace the sign-off: each imported row appears in the
review queue. For the EDC target, `target_object` is the form and `field` is the item (with its item
group); reuse across studies goes through mapping templates (§2.17, H-227), not through repeated imports.

### 2.16 **Human sign-off 1**

The plan is immutable; approving produces a new artifact. "Sign-off 1" screen (`docs/10`). A policy
amendment does not need its own sign-off: it is applied mechanically and shown item by item at sign-off 2
(§8.3, H-210b).

- **No date column can be signed off without confirming its format** (20 real examples, stratified sample
  of §8.5).
- It cannot be signed off with `DEFERRED` mappings.
- **Confirmations are events, not checkboxes (H-74).** Each confirmation produces an
  `EVIDENCE_ACKNOWLEDGED` event with the item and the hash of what was shown. `approve.gate2` (UI **or**
  CLI) checks in the engine that all the required ones exist for that plan; if one is missing, it rejects
  with code 2. Before, they existed only in the UI, and the CLI signed without them.
- **Migration mode per object (H-212).** Sign-off 1 shows, per object, the declared `migration_mode`
  (`ObjectCapabilities`, `docs/05` §1; in Veeva, Record Migration Mode: it bypasses validation except
  type, length and uniqueness, allows any lifecycle state, skips entry actions and the status cascade, and
  lets legacy authorship and dates map to `created_by__v`, `created_date__v`, `modified_by__v`,
  `modified_date__v`). The **`no_triggers`** flag is separate, **off by default**, and is approved
  explicitly at sign-off 1 (Vault warns of unexpected consequences). The post-load tasks that migration
  mode implies are listed here too (§5.9). **Only with `sink_vault_objects` (H-240).** With
  `sink_edc_migrator_package`, rule deactivation and reactivation during load belong to the vendor's
  Migrator pipeline as documented publicly; CRUCIBLE does not control them (H-223, `docs/23` §5.1).
- **Template diff (H-227).** For the EDC target, sign-off 1 reviews the **diff against the approved mapping
  template** (§2.17): template mappings applied unchanged are listed as a block with the template version;
  each mapping that deviates from the template, and each mapping the template did not cover, is reviewed
  one by one.
- **No-target items (H-226, H-228, H-249).** Sign-off 1 lists every source column and dataset that
  opened with `NO_TARGET_ITEM`, with its **source outcome** (`docs/03` §2.3): `NO_INFORMATION` with its
  triage class and proof (the register entry is drafted here and **signed at sign-off 2**, §4.5.1), or
  `NEW_ITEM` with its design change. **Sign-off 1 is not signed while a design change is proposed, under
  review or not yet applied**: the change produces a new casebook version, and sign-off 1 is given over
  the plan against that version (re-baseline, §2.14). After an applied change, sign-off 1 shows the new
  items and the pairs that now map to them as a diff. A `SPONSOR_DECLINED` column is listed with the
  sponsor's sign-off reference.
- **Design gap guard (H-249).** More than `max_new_items_per_study` proposed items (default 10) → the
  study is `BLOCKED` with `DESIGN_GAP_TOO_LARGE` and sign-off 1 is not available until a person reviews the
  design version, the mapping template and the dataset-to-form mapping (`docs/23` §3.4).

### 2.17 Mapping onto the casebook design (H-225, H-226, H-227)

This section adds what GATE 2 does for the EDC target. Everything above still applies, with "object" read
as form and "field" as item.

#### 2.17.1 The contract is the study design

- The contract is the **CDE (JSON) at a declared casebook version**, optionally with the **SDS** workbook
  (H-226; `docs/23` §3). The public documentation says the CDE is available from the study designer and
  through the API. `contract_hash` is computed over the canonical CDE.
- From the CDE GATE 2 takes the event groups, events, forms, item groups (repeating or not), items with
  their types, lengths and precision, codelists with their **codes**, unit codelists, the schedule and, from
  the SDS when present, the rule list (used at GATE 5.5, §5.12).
- **The design rules; the sources are mapped onto it** (V_vault, `docs/25` §2). CRUCIBLE never changes it
  (§2.8).

#### 2.17.2 Mapping: source dataset/column → item definition, template first

The unit of mapping is **source dataset/column → item definition** (H-225). The proposal is made in this
order (H-227):

1. **Mapping template.** The approved `crucible.mapping_template.v1` of the source profile and the
   standard form set (CDASH-aligned; library in `docs/24` §4) proposes the mapping. The hard gates of §2.5
   still apply on this study's profile: a template mapping that one of them vetoes is flagged and falls to
   step 2.
2. **Scoring** (§2.5–§2.6) for what the template does not cover, with the same rules: name weight 0,
   canonical assignment, margin, `NEEDS_REVIEW`.
3. **Sign-off 1 reviews the diff against the template** (§2.16), not the whole mapping. A template change
   re-evaluates every study that uses it (impact matrix, `docs/22` §5; promotion with `PROMOTE_TEMPLATE`,
   event `TEMPLATE_PROMOTED`).

XP-301 (`generic_odm` profile): `DM` → form `DM`; `VS` → form `VS` (6 items per row); `LB` ∪ `LBLOC` →
form `LB`, repeating item group per test, with `union_tag`; `AE` and `CM` → log forms (repeating); `SV` →
the events of the schedule (event dates, did-not-occur).

#### 2.17.3 Structural keys and deterministic sequences

Every row of B carries the **structural key**:

```text
(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)
```

- Each component comes from a mapped column, a `constant` or a **declared derivation**; a key that is not
  fully determined does not compile (§2.8).
- **Sequence numbers are derived deterministically** (H-225): within each parent, occurrences are numbered
  from 1 by the **source order key** (the total key of §1.0.2; with `object_union` the `union_tag` is part
  of it, H-54), then by the **design's order**. The same extract and plan always give the same sequences.
  `item_group_seq` is set even when the item group does not repeat (the public Migrator format requires
  it, `docs/23` §2).
- A row that cannot be placed in the full hierarchy is **`HIERARCHY_INCOMPLETE`**, T5 (§2.7 item 5,
  §3.5).
- **Events.** Event dates come from the event source (`SV` in XP-301). Scheduled events with no source
  record are declared by the plan as **did not occur** or left absent; XP-301 has 61,212 occurred and
  4,788 did-not-occur event records (`docs/10` §0.3).

#### 2.17.4 Queries and attributes

- **Queries** (§1.9) are mapped to the target's public query rules (H-228b; `docs/23` §6): the first message
  is Open; statuses Open, Answered, Closed; messages of at most 500 characters; **event or item level
  only**. A query that cannot be carried (for example form-level) is **`QUERY_NOT_TRANSFERABLE`** and is
  drafted as a loss-register entry. XP-301: 312 of 9,870 legacy queries (`docs/10` §0.3).
- **Signatures, freeze, lock, SDV, DMR** are mapped to attributes (H-228c). The original signer and date
  stay in the archive and the evidence.

#### 2.17.5 No target item → triage, then design change or proof (H-249)

Source data with no item in the design after the assignment is **`NO_TARGET_ITEM`** (H-226). It is never
forced into another item, and **it is not an end state** (H-249, replaces the earlier "dropped or archived
only" rule): it opens the triage of `docs/23` §3.5, run by GATE 2 on **100 % of the rows**:

1. **Triage.** `EMPTY`, `REDUNDANT` (a declared deterministic function of `MAPPED` columns, verified on
   every row) or `TECHNICAL` (the source profile's closed list) → outcome `NO_INFORMATION`: the column is
   `dropped` with the triage class and its proof, and a register entry is drafted (`crucible.loss_register.v1`,
   `docs/20` §11.1; `docs/23` §7), signed at sign-off 2 (§4.5.1). Otherwise `CLINICAL`.
2. **Exhaustive search** for a `CLINICAL` column: every item of every form of the design is scored (§2.5),
   and every closed transformation that could carry it into an existing item is tried in the dry run
   (`docs/21`). The five closest items and the reason each was rejected are the evidence. A fit → `MAPPED`
   (a claimed pair, reviewed at sign-off 1).
3. **Proposal.** No fit → outcome `NEW_ITEM`: CRUCIBLE drafts one design change per source dataset
   (`crucible.design_change.v1`, `docs/20` §11.7), which an Operator submits (`DESIGN_CHANGE_PROPOSED`). A
   whole dataset with no target form gives a new form with one item group.
4. **Review** one item at a time by a Supervisor (`APPROVE_DESIGN_CHANGE`, re-authentication, never
   batched; the proposer never approves) **and** the sponsor's data owner or study designer (external
   sign-off). A rejection names the destination: an existing item (back to step 2 as a claimed pair) or
   `SPONSOR_DECLINED`.
5. **Apply and re-baseline.** The design sink applies the change as a new casebook version (`docs/23`
   §3.6); `design_change.verify` checks that the new design contains exactly the approved additions
   (`DESIGN_CHANGE_APPLIED`); then `CONTRACT_DRIFT` → new CDE snapshot → re-baseline (§2.14) → GATE 2 again
   → sign-off 1 over the diff. The column is then `MAPPED` to its new item and carried.

`SPONSOR_DECLINED` columns are `dropped` and kept in the legacy archive (§1.9); rows of a whole declined
dataset end as `ARCHIVED_ONLY` (`docs/03` §6.3). No CRUCIBLE role can give a `CLINICAL` column any other
loss (`docs/07` §10).

XP-301: `DM.ETHNIC_OTHER_TEXT` (214 non-empty free-text values) is `CLINICAL`; the search finds no item;
one design change adds item `ETHOTH` ("Ethnicity, other, specify", text) to form `DM`; it is approved,
applied as casebook version 2 and the column is carried (`docs/10` §0.3.1). `DM.AGE` is `REDUNDANT`
(`NO_INFORMATION`).

**Opening a new item is never a mapping action (H-241, narrowed by H-249).** No option of the mapping
screens adds an item, a column or a code to the design. The only path is the design change above, with its
own screen (`docs/10` §41), its own capability and its own sink.

---

## GATE 3 — Transformation by tranches + Auditor 1

### 3.1 Final tranche profiles

Every row of every block already has its T1–T6 profile (`docs/06` §3): it was assigned by the **dry run of
GATE 2** with the signed-off plan and written to `tranches/assign/` (§2.10, H-111). It is a **pure
function** of the row, the plan, `v_lookup/` (§2.7) and the dispositions of the parents (cascade).

**GATE 3 re-verifies it:** when transforming each tranche, it recomputes the profile of each row. Because
the inputs are the same, any difference is a defect of ours: broken invariant, stop (code 3).

> **Origin (H-111).** Before, profiles were formed "in GATE 3", but the board put tranches in `PLANNED`
> before `TRANSFORMED`: they could not exist before transforming, because the profile depends on the
> result of the operations (`ERROR`, ambiguity).

What depends on the **state of V** (collisions, parents that no longer exist) does **not** change the
profile: it is a load hold, `load_hold` (`docs/03` §6.2), assigned by GATE 4 and GATE 5.

### 3.2 Per tranche (H-09)

```text
read from the extract → transform → ORDER BY total key → write tmp
→ read statistics from the writer itself → hash → tranche manifest
→ atomic rename → fsync
```

- **File unit = tranche:** `B/blocks/<target object>/<source object>/<block>/<profile>.parquet.age`, each
  with its manifest. The block is numbered **per source object**, so the source object has to be in the
  path (with `object_union` there would be two `LB/b0`). A failure loses at most one tranche. For the EDC
  target the target object is the **form** (`B/blocks/LB/LBLOC/b0/T3.parquet.age`).
- **Sealing unit = block:** the block manifest is written when all its tranches have a **verdict from
  both auditors** (`PASS`, or a discrepancy already arbitrated). It lists the manifests of its tranches and
  their Merkle root. GATE 4 works **on sealed blocks** (and therefore cannot be a condition for sealing;
  `docs/06` §4.3 said the opposite).
- **Rows that do not reach B** (`pending_decision`, rejected, quarantined, `exploded_empty`) are recorded
  in `B/held/<target object>/<source object>/<block>.parquet.age` with ordinal, disposition and reason.
  The auditors recompute the RAW digests of A from the **extract**, not from B.

### 3.3 Shadow columns

`__src_object`, `__src_row` and `__src_idx` (identity of the row, `docs/02` §B.5) and `__src_<letter>`
with the RAW value of each consumed column. **The origin of each cell is given by the plan** (`docs/02`
§B.9, rule 3); there is no longer a `__src_addr` column per row, which could not say that one field comes
from C and another is a constant. B is transient, so this does **not violate** "do not open columns in the
destination", and it makes the round-trip always possible. GATE 5 **never** sends shadow columns to the
destination.

### 3.4 Precomputed control totals

Written in the tranche manifest and aggregated in the block manifest. GATE 4 **verifies** them, it does
not recompute them.

### 3.5 T5 and T6

- **T5 uninsertable:** orphan, corrupt, required missing, ambiguous without policy (the four categories of
  §8.3). Its cells are **`pending_decision`** (`docs/03` §2.1, H-100), not `rejected`: the row waits for an
  individual decision (`CORRECT`, `SKIP` or `QUARANTINE`, one by one or in bulk with
  `crucible review-rows`, `docs/11`) or a policy on its pattern. Sign-off 2 is not signed while any remain
  (§4.5.1).
- **Rows without loss (H-250, D16).** Every source row ends in exactly one **row outcome**: `LOADED`
  (directly, after a signed `CORRECT`, or placed by a declared operation such as `assign_unscheduled`,
  `docs/21` §0.7), `NO_INFORMATION` (proven: an `EMPTY` row, a `DUPLICATE_ROW` identical on every cell to a
  loaded row, or a `TECHNICAL` row on the source profile's closed list such as a declared test site or test
  subject) or `SPONSOR_DECLINED` (the sponsor's external signed decision only). **`SKIP` is allowed only for
  `NO_INFORMATION` rows**; the host refuses it for any other row. `QUARANTINE` is a **temporary** state: no
  row may be quarantined at sign-off 2 or at the close act. A row whose event is missing goes to
  `assign_unscheduled`; if the design has no unscheduled event group, the design change path applies
  (§2.17.5). Rows that
  inherit their parent's disposition (`PARENT_REJECTED`, `PARENT_QUARANTINED`, §2.7) are not
  `pending_decision`.
- **T4/T5 boundary (H-192).** The rule is mechanical:
  - **T5** if any mapped field's final value is `ERROR`, breaks a **hard** contract constraint (type,
    length, required, picklist, uniqueness), or has an unresolved reference. For the EDC target this
    includes **`HIERARCHY_INCOMPLETE`** (the row cannot be placed in the full casebook hierarchy, H-225)
    and **`CODELIST_CODE_UNKNOWN`** without a policy (H-226).
  - **T4** if the row breaks **only** a rulepack **soft** rule (e.g. a range).
- **T6 multiplexed:** a row that expands to N rows of B with `explode`. It is a **per-row flag**: stored in
  `tranches/assign/` and in the tranche manifest as a count; it has no file of its own. The identity of
  each row of B is `<target obj>#<source obj>:<row>.<index>` (`docs/02` §B.5): a pure function of the row
  of A, with no global counter, so that blocks can be processed in parallel.

### 3.6 `plan_hash`, `policy_hash` and `exec_hash` recorded in each manifest (H-70, H-102, H-104)

Each tranche manifest carries three hashes:

| Hash | What it covers | Changes when… |
| --- | --- | --- |
| `plan_hash` | The signed-off plan **without the policies**: mappings, operations, `inputs` | Re-plan (new sign-off 1 of the diff, §3.2.6) |
| `policy_hash` | The **policies** applicable to the tranche's table→object **pair** | An applied amendment adds or changes a policy of that pair (§8.3) |
| `exec_hash` | The **interventions** that affect the tranche **and** the digest of the dispositions of the **parents** its rows reference | Someone intervenes on a cell or row of the tranche, or a parent's disposition changes (cascade, §2.7) |

- If the plan changes, the tranches with a different `plan_hash` are marked `STALE` (except for
  re-baseline, §3.2.6).
- **`policy_hash` is per pair (H-102).** Before, the policies were inside the `plan_hash`: a single policy
  on one column (in XP-301 terms, P-017 on `LBLOC.LBDAT`) changed the hash of **all** tranches and forced recounting all of B. Now an amendment
  changes the `policy_hash` only of the pairs it touches, and **only the tranches that have rows of the
  pattern are re-queued** (bitmap of §2.10). The other tranches of the pair do not change output: the
  amendment (`crucible.amendment.v1`, `docs/20` §3.5) lists them and links their old `policy_hash` to the
  new one.
- **These links are evidence, not a load check (H-210a).** The re-baseline manifests (§3.2.6) and the
  amendment's links are shown at sign-off 2. They are out of the load path: GATE 5.1 does not follow
  them. What GATE 5.1 checks is that each tranche manifest belongs to the exact set of sealed tranche
  manifests whose Merkle root sign-off 2 signed (§4.5.1, §5.1).
- **Interventions do not enter the plan hash.** Before they did (`interventions_hash` inside `inputs`):
  each intervention changed the `plan_hash` of **all** tranches, against "re-queue only the affected
  tranche", and the intervention also carried `plan_version`, which was circular. Now an intervention
  changes only the `exec_hash` of its tranche (and that of the child tranches, through the parents'
  digest) and re-queues them.
- **Effect on the sign-offs (H-100).** An intervention **after sign-off 1 does not invalidate it**: it is
  accounted for at sign-off 2, which shows it enumerated. An intervention **after sign-off 2 does
  invalidate it** (`APPROVAL_INVALIDATED`): it has to be signed again (`docs/11` §8).

### 3.7 Auditor 1 (in flight)

See `docs/08` §1. It verifies lineage, coverage and totals per tranche.

**Defects accumulate, they do not block.** Its verdict and its findings are **held unrevealed** by the
coordinator until Auditor 2 emits its own (§3.2.1, H-210d).

### 3.8 Transformation into the casebook model (H-225, H-226)

For the EDC target, GATE 3 writes B in the **casebook model**:

- Each row of B is one item group occurrence of one form (`docs/23` §2), with its full **structural key**
  (§2.17.3) and its items. The structural key columns are part of B; the shadow columns (§3.3) still are
  not sent.
- **Sequences** are computed by the derivation declared in the plan (§2.17.3), inside the tranche, from the
  extract order. They are a pure function of the extract and the plan, so both auditors recompute them.
- **Values** are written in the **format of their item type** (H-226, `docs/23` §4): codelist **code**;
  unit codelist as value + unit code; dates `yyyy-MM-dd` with `UN` for unknown parts; DateTime `…Z`; Time
  `HH:mm`; checkbox `true`/`false`; precision and length from the design. These are ordinary operations of
  §2.11 (`map_enum`, `parse_date`, `normalize_unit`, `cast`); no new operation exists.
- **`HIERARCHY_INCOMPLETE` is T5** (§3.5): the row is `pending_decision` until a `CORRECT` or a policy
  places it. A row whose event is missing is placed in the design's unscheduled event group by
  `assign_unscheduled` (`docs/21` §0.7, H-250), unless a signed `CORRECT` places it in the right scheduled
  event; it is never skipped. XP-301: the 37 orphan `LBLOC` rows are decided as 35 placed in `UNS` by policy
  P-026 + 2 `CORRECT` (`docs/10` §0.3).
- **Queries and attributes** (§2.17.4) are transformed from the §1.9 streams under the same two-auditor
  rule; each query and attribute references the structural key it attaches to. If that record does not
  reach B, the query or attribute cannot be carried either (H-228b) and appears in the loss register.

---

## GATE 3.2 — Blind Auditor 2 + three-way decision

### 3.2.1 Structural blindness

The read path for Auditor 1's verdict **does not exist** until Auditor 2 confirms its own. It is not hiding
in the UI: it is the absence of the path.

- **Both auditors always run, in parallel**, on each transformed tranche. Auditor 2 does **not** wait for
  Auditor 1 to pass: if it did, it would know Auditor 1's verdict by the mere fact of running, and a `FAIL`
  from Auditor 1 would never be crossed with its own (H-75). On the board they are two parallel columns
  (`docs/06` §4).
- **Held unrevealed in the coordinator (H-210d).** Auditor 1's verdict and defects are held by the
  coordinator, unrevealed: no method and no read path returns them before `VERDICT_A2`. Blindness is
  structural (the audit code does not depend on the pipeline code, and there is no read path), so it needs
  no separate encryption. The per-run age recipient and its KEK-wrapped identity (H-140, H-114) are
  **dropped**.
- In the audit chain only a **commitment** appears: `VERDICT_A1_COMMIT` with `H(verdict ‖ nonce)`, without
  the verdict. The nonce prevents guessing it by trying `PASS` and `FAIL`. It is revealed (`VERDICT_A1`,
  with the nonce) after `VERDICT_A2`, and anyone can check that it matches the commitment. Test 7 checks
  it.

### 3.2.2 Arbitration

If they disagree: golden corpus → narrow down to the **minimal cell** → minimal repro → classify
(`docs/03` §8). Only `PLAN_BUG` and `UNKNOWN` reach the human.

### 3.2.3 Deterministic discriminator (broken rule vs bad data)

**Removed from scope (H-210e).** The statistical discriminator (grouping by axis with a
`column × block` contingency, CUSUM change point per column, correlation between columns that share a
transformation; formerly detailed in `docs/08` §5) never decided anything: the level-1 hash checks
(§3.2.4) decide. Broken rule vs bad data is decided by the three-way decision of §3.2.5.

### 3.2.4 Threshold in two levels

- **Level 1, hard:** any hash discrepancy → regenerate, no discussion.
- **Level 2, statistical:** **removed from scope (H-210e)**, together with SPC and its configuration
  (`spc.toml`). Only level 1 remains.

### 3.2.5 Three-way decision — the threshold of tens

The **observed** `manual_review_count` is compared with the one **predicted** in GATE 2 (§8.3):

| Observation | Diagnosis | Destination |
| --- | --- | --- |
| Hash disagreement concentrated in one column | Broken rule | **GATE 3** — regenerate range |
| Observed > `max_manual_review_records` | **Inadequate plan** | **GATE 2** — targeted re-plan (§3.2.6) |
| Observed ≤ `max_manual_review_records` | Data defect | **Human** — decision queue (policies) and `pending_decision` rows (`crucible review-rows`) |
| Observed ≠ predicted **with the same inputs** | **The dry run of GATE 2 and the transformation diverge** | Defect `MANUAL_REVIEW_PREDICTION_MISMATCH`, blocks sign-off 2 |
| Broken invariant | Structural | Immediate stop |

> **If the list is not in the tens, it is not the data's fault: GATE 2 was not done well.**

**What it is compared with (H-57c).** The prediction is **recomputed** every time its inputs change:
re-plan, policy amendment (amendment applied, §8.3) or contract re-baseline. With an amendment only the
rows of its patterns are recomputed, with the bitmap of §2.10 (H-113). The comparison is made when GATE 3.2
closes, between the observed count and the **latest** prediction, **excluding the rows touched by
interventions**, which are counted separately (`manual_interventions`, `docs/11`), and the rows that
inherit their parent's disposition (§2.7, H-183). That way a policy decided in the queue, or a `SKIP`, do
not trigger the defect by design.

### 3.2.6 Targeted re-plan

If the plan is inadequate, **not everything is invalidated**: GATE 2 is re-run only for the affected
mappings.

**Which tranches are invalidated (H-76).** The previous version kept "the tranches with non-null values in
those columns". That is wrong: if the re-plan changes a sentinel, a `null_map`, or makes the field
required, the rows with `NULL`, `EMPTY` or `WHITESPACE` also change result and profile. The rule now:

1. **All** tranches of the **table→object pairs** whose mapping changed are invalidated.
2. An invalidated tranche is **kept** only if it is **proven** that its output does not change: it is
   transformed again with the new plan in count mode and the digest of B matches the manifest's byte for
   byte.
3. That proof produces a signed **re-baseline manifest** (`crucible.rebaseline.v1`, `docs/20` §3.4) that
   links the old manifest with the new `plan_hash`. The tranche moves to `REBASELINED`. The re-baseline
   manifest is **evidence shown at sign-off 2**, out of the load path (H-210a): the tranche manifest
   enters the set whose Merkle root sign-off 2 signs.
4. The others are regenerated.

*If the bad column changes the result in only 40 % of the tranches, 60 % of the work is kept (with proof,
not by assumption).*

The re-plan produces a new plan, which needs **a new sign-off 1** limited to the diff.

### 3.2.7 Carrying overrides over when the plan changes

Each human decision receives a **recorded** verdict (`docs/03` §11.5):

| Verdict | Condition |
| --- | --- |
| `CARRIED_FORWARD` | mapping exists and `evidence_hash` matches → applied |
| `STALE_EVIDENCE` | mapping exists, evidence changed → back to the queue |
| `STALE_MAPPING` | mapping no longer exists → archived |

**Never discarded silently.** A carried-over decision keeps its original event with author and time: it is
not re-signed.

---

## GATE 4 — Final reconciliation

### 4.1 Ladder of 11 levels

Each level says **what** it compares with **what** (H-88). "Expected A" is what the plan predicts for B
from the extract, recomputed by **Auditor 2** with its own implementation; raw aggregates of A are never
compared with those of B when an operation changes the value (`normalize_unit`, `cast`).

| # | Level | Operands | Cost |
| --- | --- | --- | --- |
| 1 | row count | `held` + rows of B against rows of the extract (§7.1) | O(1) |
| 2 | arity and types | B against the plan and the contract | O(1) |
| 3 | equality of the key set | keys of B against keys expected from the extract | O(n log n) |
| 4 | per-row hash total | manifest against recomputation over B | O(n) |
| 5 | per-column hash total | manifest against recomputation; expected A against B | O(n·c) |
| 6 | numeric aggregates (integers and exact decimals) | expected A against B; in `identity` columns, also raw A | O(n·c) |
| 7 | count of nulls and empties in B (separately) and, through the shadow column, how many came from a sentinel | expected A against B | O(n·c) |
| 8 | NDV | expected A against B (except non-bijective `map_enum`, declared) | O(n·c) |
| 9 | referential integrity | references of B against keys of B and against `Sink::lookup` in V (EDC: hierarchy completeness, §4.8) | O(n·k) |
| 10 | duplicates | idempotency keys of B (there cannot be two equal ones; EDC: also structural keys, §4.8) | O(n log n) |
| 11 | domain conformance | B against contract (picklists, lengths, ranges; EDC: codelist codes and item formats of the design, §4.8) | O(n·c) |

**Short circuit:** if 1–3 fail, the rest are not run. **Parallel per column** in 4–11.

> **Level 7 (H-112).** `SENTINEL` is an **intermediate** kind: it exists during the transformation, but it
> cannot reach B (§2.8), because `null_map` converts it (by default `to = null`, `docs/21` §8). Counting
> sentinels **in B** would always give 0. That is why level 7 counts nulls and empties in B and, reading
> the RAW value of the shadow `__src_<col>`, how many of those nulls came from a sentinel.

### 4.2 Verification, not recomputation

Totals come precomputed from GATE 3. They are recomputed only on discrepancy.

### 4.3 Selective SPC

**Removed from scope (H-210e).** SPC never decided anything; the level-1 checks of §4.1 and §3.2.4 decide.

### 4.4 Lazy narrowing

Suspicious column → per-row digests of that column → suspicious rows → cells. Cell precision at block
cost.

### 4.5 Full coverage

Both directions (§7). Lineage A→B→destination.

### 4.6 Comparing B with V (read-only)

Before loading, B is compared with what **already exists** in V (through the egress-broker, with
`Sink::exists` and `Sink::lookup`, exhaustive):

| Check | What it detects | Result |
| --- | --- | --- |
| Idempotency key of B already present in V | A record that would be created duplicated, or an earlier load | `load_hold = DEST_COLLISION`: the load mode's policy decides (§5.4) |
| Unique key of the contract (not the idempotency one) already present in V, with the destination's case sensitivity | A clash that V would reject | `load_hold = DEST_COLLISION` |
| `in_v` or `b_then_v` reference (§2.7) whose result no longer matches `v_lookup/` | The parent was deleted since GATE 2, or now there are two | `load_hold = REF_UNRESOLVED_IN_V` |
| Contract of V different from the signed-off one (in what the plan uses) | Someone changed the destination | `CONTRACT_DRIFT`: re-baseline (§2.14) |

These holds do **not** change the T1–T6 profile or the sealed manifests (H-77): they are state of V, not of
the row. They are recorded in `load/holds/` and close in the load invariant (§7.1).

For the EDC target the "idempotency key already present" check is made on the **structural key**: a
form, event or subject that already holds data in the study (for example a pre-loaded casebook of V_vault,
`docs/25` §2) is a `DEST_COLLISION`.

### 4.7 Signed report

JSON (`docs/20` §6) + PDF/A **validated with veraPDF in CI**. Minimum content: identity, volumes, coverage,
exceptions, enumerated manual interventions, statistics, audit, declared risks (shared blind spot, MVP
identity limitation, `dev_unsigned` profile if used, no online revocation check (H-204)), signatures.

**What is signed is the JSON (H-146).** A PDF/A is not reproducible byte for byte: it carries embedded
fonts and XMP metadata with dates. Therefore:

- The signature covers the report's **JSON**, which is deterministic (JCS, `docs/02` Part C).
- The PDF/A is a representation of the same JSON; its **hash is recorded** in the audit chain, but it is
  not what is signed. Two PDFs of the same JSON can have different hashes without that being a failure.
- The PDF embeds an **OFL**-licensed font (Noto), so that it does not depend on the machine's fonts. The
  PDF/A library is open decision I10 (`docs/17`).

### 4.8 Reconciling B against the study design (H-225, H-226)

For the EDC target, GATE 4 also reconciles B against the **CDE** it was signed against, before anything is
sent. Each check is total (over all of B), not sampled:

| Check | What it verifies | On failure |
| --- | --- | --- |
| **Hierarchy completeness** | Every row of B has all ten components of its structural key, and its site, subject, event group, event and form exist in B or in V (`v_lookup/`) | Structural defect: a `HIERARCHY_INCOMPLETE` row cannot be in B (it is T5, §3.5), so one found here is a defect of ours (code 3) |
| **Structural key uniqueness** | No two rows of B share a structural key, and the sequences match their declared derivation (§2.17.3) | Defect of ours (code 3) |
| **Design membership** | Every form, item group and item in B exists in the CDE of the signed casebook version | Defect of ours: the plan could not compile otherwise (§2.8) |
| **Codelist codes** | Every codelist value in B is a **code** of the item's codelist; units are a code of the unit codelist | `CODELIST_CODE_UNKNOWN`: defect of ours, because it is T5 before B |
| **Formats** | Dates `yyyy-MM-dd` (with `UN`), DateTime `…Z`, Time `HH:mm`, checkbox `true`/`false`, numeric precision, text length; hyphen-minus only; UTF-8 (`docs/23` §4) | Defect of ours (code 3) |
| **Coverage per (source dataset, form) pair** | The invariants of §7.1 per pair | Hard failure (§7) |
| **Loss register completeness** | Every `dropped` column has a `NO_INFORMATION` (with proof) or `SPONSOR_DECLINED` entry; every `ARCHIVED_ONLY` or `NOT_MAPPED` row and every `QUERY_NOT_TRANSFERABLE` query has an entry (§2.17.5, H-249) | Sign-off 2 cannot be signed |
| **Source outcomes (H-249)** | Every source column, dataset and codelist value has exactly one outcome (`docs/03` §2.3); no `NEW_ITEM` without `DESIGN_CHANGE_APPLIED`; every item of an applied design change is mapped | Sign-off 2 cannot be signed |

The counts per hierarchy level (sites, subjects, events, forms, item groups, items) and per attribute
(signed, frozen, locked, SDV) are recorded in the GATE 4 report; GATE 5.5 compares them with the readback
(§5.12).

### 4.9 B ↔ A one-to-one closure (pre-load) (H-251)

The last check of GATE 4, before the rehearsal and sign-off 2. It proves, cell by cell, that B is exactly
what the signed plan makes of A, and that nothing of A is left without an outcome.

- **Every cell of B traces back.** Every cell of B (shadow columns excluded, §3.3) follows its lineage to its
  source cell or cells of A, and **re-applying the signed plan** (rules, policies of the applied amendments,
  signed interventions, declared operations such as `assign_unscheduled`, `docs/21`) to the RAW of A
  reproduces it **exactly**.
- **Every cell of A is accounted for.** Every cell of A is consumed by at least one cell of B reproduced that
  way, or has a proven `NO_INFORMATION` outcome (triage proof, `docs/03` §2.4, or a row proof, §2.5), or is
  `SPONSOR_DECLINED` with the sponsor's sign-off (H-249, H-250).
- **100 % of cells, never sampled.** The closure is a streaming merge-join by key over A, B and the lineage
  index; its cost is bounded by the SLO of `docs/15` §5.
- **Two independent computations.** The engine and `verifier-py` (`docs/08`) each compute the closure and its
  root; the roots must be equal. A disagreement is a defect of ours (code 3) and blocks sign-off 2.
- **Result.** Zero unexplained cells. The per-cell lineage records (`crucible.lineage.v1`, `docs/20` §11.8)
  give the Merkle root **`lineage_root_ab`**, recorded in `LINEAGE_CLOSED` (closure `ab`) and **signed at
  sign-off 2** (§4.5.1). A change to B, to the plan or to an outcome after sign-off 2 invalidates it.

---

## GATE 4.5 — Rehearsal in the test environment → **SIGN-OFF 2**

- The contract declares **two identities**: `identity_test` and `identity_prod` (`docs/05` §1.1). The
  rehearsal can only write to `identity_test`; writing in rehearsal does **not** require sign-off 2 (it is
  exactly what feeds it), but it does require the `RUN` capability.
- Representative subset chosen **deterministically** (`H(block_id) mod k == 0`), not at random, so that it
  is reproducible. It always includes the blocks with T2–T5 tranches or T6 rows.
- **Referential closure (H-58d).** The **parents** of its rows (the records of B they reference) are added
  to the subset recursively, even if they are in other blocks. Otherwise forms would be loaded without
  their events and subjects (for EDC: the whole hierarchy of each casebook in the subset).
- **`in_v` references against the rehearsal identity.** They are resolved again with `Sink::lookup` in
  `identity_test`. A parent that exists in production but not in the sandbox is declared in the rehearsal
  report (it is not a plan failure, it is a difference between environments).
- **`test ↔ prod` diff** of the contract, on what the plan uses (`docs/05` §1.0): it is evidence for
  sign-off 2.
- **Approved extensions (H-117).** The contract of `identity_test` must already contain all the approved
  `value_set_extension` (§2.14) and, for the EDC target, every applied design change (H-249). If one is missing, the rehearsal does not start: rehearsing without them
  would give sandbox rejections that say nothing about the plan.
- **The rehearsal writes the `test` ledger (H-201).** Every record written to `identity_test` is appended
  to the project ledger of that identity (`project/ledger/test/seg-<n>.parquet.age` + `manifest.json`,
  `docs/22` §3), one segment per destination response batch, as in GATE 5.
- **Repeated rehearsals (H-185).** After decisions, amendments or `review-rows` re-queue tranches, the
  coordinator job stays alive and **re-runs GATE 3–4.5 automatically** for the re-queued tranches; `status`
  reports "ready for sign-off 2" when it is done. Each re-rehearsal starts with a **scoped
  `reset-test --run`** that deletes this run's own earlier writes to `identity_test` (otherwise, with
  `create_only`, the second rehearsal would collide with the first one's test records). Starting the
  rehearsal identity from zero across runs is still `reset-test` (`PURGE_TEST`, `docs/22` §3). Signatures
  in `docs/14` §1.
- **Optional full rehearsal (H-185).** With `k = 1` the rehearsal loads all of B into `identity_test` and
  reports the measured **records per hour**, which becomes the production ETA for the load window of the
  go/no-go (`docs/22` §9).
- **Readback scope (H-208).** An intermediate rehearsal may read back a sample; the **final rehearsal
  before sign-off 2 reads back in full**.
- The same load mode and the same **migration mode** that will be used in production (`docs/09` §3.3). The
  rehearsal also confirms that the migration user of `identity_test` holds the "Record Migration"
  permission for the objects that declare `migration_mode` (H-212; **only with `sink_vault_objects`**,
  H-240).
- Load, readback and **external oracle** (10⁴ cells recomputed by `verifier-py`).
- In Veeva with `sink_vault_objects`: **sandbox**, ideally refreshed from production (`docs/09`). For
  file/SQL destinations: a declared rehearsal directory or schema. For the EDC target: §4.5.2.

### 4.5.1 **Human sign-off 2**

Signed **after** the rehearsal, on the GATE 4 report + the rehearsal report. "Sign-off 2" screen
(`docs/10`).

- **What is signed (H-210a).** Sign-off 2 signs the **Merkle root of the exact set of sealed tranche
  manifests** that will be loaded. GATE 5.1 only checks that each tranche manifest belongs to that signed
  set. Re-baseline manifests (§3.2.6) and applied amendments (§8.3) are shown here as evidence, item by
  item; they are not checked again at load time.
- **It cannot be signed without marking each block of evidence as read**: each mark is an
  `EVIDENCE_ACKNOWLEDGED` event (item + hash) and `approve.gate4` requires it in the engine, also via CLI
  (§2.16).
- It cannot be signed with `UNRESOLVED_FLAGGED` patterns or with `MANUAL_REVIEW_PREDICTION_MISMATCH`.
- **It requires 0 patterns `OPEN` (H-192).** Otherwise T4 rows of an undecided pattern could be loaded
  unreviewed.
- **It cannot be signed with `pending_decision` rows (H-100).** `approve.gate4` counts them in the engine
  and, if any remain, rejects with code 2 and `reason_code = PENDING_DECISION`. Each T5 row must have
  received an explicit decision (`CORRECT`, `SKIP` or `QUARANTINE`), one by one or in bulk with
  `crucible review-rows` (`docs/11` §3.5), or a policy on its pattern. Before, they were rejected
  automatically without anyone looking at them.
- **No row loss (H-250).** It cannot be signed while any row is `quarantined`, while any `SKIP` covers a row
  that is not proven `NO_INFORMATION`, or while a `SPONSOR_DECLINED` row waits for the sponsor's external
  sign-off. The row outcome invariant (§7.1) must balance.
- **Lineage B ↔ A (H-251).** It cannot be signed without the pre-load closure of §4.9: 100 % of cells,
  engine and `verifier-py` equal, zero unexplained cells. The signature covers `lineage_root_ab`.
- **Rows inherited from a parent (H-183)** (`PARENT_REJECTED`, `PARENT_QUARANTINED`, §2.7) are listed
  **grouped by parent**; they need no decision of their own.
- **Amendments applied (H-210b)** are shown item by item: each policy, its pattern, the pairs whose
  `policy_hash` changed and the re-queued tranches.
- **Interventions made after sign-off 1** (including those of `review-rows`): they did not invalidate
  sign-off 1; they are **accounted for here**, enumerated one by one, and the signer sees them before
  signing.
- Any intervention **after this signature invalidates it** (`APPROVAL_INVALIDATED`, `docs/11` §8).
- **Design changes (H-249).** Sign-off 2 is **blocked** (code 2) while any source column is `NEW_ITEM`
  without `DESIGN_CHANGE_APPLIED`, or while a `SPONSOR_DECLINED` decision waits for the sponsor's external
  sign-off. Every applied design change is shown with its items, its review decisions, its external
  sign-off and its verification result (`EXACT`).
- **Loss and exclusion register, item by item (H-228d).** For the EDC target, sign-off 2 shows every entry
  of `crucible.loss_register.v1` (`docs/20` §11; `docs/23` §7) one by one: what is not carried (a
  `NO_INFORMATION` column with its triage class and proof, a `SPONSOR_DECLINED` column or dataset with the
  sponsor's sign-off (H-249), each `QUERY_NOT_TRANSFERABLE` query or group, an
  attribute that cannot be set), how many records or values, where it is kept (the audit archive, §1.9) and
  the decision with its reason (`docs/07` §10). Each entry is acknowledged (`EVIDENCE_ACKNOWLEDGED`); signing
  sign-off 2 signs the register (event `LOSS_REGISTER_SIGNED`). It **cannot be signed** with an entry
  without a decision, or with a `NOT_MAPPED` row left (`docs/03` §6.3). XP-301 shows, among others,
  `DM.AGE` (`REDUNDANT`) and the 312 form-level queries, and the applied design change `ETHOTH`
  (`docs/10` §0.3).
- **Rehearsal reconciliation (EDC, H-229, H-230).** The value-level reconciliation of the rehearsal
  (§4.5.2), with every difference classified as a migration difference or a rule effect; none is accepted
  silently.
- **External anchor (H-73).** Each sign-off shows the **root of the audit chain** at that moment (64 hex
  characters and a short code of 12). The signer writes it down outside the machine (paper record, e-mail
  to quality, RFC 3161 timestamp if the organization has one). Without an anchor, whoever controls the
  machine could truncate or redo the chain before the final seal without anyone noticing.

### 4.5.2 Rehearsal in the study's test environment (H-223, H-230, H-231)

How the rehearsal of GATE 4.5 runs for the EDC target. It happens **before** sign-off 2 (§4.5.1) and
feeds it.

- **Where.** The rehearsal loads into the **study's test environment**, which is CRUCIBLE identity `test`;
  production is `prod` (H-231). The study design in the test environment must be the **same casebook
  version** as the signed CDE; the `test ↔ prod` diff compares the two CDEs.
- **Through the chosen sink.** The rehearsal uses **the same sink** as production (§5.11):
  - `sink_edc_migrator_package`: CRUCIBLE writes the package for the test environment
    (`crucible.migrator_package.v1`, event `PACKAGE_WRITTEN`); the load operation runs it in the test
    environment; CRUCIBLE then reads back (§5.12). The vendor's own load reports (counts only) are attached
    as evidence, not as the reconciliation.
  - `sink_edc_api`: CRUCIBLE loads directly within the API limits (§5.11).
- **Readback is value-level** (§5.12): study data extract + audit trail export + counts per hierarchy
  level and attributes, compared item by item with B. The final rehearsal reads back in full (H-208).
- **Rule effects are measured here first** (H-229): differences produced by the design's rules (derived
  values, system queries) are classified against the SDS rule list, so sign-off 2 sees what to expect in
  production.
- **Per-sink limits** (H-240) are checked on the rehearsal package or batches (§5.11); the measured
  throughput becomes the ETA of the cutover window (`docs/22` §9).
- **Re-rehearsal.** Starting the test environment from zero depends on the sink: with `sink_edc_api` the
  scoped `reset-test --run` applies; how test casebooks are cleared with the Migrator path is ⚠️
  unverified (`docs/23` §12).

---

## GATE 5 — Load

**It starts only when B is complete** (all blocks sealed), sign-off 2 is signed and the **go/no-go
decision is recorded** (H-189). That is what the original brief asked for: B is transient and is moved in
full.

**Cutover precondition (H-189).** A production load is part of the cutover runbook of `docs/22` §9: legacy
freeze (`source_freeze_ref`, §1.0.3), final extract, go/no-go checklist and decision (event
`GO_NO_GO_RECORDED`, artifact `crucible.cutover.v1`, capability `APPROVE_CUTOVER`, Release, after
sign-off 2), load window against the measured throughput (§4.5, H-185) and the measured API time (H-208),
rollback criteria (deletes are irreversible, §5.8), and the calendar check that avoids Vault General
Release week and the weekend after. Without a `GO` decision for this run, GATE 5 does not start.

### 5.0 Who talks to the destination

Only the **egress-broker** (`docs/01` §6.3). The workers prepare batches on disk
(`crucible.dest_batch.v1`); the broker sends them and writes the responses (`crucible.dest_response.v1`),
both **encrypted** (`docs/20` §9). The broker manages session, renewal, pagination, rate limit and retries;
the worker knows nothing of the network. Each request and response stays in the broker's audit chain **by
hash**, without PHI.

- **Credentials:** kept with DPAPI of the service account or wrapped with the KEK (`docs/14` §4.3); the
  broker unwraps them only while it lives. **Session expired** in the middle of a load: the broker
  re-authenticates, checks that the `remote_id` is still the same, records `SESSION_EXPIRED` and resumes as
  in §5.5 (first querying what exists).
- **Ledger segments (H-201).** On each destination response batch, GATE 5 appends the records of that batch
  to the project ledger of `identity_prod` as **one new append-only segment**
  (`project/ledger/prod/seg-<n>.parquet.age`), hash-chained to the previous one and listed in the segment
  manifest (`manifest.json`, `docs/22` §3). The ledger is never rewritten per response; it is compacted at
  GATE 5.5.

### 5.1 Hard preconditions

- **`destination_identity`** verified against the `identity_prod` approved in the sign-off. If it does not
  match, **nothing is written** (code 5).
- **Membership in the signed set (H-210a).** Each tranche manifest to be loaded belongs to the set of
  sealed tranche manifests whose Merkle root sign-off 2 signed (§4.5.1). The manifest carries
  `plan_hash`, `policy_hash` and `exec_hash` (§3.6), so membership covers all three. If a manifest is not
  in the set, the block is rejected (code 6). Re-baseline manifests and amendments are not followed here:
  they were evidence at sign-off 2.
- **Hash of the contract of `identity_prod`** re-verified on what the plan uses, including the pinned API
  version (`Identity.api_version`, H-203) (if someone changed a field we use, it blocks; `CONTRACT_DRIFT`).
  It must already contain the approved `value_set_extension` (§2.14, H-117) and, for the EDC target, the
  casebook version of every applied design change (H-249).
- **Source fingerprint (H-187).** The fingerprint of A is taken again through `source.fingerprint` (event
  `SOURCE_FINGERPRINT_CHECKED`) and compared with the one in the extract manifest (§1.0.3). A mismatch stops
  the load with `EXTRACT_MISMATCH`: the way forward is a new extract plus a delta run (§5.4).
- **Go/no-go recorded** for this run (`GO_NO_GO_RECORDED`, `docs/22` §9, H-189).

### 5.2 Topological order

- Derived from the contract's `relations[]` and the plan's `resolve_ref`.
- **Cycles resolved in two phases:** load with a null reference → second pass that fills it. Only if the
  reference field is not required; if it is, the plan does not compile.
- **A cycle forces `upsert` (H-120).** The second pass **updates** records that the first one created, and
  `create_only` (§5.4) does not update. If an object in the cycle has mode `create_only`, the plan does not
  compile (§2.8).

### 5.3 Stable idempotency (H-02)

```text
idempotency_key = "cr1-" ‖ base32_lower_nopad( first 20 bytes of
                     BLAKE3_keyed( K_idem,
                        lp(target_object) ‖ lp(union_tag) ‖ composite_key(natural_key_A)
                        ‖ explode_index(u32 BE) ) )
K_idem = derive_key("crucible idempotency v1", K)
lp(x)  = u32 BE(length of x in bytes) ‖ x
composite_key = the encoding of docs/02 §A.9 (cmp_form per component, with lengths)
```

- **36 characters, only `[a-z0-9-]`.** The previous version used base64url, which mixes upper and lower
  case: if the destination compares without distinguishing them, two different keys would collide. 160
  bits make a collision negligible. Lowercase base32 also means that the unverified case sensitivity of
  Vault's uniqueness cannot create collisions (H-214).
- **`union_tag`** (§2.2): without it, two united tables with the same natural key would give the same key.
- **Length-prefixed fields** (`lp`): before, the concatenation had no separator, and `("ab","c")` and
  `("a","bc")` gave the same result.
- **It does not include `plan_version` or `block_id`.** The previous version included them and, therefore,
  re-planning or changing `rows_per_block` produced new keys for the same records: **duplicates in V**.
- `natural_key_A` is the declared key or the candidate key approved at sign-off 1. If an object has no
  natural key, the whole RAW row is used (as in §1.0.2), and it is declared as a risk: two identical rows in
  A would be a single record in V (already marked with `DUPLICATE_ROW`).
- The field that receives it is declared by **each object** (`ObjectCapabilities.idempotency_field`,
  `docs/05` §1.2); the contract snapshot verifies that it exists, is unique and is ≤ 255 characters
  (§2.8, H-214). See open decision I11 (`docs/17`): readable key (`XP301-012-0044`) versus hash. If other
  integrations already use that field (`idempotency_shared`), the `cr1-` prefix separates them and the
  GATE 4 check verifies it.
- If an object declares `supports_upsert` but **does not guarantee uniqueness**, **`upsert` is forbidden**
  on that object and only `create_only` with a prior check is allowed.
- **The natural key cannot change after loading (H-91).** A re-plan that changes the approved natural key
  of an already loaded object would produce new keys for existing records: duplicates. The compiler
  detects it (`NATURAL_KEY_CHANGED`) and does not compile, unless the plan declares the explicit mapping
  old key → new key.
- **EDC sinks (H-223, H-225, H-228).** A casebook record has no free field to hold `cr1-`. With the EDC
  sinks the record in V is addressed by its **structural key** (§2.17.3); the `cr1-` key stays CRUCIBLE's
  key in the ledger and the **join key** of the audit archive (§1.9). The Migrator path documents
  provenance fields (Source System, Source ID, Source User, Source Type, Source System Created Date); how
  the package carries them is ⚠️ unverified (`docs/23` §5.1, §12). The public API has no original-user or
  original-date fields on data endpoints.

### 5.4 Modes

| Mode | Behaviour | If there is `DEST_COLLISION` |
| --- | --- | --- |
| `create_only` | Only creates | The record is not sent; it is held (`load_hold = DEST_COLLISION`) with a reason |
| `upsert` | Creates or updates by idempotency key (Veeva: a record with no changed values comes back as a per-record WARNING no-op, mapped to `LOADED_UNCHANGED`, §5.10; the REST form of "unchanged field" behaviour is ⚠️ unverified, spike) | Updated |
| `replace_block` | Replaces the content of a block loaded before | What is left over in V is **not deleted silently**: it is listed as held and its deletion requires `PURGE_DEST` |

> "Quarantine" is a decision about a **row of A** (before sign-off 1 or by intervention). At load time the
> term is **hold** (`load_hold`), which is state of V (H-90).

**Load scope: `full` or `delta` (H-186).** A run is created with `--scope full|delta` (`run new`,
`docs/14` §1). Veeva's own practice is a bulk load early plus a delta at cutover; re-sending all rows
(≈ 1.2 M source rows and ≈ 8 M item values in XP-301, `docs/10` §0.3) would leave one Vault audit entry
per record for nothing. With the Migrator path the delta is also bounded by the per-study load limits
(§5.11).

| Scope | What is sent |
| --- | --- |
| `full` (default) | Every row of B not held |
| `delta` | Only the keys `ADDED` and `CHANGED` in the extract diff against `--previous` (`docs/22` §4). `UNCHANGED` keys count as **not_resent** (§7.1, H-181). `REMOVED` keys follow `docs/22` §4.4 |

The snapshot semantics do not change: B is still the complete, sealed result of the plan over the extract;
the scope only decides what is sent.

### 5.5 Partial failure and resumption policy

| Policy | Behaviour | When |
| --- | --- | --- |
| `forward_only` | Stops, keeps what was loaded, compensates with a log and resumes | Cloud destinations |
| `all_or_nothing` | Rollback in the same transaction | Transactional SQL |
| `per_block` | Each block is its own unit | Default in v1 |

**Chosen by contract (`Capabilities.transactional_scope`: `ForwardOnly` · `AllOrNothing` · `PerBlock`,
`docs/05` §1.4) and recorded in the sign-off.** In Veeva, partial success is per record: the request
status is `SUCCESS`, `WARNING` or `FAILURE`, each record has its own status, and **per-record results come
back in input order** (H-213; source:
<https://general.veevavault.dev/vault-api/api-reference/25.3/vault-objects/create-upsert-object-records/>).
On raw objects, a uniqueness error fails the whole batch.

**Resumption after a cut in the middle of a request:** it is not known whether the request arrived. Before
resending, the broker **queries by idempotency key** which records of the batch already exist in V and
sends only the rest. It never resends blindly.

**Rows rejected or held are not losses (H-250).** A `DEST_REJECTED` or `HELD` row is fixed and loaded by a
corrective child run (§5.8) before the close act. Leaving one unloaded at close (`ACCEPT_UNLOADED`,
`docs/22` §6.2) is allowed only as `SPONSOR_DECLINED`, with the sponsor's external sign-off for those rows.
XP-301: the 6 rejected `VS` forms and the 23 held `LB` item groups are loaded by `run_3` before close.

### 5.6 Rate limit

Token bucket + backoff. **Jitter is of time, never of data.** The destination's rate headers are recorded
in the audit chain.

**Veeva (H-208).** There is no daily-quota model: Vault enforces no daily limit since v21.1, and over the
burst limit it delays responses instead of rejecting them. The broker reads
`X-VaultAPI-BurstLimitRemaining` and `X-VaultAPI-ResponseDelay` and backs off when the remaining burst is
near 10 %. The measured API time is shown at the go/no-go (`docs/22` §9).

### 5.7 Capture

Request and response per batch. A partial failure is **not** retried silently.

### 5.8 Corrective reload (H-14)

The original brief asks to be able to **overwrite if the transfer was done badly**. Procedure:

1. The problem is detected (GATE 5.5, or later, e.g. during hypercare).
2. **Child run with `--parent-run` (H-182)** (`docs/22` §2.3). The fix goes where it belongs (rulepack,
   plan or intervention). The child run **carries** the parent's interventions and `ROWS_REVIEWED`
   decisions, with the `CARRIED_FORWARD` / `STALE_EVIDENCE` verdicts (same rule as a new extract, `docs/22`
   §4.3), so the rows already decided do not come back as `pending_decision`. **Sign-off 1 of the diff only
   if the plan changes**; then targeted re-plan → GATE 3–4.5 **only for the affected blocks**.
3. **Read back the target keys first (H-188).** Before the corrective reload, the broker reads back the
   keys it is about to overwrite. If the value in V differs from the ledger's `b_row_digest` (after
   `readback_normalize`), someone changed the record since CRUCIBLE loaded it (e.g. a business user): the
   row is held with **`load_hold = DEST_MODIFIED_SINCE_LOAD`** (also a reason code) and is not overwritten
   silently.
4. Correction sign-off 2, which shows the **field-by-field diff** between the **current value in V** (not
   only what CRUCIBLE wrote) and what is about to be loaded (H-188).
5. Load in `upsert` mode (or `replace_block`) with the **same** idempotency key (§5.3): the records are
   updated, not duplicated. `reason_code = CORRECTIVE_RELOAD`. Rows whose key is already in the ledger with
   the same `b_row_digest` are not resent (*not_resent*, §7.1, H-181).
6. GATE 5.5 again on those blocks.

**Releasing a quarantine is a corrective reload (H-100, H-182).** A quarantined row did not reach B. To load
it later, the quarantine is lifted with the intervention action **`RELEASE_QUARANTINE`** (`docs/03` §10) or
by a policy change, its tranche is regenerated and it is loaded by this same procedure: child run,
correction sign-off 2 and `CORRECTIVE_RELOAD`.

**Deleting records from V is irreversible (H-218).** Deleting records from V (e.g. those that should not
have been loaded) requires `PURGE_DEST`. Vault has **no recycle bin** for object records: a deleted record
cannot be recovered (source: <https://medical.veevavault.help/en/gr/33784/>), and the deletions endpoint
keeps only the id and the deletion date, for 30 days. So `purge-dest` is **irreversible**, and the project
ledger is the only record of what was deleted. The previous version assumed a restorable recycle bin in
Veeva (H-64). Deleting a record referenced by others is blocked by Vault (a cascade-delete endpoint
exists; CRUCIBLE does not use it).

### 5.9 Migration mode and post-load tasks (H-212)

> **Only with `sink_vault_objects` (H-240).** The EDC sinks have no Record Migration Mode; their post-load
> tasks (for example rules reactivated by the Migrator pipeline) are listed per sink in `docs/23` §5.

- Migration mode is a **declared, per-object plan choice** (`ObjectCapabilities.migration_mode`,
  `docs/05` §1), shown at sign-off 1 (§2.16). It is the same in the rehearsal and in production (§4.5). In
  Veeva, the broker sends the migration-mode header only for the objects that declare it, and the
  No Triggers header only where `no_triggers` was approved at sign-off 1 (`docs/09` §3.3).
- The migration user's "Record Migration" permission is checked at run-level GATE 0 (#16) and in the
  rehearsal.
- Migration mode skips things that the destination owner has to do afterwards. CRUCIBLE declares them as
  **post-load tasks for the destination owner**, listed in the GATE 5.5 report and in the close act:
  - entry actions skipped by migration mode;
  - no status cascade;
  - resetting the starting numbers of auto-numbered names (custom names still advance the counter, and
    failed creates increment it).
- With triggers on (the default), Vault triggers still run under migration mode; their effect on fields is
  handled as `server_managed` (GATE 5.5).

### 5.10 Load path in Veeva (H-213)

> **Only with `sink_vault_objects` (H-240).** This is the secondary sink for non-casebook Vault objects.
> The EDC load paths are in §5.11.

- The broker loads through the REST bulk endpoint **`/vobjects`** (create/upsert object records), with
  `max_batch_records = 500` (Vault's limit is 500 records and 50 MB per request) and `idParam` on the
  object's unique `idempotency_field`. Vault Loader is not used by the engine (from API v26.2 it runs
  parallel chunks and does not guarantee load order).
- **Pre-send assertion:** the idempotency keys within a batch are unique. A duplicate `idParam` value in
  one batch fails the whole batch, so the broker refuses to send such a batch (it is a defect of ours).
- **Response mapping** to `final_row_status` (`docs/03` §6.3):

| Vault response per record | `final_row_status` |
| --- | --- |
| Success, `event = created__sys` | `LOADED_CREATED` |
| Success, `event = updated__sys` | `LOADED_UPDATED` |
| WARNING "no changes in values" (no-op) | `LOADED_UNCHANGED` |
| Failure | `DEST_REJECTED` |

- **Raw objects:** a uniqueness error fails the whole batch, and parent references must be by `id`
  (resolved per identity, §2.7 item 4).

### 5.11 The sink: package or API load (H-223, H-240)

The load step is a **pluggable sink**, declared once per destination identity (`docs/03` §14.1; detail in
`docs/23` §5). GATE 5 starts under the same preconditions (§5.1) whatever the sink.

| Sink | What GATE 5 does | Status |
| --- | --- | --- |
| `sink_edc_migrator_package` | Writes the **loader package documented publicly** for the vendor's EDC Migrator: one UTF-8 CSV per form definition, the events CSV, `queries.csv`, `attributes.csv` and the YAML mapping files, plus the manifest `crucible.migrator_package.v1` with the hash of every file (event `PACKAGE_WRITTEN`). The existing load operation runs it **unchanged** | **Primary**. ⚠️ The exact column schemas of the Migrator templates are unverified (`docs/23` §12) |
| `sink_edc_api` | Loads directly through the **public Clinical Data API**: subjects, event dates and did-not-occur, form data, submit, queries. For small loads and top-ups | EDC sink |
| `sink_edc_internal` | Calls an **interface** for an internal loader the vendor may plug in. CRUCIBLE ships no implementation | Interface only |
| `sink_vault_objects` | `/vobjects` load of non-casebook Vault objects (§5.9, §5.10; H-212, H-213, H-214, H-216) | Secondary |

**Per-sink limits (H-240).** The broker or the package writer enforces them before sending; a batch or
file that would exceed one is split, never sent to fail:

| Sink | Limits (public documentation) |
| --- | --- |
| `sink_edc_migrator_package` | Each file < 4 GB; per-study load and volume limits of the Migrator (7 loads and 100 GB per study); hyphen-minus only; UTF-8 |
| `sink_edc_api` | 100 subjects or events per call; 25 forms × 100 items per set-data call; burst limit per 5-minute window; 20 logins per minute |
| `sink_vault_objects` | 500 records and 50 MB per request (§5.10) |

- **What is declared honestly (H-223).** Rule deactivation during the load and the migration provenance
  fields are documented only for the Migrator path; the public API has no original-user or original-date
  fields on data endpoints. Signatures, freeze and lock have no public API endpoint, so with `sink_edc_api`
  those attributes go to the loss register unless carried by the Migrator path. Fully replacing the
  vendor's loader would need internal capabilities that public documentation does not expose.
- **The `/vobjects` text output stays as the secondary sink** (`sink_vault_objects`): nothing of §5.3–§5.10
  is removed for it.
- **Response mapping.** With `sink_edc_api`, per-call results map to `final_row_status` as in §5.10, with
  one difference: the public API returns `SUCCESS:UPDATED` even when nothing changed, so the response alone
  cannot give `LOADED_UNCHANGED` (`docs/23` §5.2). With `sink_edc_migrator_package`, the status of each row is set by the
  readback of §5.12; the vendor's migration reports (counts only) are attached as evidence.

---

## GATE 5.5 — Post-load reconciliation

- Readback of each block from the destination and field-by-field comparison against B, **after
  normalizing** what was read with the field type's `readback_normalize` (`docs/21` §2). Without that rule,
  precision, time zone or the order of a list would give false `READBACK_MISMATCH`. In Veeva,
  `readback_normalize` covers whitespace trimming, number scale padding, UTC DateTime and lowercase
  booleans (H-216).
- **The readback covers 100 % of the loaded keys (H-208).** It is the guarantee and is never sampled at
  GATE 5.5 (sampling is allowed only in intermediate rehearsals, §4.5).
- The fields that the destination **modifies on its own** (default values, triggers, `server_managed`) are
  not compared against B: they are listed as such in the report.
- **Without doubling the cost, when the destination allows it:** if the contract declares
  `aggregate_readback = true`, the destination computes **its own aggregates** per object and field,
  filtering by the block's idempotency keys; aggregates are compared with aggregates and the comparison goes
  down to rows only if they disagree.
- **If it does not allow it (Veeva, H-216):** readback by idempotency key in batches with the VQL value-list
  filter **`CONTAINS`** (not `IN`, which in VQL is only for relationship subqueries; `docs/09` §5.1.1):
  - each query is sent by **POST** and sized to the **50,000-character** limit of a POST query;
  - at most **5 concurrent queries** (Vault's limit per user and vault);
  - the readback **resumes from the last key** read, never from a cursor (cursors last at most 72 h and are
    not guaranteed);
  - read-after-write consistency after bulk writes is ⚠️ unverified: a mismatch is **retried with backoff**
    before it becomes `READBACK_MISMATCH`.
- **In both cases**, a **sample materialized by us** of 10⁴ rows per object, read in full.
- **It re-closes the invariants, including the destination's rejections (H-181, H-190):**

  ```text
  |rows of B|   = |sent| + |held (load_hold)| + |not_resent|
  |sent|        = |created| + |updated| + |unchanged| + |rejected by the destination|
  |ledger rows written by this run|        = |created| + |updated| + |unchanged|
  |cr1- records in V (this identity)|      = |ledger rows without purged_event|     (docs/22 §3.4)
  ```

  - **not_resent** = rows whose key is already in the ledger with the same `b_row_digest` (a child run that
    resends only 6 of ≈ 1.2 M rows, or `UNCHANGED` keys under `--scope delta`).
  - Created and updated go **separately** (H-80): with `upsert` or a corrective reload, adding "accepted" to
    "pre-existing" counted updated records twice. `unchanged` is the per-record no-op of §5.10 (H-213).
  - The former third equation (`|in V according to the ledger| = created + updated + pre-existing
    untouched`) had two definitions and "pre-existing untouched" was undefined. It is replaced by the
    per-run equation and the project-wide equation above (H-190).

- **It closes against the project ledger (H-108).** The last equation does not look only at the keys of
  this run, but at the ledger of the identity (`project/ledger/<identity>/`, `docs/22` §3): what CRUCIBLE has
  written to that identity in **all** runs. That way a record loaded by an earlier (or abandoned) run that
  this run no longer sends does not disappear from the counts. GATE 5 appends each record to the ledger as a
  new segment when it receives the destination's response (§5.0, H-201); GATE 5.5 marks it as read back
  (`docs/22` §3.3) and **compacts** the segments into one version.
- Each row receives its final status (`final_row_status`, `docs/03` §6.3).
- If something does not add up, it goes back to GATE 5 **only** for the affected blocks, **once**.
- **No loop between GATE 5.5 and GATE 5 (H-116).** If a `READBACK_MISMATCH` **repeats** after reloading, it
  is not a load failure: the destination changes the field on its own (a trigger, a default value). That
  mismatch does **not** go back to GATE 5. It goes to one of two exits:
  - to the **contract**: the field is declared `server_managed` (re-baseline, §2.14) and is no longer
    compared;
  - to the **corrective reload** (§5.8), if what was wrong was our value.
- The report lists the **post-load tasks** for the destination owner (§5.9, H-212).
- For the EDC target, the readback and the comparison are value-level, as in §5.12. The VQL readback
  above applies only to `sink_vault_objects` (H-216, H-240).

### 5.12 Value-level reconciliation for the EDC target (H-229, H-230)

Value-level reconciliation is **CRUCIBLE's core value** for the EDC target: the vendor's migration reports
give counts only (H-230). After the load (and after each rehearsal, §4.5.2):

1. **Read back.** The study data extract (CSV or SAS) and the **audit trail export** of the study
   (`docs/23` §8). Whether the Clinical Data API exposes these jobs in every release is ⚠️ unverified
   (`docs/23` §12); without it the files are produced by the study team and imported, with their hash
   recorded.
2. **Normalize** what was read with `readback_normalize` per item type (`docs/21` §2): code vs label,
   date and `UN` parts, DateTime zone, numeric precision, whitespace.
3. **Compare item by item** with B, by structural key (§2.17.3). 100 % of the loaded keys (H-208).
4. **Compare counts** per hierarchy level (sites, subjects, event groups, events, forms, item groups,
   items) and **attribute counts** (signed, frozen, locked, SDV, DMR) with the GATE 4 counts (§4.8).
5. **Classify every difference** (H-229):

| Class | What it is | Outcome |
| --- | --- | --- |
| **Migration difference** | The value in V is not the value in B, and no rule of the design explains it | `READBACK_MISMATCH`: goes to §5.8 (corrective reload) or to the contract, as above; never accepted silently |
| **Rule effect** | A derived value or a system query created by a rule of the design after the load | `RULE_EFFECT`. Matched to a rule in the **SDS rule list** when available; otherwise **flagged for review**, never silently accepted. CRUCIBLE does not execute Vault rules |

Then the archive is **joined**: the Vault identity of each loaded record is added to the join key index of the
   audit archive (§1.9), so legacy audit trail and migrated data can be re-joined.

The GATE 5.5 report shows the counts, the differences by class, the rule effects with their rules or
review state, and the signed loss register (§4.5.1).

After GATE 5.5 and the end-to-end lineage closure (§5.13), the run and the project are closed with the
**close act** (`docs/22` §6; see §9.2).

### 5.13 A → B → V end-to-end closure (final validation) (H-251)

The very last validation, after the value-level reconciliation of §5.12 and before the close act. It joins
the pre-load closure (§4.9) with what V holds.

- **From A to V.** For every cell of A that reaches B, the expected target value is
  `readback_normalize(wire_encode(transform(A)))` (`docs/21` §2, `docs/23` §4) and must equal the value read
  back from V at the **structural key its lineage names** (`docs/23` §2.1).
- **From V to A.** Every value of V written by CRUCIBLE (ledger of the identity, `docs/22` §3) traces back to
  cells of A through its lineage record. A value in V that CRUCIBLE did not write (pre-existing casebooks,
  site entry after the freeze) is listed and never compared (`docs/23` §8.4).
- **Differences.** The only accepted difference is a classified `RULE_EFFECT` (explained by a design rule,
  `docs/23` §9). Any other difference blocks the close: it goes to the corrective path (§5.8) and the
  closure is recomputed over the reference-run state.
- **100 % of cells, two computations.** Never sampled; streaming merge-join by key; engine and `verifier-py`
  must agree; SLO in `docs/15` §5.
- **Result.** Root **`lineage_root_abv`** (`crucible.lineage.v1`, `docs/20` §11.8), recorded in
  `LINEAGE_CLOSED` (closure `abv`) and **required by the close act** (`docs/22` §6.2 criterion 12).

---

## 7. The coverage matrix (the central invariant)

Checked at **every gate**; its failure is **hard**.

### 7.1 Invariants in both directions (H-10, H-56)

Let `nA(d)` be the number of cells of A with `a_cell_disposition = d` (`docs/03` §2.1) and `nB(o)` the
number of cells of B with `b_cell_origin = o` (§2.2). **Both are partitions**: each cell has exactly one
value, assigned with the precedence written in `docs/03`.

```text
A → B  (nothing from the source is lost)        — cell and column: per table of A
  Per cell:    |cells of A| = Σ_d nA(d)
               (after sign-off 1: nA(deferred) = 0;
                when sign-off 2 is signed: nA(pending_decision) = 0)
  Per column:  each column of A has exactly one column disposition (docs/03 §2)

A → B  per row                                   — per pair (source table, target object)
  For each pair p:
    |rows of A of the table| = |reach B through p| + |pending_decision in p| + |rejected in p|
                               + |quarantined in p| + |exploded_empty in p|
  Tables that feed no object: all their rows, with all their cells dropped

B → A  (nothing appears out of nowhere)          — per pair (source table, target object)
  Per cell:    |cells of B| = Σ_o nB(o)          (shadow columns do not count)
  Per row:     |rows of B|  = |consumed by the pair| + Σ (n_expansion − 1) over T6 rows

Load                                             — per target object
  |rows of B| = |sent| + |held (load_hold)| + |not_resent|                          (GATE 5, H-181)
  |sent|      = |created| + |updated| + |unchanged| + |rejected by the destination| (GATE 5.5)
```

**For the EDC target the pair is (source dataset, form) (H-225).** Every invariant above that says "per
pair (source table, target object)" is checked per **(source dataset, form)** pair: in XP-301, (`DM`,
`DM`), (`VS`, `VS`), (`LB`, `LB`), (`LBLOC`, `LB`), (`AE`, `AE`), (`CM`, `CM`) and (`SV`, events).
Extra terms close the EDC invariants: rows of a dataset that feeds no form are `ARCHIVED_ONLY` when the
sponsor declined its design change, or `NOT_MAPPED` with a `NO_INFORMATION` proof (counted per dataset,
`docs/03` §6.3), and cells of a column with no target item are `dropped` with their outcome
(`NO_INFORMATION` or `SPONSOR_DECLINED`). Queries and attributes close their own count:
`|legacy queries| = |carried| + |QUERY_NOT_TRANSFERABLE|`, and the same for attributes.

**Row outcome invariant (H-250).** Per pair, at sign-off 2 and at the close act:

```text
|rows of A in p| = |LOADED (direct, CORRECT, placed by assign_unscheduled)| + |NO_INFORMATION|
                   + |SPONSOR_DECLINED|
|quarantined in p| = 0      |SKIP on rows not NO_INFORMATION| = 0
at close: |DEST_REJECTED| + |HELD| = 0, or every such row SPONSOR_DECLINED with the sponsor's sign-off
```

**Source outcome invariant (EDC, H-249).** Counted per source column, per source dataset and per source
codelist value, checked at sign-off 1, sign-off 2 and the close act:

```text
|source columns|         = |MAPPED| + |NO_INFORMATION| + |NEW_ITEM| + |SPONSOR_DECLINED|
|NO_INFORMATION|         = |EMPTY| + |REDUNDANT| + |TECHNICAL|          (each with a proof over 100 % of rows)
at sign-off 2:  |NEW_ITEM not applied| = 0   and   |SPONSOR_DECLINED waiting for sign-off| = 0
|dropped columns|        = |NO_INFORMATION| + |SPONSOR_DECLINED|         = |data_item entries in the register|
```

- A `NEW_ITEM` column whose change is applied and re-baselined is mapped to its new item: its cells are
  `consumed` and it is counted as **carried** in every invariant above, like any mapped column.
- `SPONSOR_DECLINED` is counted where the old `ARCHIVED_ONLY` was counted: per dataset for whole datasets,
  as `dropped` cells for columns, never inside a pair.

**The per-row invariant is per pair (H-105).** With `object_split` a row of a wide dataset (illustrative
`VSDM`, §2.2) can reach B for form `DM` and stay T5 for form `VS`. Counted "per table", that row would be both among the consumed
and the pending ones, or in neither. Per pair, each row is in exactly one term. The disposition of its
**cells** is still a single one (`docs/03` §2.1.1), so the per-cell invariant does not change. With
`table→object` there is a single pair and both forms coincide. Rows rejected or quarantined by inheritance
from a parent (`PARENT_REJECTED`, `PARENT_QUARANTINED`, §2.7) are in the `rejected` and `quarantined`
terms.

**The `not_resent` term (H-181).** A row of B whose key is already in the project ledger with the same
`b_row_digest` is not sent again: a corrective child run that fixes 6 rows does not resend the other
≈ 1.2 M, and under `--scope delta` the `UNCHANGED` keys are not sent (§5.4). Without this term the load
invariant would fail for every child run. Those rows take their `final_row_status` from their **reference
run** (the last writer in the ledger, `docs/22` §6.3).

The load terms correspond to `final_row_status` (`docs/03` §6.3): created (`LOADED_CREATED`), updated
(`LOADED_UPDATED`), unchanged (`LOADED_UNCHANGED`, H-213), rejected by the destination (`DEST_REJECTED`) and
held (`HELD`).

**Worked example** (test 3 checks it with these figures). A 10-row excerpt of the XP-301 source dataset
`DM`, with 4 columns: A `USUBJID`, B `RECORDID` (legacy internal record id), C `BRTHDTC`, D
`ETHNIC_OTHER_TEXT`. The plan, against casebook version 2, maps A → the subject component of the structural
key, C → item `BRTHDAT` and D → item `ETHOTH` of form `DM` (added by the applied design change, §2.17.5,
H-249); it leaves B `dropped` as `NO_INFORMATION` / `TECHNICAL` (the legacy id is kept in the audit
archive's join key index, §1.9; one register entry); and it adds an item with `constant`
(illustrative: `DMPERF = Y`; item names follow the V_vault design, `docs/25` §2). One row is T5 (an exact
copy of another row of the excerpt, `DUPLICATE_ROW`, identical on every cell, so `NO_INFORMATION`) and the
Supervisor decides to reject it (`SKIP`, allowed only for such rows, H-250); until that decision its 4
cells are `pending_decision`. To keep the figures small, the other components of the structural
key (site, event, form, sequences) are left out of the count; in a real plan each one is also a `derived`
or `constant` cell of B (§2.17.3) and enters the B → A sum the same way.

| Concept | Calculation | Value |
| --- | --- | --- |
| Cells of A | 10 × 4 | 40 |
| `rejected` (all the cells of the rejected row; takes precedence over `dropped`) | 1 × 4 | 4 |
| `dropped` (`RECORDID` in the remaining 9 rows) | 9 × 1 | 9 |
| `consumed` (`USUBJID`, `BRTHDTC` and `ETHNIC_OTHER_TEXT` in the remaining 9 rows) | 9 × 3 | 27 |
| Σ | 4 + 9 + 27 | **40** ✓ |
| Rows of B | 9 consumed + 0 expansions | 9 |
| Cells of B | 9 × 4 fields (subject key, `BRTHDAT` and `ETHOTH` `derived` 27 + `constant` 9) | **36** ✓ |
| Source outcomes (H-249) | `MAPPED` 3 (A, C, D) + `NO_INFORMATION` 1 (B, `TECHNICAL`) + `NEW_ITEM` 0 open + `SPONSOR_DECLINED` 0 | **4** columns ✓ |

> Without the B→A direction, `constant(value)` and `split` produce cells **with no explanation**. The
> previous version mixed cells of A and of B in a single enum (`constant` and `split_part` inside the
> partition of A), so Σ did not add up as soon as there was a constant; nor did it say which code a
> `dropped` cell of a rejected row received, nor did it count the rows of an empty `explode`, nor the rows
> held at load time.

### 7.2 Final closure in GATE 5.5

GATE 5 rejects records; without closing again, the final report would not add up.

The invariants of §7.1 close **counts**. The cell-level proof that every datum of A reaches V and every value
CRUCIBLE wrote to V comes from A is given by the two lineage closures: B ↔ A before the load (§4.9,
`lineage_root_ab`) and A → B → V after the readback (§5.13, `lineage_root_abv`) (H-251).

### 7.3 How it is checked at no cost

Aggregates per block × column. It goes down to cells only when the aggregates do not add up.

### 7.4 Storage — 4-bit disposition code

One row per cell would be 12 GB at 10⁹ cells. **It is not stored that way:**

- A vector of **4 bits per cell** with the `a_cell_disposition` → **500 MB uncompressed** at 10⁹ cells.
- Extremely repetitive → with RLE + zstd, **30–120 MB expected**.
- **The address is not stored: it is reconstructed** (`block × rows_per_block + ordinal`), because it is a
  pure function.
- The **reason** is stored only for cells that are **not** `consumed`:
  `coverage/exceptions/<source object>/<block>.parquet` with `(ordinal, col, reason_code)`. It contains no
  values, so it is not PHI.

> Result: the full matrix fits in **less than 150 MB** at 10⁹ cells.

---

## 8. Transformation accuracy

### 8.1 The required coverage

The threshold is set in **records** (`max_manual_review_records`, 50 by default). The table translates that
threshold into the per-cell coverage it implies **in the worst case of one bad cell per record**; it is an
illustrative bound, not a second threshold (H-93).

| Volume | Max. manual (records) | Implied per-cell coverage |
| --- | --- | --- |
| 10⁶ cells | 50 | ≥ 99.995 % |
| 10⁷ cells | 50 | ≥ 99.9995 % |
| 10⁹ cells | 50 | ≥ 99.999995 % |

### 8.2 EXACT coverage, not estimated

Sampling cannot predict 5·10⁻⁸. **It does not need to:** profiling already walked **all** values (§1.5.1)
and the rulepack is applied **once per distinct value with its count**:

```text
uncovered_cells = Σ over uncovered distinct values ( value_count )
```

It is a **count**, not an extrapolation. It gives the coverage **per cell**; the count **per record** of
§8.3 comes from the full dry run (§2.10).

### 8.3 `manual_review_count` (SINGLE DEFINITION)

Number of **records** (rows of A) that require an **individual decision**, that is, that fall in one of
these four categories **and are not covered by an approved policy**:

1. **Orphan** — `resolve_ref` with no parent in B or in V.
2. **Corrupt** — breaks a hard constraint of the destination.
3. **Ambiguous** — shape with more than one candidate rule.
4. **Required missing** — without an approved default value.

Formal definitions (H-57):

- **Pattern:** the set of cells that share `(column, reason_code, shape signature)`. A **policy** is
  approved on a whole pattern (`docs/07` §4) and covers all its cells.
- **A row counts** if it has **at least one** cell in one of the four categories that is **not** covered by
  a policy. It counts **once**, whatever cells it has.
- **Rows inherited from a parent do not count (H-183).** A child row that inherits `PARENT_REJECTED` or
  `PARENT_QUARANTINED` (§2.7), or that waits for a `pending_decision` parent, is not counted: the decision
  is the parent's. Only the parent counts.
- **Relationship with the profiles:** a row with ambiguity **covered** by a policy is **T3** and does not
  count; a row with ambiguity **without** a policy is **T5** and does count (`docs/06` §3). The previous
  version defined T3 and T5 with the same condition, and T3 was unreachable. The T4/T5 boundary is the
  mechanical rule of §3.5 (H-192).
- **What happens to the rows that count (H-100).** They are the T5 rows: their cells stay
  `pending_decision` (`docs/03` §2.1) until someone decides on each one (`CORRECT`, `SKIP` or `QUARANTINE`,
  in bulk with `crucible review-rows`, `docs/11` §3.5), or a policy on their pattern places them (for example
  `assign_unscheduled`, H-250). `SKIP` only for `NO_INFORMATION` rows; `QUARANTINE` only until sign-off 2. Sign-off 2 is not signed with pending ones
  (§4.5.1). Before, they were rejected automatically and nothing forced anyone to look at them.
- **Predicted** in GATE 2 (§2.10), with the current plan and policies, by full dry run.
- **Policies are part of the plan, but they have their own hash (H-102).** Deciding a policy in the queue
  during GATE 3 is an **amendment**. Decided policies accumulate in the **"Pending amendment"** tray and are
  applied **together**, N policies at once (artifact `crucible.amendment.v1`, `docs/20` §3.5; events
  `AMENDMENT_PROPOSED` and **`AMENDMENT_APPLIED`**). **The amendment has no separate signature (H-210b):**
  `amend apply` is mechanical, the event `AMENDMENT_APPROVED` is removed, and sign-off 2 shows the amendment
  item by item (§4.5.1). A full sign-off 1 stays required for mapping and operation changes (§3.2.6). The
  amendment does **not** change the `plan_hash`: it changes the `policy_hash` of the pairs it touches
  (§3.6), and only the tranches with rows of its patterns are re-queued. The prediction is recomputed for
  those patterns (§2.10).
- **Observed** in GATE 3.2 (§3.2.5), without counting the rows touched by interventions.
- Threshold: `max_manual_review_records` (50 by default).
- **Predicted ≠ observed (with the same inputs) is a defect of ours**, not of the data.

### 8.4 The four principles

| # | Principle | Consequence |
| --- | --- | --- |
| **P1** | No lossy op without a declaration and an exact count | Without that, the plan does not compile |
| **P2** | Every rule total over the observed shapes | A gap belongs to the rulepack: it is fixed in GATE 2 |
| **P3** | Ambiguity is never resolved by guessing | It is the most silent way to corrupt |
| **P4** | Exact round-trip where reversible is declared | If it says reversible, B→A′ reproduces the RAW layer of A |

### 8.5 Stratified dry-run sample

- Per **observed shape** of each column, up to `k` per shape.
- Mandatorily the extremes (min, max, longest) and one point per quantile bucket. They are shown on screen
  to whoever has `READ_PHI`; they are **never** written to a manifest.
- Deterministic **by hash of the key**.
- Disjoint from the sample used to tune rules (otherwise `expected_conformance` would be circular).
- The 20 examples of the date confirmation of sign-off 1 come from here, prioritizing **ambiguous** shapes
  (day ≤ 12 and month ≤ 12).

---

## 9. State machine and automatic progress

It **progresses on its own** only if **all four** hold:

1. preconditions
2. invariants and coverage matrix (both directions)
3. both auditors agree
4. decision queue empty

(The former fifth condition, "no SPC signal", is removed together with SPC, H-210e.)

It **stops dead** if any of them fails. Each stop produces a signed report with `reason_code` and a
notification **to the role that has to act**, which stays in the **notification centre** of `docs/10`
(section "States, notifications and resumption"; the earlier reference to `docs/10` §14, the Load screen,
was wrong, H-173).

### 9.1 Human unavailability policy

| Mode | Behaviour |
| --- | --- |
| `hold` | The machine waits (default, see I12 in `docs/17`) |
| `proceed_flagged` | Progresses with `UNRESOLVED_FLAGGED` patterns, and **sign-off 2 cannot be signed** until they are resolved |

`proceed_flagged` **never** allows loading an unresolved pattern into the destination.

### 9.2 After GATE 5.5: closure (H-109)

The state machine does not end at GATE 5.5. The result is accepted by a person, not by the tool:

- The run that delivers the migration moves to `CLOSED` and the project is closed with the **close act**
  (`crucible.close_act.v1`), signed by a Supervisor **and** a Release (`APPROVE_CLOSE`, event
  `PROJECT_CLOSED`).
- The act carries the final status of each row (`final_row_status`, `docs/03` §6.3), the criteria for
  "done" (destination rejections and holds, zero or accepted one by one), the purge hold before purging
  (formerly the correction window, H-176), the post-load tasks for the destination owner (§5.9) and the
  list of what is retained. For the EDC target it also carries the signed loss register (§4.5.1) and the
  hash of the audit archive with its join key index (§1.9, H-228).

Normative detail in `docs/22` §6. The rollback actions (withdrawing a sign-off, abandoning a run,
cancelling a job) are in `docs/22` §7.
