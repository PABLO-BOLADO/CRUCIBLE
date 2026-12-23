# 01 — Architecture and components

This document closes deviation **D-3** (the original brief asked for "quite a few independent
components"). Here **independence is defined as a contract**, not as a number of folders, together with the
**process model** that makes it real at run time.

---

## 1. The rule: independence = contract, not folder

A component is independent when it meets **all four**:

1. **It has a declared input and output contract** (types, artifacts, errors; `docs/20`).
2. **It shares no mutable state** with another component: it only exchanges immutable artifacts or messages.
3. **It can be run and tested on its own**, with its dependencies declared.
4. **It can be replaced by another implementation** without touching the others.

Under that definition, the system has **8 crates with contract modules**, and each module can be promoted
to its own crate when build times or the team justify it (§4).

---

## 2. The nine crates

| Crate | Purpose | Depends on |
| --- | --- | --- |
| `crucible-core` | Primitives: RAW/INTERP canonical encoding, hash, Merkle, ids, taxonomy, config, contract and sink traits | nothing |
| `crucible-ledger` | Audit chains, manifests, signing | `core` |
| `crucible-pipeline` | A→B processing (GATE 1–3), **source adapters** (ODM, SAS XPT/sas7bdat, CSV, H-224) and the **legacy audit archive writer** (H-228) | `core`, `ledger` |
| `crucible-audit` | Auditor 1, Auditor 2, arbitration, reconciliation (GATE 3–4, 5.5) including **value-level reconciliation** and the **loss register** (H-228, H-230) | `core`, `ledger` |
| `crucible-load` | Sinks and contract adapters (GATE 4.5–5), including the **EDC sinks** and the CDE reader (H-223, H-226) | `core`, `ledger` |
| `crucible-engine` | Engine host: coordinator jobs (state machine), dispatcher, worker threads, egress-broker control, JSON-RPC server (H-174); **portfolio scheduler** and **template library** (H-227, H-232) | all of the above |
| `crucible-cli` | Headless execution | `engine` |
| `crucible-ui` | Tauri 2 interface | **none in Rust**: talks to `engine` over JSON-RPC (`docs/20` §7) |
| `crucible-broker` | Egress broker (§6.3): separate process outside the engine graph, drains the encrypted queue written by `load` | `core`, `ledger`, `load` |

> **Audit change (H-30, H-31).** There used to be 6 crates: the coordinator and the dispatcher had no
> crate (the `scheduler` lived in `load`), and `audit` mixed the log, which everyone uses, with the
> auditors, which must be independent. Now the log is `ledger` and orchestration is `engine`.

> **Round 5 (H-222–H-240).** The Vault EDC target and the migration factory add **modules, not crates**:
> source adapters and the archive writer in `pipeline`, the EDC sinks in `load`, value-level reconciliation
> and the loss register in `audit`, the portfolio scheduler and the template library in `engine`. The
> dependency graph below does not change; the promotion criteria of §4 decide if any of them becomes a
> crate later (the SAS and ODM readers are the likely candidates, by external dependencies).

### Dependency graph (strict)

```
                 ┌──────────── core ────────────┐
                 │  (taxonomy, contract + sink  │
                 │   traits, SourceAdapter)     │
                 ▼               ▼              │
              ledger ◄───────────┼──────────────┤
           ┌─────┼─────┐         │              │
           ▼     ▼     ▼         │              │
     pipeline  audit  load ◄─────┘              │
     ·source   ·reconcile ·sink_edc_migrator_package
      adapters ·loss      ·sink_edc_api         │
     ·archive             ·sink_edc_internal (interface)
                          ·sink_vault_objects   │
           └─────┼─────┘                        │
                 ▼                              │
               engine ◄─────────────────────────┘
               ·host ·coordinator ·portfolio ·templates
              ┌──┴──┐
              ▼     ▼
             cli   (ui: separate process, JSON-RPC)
```

- **`core` depends on nothing.** It is the root.
- **`pipeline`, `audit` and `load` do not know each other.** They communicate through artifacts. The
  round-5 modules keep the rule: the archive writer (`pipeline`) reads the readback through the
  reconciliation artifact, not through `audit`; the loss register (`audit`) reads the coverage and the
  archive manifest as artifacts; the EDC sinks (`load`) read B and the plan.
- **The portfolio is orchestration only.** `engine::portfolio` decides which project runs next; it never
  computes data, and no gate logic lives in it (`docs/24` §1.3).
- **`audit` does not depend on `pipeline`**, directly or transitively. The auditors read artifacts; they do
  not call the transformer's functions.
- **Nobody depends on `cli`.** The UI does not link engine Rust code.

> ⚠️ **This is a build invariant, not a convention.** It is checked in CI with `cargo deny` (per-crate
> bans) and with a test that walks `cargo metadata`.

### 2.1 What the two auditors may share with the transformer (H-31)

Independence is not only about crates: two implementations that use **the same date library** share its
bugs.

| Piece | Shared between `pipeline` and `audit`? | Why |
| --- | --- | --- |
| `core::canonical` (RAW/INTERP encoding) | **Yes, deliberately** | It is the definition of "equal". The independent one is `verifier-py`, which reimplements it against the vectors |
| `core::hash`, `core::ids` | Yes | Primitives verified by vectors |
| Plan parser | **No** | `pipeline` compiles the plan to IR; Auditor 2 interprets the plan JSON with its own reader |
| Date, number and unit parser | **No** | `pipeline` uses the chosen library (I9); Auditor 2 uses its **own, minimal** implementation, only for the rulepack's formats |
| Time-zone database (tzdb) | **Yes, deliberately** (H-138) | The three implementations embed **the same version** of the IANA database, pinned in the extract manifest (`docs/21` §0.4, H-211). Two different databases would give different instants without either being wrong. It is a **declared shared blind spot**: no auditor detects an error in the tzdb, and the report says so (`docs/20` §6) |
| Regex engine | **No** | `pipeline` uses `regex`; Auditor 2 uses a second engine (or its own automaton for the rulepack regexes, which are bounded). What is shared is the **dialect**: each engine receives the pattern through its own translator, tested with vectors (`docs/21` §0.4), because `\d` or `.` do not mean the same thing in every engine |
| Parquet reading | Yes | Cross-checked against the manifest's counts and digests; the layout is normative (`docs/20` §10) |

> **Honest independence (H-138).** "Independent" means that a bug in one implementation is not repeated in
> the other. What is shared on purpose (canonical encoding, tzdb, regex dialect) is shared because it is
> the **definition** of the result, not a computation, and it is protected by vectors; the list of shared
> blind spots goes in the report.

---

## 3. The contract modules

### 3.1 `core`

| Module | Contract | Implementation |
| --- | --- | --- |
| `canonical` | `raw_encode(RawValue) → Bytes`, `interp_encode(Value) → Bytes` (`docs/02`) | Own |
| `jcs` | RFC 8785 canonical JSON | Own (~80 lines) |
| `hash` | `digest_keyed`, `derive_key` | `blake3` |
| `merkle` | `root`, `proof`, `verify` | Own (~50 lines) |
| `ids` | `CellAddr`, `addr_text`, `block_id`, `idempotency_key` | Own (pure function) |
| `taxonomy` | Closed enums of `docs/03` | Own |
| `config` | Versioned config + canonical hash | Own |
| `contract` | `TargetContract` trait (`docs/05`), including `StudyDesign` (`docs/05` §1.6) | Own |
| `sink` | `Sink` trait (`docs/05`) | Own |
| `source` | `SourceAdapter` trait and the `source_profile` enum (`docs/03` §14.2, H-224) | Own |

### 3.2 `ledger`

| Module | Contract |
| --- | --- |
| `chain` | `append(Event)`, `verify(Chain)` |
| `manifest` | `seal(Manifest)`, `verify(Manifest)` |
| `sign` | `sign`, `verify_strict` (Ed25519) |

### 3.3 `pipeline`

| Module | Contract | Depends on |
| --- | --- | --- |
| `source` | `open(SourceDecl) → Reader` (Parquet, CSV, Excel, SQLite, ODBC) | `core` |
| `source::odm` | CDISC ODM 1.3.2 `ClinicalData` adapter: item data, repeat keys, `AuditRecord`, `Signature`, `Annotation` and vendor query extensions, streamed (H-224) | `core::source` |
| `source::sas` | SAS XPT v5/v8 and sas7bdat adapter, one dataset per source object (H-224). Library choice ⚠️ unverified (spike, `docs/23` §12) | `core::source` |
| `source::csv_export` | CSV export adapter with a declared data dictionary (`generic_csv`) | `core::source` |
| `source::profile` | Applies a source profile (`rave`, `inform`, `generic_odm`, `generic_csv`): which adapter reads which file, the canonical source structure and which legacy fields carry audit, queries, signatures and statuses (`docs/24` §4.2). Vendor layouts are configuration, never code | `source::*` |
| `archive` | `archive(Extract, Profile) → AuditArchive` (`pre_load`) · `complete(AuditArchive, Reconciliation) → AuditArchive` (`post_load`): the only writer of `crucible.audit_archive.v1` (`docs/20` §11.2, H-228) | `source::odm`, `core` |
| `extract` | `extract(Reader) → ExtractArtifact` | `source` |
| `index` | `index(Extract) → CellIndex` | `core::ids` |
| `profile` | `profile(Extract) → ColumnProfiles` (with exact spillable counting; encrypted, `docs/04` §1.5) | `core::canonical` |
| `fingerprint` | `fingerprint(Profiles, Rulepack) → Signatures` | `core::config` |
| `match` | `match(Profiles, DestProfile) → Scoring` | `fingerprint` |
| `plan` | `synthesize(Scoring) → Plan` · `compile(Plan) → Ir` | `match` |
| `transform` | `execute(Ir, Extract) → TrancheOut` | `plan`, `core::canonical` |
| `defects` | `register(Σ observations) → DefectRegistry` | `core::taxonomy` |
| `tranche` | `classify(Row, Plan) → Profile` | `core::ids` |

### 3.4 `audit`

| Module | Contract | Depends on |
| --- | --- | --- |
| `auditor1` | `verify_lineage(Extract, Plan, B) → Verdict` | `core`, `ledger` |
| `auditor2` | `rederive(Extract, PlanJson) → ExpectedB` · `compare(ExpectedB, B) → Verdict` | `core` (**never** `pipeline`) |
| `arbitrate` | `arbitrate(V1, V2) → Classification` | `core::taxonomy` |
| `reconcile` | `reconcile(A, B, V) → Reconciliation` (GATE 4 and 5.5). For the EDC sinks: **value-level** comparison of B with the readback (study data extract, audit trail export) after `readback_normalize`, counts per hierarchy level and per attribute, and classification of each difference as migration difference or rule effect (`docs/08` §10, H-229, H-230) | `core` |
| `loss` | `loss_register(Coverage, Decisions, AuditArchiveManifest) → LossRegister`: the only writer of `crucible.loss_register.v1` (`docs/20` §11.1, H-228) | `core` |

> **Round 4 (H-210d, H-210e).** Auditor 1's verdict is kept as a hash commitment, held unrevealed in the
> coordinator chain until arbitration; there is no per-run age recipient to encrypt it. `audit` has no SPC
> or statistical-discriminator module: both are out of scope (`docs/08`).

### 3.5 `load`

| Module | Contract |
| --- | --- |
| `contract_file`, `contract_sql`, `contract_generic` | Contract adapters (v1) |
| `sink_file`, `sink_sql`, `sink_generic` | Sinks (v1) |
| `ratelimit` | Token bucket + backoff |
| `contract_cde` | Reads the vendor CDE file (and the SDS, if any) into `StudyDesign` and writes the normalised `cde.json` (`docs/20` §11.6). Rejects constructs it does not know (I18) |
| `sink_edc_migrator_package` | **Primary EDC sink** (§3.5.1): writes the loader package and its manifest `crucible.migrator_package.v1` (`docs/20` §11.4, `docs/23` §5.1) |
| `sink_edc_api` | EDC sink over the public Clinical Data API, through the broker (`docs/23` §5.2) |
| `sink_edc_internal` | **Interface only**: the trait an internal loader would implement; no implementation ships (`docs/23` §5.3) |
| `sink_vault_objects` | Secondary sink: non-casebook Vault object records through `/vobjects` (formerly the `veeva` module; H-212–H-216 apply here only, H-240, `docs/23` §5.4) |
| `readback_edc` | Reads back casebook data: study data extract and audit trail export, fetched through the broker or registered with `readback.import` (`docs/20` §7.2.3, H-230) |

#### 3.5.1 The EDC sinks (H-223, H-240)

The load step is a **pluggable sink**; the rest of the pipeline does not change with it.

| Sink | What it produces | Network | Who runs the load | Readback |
| --- | --- | --- | --- | --- |
| `sink_edc_migrator_package` | Package files (UTF-8 CSV per form definition, events CSV, `queries.csv`, `attributes.csv`, YAML mapping files) + manifest; `PACKAGE_WRITTEN` | None for writing; the plaintext hand-over copy is written by the broker (§6.3) | The vendor's load operation, unchanged | `readback_edc` after the vendor's load |
| `sink_edc_api` | Batches (`crucible.dest_batch.v1`) for the public API; public limits per call | Broker only | CRUCIBLE, through the broker | `readback_edc` |
| `sink_edc_internal` | — (interface) | — | An internal loader the vendor may plug in | Same contract as the others |
| `sink_vault_objects` | Batches for `/vobjects` | Broker only | CRUCIBLE, through the broker | VQL (`docs/09`) |

- **Declared honestly (H-223).** Rule deactivation during the load and migration provenance fields are
  documented only for the Migrator path; the public API has none on data endpoints. Fully replacing the
  vendor's loader needs internal capabilities (`docs/23` §1.2). The interface `sink_edc_internal` is where
  they would plug in.
- All EDC sinks share the **pre-validation against the design** (codes, formats, lengths, precision,
  hierarchy) done before GATE 4, so no sink can send a value the design would reject for a known reason.

### 3.6 `engine`

| Module | Contract |
| --- | --- |
| `host` | The long-lived engine host process: one per installation, sole writer of project-level state (`project.json`, project ledger, ID counters, project lock), hosts the coordinator jobs (§6, H-174) |
| `coordinator` | One job per active run, run as a task inside the host: gate state machine (`docs/04` §9), reconciliation of `state.db` |
| `scheduler` | `dispatch(Cards, Wip) → Assignments` (`docs/06` §5) |
| `workers` | Worker threads: start, lease and admission control (§6, §7.2). Workers are threads, permanently (H-210c) |
| `broker` | Starts and drives the egress-broker: the only separate process and the only one with network access (§6.3) |
| `portfolio` | **Portfolio queue and capacity scheduler** (§6.4, `docs/24` §3, H-232): admission of projects to run, by priority, readiness, dependencies and capacity; derives `study_state` (`docs/03` §11.7) and emits `STUDY_STATE_CHANGED`. Sole writer of `crucible.portfolio.v1` and the `portfolio` chain |
| `templates` | **Template library** (`docs/24` §4, H-227): source profiles and mapping templates, drafts and promotions (`TEMPLATE_PROMOTED`), the template impact matrix. Sole writer of `templates\` |
| `rpc` | JSON-RPC server over the local **named pipe** `\\.\pipe\crucible` (`docs/20` §7). No command queue on disk (H-69) |
| `auth` | Actor identity read from the pipe client's token at identification level (`SecurityIdentification`, H-174; Windows account in the MVP), re-authentication on signing, and capability checks (`docs/14` §1.3) |

### 3.7 `cli` and `ui`

`cli` exposes the surface of `docs/14` §1 by calling the same methods as the interface. `ui` is a **Tauri 2**
application. Both are **clients of the engine host's named pipe** (§6, `docs/20` §7.1): neither starts the
engine as a child nor runs methods "in process". **They cannot bypass the contracts**, because they have no
other path to the engine than the capability-checked methods, and the actor is set by the operating system,
not by the client.

> **Third-round change (H-127).** The interface used to start the engine as a child and talk over stdio:
> closing the window killed a run of several hours, and the CLI acted "in process" with `K`.

---

## 4. Module → crate promotion criteria

A module is promoted to its own crate when **one** of these holds:

| Criterion | Threshold |
| --- | --- |
| Build time of the containing crate | > 60 s incremental |
| Number of external dependencies of the module | > 5 |
| Need to build it for another platform | Any |
| Different team | Any |

**No promotion for aesthetics.** Empty folders would be noise, and noise produces errors.

---

## 5. Artifacts as the contract between components

Components do not call each other live: **they exchange immutable artifacts** (formats in `docs/20`, paths
in `docs/20` §8).

| Artifact | Producer | Consumers |
| --- | --- | --- |
| `snapshot/` | `extract` | `index`, `profile`, `audit` |
| `cellindex/` | `index` | `tranche`, `audit`, `ui` |
| `profile/` | `profile` | `fingerprint`, `match` |
| `v_sample/`, `v_lookup/` | `load` (through the broker) | `match`, `transform` (`resolve_ref`), `audit` |
| `plan/` | `plan` | `transform`, `audit`, `load`, `verifier-py` |
| `B/blocks/`, `B/held/` | `transform` | `audit`, `load` |
| `defects/<producer>/` | each producer its own (`docs/20` §8) | `audit`, `ui`, `plan` (re-resolution) |
| `coverage/` | `transform` | `audit` |
| `audit/chains/` | `ledger` (each chain writer its own) | `audit`, `ui`, `verifier-py` |
| `load/batches/` | `load` (worker) | broker |
| `load/responses/`, `load/keymap/`, `load/holds/` | broker | `audit::reconcile`, `ui` |
| `project/ledger/` | `engine::host`, the only writer (from the responses; H-174) | GATE 5.5, `reset-test`, `ui` |
| `state/state.db` | `engine::coordinator` (inside the host) | `ui`, `cli` **through the pipe** (**cache**, not an artifact) |
| `contract/<identity>/cde.json` | `load::contract_cde` | `match`, `plan`, `transform`, `audit`, `load`, `verifier-py` |
| `archive/<extract_hash>/` (`crucible.audit_archive.v1`) | `pipeline::archive`, the only writer (both phases) | `audit::loss`, `audit::reconcile` (join index), `ui`, `verifier-py` |
| `loss_register/` (`crucible.loss_register.v1`) | `audit::loss` | sign-off 2, close act, report, `ui` |
| `package/<identity>/` (`crucible.migrator_package.v1`) | `load::sink_edc_migrator_package` | broker (hand-over copy), `audit::reconcile` (count cross-check), `ui` |
| `readback/<identity>/` | broker (fetched) or `engine::host` (`readback.import`) | `audit::reconcile`, `pipeline::archive` (through the reconciliation artifact) |
| `portfolio/portfolio.json`, `portfolio` chain | `engine::portfolio`, the only writer | `ui`, `cli` through the pipe |
| `templates/` | `engine::templates`, the only writer | `plan` (GATE 2, template first), `ui` |

**Rule:** an artifact is written by **a single** component and read by many. Nobody rewrites another
component's artifact; it produces a new one and records the relationship.

---

## 6. Process model (H-32, H-127, H-174)

```
┌──────────────────────┐                   ┌─────────────────────────────────────────────┐
│ crucible-ui (Tauri)  │  \\.\pipe\crucible │ ENGINE HOST (crucible-engine)               │
│ + WebView2           │ ────────────────► │  · one per installation, long-lived         │
├──────────────────────┤  JSON-RPC, DACL,  │  · sole writer of project-level state       │
│ crucible-cli         │ ────────────────► │    (project.json, project ledger,           │
└──────────────────────┘  local only       │     ID counters, project lock)              │
   (each client with                       │  · coordinator job per active run = a task  │
    its own Windows                        │  · worker threads + admission control       │
    account)                               │  · unwraps K; stdout forbidden              │
                                           │  · no network                               │
                                           │  · portfolio scheduler + template library   │
                                           └──────────────────────┬──────────────────────┘
                                             inherited pipe (orders) │  batches / responses
                                                                     ▼  on disk (encrypted)
                                                           ┌──────────────────────┐
                                                           │ EGRESS-BROKER        │
                                                           │ separate process;    │
                                                           │ network only to the  │
                                                           │ destination's hosts  │
                                                           └──────────────────────┘
```

| Process / unit | Network | Writes | Lifetime |
| --- | --- | --- | --- |
| Engine host | **None** (per-executable block rule) | `project.json`, project ledger, ID counters, project lock (only writer, H-174); `portfolio.json`, the `portfolio` chain and `templates\` (only writer, H-227, H-232); through its coordinator jobs: `state.db`, run manifests, `coord` chain | Long-lived, one per installation; **stays alive when every client closes** |
| Coordinator job (task inside the host, one per active run) | — (inside the host) | `state.db`, run manifests, `coord` chain | As long as its run is active |
| Worker (N threads inside the host, H-210c) | — (inside the host) | Its artifacts and its `wNN` chain | As long as its card |
| Egress-broker (separate process) | **Only** the `hosts` (with their port) of `identity_prod` / `identity_test` | `load/responses/`, `v_sample/`, `v_lookup/`, `readback/` (fetched), `broker` chain; the plaintext hand-over copy of a Migrator package, at the identity's declared location (§6.3) | Only while the destination has to be contacted |
| Interface (Tauri) | **None** (per-executable block rule, plus the CSP) | Nothing except its WebView2 folder, in the user's profile, outside the data root (`docs/14` §4.1, H-199) | Independent of the host and of runs |
| WebView2 (Fixed Version, in the application folder) | **None** (block rule on **its** executable, not on the system WebView2) | Its user-data folder in the user's profile, outside the data root (H-199) | That of the interface |
| CLI | **None** (per-executable block rule) | Nothing: it sends requests over the pipe | As long as the command |

> **Origin (H-72).** The interface, WebView2 and the CLI show or ask for PHI and had no block rule: their
> "no network" depended on the CSP or on nothing. Now **every** CRUCIBLE executable except the broker has
> its outbound traffic blocked by the firewall (`docs/04` GATE 0 #3, `docs/14` §6), and crash dumps (WER)
> are disabled for all of them (`docs/04` GATE 0 #11).

> **Origin (H-174).** In round 3 there was one coordinator **process** per run behind a per-run pipe
> `\\.\pipe\crucible-<project_id>-<run_id>`. It could not serve project-level methods (`project.create`,
> `extract`, `rulepack.*`, `reset-test`, `close`, `purge`, `audit verify`, `run.list`, `roles.change`),
> two runs of one project both wrote `project/ledger/`, and it was circular: `run_<n>` was assigned by a
> coordinator that did not exist yet. Rejected alternatives: a stdio child (the engine dies with the UI,
> one client only, no OS identity per client); localhost TCP (any local process connects, no peer SID,
> breaks "zero listening sockets"); gRPC/COM/ALPC (more machinery for the same result).

### 6.0 Clients over the named pipe (H-127, H-69, H-174)

- **One engine host per installation** (H-174). It is a long-lived process that owns all project-level
  state (`project.json`, the project ledger, ID counters, the project lock) and is its **only writer**. It
  runs one coordinator job per active run **as a task inside the host**, not as a separate process. Closing
  the interface or the CLI does not stop it.
- **How it runs (H-174).**
  - **MVP:** the host is a detached process (`DETACHED_PROCESS`) started by the user on a single machine. It
    runs under the account that started it, and that account can technically read the data root. This is
    a **declared limitation**; tampering is detected by the hash chains and the external anchors
    (`docs/20` §1.2).
  - **Target:** a Windows service running under a virtual account.
  - The scheduled-task launcher and the separate MVP "run account" of round 3 are **dropped** (H-174,
    H-210f).
- **Clients (interface and CLI) connect through the single well-known pipe `\\.\pipe\crucible`**, with a
  DACL that admits only the SIDs of `roles.toml` (plus the administrators group, with only `ROLES_ADMIN`,
  H-207) and with `PIPE_REJECT_REMOTE_CLIENTS` (clients on this machine only). Details in `docs/20` §7.1.
- **The actor comes from the operating system**: the host reads the client's SID from its token at
  identification level (`SecurityIdentification`): it needs the caller's SID, not full impersonation
  (H-174). The actor never travels in the message.
- **The client checks the server** (H-174): before sending anything it calls `GetNamedPipeServerProcessId`
  and checks the Authenticode signature of that process's executable, so a fake server cannot squat the
  pipe name.
- **No command queue on disk** (H-69). The earlier version left a second client's orders in
  `state/commands/`, with the actor written in the JSON: anyone with write access to that folder could sign
  as someone else. It no longer exists; all clients are equal and talk over the pipe.
- **Stdout is forbidden in the host.** It has no console and no inherited channel with a client. Whatever
  could previously "go out on stdout" goes to the application log, without PHI (`docs/14` §5).
- **No listening sockets in any process.** The pipe is local; workers are threads inside the host; the host
  drives the broker over an inherited anonymous pipe; the broker only opens outbound connections.
- The Windows APIs cited are ⚠️ unverified (`docs/19` §8): they are confirmed in Phase 0.

- **Workers are threads, permanently (H-210c).** Every non-broker executable is already blocked by the
  firewall, so worker processes would only add memory isolation; admission control (§7.2) covers that.
  Workers are threads with admission control inside the host; **the broker is the only separate process**.
  This removes per-worker Job Objects, per-worker firewall rules and the key handoff to workers. (Round 3
  planned worker processes after an MVP with threads, H-143; that step is cancelled.)

### 6.1 Sharded audit

A single hash chain `Hₙ = BLAKE3(prev ‖ event)` **serializes every write**. With N workers, every event
would compete for the same end of the chain.

**Solution:**

```
audit/chains/w00.jsonl   → root R00
audit/chains/w01.jsonl   → root R01
audit/chains/coord.jsonl → root Rc
audit/chains/broker.jsonl→ root Rb
...
block manifest           → stores the roots of the workers that touched the block
merge                    → global root = Merkle([Rc, Rb, R00, R01, …]) in fixed chain-name order
```

- **A chain's "root" is its head** (last `seq` and its hash); the global root is the Merkle tree of the
  heads. Exact construction, the `prev` of the first event and the external anchor: `docs/20` §1.2 (H-73).
- **Deterministic order:** roots are sorted by chain name, never by arrival.
- **Tamper-evident:** each chain is verified separately, then the tree of roots.
- **Causality without total order:** events carry `caused_by`. Order **within** each chain is total;
  **between** chains it is not, and this is declared.

### 6.2 Coordinator failure and consistency on NTFS (H-134)

- Each worker holds a **lease** on its card with a TTL, renewed by its coordinator job's heartbeat. If it
  expires, the worker **finishes its atomic step and stops**: it leaves no partial files.
- Worker threads live inside the host, so a host crash stops them too (H-210c). On restart, the host and
  its coordinator jobs **reconcile `state.db` from the artifacts** (the cache never rules) and re-queue the
  cards with expired leases.
- **It is a single point of failure by decision.** A migration does not need availability: it needs
  correctness.

**Write rules on NTFS** (the earlier version said "write to `tmp` and rename", which is not enough on
Windows):

| Situation | Rule |
| --- | --- |
| Writing an artifact | Temporary file **in the same directory** (same volume) → `FlushFileBuffers` → `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING \| MOVEFILE_WRITE_THROUGH`. Never a `rename` without flushing first |
| Orphan temporary file after a power cut | Deleted on restart; no reader opens a `*.tmp` |
| Appending an event to a JSONL chain | One complete line ending in `\n` and `FlushFileBuffers` before the step counts as done |
| Torn line at the end of a chain | On restart the tail is validated (valid JSON, correct `seq` and `prev`, ends in `\n`). Whatever fails validation is moved to `<chain>.jsonl.torn`, `CHAIN_TAIL_TORN` is recorded with the last valid `seq` and the hash of the `.torn` file, and the step that was writing it is repeated |
| Disk full | Before each step, free space is checked against its estimate. If the system still returns disk full, the step fails cleanly, deletes its temporary file, emits `DISK_FULL`, and the gate stops with that `reason_code`; nothing is left half-written |
| File locked by another process (antivirus, indexer) | Bounded retry; if it persists, stop with a reason, never a partial write |

⚠️ The guarantees of `MoveFileExW` with `MOVEFILE_WRITE_THROUGH` are unverified (`docs/19` §8); the
simulated power-cut test in Phase 0 confirms them.

### 6.3 Egress-broker (H-04)

The earlier version forbade any network output (GATE 0, egress attestation) and at the same time loaded into
Veeva, which is in the cloud. Both could not be true. The broker resolves the contradiction:

- It is the **only** executable whose outbound traffic the firewall allows, and only to the ports declared
  by the identities' `hosts` (`docs/05` §1.1). Because the firewall does not filter by name, the **host**
  allow-list is enforced by the broker itself, by validating the TLS certificate name (H-66, `docs/04`
  GATE 0).
- **It never reads the extract or B directly**: it receives batches already prepared on disk by the workers
  (destination fields only, never shadow columns) and leaves the responses on disk, both encrypted
  (`crucible.dest_batch.v1` / `crucible.dest_response.v1`, `docs/20` §9). Session, credentials,
  pagination, rate limiting and retries belong to the broker; the worker knows nothing about the network.
- It records in its chain every request (body hash, size, rate headers) and every response.
- Egress attestation (`docs/14` §6) becomes **per process**: every other executable has its outbound
  traffic blocked by the firewall; in the broker, every connection is in its chain and all of them go to
  allow-listed hosts.
- It is the only separate process and the only networked one (H-174, H-210c).
- **EDC sinks (H-223).** For `sink_edc_api` the broker sends the batches and fetches the readback, within
  the public limits (`docs/23` §5.2, §10). For `sink_edc_migrator_package` it sends nothing to the target:
  it writes the plaintext hand-over copy of the package to the location the identity declares (the
  package's "destination"), records the file hashes in its chain, and nothing else. The load itself is run
  by the vendor's operation outside CRUCIBLE (`docs/23` §1.2, §5.1).
- **Shared budget across studies (H-232).** With several projects running, the broker's per-identity rate
  limit is the only one that talks to the target; the portfolio scheduler gives each study a share of the
  API budget (§6.4), and the broker enforces it per request.

### 6.4 Portfolio scheduler inside the host (H-232)

> **Origin (H-232).** The host ran one project at a time in practice. A backlog of about 170 studies needs
> a factory: several studies in parallel, one operator, consistent quality.

- **Several projects run in parallel inside the same host**, each with its own coordinator job (§6.0).
  **One active run per project** stays the rule (`docs/22` §1, H-178): the parallelism is across studies,
  never inside one study's gates.
- `engine::portfolio` is a **capacity scheduler** over the coordinator jobs: it admits the next project by
  priority, readiness and dependencies (`docs/24` §3.1) when the resources it needs fit (`docs/24` §3.2):
  worker threads and memory (the budget of §7.2 is shared by all running projects), disk, the API budget
  per identity, and the vendor loader's per-study limits documented publicly (`docs/23` §10).
- It **never moves a study forward by itself**: it starts the automatic steps that produce the next trigger
  (`docs/24` §2.2). Sign-offs, decisions and loads stay human actions with their capabilities.
- It derives each study's `study_state` from the project's events (`docs/03` §11.7) and is the only writer
  of `crucible.portfolio.v1` and the `portfolio` chain (`docs/20` §1.1, §11.5).
- **Failure isolation between studies** (`docs/24` §11): a study's failure (`WORKER_OOM`, a broken
  invariant, a stopped gate) stops that study's coordinator job only. Shared resources fail per study: a
  full disk stops admission of new work for everyone, and each running gate stops cleanly with `DISK_FULL`
  (§6.2).
- **The host is still a single point of failure** (§6.2), now for the whole portfolio. On restart each
  project is reconciled from its artifacts; the portfolio state is re-derived from the chains.
- Example: the reference study XP-301 (`docs/10` §0.3) runs as one project among others of the same wave;
  its GATE 1 on the `LB` source (about 1.1 M rows) and another study's GATE 3 share the worker pool under
  the same admission control.

---

## 7. The engine: our own interpreter over Arrow

The plan is executed by **our interpreter** of the closed vocabulary, over Arrow batches.

**Why not an external engine for the transformation:**

| Risk of the external engine | How our own interpreter removes it |
| --- | --- |
| Parallel aggregation destroys order | We control order by design |
| `PARTITION_BY` is non-deterministic | It does not exist in our vocabulary |
| Bulk upsert serializes | We do no local upsert: we write new files |
| Silent fallback to memory | We fail cleanly with admission control and a hard limit (§7.2) |

**Extraction from A does use the source's engine** (it is the only part that needs it, and where we do not
control the semantics).

### 7.1 The IR

```
ColumnPlan {
  sources:      [ColRef]          // 1 except concat / coalesce / to_json / normalize_unit
  target_field: FieldRef
  steps:        [Step]
  shadow:       [ColRef]
}
Step = one of the 17 operations of docs/04 §2.11, with its parameters
```

- For the EDC sinks `target_field` is an **item definition** of the design, and the IR gains the
  structural derivation of each pair (structural key components and `assign_sequence`, `docs/21` §0.6),
  computed over each parent instance as `docs/21` §0.6 defines, after the value steps. It is not a value step and is not in the closed list of 17.
- Flat list of steps **in topological dependency order**.
- Each step is a **pure function** `ArrayRef → ArrayRef`, except `resolve_ref`, which also reads an
  immutable index (keys of the parent object in B, or `v_lookup/` frozen at GATE 2, H-103), loaded before
  the batch. It never queries V in GATE 3.
- **A step cannot see the whole batch**: windows and aggregates are forbidden, because they break
  per-batch determinism.
- `explode` (multiplexed) is applied **at the end** of the batch, with an explicit expansion step.

### 7.2 Memory model (H-133, H-200, H-210c)

> **Origin (H-133).** The earlier version computed the peak as `batch_rows × average_row_width × factor`
> and set `max_rss_bytes = 8 GiB` per worker with 6 workers (48 GiB), without saying how to "fail cleanly":
> a process cannot measure its RSS in time to avoid being killed by the system, and a 1 MB free-text row
> breaks any average.

> **Origin (H-200).** Decrypting a whole age file into memory is not feasible at scale: 1 M rows × 50 text
> columns make a block of 1 GB or more before Arrow decoding, workers get 2 GiB, and halving the batch after
> `WORKER_OOM` cannot shrink a file that must be read whole.

1. **One age stream per Parquet row group (H-200).** Encrypted Parquet files are written as one age stream
   per row group, indexed in a sidecar (the row-group index of `crucible.parquet_layout.v1`, `docs/20` §10;
   `docs/14` §4.2). A worker decrypts and decodes **one row group at a time**; no file is ever decrypted
   whole into memory.
2. **Admission control by metadata.** Before giving a batch to a worker, the coordinator estimates its
   memory from the **file bytes** of the row groups it will read (from the row-group index, H-200), the cell
   index (the real `byte_len` of each cell in the batch, `docs/04` §1.3) and the plan's expansion factor
   (`explode`, `to_json`). If the estimate does not fit the worker's budget, it splits the batch **before**
   dispatching it. The average width is not used.
3. **Budget enforced inside the host (H-210c).** Workers are threads, so there is no per-worker Job Object:
   the per-worker budget is enforced as a byte semaphore shared by the threads, and one Job Object
   (`JOB_OBJECT_LIMIT_PROCESS_MEMORY`, ⚠️ unverified) wraps the whole host process as the hard limit. A
   worker that would exceed its budget stops its step with its own code instead of being killed blindly by
   the system.
4. **`WORKER_OOM`.** The coordinator records the event, discards the batch's temporary file and
   **re-queues it with half the rows**. After `oom_max_halvings` halvings without success (default 4), the
   card goes to `BLOCKED` with that `reason_code`; half a tranche is never written.
5. **Machine budget:** `n_workers × worker_mem_bytes + coordinator_mem_bytes + system reserve` ≤ physical
   RAM. GATE 0 warns if this does not hold and proposes an `n_workers` that fits.
6. **Realistic defaults** (`[runtime]` section of the config, `docs/14` §2): `batch_rows = 65 536` as a
   ceiling (admission lowers it), `worker_mem_bytes = 2 GiB` (the memory SLO per worker, `docs/15` §5,
   H-211), `coordinator_mem_bytes = 1 GiB`, `n_workers = min(cores − 2, (RAM − 4 GiB) / worker_mem_bytes)`.
   On a 32 GiB, 8-core machine that gives 6 workers and about 13 GiB of total peak.

Changing these values does **not** change any result: they belong to `[runtime]`, outside the plan
(`docs/14` §2).

---

## 8. Location, repository and infrastructure

| Item | Location |
| --- | --- |
| **Code** | `<repo>` |
| **`.git`** | Inside that folder, **with no remote until an explicit decision** (`docs/14` §3) |
| **Data root** | Outside OneDrive, on a BitLocker volume (`C:\CRUCIBLE-data`) |

**Why the data lives outside OneDrive:** any file from a medical study in a synced folder **leaves the
machine**. Besides, OneDrive already destroyed a `.git` on this computer (2026-10-29) and loops on hard
links.

**Rule:** code may live in OneDrive (the user asks for it); data **never**.

**Test data is not study data (H-237).** The rule above applies to **real study data** (PHI). The four test
sets (V_vault, A_control, B_poor, C_massive) are synthetic or open, contain no PHI and live **in the
repository** under `testdata/`, so the package can be handed over and validated by others. Large generated
files are reproducible from a fixed seed; the generator and its seed are the source of truth (`docs/25`
§6–§7). Runs over test data still write their artifacts under the data root.
