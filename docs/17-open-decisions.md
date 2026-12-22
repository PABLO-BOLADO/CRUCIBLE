# 17 — Open decisions (pending confirmations)

> **None of these decisions blocks Phase 0.** All have a reasoned default value. If you say nothing, the
> values in the "Default" column are used. If you say something different, it is recorded as a design
> decision with its justification. **I13 is closed by H-222** (round 5): the target is Vault EDC casebook
> data; only the client's exact environment remains to confirm. Round 5 adds **I16–I21**, the items still
> unverified after round 5 (`docs/19` §12.5); each is a spike item with a safe default, and none is assumed.

---

## I1 — Volume profile

| | |
| --- | --- |
| **Question** | At what scale is "finishes in a reasonable time" measured? |
| **Default** | `realistic` = 10⁷ cells · `scale` = 10⁹ cells |
| **Why** | 10⁷ is the size of a real medium study; 10⁹ is the ceiling of a large longitudinal study. The SLOs of `docs/15` §5 are declared at 10⁹ |
| **How it is closed** | `crucible bench --profile scale` on your machine |
| **Impact if it changes** | Only the SLOs. The architecture does not change |

---

## I2 — Who signs the GATE 4→5 sign-off

| | |
| --- | --- |
| **Question** | Can the same person sign off GATE 2→3 and GATE 4→5? |
| **Default** | Yes, the same person, **and it is recorded as a deviation** if the destination (Veeva / regulatory) requires segregation of duties |
| **Why** | In a migration done by a single person, requiring two different signatures means one of them is fictitious. A real signature and a declared deviation are better than two signatures from the same hand in disguise |
| **How it is closed** | Confirm whether the destination requires segregation. If it does, the system **already supports it** (capabilities in `docs/03`) |
| **Impact if it changes** | Only the capability configuration. The code does not change |

---

## I3 — Domain of the synthetic study

| | |
| --- | --- |
| **Question** | What shape does A have so that the realism is real? |
| **Default** | Cohort (subjects) + laboratory (results per visit) + events (adverse, concomitant) · 15–30 years · with **encoding drift** halfway through the study |
| **Why** | It is the shape that produces **all** the hard cases: composite keys, changing units, recycled codes, ambiguous dates, parent-child hierarchies, fields that are picklists in the destination |
| **How it is closed** | You can say "I want another domain" (e.g. devices, pharmacovigilance) and the generator is adjusted. The tool does not change: it is already generic |
| **Impact if it changes** | Only the synthetic generator (`docs/15` Phase 0.5) |
| **Round 5 (H-236)** | The synthetic study now takes the shape of a legacy EDC export: the four test sets V_vault, A_control, B_poor and C_massive (`docs/25`), and the reference study XP-301 (= C_massive, `docs/10` §0.3). The default above still describes the hard cases they must contain |

---

## I4 — `max_manual_review_records`

| | |
| --- | --- |
| **Question** | How many rows can a human review per sign-off session without becoming negligent? |
| **Default** | **50** |
| **Why** | It is the threshold at which human review stops being real. If the system asks for more than 50, the problem **is not the human's**: the column should go to a T3/T4 pattern |
| **How it is closed** | Adjusted in `config/crucible.toml` |
| **Impact if it changes** | Only the threshold that triggers "this cannot be reviewed by hand, a policy must be decided" |

---

## I5 — WIP per Kanban column

| | |
| --- | --- |
| **Question** | How many cards can there be in a column at the same time? |
| **Default** | `n_workers` (6 on your machine) |
| **Why** | More WIP than workers adds no parallelism; it only adds intermediate state and makes the board less readable |
| **Exception** | `ARBITRATED` has WIP 1 **by design**: it is where the two verdicts are compared and it must be sequential |
| **Impact if it changes** | Only performance and board readability |
| **When it applies** | The Kanban is **out of the MVP** (H-143, `docs/15` §1); in the MVP tranches are dispatched from a simple queue |

---

## I6 — `batch_rows`

| | |
| --- | --- |
| **Question** | How many rows per in-memory batch? |
| **Default** | **65 536** |
| **Why** | It is the size at which Arrow's per-row cost stops improving and peak memory stays manageable with wide data |
| **How it is closed** | `crucible bench --profile smoke` and the elbow is chosen |
| **Impact if it changes** | Performance and peak memory. It does **not** affect the result: digests are per cell and per row, not per batch |

---

## I7 — Rulepack rule format

| | |
| --- | --- |
| **Question** | TOML, YAML or JSON? |
| **Default** | **TOML** (`docs/13`) |
| **Why** | Human-readable, without significant indentation (YAML), with comments (JSON has none), and already in the Rust ecosystem |
| **Impact if it changes** | Only the rulepack files; the engine reads an already parsed tree |

---

## I8 — Does the readable notation carry the block?

| | |
| --- | --- |
| **Question** | `LB!C301877` or `LB!b1:C301877`? (H-222: examples use study XP-301, `docs/10` §0.3) |
| **Default** | **No block** |
| **Why** | **Citation stability.** If the address carried the block, changing `rows_per_block` would break **every** address cited in already signed reports. The block is **derived**: `block = (row − 1) / rows_per_block` |
| **Where the block does appear** | In the reports, as `b` + base-36 (`b0`…`b1`), which is a display identifier, not an address |
| **Impact if it changes** | Breaks citation compatibility between report versions. **Not recommended** |

---

## I9 — Transformer date library

| | |
| --- | --- |
| **Question** | `chrono` or `jiff`? |
| **Default** | **`jiff`** (time zones with an embedded, versioned IANA database; explicit DST arithmetic) |
| **Why** | The main risk in longitudinal medical data is DST and historical zone changes. The version of the zone database is recorded in the manifest |
| **Impact if it changes** | Only `pipeline`. Auditor 2 uses its own minimal implementation (`docs/01` §2.1); the **zone database** is shared, in the same version, and it is a declared blind spot (`docs/08` §2.1, H-138) |

---

## I10 — PDF/A generation

| | |
| --- | --- |
| **Question** | Which library generates the report's PDF/A? |
| **Default** | Generate **PDF/A-2b** from the report JSON with a network-less Rust library (candidates: `printpdf`, `krilla`; **unverified**), validated with veraPDF in the local CI (JRE and veraPDF vendored, `docs/15` §2) |
| **What is signed (H-146)** | **The report JSON**, which is the canonical evidence and is reproducible. The PDF/A is **not** byte-for-byte reproducible (internal dates, identifiers, library compression), so it is neither signed nor compared: it is **registered by its hash** in an event together with the hash of the JSON it comes from |
| **Font** | An **OFL**-licensed font, **embedded** in the PDF (PDF/A requires it) and vendored with its hash; never a system font |
| **Impact if it changes** | Only the rendering; the report JSON remains the evidence |

---

## I11 — Readable or hashed `external_id`?

| | |
| --- | --- |
| **Question** | Does the idempotency field in V carry the readable natural key (`ST01-4471`) or the keyed hash (`b3:44d1…`)? |
| **Default** | **Keyed hash** |
| **Why** | The natural key may be a patient identifier; the hash reveals nothing and is stable (`docs/04` §5.3) |
| **Against** | In Vault, a user does not recognize the record by its `external_id`. If the destination already uses readable keys, `natural` is chosen in the plan (`docs/20` §2) |
| **Which field** | The object's declared `idempotency_field`, which the contract snapshot verifies exists, is unique and is ≤ 255 characters; nothing assumes `external_id__v` (H-214) |
| **Impact if it changes** | Only the value of the field; stability across plans is kept in both modes |
| **Round 5 (H-240)** | Applies to the secondary sink `sink_vault_objects` only. Casebook data is identified by its structural keys `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)` (H-225) |

---

## I12 — Mode when the human is unavailable

| | |
| --- | --- |
| **Question** | `hold` or `proceed_flagged` by default? |
| **Default** | **`hold`** |
| **Why** | `proceed_flagged` gets work done earlier but reaches sign-off 2 with pending patterns; with `hold` the state is always simple to explain |
| **Impact if it changes** | Only the total time of the run |

---

## I13 — Which Vault application is the destination (narrowed by H-219; **closed by H-222**)

| | |
| --- | --- |
| **Closed (H-222, round 5)** | The primary target is **Vault EDC casebook data** of a study whose design was built in Vault's study designer (hierarchy Site > Subject > Event Group > Event > Form > Item Group > Item, `docs/23` §2). The contract is the study design: the Casebook Design Export (CDE) and optionally the SDS (`docs/23` §3, H-226). `/vobjects` stays as the secondary sink `sink_vault_objects` for non-casebook Vault objects (H-240). H-219 is superseded |
| **Still to confirm (not a blocker of the core)** | The client's **exact environment** per study: study design and casebook version, Vault release, which sink is used (`sink_edc_migrator_package` or `sink_edc_api`, `docs/23` §5), and the study environments mapped to the identities `test` and `prod` (H-231). Confirmed per study at intake (`docs/24` §2), before its rehearsal |
| **Text below** | Round-4 record, kept for history. It no longer applies |
| **Question** | Which Vault application does the client actually use for the target data, and which concrete objects receive it? Are they raw objects (formerly High Volume Objects)? |
| **Already decided (H-219)** | CRUCIBLE targets **Vault object records loaded through `/vobjects`** (for example Clinical Operations objects, with Study Migration Mode as an option; <https://general.veevavault.dev/clinical/migrations/guides/clinical>). The project declares `target_application` at creation. An **EDC/CDMS casebook** target has no public bulk path (Veeva Services only, ⚠️ partially confirmed) and is **out of scope**: it is escalated to the vendor. The reference case (subjects, visits, lab results) is read as custom objects in a Vault that accepts `/vobjects` loads |
| **Default** | **None** for the client's application: it cannot be assumed |
| **Why it matters** | If the client's target turns out to be an EDC/CDMS casebook, the project is out of scope for CRUCIBLE. If the objects are raw objects, they have other limits (H-55; uniqueness errors fail the whole batch and parent references must be by `id`, H-213) |
| **How it is closed** | By asking the owner of the target vault and with unknown #0 of the spike (`docs/09` §0 and §9), in Phase 1 |
| **Blocks** | It must be confirmed **before Phase 5** (H-219). It does **not** block the core or the MVP, which use the generic contract |
| **Impact if it changes** | An object-record application: the Veeva adapter of `docs/09`, with the same core. An EDC/CDMS casebook: out of scope |

---

## I14 — Vault migration mode: available and granted?

| | |
| --- | --- |
| **Question** | Will the migration user have the **Record Migration** permission that enables **Record Migration Mode**, in rehearsal and in production, for the objects of the plan? |
| **Confirmed (H-212)** | The mode exists for object records: it bypasses validation except type, length and uniqueness, allows any lifecycle state, skips entry actions and status cascade, and lets you set Created By, Created Date and Last Modified; triggers still run unless **No Triggers** is also set (<https://platform.veevavault.help/en/gr/761685/>) |
| **Default** | **Not used** (`ObjectCapabilities.migration_mode = false`): each record is born in the initial lifecycle state and goes through the current triggers and validations; system metadata (created by, created date) stays with the integration user and the load date, and the report declares it not migrated. Migration mode is a **declared, per-object plan choice** shown at sign-off 1; `no_triggers` is a separate flag, off by default, approved explicitly at sign-off 1 (H-212) |
| **Why** | It is the prudent assumption: if the permission is granted, the mode is enabled per object; if it were assumed and then missing, the rehearsal and the load would fail or load something else |
| **How it is closed** | Spike unknown #17 (`docs/09` §3.3 and §9) and a formal request for the permission to the destination owner, in **both** identities. The permission is checked at run-level GATE 0 and in the rehearsal (H-212) |
| **Impact if it changes** | Only the contract (per-object capability) and the plan (which objects use it), plus the declared post-load tasks for the destination owner (skipped entry actions, no status cascade, reset of auto-number starting numbers). The `test ↔ prod` diff at sign-off 2 shows if one identity has it and the other does not |
| **Round 5 (H-240)** | Applies to the secondary sink `sink_vault_objects` only. The EDC sinks do not use Record Migration Mode; provenance on casebook data is I17 |

---

## I15 — SSPI re-authentication over the named pipe (new in round 4)

| | |
| --- | --- |
| **Question** | Does host-side re-authentication work as decided by H-198: an SSPI/Negotiate exchange over the pipe, with fresh credentials collected by the Windows credential prompt, verified **by the host**? |
| **Default** | The H-198 design (⚠️ unverified API details). The actions that need re-authentication are the "reauth" column of `docs/03` §12 |
| **Why** | Re-authentication checked by the client is forgeable, and passing a password over IPC is not acceptable (H-198) |
| **How it is closed** | A spike in Phase 0, with the pipe skeleton (`docs/19` §11.6); test 75 (`docs/15` §4.3) |
| **If the spike fails** | Escalated to you. The alternative documented by H-198 is its target model: a per-user Windows Hello/TPM key signs a host challenge, checked against `signers.toml`. A client-side check is not an option |
| **Impact if it changes** | Only the re-authentication mechanism of `docs/14` §1.3; the list of actions does not change |

---

## Round-5 open items (I16–I21)

These are the items still unverified after round 5 (`docs/19` §12.5). They come from vendor behaviour that
the public documentation does not describe in full. Each is closed by a spike (`docs/23` §12); until then the
default applies. None is assumed in a regulatory deliverable.

## I16 — Column schemas of the EDC Migrator CSV templates (new in round 5)

| | |
| --- | --- |
| **Question** | What are the exact columns, order and header rules of the Migrator CSV files (one CSV per form definition, the event CSV, `queries.csv`, `attributes.csv`)? |
| **Default** | The structure documented in the public Migrator help (`docs/23` §5.1), held as a **versioned template schema** in configuration, not hard-coded. `sink_edc_migrator_package` validates every file it writes against that schema and records the schema hash in `crucible.migrator_package.v1` |
| **Why** | The public pages point to downloadable templates; their columns are ⚠️ unverified |
| **How it is closed** | Spike against the downloadable templates and one package accepted by the loader in a test environment |
| **Impact if it changes** | Only the template schema configuration of the sink |

---

## I17 — How the Migrator receives the provenance fields (new in round 5)

| | |
| --- | --- |
| **Question** | How are Source System, Source ID, Source User, Source Type and Source System Created Date passed to the Migrator for each migrated object? |
| **Default** | CRUCIBLE carries them for every record in B and writes them where the template schema (I16) says. If the path cannot be confirmed, they stay in the legacy audit archive with the join key (`docs/23` §6), and the report declares them not set in Vault |
| **Why** | The public audit-trail reference says these fields are "set during migration", but not how they are supplied (H-223). The public Clinical Data API has no original-user/date fields on data endpoints |
| **How it is closed** | Spike with the Migrator templates (I16), or confirmation from whoever runs the load |
| **Impact if it changes** | Only the Migrator sink output; the archive keeps the provenance in any case |

---

## I18 — The Casebook Design Export (CDE) JSON schema (new in round 5)

| | |
| --- | --- |
| **Question** | What is the exact JSON schema of the CDE (event groups, events, forms, item groups, items, codelists, unit codelists, rules)? |
| **Default** | A CDE reader that accepts the subset described in `docs/23` §3 and rejects (compile error) any construct it does not know, rather than ignoring it. `contract_hash` is computed over the canonical CDE (H-226). V_vault (`docs/25` §2) is CDE-like, built from public information |
| **Why** | The public documentation says the CDE exists and how to obtain it; the detailed schema is ⚠️ unverified |
| **How it is closed** | Spike with a real CDE from a test study design; the reader is adjusted and V_vault is aligned to it |
| **Impact if it changes** | Only the CDE reader and V_vault; the canonical contract model does not change |

---

## I19 — Medidata Rave and Oracle InForm export layouts (new in round 5)

| | |
| --- | --- |
| **Question** | What exactly do Rave and InForm exports look like (ODM vendor extensions, SAS dataset layouts, query and audit exports)? |
| **Default** | Source profiles `rave` and `inform` declare the layout as **configuration** on top of the `generic_odm` and `generic_csv` adapters (H-224, `docs/24` §4). Nothing vendor-specific is hard-coded |
| **Why** | No access to these systems; their layouts are ⚠️ unverified |
| **How it is closed** | Profiling the first real export of each system at study intake; the profile is promoted like a rulepack (`PROMOTE_TEMPLATE`) |
| **Impact if it changes** | Only the source profile configuration |

---

## I20 — Study-data extract jobs through the API for readback (new in round 5)

| | |
| --- | --- |
| **Question** | Does the Clinical Data API expose the study data extract and audit trail export jobs in every release, so readback can be automated? |
| **Default** | Readback reads the **study data extract** (CSV or SAS) and the audit trail export as **files**, whether obtained by API or downloaded by a person and imported with their hash (`docs/23` §8). Value-level reconciliation (H-230) works the same on both paths |
| **Why** | The public documentation lists these job types; whether they can be started and fetched through the API in every release is ⚠️ unverified |
| **How it is closed** | Spike in a test environment |
| **Impact if it changes** | Only how readback files are obtained; the comparison does not change |

---

## I21 — Loader performance at portfolio scale (new in round 5)

| | |
| --- | --- |
| **Question** | How many studies can be loaded in parallel, and at what throughput, within the documented limits (Migrator: files < 4 GB, 7 loads and 100 GB per study; API: burst limit per 5-minute window, 20 logins per minute)? |
| **Default** | The capacity scheduler (`docs/24` §3) enforces the documented limits and starts with **one load per study at a time** and a conservative number of parallel studies; the number is raised only from measured values |
| **Why** | Throughput across many studies is not documented publicly (H-235: measured, not promised) |
| **How it is closed** | The full rehearsal and the portfolio report (`docs/24` §9) |
| **Impact if it changes** | Only the scheduler's capacity settings |

---

## Decisions closed by the audit

| Topic | Decision | Where |
| --- | --- | --- |
| UI stack | **Tauri 2** + JSON-RPC 2.0 | `docs/10` §22 |
| **Engine ↔ client transport** (H-127; refined by H-174) | **Local named pipe**, not stdio. Clients (UI and CLI) connect over a named pipe with a DACL and `PIPE_REJECT_REMOTE_CLIENTS`; the actor comes from the caller's Windows identity, not from a field of the message. **Replaces the stdio** decided in the first round (H-48): with stdio the engine was a child of the UI and died with it, and the on-disk command queue that complemented it allowed impersonating the actor (H-69). Since round 4 the server is one engine host and uses `SecurityIdentification`, not full impersonation (H-174, below). The Windows APIs cited are ⚠️ unverified until Phase 0 | `docs/01` §6; `docs/20` §7.1 |
| Identity in the MVP | Windows account; no personal signature; declared limitation; target model documented. The roles are pipe clients with their own account (H-128). The separate MVP **run account** was dropped (H-174): the host runs under the account that started it | `docs/14` §1.3 |
| Encoding of A | Two layers: lossless RAW and INTERP | `docs/02` |
| **D1 — Transport and process host** (H-174, round 4) | **One long-lived engine host per installation** behind one well-known pipe `\\.\pipe\crucible` (DACL, `PIPE_REJECT_REMOTE_CLIENTS`, actor = caller's Windows SID). The host owns all project-level state (`project.json`, the project ledger, ID counters, the project lock) and is their **only writer**; it runs one coordinator job per active run **as a task inside the host**. The egress-broker stays a separate process (the only networked one). The server uses `SecurityIdentification`; the client checks the server (`GetNamedPipeServerProcessId` + Authenticode signature) so a fake server cannot squat the pipe name. **MVP:** a detached process started by the user, under that user's account (which can technically read the data root: declared limitation, detected by hash chains and external anchors). **Target:** a Windows service with a virtual account. The scheduled-task launcher and the MVP run account are dropped. Rejected: stdio child, localhost TCP, gRPC/COM/ALPC, per-run pipe | `docs/01` §6; `docs/14` §1, §7; `docs/20` §0.2, §7; `docs/22` §1–§3 |
| **D2 — Key scope** (H-175, round 4) | **One K per project**, plus an explicit **`idempotency_domain`** (study × target vault) in `project.json`. `K_idem` belongs to the domain: a later project or wave of the same domain **imports** it from escrow, so it upserts the same records instead of duplicating them. One age data key per project (purge can crypto-shred one project; escrow is per project). K **cannot be rotated** (external IDs already live in Vault); a compromise leaks only the linkability of pseudonyms, and a re-key means a new domain and a full reload. Rejected: per installation, per run, per study only | `docs/02` §A.7; `docs/04` §5.3; `docs/14` §4; `docs/22` §1 |
| **D3 — Close act** (H-176, round 4) | The signed close act is **immutable**. `APPROVAL_WITHDRAWN` is allowed only **before both signatures exist**. After that, a problem is handled by **`PROJECT_REOPENED`** (Supervisor or Release, with reason and re-authentication; both signers notified; capability `REOPEN_PROJECT`), a corrective **child run**, and a **new** act (`sequence: 2`, `supersedes: <hash of act 1>`) signed again by both. The original act stays valid as a historical record. The correction window survives only as a **purge hold**; reopening after it is allowed only if the extract was retained, otherwise the new act declares what can no longer be verified. Rejected: withdrawal inside the window | `docs/22` §1.2, §6, §7; `docs/20` §3.6; `docs/03`; `docs/10` |
| **Target and role** (H-222, H-223, round 5; closes I13) | The primary target is **Vault EDC casebook data**; CRUCIBLE is the end-to-end migration system around the load, with pluggable sinks `sink_edc_migrator_package`, `sink_edc_api`, `sink_edc_internal` (interface) and the secondary `sink_vault_objects`. H-219 is superseded | `docs/23`; `docs/05`; `docs/09` |
| **Migration factory** (H-232–H-235, round 5) | A portfolio layer runs several studies in parallel under a capacity scheduler, with exception-based operation, green-lane batch sign-off (one signature per study) and at least one other named identity per study for GxP sign-offs | `docs/24` |
| **Test data and language** (H-236–H-238, round 5) | Four test sets under `testdata/` (no PHI, reproducible from a seed); the product is English only | `docs/25`; `docs/14` §4; `docs/10` |
| **No information loss; additions only with proof** (H-249, owner decision; supersedes H-241, narrows H-226) | Every source column, dataset and codelist value ends `MAPPED`, `NO_INFORMATION` (proven on 100 % of rows), `NEW_ITEM` (design change proposed with evidence, reviewed one item at a time by a Supervisor with `APPROVE_DESIGN_CHANGE` plus the sponsor's external sign-off, applied by a design sink, verified, re-baselined) or `SPONSOR_DECLINED` (sponsor's signed decision only). `max_new_items_per_study` default 10 (`DESIGN_GAP_TOO_LARGE`). Open point, not a blocker: whether the vendor offers a design import for `design_sink_internal` (⚠️ unverified; `design_change_spec` is the default) | `docs/23` §3.3–§3.6; `docs/00` D16; `docs/03` §2.3–§2.4; `docs/20` §11.7 |
| **No row loss** (H-250, owner decision) | Every source row ends `LOADED`, `NO_INFORMATION` (proven) or `SPONSOR_DECLINED` (sponsor's signed decision); `SKIP` only for `NO_INFORMATION` rows; a row whose event is missing goes to the unscheduled event group by `assign_unscheduled`; quarantine empty at sign-off 2 and close; `ACCEPT_UNLOADED` needs the sponsor's sign-off | `docs/03` §2.5; `docs/21` §0.7; `docs/22` §6.2; `docs/23` §2.3, §7 |
| **One-to-one lineage closures** (H-251, owner decision) | B ↔ A before the load (`lineage_root_ab`, signed at sign-off 2) and A → B → V after the readback (`lineage_root_abv`, required by the close act); 100 % of cells; engine and `verifier-py` must agree | `docs/04` §4.9, §5.13; `docs/20` §11.8 |
| **Audience of the plan** (H-252, owner decision) | `docs/` is the plan for the implementer, with a per-phase reading map; the vendor receives the Phase 12 delivery package, written from the implemented system | `docs/15` §2.4, §2.5 |
| **Resident vault** (H-253, owner decision) | The test sets are migrated one at a time into one resident vault (A_control, B_poor, C_massive), with a per-casebook non-regression snapshot after each; each set can still run alone | `docs/25` §1, §8.4; `docs/15` §4.6 |

---

## Summary

| # | Decision | Default | Blocks Phase 0? |
| --- | --- | --- | --- |
| I1 | Volume profile | `realistic` 10⁷ / `scale` 10⁹ | No |
| I2 | Who signs GATE 4→5 | The same person, with the deviation recorded | No |
| I3 | Study domain | Cohort + laboratory + events, 15–30 years | No |
| I4 | Rows per manual review | 50 | No |
| I5 | WIP per column | `n_workers` | No |
| I6 | `batch_rows` | 65 536 | No |
| I7 | Rulepack format | TOML | No |
| I8 | Block in the address | No | No |
| I9 | Date library | `jiff` | No (Phase 2) |
| I10 | PDF/A | PDF/A-2b; the JSON is signed, the PDF registered by hash; library to be verified | No (Phase 5) |
| I11 | `external_id` | Keyed hash | No (Phase 7) |
| I12 | Unavailability | `hold` | No |
| I13 | Client's Vault application | **Closed by H-222**: Vault EDC casebook; exact environment confirmed per study at intake | No |
| I14 | Migration mode | Not used (applies to `sink_vault_objects` only, H-240) | No (Phase 9) |
| I15 | SSPI re-authentication | H-198 design | Spike in Phase 0; does not block starting it |
| I16 | Migrator CSV template columns | Versioned template schema from the public help | No (spike) |
| I17 | Provenance field input | Carried in B; kept in the archive if the path is unconfirmed | No (spike) |
| I18 | CDE JSON schema | Reader for the documented subset; unknown constructs rejected | No (spike) |
| I19 | Rave / InForm export layouts | Source-profile configuration, never hard-coded | No (first real export) |
| I20 | Extract jobs through the API | Readback from files, by API or imported with hash | No (spike) |
| I21 | Loader performance at portfolio scale | Documented limits enforced; parallelism raised only from measurements | No (full rehearsal) |

**None blocks Phase 0.** I1–I8 and I12 change without touching code; I9 and I10 are dependency choices,
localized in one module; I14 is contract configuration; I15 is a Phase 0 spike with a documented
alternative. I13 is closed by H-222. I16–I21 are spike items whose defaults keep vendor formats in
configuration; none is assumed.
