# CRUCIBLE

**A deterministic, auditable migration factory for legacy EDC studies into Vault EDC.**
It moves clinical study data from legacy EDC systems (Medidata Rave, Oracle InForm, generic CDISC ODM and
generic CSV shapes) into Vault EDC casebooks, with proof that every value is accounted for (H-222, H-223).

> **Status:** implemented and run end to end on the synthetic and open test sets against a local test
double of the target; the final host runs closed on 2026-12-18 and the ones touched by the last
corrections were repeated on 2026-12-21 (R_ist, the 20 gate-3 tests of B_poor and the three-set
resident run). The portable ZIP and the per-user MSI are built, signed with a test certificate and
qualified; the IQ, OQ and PQ records of 2026-12-22 exist. About 100,000 lines of Rust in seven crates,
an independent verifier in Python and a Tauri 2 interface. The static inventory
(`delivery/validation/INVENTORY_SUMMARY.json`, status `to be executed`) counts **1,160 cargo tests**
(crates/ and ui/) and **199 pytest tests**; the executed OQ record of 2026-12-22 has 1,294 passed,
0 failed and 65 ignored. Known gaps: the GATE 3 memory at the largest scale misses the 6 GB target
(11,243.1 MiB peak working set) and the target exercised is the test double `vaultsim`, never a real
Vault. What is **not** implemented is listed, with the file to check, in
[`delivery/statements/KNOWN_LIMITATIONS.md`](delivery/statements/KNOWN_LIMITATIONS.md).
> The `docs/` folder is the **design**; where the design and the code differ, the code and the
delivery documents are what counts.

## Start here

| If you want to | Open |
| --- | --- |
| See the map of the delivery package | [`delivery/README.md`](delivery/README.md) |
| Read the five-minute summary | [`delivery/EXECUTIVE_SUMMARY.md`](delivery/EXECUTIVE_SUMMARY.md) |
| Walk the product on one page | [`delivery/guide/index.html`](delivery/guide/index.html) (interactive guide, with a recorded walkthrough) |
| Watch the project presentation | [`delivery/presentations/CRUCIBLE_project_presentation.mp4`](delivery/presentations/CRUCIBLE_project_presentation.mp4) or the deck `.pptx` beside it |
| See a finished migration in two minutes, with no build | Serve `ui/crucible-ui/ui/` and open it in a browser ([`delivery/guides/USER_GUIDE.md`](delivery/guides/USER_GUIDE.md) §2). The list of studies opens; a recorded run opens read-only, in a guided or a technical view |
| Know what was measured | [`delivery/RESULTS.md`](delivery/RESULTS.md) |
| Know what it takes to integrate it in a Veeva Vault environment | [`delivery/INTEGRATION_NOTE.md`](delivery/INTEGRATION_NOTE.md) |
| Know what it does not do | [`delivery/statements/KNOWN_LIMITATIONS.md`](delivery/statements/KNOWN_LIMITATIONS.md) |
| Install the portable bundle (or the per-user MSI) | [`delivery/release/QUICKSTART.md`](delivery/release/QUICKSTART.md) and [`delivery/install/INSTALL.md`](delivery/install/INSTALL.md) |
| Rebuild and re-verify everything | `cargo xtask ci`, then the end-to-end runs described in [`delivery/REBUILD.md`](delivery/REBUILD.md); the final measured figures are in [`delivery/RESULTS.md`](delivery/RESULTS.md) §14 |
| Read the design | The documentation index below |

## What runs today

| Part | State |
| --- | --- |
| Engine host over a local named pipe, 63 methods, caller identified by Windows token, role and capability check on every method | Implemented |
| GATE 0 preconditions; GATE 1 immutable extract; GATE 2 mapping plan from a template, with triage of every source column | Implemented |
| GATE 3 transformation with a closed vocabulary of 17 operations; GATE 3.2 second auditor in a different language (Python) that recomputes B from the extract and must agree digest by digest | Implemented |
| GATE 4 checks against the study design and the vaultsim package template (CRUCIBLE's own `crucible-vaultsim-template/1` format, built from public documentation and never validated against the real EDC Migrator); GATE 4.5 rehearsal; GATE 5 load; GATE 5.5 value-level readback | Implemented, against the test double `vaultsim` only |
| Two sign-offs, the cutover go / no-go record, the signed report, the loss and exclusion register, the encrypted audit archive, the signed close act | Implemented |
| Design change: proposed with proof, approved item by item, applied by the designer role, verified | Implemented, against the test double |
| Hash-chained, signed audit ledger and `audit verify` | Implemented |
| Interface: the list of studies with the state, last act and next thing to do of each; every run step and every evidence document, in a guided and a technical view; long acts shown in a band while the host works; refusals explained in plain words; a recorded run for review with no engine | Implemented |
| Validation listings (`tools/listings`): 60 SQL listings (S, R, V) over a SQLite review database built from the source package, the loaded destination and the close act | Implemented, standard-library Python only |
| Self-contained installation: a portable bundle folder assembled by `cargo xtask bundle` | Implemented; see [`delivery/install/INSTALL.md`](delivery/install/INSTALL.md) |
| Source profiles: CDISC ODM + SAS XPT (`generic_odm`), Rave (`rave`), InForm (`inform`), generic CSV (`generic_csv`); SQLite, Parquet and ODBC readers are library only; `sas7bdat` is not implemented | Implemented and wired to the host, from public documentation, never checked against a customer export |
| Network transport to a real target, TLS on the egress broker, TPM keys, a commercial code-signing certificate | **Not implemented**: nothing in this delivery touches a real system. `crucible-broker` sends only to the vaultsim HTTP double on `127.0.0.1` (TLS and the certificate-name allow-list are not built). The per-user MSI under `delivery/install/wix/` is built and signed with a self-signed test certificate; it installed, first-started and uninstalled cleanly in the IQ checks of 2026-12-22 (`delivery/RESULTS.md` §14.4) |
| Portfolio scheduling across studies | Host `portfolio.*` methods and CLI verbs exist (`portfolio.run` refused); there is no scheduler |

## Transparency statement (H-239)

- `docs/` is the **plan**, kept as written. The delivery documents under `delivery/` are written from the
  implemented and tested system, not from the plan (`docs/15` §2.5, H-252).
- Both are built from **public information only**: the public Vault CDMS help, the public Clinical Data
  API reference, the public EDC Migrator help, CDISC standards, and EMA and FDA guidance. Sources are cited in
  `docs/09` §0.1 and `docs/23`.
- CRUCIBLE is **not a vendor product** and is not endorsed by any vendor. **No proprietary data, formats or
  internals** were used.
- Anything about the vendor that the public documentation does not state is marked **`⚠️ unverified`** and
  is a spike item (`docs/23` §12, `docs/19` §12.5). Nothing unverified is assumed.
- Some things need **internal capabilities** that public documentation does not expose: rule deactivation
  during load and migration provenance fields are documented only for the vendor's Migrator path. Fully
  replacing the vendor's loader is therefore not claimed (`docs/23` §10).
- Test data is synthetic or open, contains no PHI, and lives under `testdata/` (H-236, H-237).
- **Non-interference (H-242).** CRUCIBLE is a **non-commercial, not-for-profit showcase** prepared for Veeva
  by an independent candidate. It does **not** connect to, load into, scrape or probe any real Vault or any
  other vendor system. Every sink is exercised only against the local test double `vaultsim` and the V_vault
  test set (`docs/25` §2). Any use against a real environment would be decided and run by the vendor, under
  its own procedures. No vendor trademarks are used beyond naming the products that the public
  documentation describes (`docs/23` §1.2).

## What it is designed to be

The table below is the **design**; the table above says which parts run today. The end-to-end migration
system **around the load**, for a portfolio of studies:

| Step | What CRUCIBLE does |
| --- | --- |
| Ingest | Source adapters for CDISC ODM 1.3.2, SAS (XPT, sas7bdat) and CSV; source profiles `rave`, `inform`, `generic_odm`, `generic_csv` (H-224) |
| Map | Source dataset/column → Vault item definition, proposed from a **mapping template** first (H-225, H-227) |
| Pre-validate | Against the **study design** (Casebook Design Export, optionally the SDS); the design is never changed silently or by CRUCIBLE itself; a new item only through an approved, applied and verified design change (H-226, H-249) |
| Fill design gaps with proof | Source data with no item is triaged on 100 % of rows; clinical data gets a **design change** proposed with evidence, approved one item at a time by a Supervisor and the sponsor, applied by the study designer and verified; nothing clinical is dropped by CRUCIBLE (H-249) |
| Transform | Closed vocabulary of operations; every value has an origin (`docs/21`) |
| Load | Through a **pluggable sink**: a package in `vaultsim`'s own template format (`sink_edc_migrator_package`, `crucible-vaultsim-template/1`, built from public documentation and never validated against the real EDC Migrator), the public API (`sink_edc_api`), an interface for an internal loader (`sink_edc_internal`), or Vault objects (`sink_vault_objects`, secondary) (H-223, H-240) |
| Reconcile | **Value-level reconciliation**: read back and compare item by item; classify differences as migration differences or rule effects (H-229, H-230) |
| Archive | The full legacy audit trail as a certified archive with join keys; queries transformed; signatures and statuses as attributes (H-228) |
| Account | A **loss and exclusion register**, signed item by item, for everything that is not carried, with the proof that each excluded column carries no information or the sponsor's signed decision (H-228, H-249) |

**One operator runs many studies in parallel.** Each study moves through a state machine under a capacity
scheduler; the dashboard shows only exceptions; studies with no open exception can be signed in a green-lane
batch, still one signature per study (H-232, H-233). GxP sign-offs need at least one other named identity
per study (H-234).

The reference case is the synthetic study **XP-301** (48 sites, 6,000 subjects; full numbers in `docs/10`
§0.3).

## What it is NOT

- It is not a vendor product and does not use vendor internals (see the transparency statement).
- It does not change the study design by itself: no form, item or codelist value is added silently or as a
  side effect of a load (H-226). It also does not lose source information (D16): when clinical data has no
  item, CRUCIBLE proposes a design change with the proof that no existing item fits; a Supervisor and the
  sponsor approve it item by item; the study designer applies it; CRUCIBLE verifies the exact additions and
  re-baselines (`docs/23` §3.3–§3.6, H-249).
- It does not execute Vault rules; it classifies their effects (H-229).
- It is not a generic ETL with free SQL. The transformation vocabulary is **closed**.
- It uses no AI, no ML and no trained decision trees. Everything is rules, statistics and hashes.
- It does not replace clinical judgement.
- It is not a cloud service. It is a local program on one Windows machine: a Rust **engine host** and a
  Tauri 2 UI that is a **client of that host over a local named pipe** (H-174). Only one process, the
  egress-broker, talks to the network, and only to the destination. The product is English only (H-238).

## The three databases

| Symbol | What it is | Touched |
| --- | --- | --- |
| **A** | Legacy source (an EDC export: ODM, SAS or CSV, or any other engine or format) | **Never**. Read once per extract |
| **B** | Transient, in the shape of the destination, plus shadow lineage columns | Created |
| **V** | Destination (Vault EDC casebooks). Its contract and a **read-only sample** are read in GATE 2 and 4 | Written only in GATE 4.5 (rehearsal) and GATE 5, plus the deletions of `reset-test` (test identity only) and `purge-dest` (H-211) |

## The nine gates

The five of the original brief (1, 2, 3, 4, 5) plus four control gates (0, 3.2, 4.5, 5.5).

| Gate | Name | Human point |
| --- | --- | --- |
| 0 | Preconditions (project-level before the first extract, run-level at `run start`, H-178) | — |
| **1** | Indexing | — |
| **2** | Evaluation and plan | **Sign-off 1** |
| **3** | Transformation + Auditor 1 | — |
| **3.2** | Blind Auditor 2 + three-way decision | — |
| **4** | Final reconciliation | — |
| 4.5 | Rehearsal in a test environment | **Sign-off 2** (on the evidence of GATE 4 and of the rehearsal; includes the loss register, H-228) |
| 5 | Load | — |
| 5.5 | Post-load reconciliation (value level, H-230) | — |

**In the ideal case the human steps in twice per study.** They can also intervene at any point on demand
(`docs/11-manual-intervention.md`). The gates do not change in round 5. The project's **close act** and the
cutover **go/no-go** are not gates (`docs/22` §6, §9).

## Study, project and run

| Entity | What it is |
| --- | --- |
| **Study** (portfolio) | One study of the backlog = one project, moving through `INTAKE` → … → `CLOSED` (or `BLOCKED`) (`docs/24` §2) |
| **Project** | One complete migration from A to V: key K, idempotency domain, identities and contracts, rulepacks, extracts and ledger (`docs/22`) |
| **Run** | One effective plan over one extract: gates 2 to 5.5 with their sign-offs. One active run per project |

The single CLI table is `docs/14` §1; the full sequence is in `docs/22` §8; portfolio commands are in
`docs/24` §10. Live studies are cut over per study inside a wave: site data-entry freeze, final extract,
delta, go/no-go (`docs/22` §9, H-231).

## Version control

**Local** Git on a single `main` branch. Hooks prevent committing **real study data**, credentials or PHI;
the synthetic and open test sets under `testdata/` are committed (H-237, `docs/14` §3). Nothing is
pushed to a remote by the build, test or release scripts.

## Licence

Copyright notice in [`LICENSE`](LICENSE); the transparency and non-interference statement is
[`delivery/statements/TRANSPARENCY.md`](delivery/statements/TRANSPARENCY.md).

## Documentation index

| Doc | Contents |
| --- | --- |
| [`docs/00-vision.md`](docs/00-vision.md) | Vision, scope, Vault EDC context, principles |
| [`docs/01-architecture.md`](docs/01-architecture.md) | Components, crates, engine host and processes, egress-broker, independence (D-3) |
| [`docs/02-canonicalization.md`](docs/02-canonicalization.md) | **Two-layer canonical encoding (G1)** and A1-style addressing (G10) |
| [`docs/03-taxonomy.md`](docs/03-taxonomy.md) | Closed enums: dispositions, reasons, classes, capabilities |
| [`docs/04-gate-protocol.md`](docs/04-gate-protocol.md) | The nine gates in detail and the operation vocabulary |
| [`docs/05-contract-and-sink.md`](docs/05-contract-and-sink.md) | `TargetContract` and `Sink`; agnosticism |
| [`docs/06-tranches-kanban.md`](docs/06-tranches-kanban.md) | Tranches by risk, Kanban, scheduler |
| [`docs/07-defects-and-decisions.md`](docs/07-defects-and-decisions.md) | Defect register and policy queue |
| [`docs/08-auditors-and-quality.md`](docs/08-auditors-and-quality.md) | Auditor 1, blind Auditor 2, arbitration |
| [`docs/09-veeva.md`](docs/09-veeva.md) | Vault adapter: public sources, limits, pitfalls, spike items |
| [`docs/10-ui-ux.md`](docs/10-ui-ux.md) | Tauri 2, every screen, **PowerQuery-style step editor (D-4)**, acceptance criteria; reference case XP-301 (§0.3) |
| [`docs/11-manual-intervention.md`](docs/11-manual-intervention.md) | **Intervention at any point (D-1)** |
| [`docs/12-b-materialization.md`](docs/12-b-materialization.md) | **B queryable as a SQL database (D-2)** |
| [`docs/13-rulepack.md`](docs/13-rulepack.md) | Rulepack format and **automatic draft (D-5)** |
| [`docs/14-operations-and-security.md`](docs/14-operations-and-security.md) | CLI, actor identity, local git, keys, encryption, egress, backup and continuity |
| [`docs/15-phases-and-tests.md`](docs/15-phases-and-tests.md) | Phases, **reading map per phase** and **delivery package** (H-252), test map, **scope discipline (D-6)**, validation package |
| [`docs/16-vision-traceability.md`](docs/16-vision-traceability.md) | Comparison with the original brief; deviations and remedies; requirement IDs |
| [`docs/17-open-decisions.md`](docs/17-open-decisions.md) | Confirmations pending from the owner; round-5 spike items I16–I21 |
| [`docs/18-glossary.md`](docs/18-glossary.md) | Glossary |
| [`docs/19-audit-log.md`](docs/19-audit-log.md) | **Plan audit**: 243 findings in five rounds and owner clarifications, remedies and where they were fixed |
| [`docs/20-schemas.md`](docs/20-schemas.md) | **Normative schemas**: plan, manifests, events, close act, report, JSON-RPC over named pipe, broker, Parquet layout, data root |
| [`docs/21-transform-operations.md`](docs/21-transform-operations.md) | **Normative semantics of the 17 operations**, with vectors; sending and readback by type |
| [`docs/22-projects-and-runs.md`](docs/22-projects-and-runs.md) | **Projects and runs**: lifecycle, per-identity ledger, re-extraction, impact matrix, close act, rollback, full CLI sequence, cutover |
| [`docs/23-vault-edc-target.md`](docs/23-vault-edc-target.md) | **Vault EDC target**: transparency statement, casebook model, CDE/SDS contract, value formats, sinks, audit archive, loss register, value-level reconciliation, rule effects, limits, EMA/FDA alignment, unverified items |
| [`docs/24-portfolio.md`](docs/24-portfolio.md) | **Portfolio (migration factory)**: study state machine, queue and capacity scheduler, template library, exception dashboard, green-lane sign-off, segregation of duties, waves, metrics |
| [`docs/25-test-datasets.md`](docs/25-test-datasets.md) | **Test datasets** V_vault, A_control, B_poor, C_massive: formats, generators and seeds, golden results, licences |
| [`testdata/`](testdata/) | The test sets themselves and their generators (no PHI; `docs/25` §6) |

## Golden rule

> **"Nothing escapes" does not mean "everything is migrated".**
> It means that **every value is accounted for**: migrated, archived, or not migrated **with a documented
> and approved reason** in the loss and exclusion register. The goal is the absence of unexplained gaps.

## Notice on unverified items

Vendor facts come from public documentation only and cite their source in `docs/09` and `docs/23`.
Everything else stays marked **`⚠️ unverified`** and is closed by a spike (`docs/19` §11.6 and §12.5,
`docs/17` I16–I21). The EMA guideline on computerised systems (2023) and the FDA Q&A on electronic systems
(2024) are cited from their public texts in `docs/23` §11; other regulatory references (21 CFR Part 11, EU
Annex 11, ALCOA+, ICH E6(R3)) have not been verified against the official source and **must not be cited**
in regulatory documentation until they are. Nothing marked unverified may be used in a regulatory
deliverable without checking it first.
