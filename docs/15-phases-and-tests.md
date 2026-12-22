# 15 — Phases, tests and scope discipline (D-6)

> **Origin of this document.** The original brief said *"the idea is simple"*. The plan accumulated 221
> audit findings in four rounds (`docs/19`), dozens of definitions and 77 numbered tests (H-211). That is
> real: **the plan is heavier than the idea**. This document closes deviation D-6 with **scope
> discipline**: the weight is on paper, not in the first milestone.
>
> **Round 5 (H-222, H-236).** The target is now Vault EDC casebook data (`docs/23`) and the work is a
> portfolio of studies (`docs/24`). The MVP keeps its size but changes its ends: a `generic_odm` source
> package in, a `sink_edc_migrator_package` package out, and value-level reconciliation against V_vault's
> `vault.db` (§1). Dataset generation moves to Phase 0.5 with the four test sets of `docs/25`. Tests 78–101
> are added (§4.4); the portfolio is a new Phase 11.

---

## 1. The discipline rule (D-6)

> **Nothing is implemented before the MVP proves the complete chain.**

The MVP is small on purpose:

```
1 project · 1 run · 1 study design (V_vault cde.json) · 1 source package (generic_odm: XPT v5 + odm.xml)
2 blocks · N tranches · forms DM and VS first, then the rest of A_control / B_poor
A → index → profile → plan → sign-off 1 → B → auditor 1 ∥ auditor 2 → reconciliation (GATE 4)
→ sink_edc_migrator_package (form data + events) → vaultsim loads it into a copy of vault.db
→ readback → value-level reconciliation against B
with a signed report verified by verifier-py (3 operations)
```

> **Origin (H-222, H-223, H-230, H-236).** The previous MVP ended at a file destination with the generic
> contract. The target is now a Vault EDC study design, and value-level reconciliation is CRUCIBLE's core
> value, so the MVP proves it: the contract is V_vault's `cde.json` (`docs/25` §2), the source is the
> `generic_odm` profile (`docs/04` §1.8), the sink is `sink_edc_migrator_package` (`docs/23` §5.1), and the
> package is loaded by the **test double `vaultsim`** into a scratch copy of `vault.db` (`docs/25` §2.9),
> read back and compared item by item (`docs/23` §8). Nothing in the MVP talks to a network: the package
> sink writes files, and `vaultsim` is local. Queries, attributes, the audit archive, rule effects and the
> signed loss register come in Phase 7.

**The MVP closes in Phase 5** (H-50): GATE 4 reconciliation and `verifier-py` belong to Phase 5. It is the
only MVP closing phase in the whole plan; any other mention is an erratum.

**If that chain works, the rest is scale. If not, the lesson was cheap.**

### 1.1 MVP cuts (H-143)

The MVP of the previous version dragged along pieces that are not needed to prove the chain. They stay
out of the MVP, with their later phase:

| Cut in the MVP | How it stays in the MVP | Phase in which the full version comes in |
| --- | --- | --- |
| ~~Workers as network-less **processes**~~ | Workers are **threads** behind a trait (`Worker`) with admission control, **permanently**; only the broker is a separate process (H-210c) | — (removed, H-210c) |
| K and the other keys wrapped by a **KEK in the TPM** | Keys protected with **DPAPI** of the account that starts the engine host (the separate MVP "run account" was dropped, H-174) | 7 (installer) |
| Full GATE 0 | **Minimal GATE 0**, split by H-178: **project-level** checks before the first `extract` — unsynchronized root (#1), BitLocker (#2), signature with the `dev_unsigned` profile if there is no certificate yet (#4), K unwrapped (#5), WER disabled (#11); **run-level** check at `run start` — `run.lock`, one active coordinator job per project (#9) | 7 (firewall and egress check, per-identity contracts, `remote_id`) |
| **Kanban** and risk scheduler | Simple tranche queue by object order (topological) and block | 10 |
| ~~**SPC** (CUSUM, PSI, KS, Nelson rules)~~ | No SPC; the hard level 1 (hash mismatch) decides | — (removed from scope, H-210e) |

**Kept in the MVP, uncut:** the **two layers** RAW and INTERP, exact bidirectional **coverage**, the
**two auditors** (in parallel, with verdict commitment), the **signature** of manifests and report, and
**`verifier-py`** (3 operations).

**The MVP is single-user and needs no installer (H-178).** The engine host is a detached process started
by the user on one machine (H-174); it runs under the account that started it. Nothing in Phases 0–5
depends on the installer of Phase 7 or on a Windows service.

### 1.2 Anti-over-engineering rule

- **No phase adds scope to an earlier phase unless the earlier one is green.**
- **No component is implemented "just in case".** If it is not in the MVP or in the current phase, it is not
  written.
- **No test is written for code that does not exist.** Each test goes in the phase in which **everything**
  it tests exists (§4). A test that spans several phases is split and each part carries its phase (H-92).

---

## 2. The phases

Reordered by H-92: tests no longer come before what they test, the Veeva spike moves up to Phase 1 and
each source has its phase.

| Phase | Contents | Blocking | MVP scope |
| --- | --- | --- | --- |
| **0** | Local Git with anti-data hooks · MSVC toolchain · **code-signing certificate and signing flow** (H-132) · **local CI** `cargo xtask ci` (H-142) · `crucible-core` (RAW and INTERP encoding with vectors, JCS, keyed BLAKE3, Merkle, IDs, taxonomy, contract and sink traits) · `crucible-ledger` (fragmented chains, log separation, signature, external anchor) · `crucible-engine` skeleton: **one engine host per installation** behind the well-known pipe `\\.\pipe\crucible`, sole writer of project-level state, running each run's **coordinator job as a task inside the host**; clients over the named pipe with caller identification (`SecurityIdentification`) and the client's check of the server process (H-174; replaces the separate coordinator and impersonation of H-127), `state.db`, JSON-RPC · PHI-free error boundary and *panic hook* (H-135) · CLI with **only** `preflight` and `audit verify` · **minimal GATE 0** (§1.1) · `docs/20` schemas as JSON Schema | **Yes** | Yes |
| **0.5** | Generic synthetic generator: `clean` and `dirty`, three profiles (`smoke`, `realistic`, `scale`), worst case, ground truth, cohort with encoding drift (engine tests 10, 19, 26, 47, 59) · **the four test sets of `docs/25`**: V_vault (`cde.json`, SDS sheets, `vault.db`, `vaultsim`), A_control (from the CDISC pilot), B_poor (defect catalogue), C_massive (XP-301), each with `MANIFEST.json` and `EXPECTED.json`, one command, fixed seeds (H-236, H-237). *The old clinical case (`lab_1995` ∪ `lab_2010`) is retired; `object_union` is now `LB` ∪ `LBLOC` (H-222)* | **Yes** | Yes (V_vault, A_control, B_poor; C_massive may follow before Phase 7) |
| **1** | `TargetContract` + `Sink`; adapters: **generic contract**, files, SQLite, and the **EDC design contract read from `cde.json`** (`docs/23` §3, I18: CRUCIBLE's CDE-like format until spike #41); the `Sink` trait with the four sinks declared (`sink_edc_migrator_package`, `sink_edc_api`, `sink_edc_internal` interface, `sink_vault_objects`) · **Vault EDC spike** (§3), in parallel: it does not block the MVP, but its answers fix the real contract before Phase 7 | **Yes** (generic contract) | EDC design contract from V_vault `cde.json` (H-226) |
| **2** | **Project and run** (`project create`, project-level GATE 0 before the first `extract`, `run new`; `docs/22` §1–2, H-178) · GATE 1 in **two phases** (read into encrypted sorted runs in `tmp\` + k-way merge, with a disk-space assertion, H-126) · sources **Parquet, CSV and SQLite** · **source adapters SAS XPT v5 and CDISC ODM 1.3.2, source profile `generic_odm`** (`docs/04` §1.8, H-224), with the side streams of `docs/04` §1.9 captured (counts only in the MVP) · index, profile, pre-classification (not tranches, H-08), coverage of A | **Yes** | `generic_odm` (XPT v5 + `odm.xml`) |
| **3** | GATE 2: table→object and per-column mapping, `object_split` / `object_union` as a manual proposal, full dry run, `manual_review_count`, format confirmation with `EVIDENCE_ACKNOWLEDGED`, sign-off 1 · IR · **triage of unmatched source data, exhaustive search evidence and design change proposal and review** (`crucible.design_change.v1`, `APPROVE_DESIGN_CHANGE`, `DESIGN_GAP_TOO_LARGE`; H-249) | **Yes** | 1 table → 1 object; triage and proposal (H-249) |
| **4** | GATE 3/3.2: profiles T1–T6, B with shadow columns and `B/held/`, A→B and B→A coverage, **two auditors in parallel with commitment**, arbitration, defects, decision queue, **amendments**, **`review-rows`**, `resolve_ref` with `match = in_b` · workers as threads behind a trait · **rows without loss** (H-250): row outcomes, `SKIP` only for `NO_INFORMATION` rows, `assign_unscheduled` (`docs/21` §0.7) | **Yes** | 2 blocks, N tranches |
| **5** | GATE 4 + signed report (JSON; PDF/A registered by hash, I10) + `verifier-py` with **3 ops** (identity, cast, parse_date) · **`sink_edc_migrator_package`** for form data and events (`docs/23` §5.1) · **value-level reconciliation** of the package loaded by `vaultsim` into a copy of `vault.db` (`docs/23` §8, `docs/25` §2.9) · **design change apply and verify** with `vaultsim apply-design-change`, exact-additions check and re-baseline (H-249) · **B ↔ A lineage closure** (`docs/04` §4.9, `lineage_root_ab`; H-251) · **resident-vault harness**, steps A_control and B_poor (`docs/25` §1, H-253) | **Yes** | Yes (3 ops, package, reconciliation against `vault.db`) — **closes the MVP** |
| **6** | Full `verifier-py` (17 ops, own age decryptor) · **Excel** and **SQL over ODBC** sources (SQL Server, Oracle, PostgreSQL, MySQL). (Workers as network-less processes were removed, H-210c) | No | — |
| **7** | Installer (firewall rules per executable, **KEK in the TPM**, data folder with ACL) · **egress-broker** · full GATE 0 · GATE 4.5/5/5.5 (rehearsal and production identities, `resolve_ref` with `in_v` and `v_lookup/`, topological order, load, readback) · **EDC evidence complete** (H-228–H-230): queries and attributes in the package, legacy audit archive with join keys, loss register signed at sign-off 2, `design_change_spec` delivery and sign-off 2 blocking on unapplied design changes (H-249), rule-effect classification, package load budget (7 loads / 100 GB) · C_massive at scale (PQ) · **per-identity ledger** in append-only segments (H-201), `reset-test`, `ledger reset` (H-220), corrective reload, re-extraction, **delta load and cutover** (`docs/22` §9, H-186, H-187, H-189), `accept-unloaded` with the sponsor's sign-off (H-184, H-250), **A → B → V lineage closure** (`docs/04` §5.13, `lineage_root_abv`; H-251), rollback and **project close** (`docs/22`) · **backup, restore and machine move** (`docs/14` §12, H-197) · escrow and KEK-loss test · **validation package** (§8, H-202) | No | File sink |
| **8** | Tauri 2 UI (every screen of `docs/10`, criteria U1–U22) | No | — |
| **9** | `sink_edc_api` (public Clinical Data API, through the broker) and `sink_vault_objects` (secondary, H-240), **after** the Phase 1 spike; `sink_edc_internal` conformance test against a stub. *I13 is closed by H-222 (`docs/17`)* | No | — |
| **10** | Kanban and risk scheduler · B materialization (including its SQLCipher test, H-211) · rulepack draft · advanced intervention. (SPC and the statistical discriminator were removed from scope, H-210e) | No | — |
| **11** | **Portfolio layer** (`docs/24`, H-232–H-235): study state machine, portfolio queue and capacity scheduler, template library and promotion, exception-based dashboard, green-lane batch sign-off, waves and per-study cutover, portfolio report, failure isolation between studies · **full resident-vault run**: A_control, B_poor and C_massive migrated one at a time into one resident vault, each to its close act (H-253) | No | — |
| **12** | **Delivery package** (H-252): the folder given to the vendor, written from the implemented and tested system, not from the plan (§2.5) | No (last phase) | — |

> **Why these order changes (H-92).** The previous version put B coverage tests (3, 4, 18, 26) in Phase 2,
> before B existed; egress (test 17) in Phase 0, with no installer or broker; the GATE 4.5 oracle (which
> uses full `verifier-py`) in a phase before full `verifier-py`; the Excel and ODBC sources with no phase;
> and the Veeva spike in Phase 9, when the contract (Phase 1) depends on its answers.

### 2.1 Code signing from Phase 0 (H-132)

- In Phase 0 the organization's **code-signing certificate** is obtained (or it is recorded that there is
  none yet) and the **signing flow** is defined: who signs, with which key, on which machine, and that the key
  is never in the repository nor on the data machine.
- The release signs **all** executables (engine host, broker, UI, CLI; there is no separate worker
  executable, H-210c) and the release manifest. At runtime the **engine host** verifies the others with
  `WinVerifyTrust` with no network revocation check (`WTD_REVOKE_NONE`) plus a pinned publisher thumbprint
  and the release-manifest hashes (H-204); each client verifies the pipe server
  (`GetNamedPipeServerProcessId` + Authenticode signature of that executable, H-174); the host itself is
  verified by the installer or WDAC (`docs/04` GATE 0 #4) (⚠️ APIs unverified).
- While there is no certificate, the **`dev_unsigned`** profile is used: GATE 0 #4 does not stop, but the
  report declares it on its cover. A `dev_unsigned` report is not deliverable.

### 2.2 Local CI, no remote (H-142)

- **`cargo xtask ci`** is the CI: build `--locked --offline`, tests, `cargo deny`, crate-graph check
  (`docs/01` §2), the vectors of `docs/02` and `docs/21` in Rust and in `verifier-py`, Parquet golden file,
  and PDF/A validation with veraPDF.
- It runs in the **`pre-push`** hook and **before every release**. With no remote (`docs/14` §3) there is no
  cloud CI; the result of `cargo xtask ci` is stored with the release.
- The **JRE** and **veraPDF** are **vendored** with their hash: the CI downloads nothing.

### 2.3 Checkpoints

| After | What must work |
| --- | --- |
| **Phase 0** | Canonical vectors green in Rust; two runs of `preflight` + `audit verify` produce byte-identical manifests (except the events, which carry time); a pipe client acts with **its own** identity |
| **Phase 2** | Project and run created; extract + index + profile + pre-classification + coverage of A with verified totality |
| **Phase 4** | Transformation and two auditors, with tests 3, 4, 6, 7, 9, 10, 18, 21 and 47 green, including the tens-threshold test |
| **Phase 0.5** | `python -m crucible_testdata all` regenerates the test sets and `verify` matches every `MANIFEST.json` (test 78); `RESIDENT_EXPECTED.json` is generated, `vaultsim add-sites` and `vaultsim snapshot` work, and `vault.db` holds no A_control site before the resident run (`docs/25` §2.7–§2.9, §8.4; H-253) |
| **Phase 5** | **The complete MVP**: signed GATE 4 report verified by `verifier-py`; A_control and B_poor packages written by `sink_edc_migrator_package`, loaded by `vaultsim` and reconciled value by value against `vault.db` with the outcomes of their `EXPECTED.json` (tests 84, 85, 98); the B ↔ A closure gives `lineage_root_ab` equal in the engine and `verifier-py` (test 113); **resident steps 1–2**: A_control then B_poor migrated into `work/resident.db`, every casebook not written by a step keeps its hash, the design changes of step 1 are the design of step 2, and each set run alone on a fresh copy gives its standalone `EXPECTED.json` (tests 115–117; H-253) |
| **Phase 7** | Load into a test environment + readback + ledger + signed close act; backup and restore verified |
| **Phase 9** | `sink_edc_api` working against the API mock and, when available, a sandbox |
| **Phase 11** | Several studies (A_control, B_poor copies, C_massive) run in parallel under the capacity scheduler; a batch sign-off session; the portfolio report (tests 93–97, 101); the **full resident run** (A_control → B_poor → C_massive, each to its close act) matches `RESIDENT_EXPECTED.json` after every step (test 115; H-253) |
| **Phase 12** | The delivery package is complete (§2.5); one command rebuilds it from source and re-verifies it on a clean machine with byte-identical binaries and equal evidence roots (test 118; H-252) |

### 2.4 Reading map for the implementer (H-252)

`docs/` is the plan for the **implementing agent**, not a document for the vendor. Before each phase, read
these sections; everything else is context. `docs/03`, `docs/18` and `docs/20` are references to look up,
not to read in full.

| Phase | Read before starting | Look up while working |
| --- | --- | --- |
| **0** | `docs/00` §3 (the decisions D1–D16); `docs/01` §1–§6; `docs/02` A.1–A.10; this document §1–§2 | `docs/03` §1, §12, §13; `docs/14` §3–§5, §9; `docs/20` §0–§1 |
| **0.5** | `docs/25` (all; §1 and §8.4 for the resident vault, H-253) | `docs/23` §2–§4; `docs/10` §0.3 (XP-301 figures) |
| **1** | `docs/05` §1–§4; `docs/23` §3 (the design is the contract); §3 of this document (spike) | `docs/09` §0–§3; `docs/20` §11.6 |
| **2** | `docs/22` §1–§2; `docs/04` GATE 0 and GATE 1 (§1.0–§1.9) | `docs/02` B.1–B.11; `docs/20` §3, §8 |
| **3** | `docs/04` GATE 2 (§2.0–§2.17, with §2.17.5 triage and design change); `docs/23` §3.3–§3.6 | `docs/03` §2–§2.5, §5, §12; `docs/13`; `docs/20` §2, §11.1, §11.3, §11.7; `docs/21` §0–§1 |
| **4** | `docs/04` GATE 3 and GATE 3.2 (§3.1–§3.8, §3.2.1–§3.2.7); `docs/06`; `docs/07`; `docs/08` §1–§4; `docs/11` | `docs/03` §6, §8–§10; `docs/21` §0.6–§0.7; `docs/20` §4–§5 |
| **5** | `docs/04` GATE 4 (§4.1–§4.9) and §7; `docs/23` §5.1, §8; `docs/25` §2.9 (`vaultsim`) | `docs/08` §10; `docs/20` §6, §11.4, §11.8; `docs/21` §2 |
| **6** | `docs/08` §2 (Auditor 2 and `verifier-py`); `docs/21` §1 | `docs/02` A.10 |
| **7** | `docs/04` GATE 4.5, GATE 5, GATE 5.5 (§4.5.1–§5.13), §9; `docs/22` §3–§9; `docs/23` §6–§9; `docs/14` §6–§8, §12 | `docs/20` §3.6, §3.7, §9, §11.2; `docs/03` §11 |
| **8** | `docs/10` (all screens and §33) | `docs/03` §12 (what each role may do) |
| **9** | `docs/23` §5.2–§5.4; `docs/09` | `docs/05` §4 |
| **10** | `docs/06`; `docs/12`; `docs/13` §6–§7 | — |
| **11** | `docs/24`; `docs/25` §1 and §8.4 (resident run) | `docs/20` §11.5; `docs/10` §36, §37, §40 |
| **12** | §2.5 of this document; §8 (validation package); `docs/16` §7 and §9 | `docs/14` §9, §11; `docs/23` §1.2 |

`docs/17` (open decisions) and `docs/19` (audit log) explain **why**; read a row of `docs/19` only when a
section cites its H-id and the reason matters for the code.

### 2.5 Phase 12 — Delivery package (H-252)

What goes to the vendor is the **delivered folder**, not the plan. It is written from the implemented and
tested system, never copied from `docs/`.

| Content | What it holds |
| --- | --- |
| Source code and reproducible build | The repository at the release tag, with the pinned toolchain and vendored tools (§2.2, `docs/14` §9) |
| Signed binaries | Every executable and the release manifest, signed (§2.1) |
| User guide | Each screen and each command, from the implemented UI and CLI |
| Operator guide | Installation, configuration, project and run lifecycle, cutover, close, backup and restore |
| Security and administration guide | Roles and capabilities, key custody, egress attestation, Windows perimeter, retention |
| Validation package | IQ, OQ, PQ, the traceability matrix and the **executed** test evidence (§8) |
| Test sets | The four test sets of `docs/25` with their generators, `EXPECTED.json` and `RESIDENT_EXPECTED.json` |
| `vaultsim` and the conformance kit | The target test double and the vendor conformance kit (`docs/25` §2.9–§2.10) |
| `verifier-py` | The independent verifier, with its own instructions |
| Transparency and non-interference statement | What CRUCIBLE does and does not do with the target, built from public information only (`docs/23` §1.2) |
| Known limitations | Every unverified point, open decision and measured SLO miss |
| Executive summary | Two pages for reviewers, written from the delivered system |
| One command | Rebuilds everything from source and re-verifies it: binaries byte-identical, test sets regenerated, the evidence of the four sets re-verified by `verifier-py` with equal roots |

The plan documents (`docs/`) are then **removed** from the delivered folder or kept, by owner decision, as an
appendix marked **"design history"**. Test 118 checks the package.

---

## 3. The Veeva spike (Phase 1)

**It does not block the MVP** (the core is agnostic and the MVP uses V_vault's design and the `vaultsim`
test double), but it **is the first step of the Vault sinks** and it is done in Phase 1, not at the end
(H-92): the contract depends on its answers (H-60–H-65).

> **Round 5 (H-222, H-240).** The spike now has two parts. **Part A — Vault EDC** (primary target): the
> spike items #39–#45 of `docs/09` §9 and `docs/23` §12 — Migrator CSV template columns (I16), provenance
> input (I17), CDE JSON schema (I18), Rave and InForm export layouts (I19), extract jobs through the API
> (I20), loader performance (I21) and Clinical Data API details. Its fixtures replace `vaultsim`
> assumptions where they differ (`docs/25` §2.9). **Part B — `sink_vault_objects`** (secondary): the
> steps below, unchanged, for non-casebook Vault objects only.

**The list of unknowns is the one in `docs/09` §9 (#0 to #36); it is not copied here** (H-67: the previous
version copied only 10 of 16). The fourth round's research confirmed part of it against Veeva's public
documentation; what is still open is listed in `docs/19` §11.6. This is the execution order against a
sandbox:

1. **#0** — Which Vault application and which objects receive the data; whether they are HVO (raw objects).
   ~~If it is an EDC/CDMS casebook, the spike stops and the target is escalated to the vendor (H-219; I13).~~
   *Superseded by H-222: the EDC casebook is the primary target and is covered by Part A; this step only
   confirms which non-casebook objects, if any, go to `sink_vault_objects`.*
2. Authentication and session (#4, #36): login at `/auth` (`GET` or `POST`), SSO and its hosts, `vaultId`,
   expiry.
3. Metadata (#5–#7, #11, #18, #19, #21, #32): `GET /metadata/vobjects` and `GET /metadata/vobjects/{obj}`,
   saving the **raw JSON**; picklists with `GET /objects/picklists/{name}`.
4. Reading (#3, #14, #15, #23, #24, #30): VQL, `PAGESIZE`, list filter operator (`CONTAINS`, H-216), query
   length, cursors, read-after-write consistency.
5. Writing (#1, #8, #10, #12, #17, #20, #22, #25, #28, #33): `POST /vobjects/{obj}` with 1 record and then
   in batch; the declared `idempotency_field` (H-214); `UnchangedFieldBehavior`; migration mode; long
   strings; empties.
6. Deletion and audit (#9, #31, #35): delete the record, check whether it can be undone, read
   `object_audit_trail`.
7. Limits and network (#2, #16, #26, #27, #34): rate headers, daily limit, proxy. (#13 and #29, Vault
   Loader and File Staging, are dropped: Loader is not used, `docs/09` §9, H-213.)

**Deliverables:** `spike/fixtures/*.json` (transcripts with credentials and vault ids redacted, `docs/14`
§3 G11) → **test base for the whole adapter without touching Vault again**; `spike/LIMITS.md`;
`spike/VERDICT.md` with the answer to every unknown.

**If there is no sandbox:** mock (from the OpenAPI if it exists, #34), and the limits stay **provisional**
until the rehearsal.

---

## 4. The tests and which phase they belong to

The phases in this table were reassigned by H-92: each test goes in the phase in which what it tests
exists. These phases are the reference; other documents cite them (H-211: canary test 59, escrow test 41,
KEK-loss test 64, SQLCipher in Phase 10).

| # | Test | Phase |
| --- | --- | --- |
| 1 | Deterministic build (`--locked --offline`, `cargo test`, `cargo deny`) | 0 |
| 2 | Reproducibility: GATE 1 and GATE 3 twice → Parquet files identical in content (`docs/14` §9), with different `threads` | 2 (GATE 1) / 4 (GATE 3) |
| 32 | **Cell address** (bijective, reversible, collision-free, ≤ 32 chars) | 0 |
| 33 | **Address stability** within the extract | 2 |
| 34 | **Navigation chain** A→B→V by address and by natural key | 2 (A) / 4 (B) / 7 (V) |
| 35 | **Rejection of a foreign extract** | 2 |
| 17 | Egress: firewall active, zero outbound connections except the broker | 7 |
| 3 | A→B coverage: remove a cell → hard error | 4 |
| 4 | **B→A coverage**: add a cell with no origin → hard error | 4 |
| 5 | Column totality | 2 |
| 18 | Deterministic tranches | 4 |
| 26 | **Packed coverage**: 10⁹ cells → matrix < 150 MB | 2 |
| 11 | Precision: a rule that does not cover 5 % → rejected in GATE 2 | 3 |
| 12 | Declared coverage: lossy op without declaration → rejected at compile time | 3 |
| 31 | **Format confirmation**: two candidate formats → not auto-approved | 3 |
| 6 | Resumption | 4 |
| 7 | Blindness: A1's verdict unreadable for A2 until `VERDICT_A2`; the commitment matches the reveal | 4 |
| 8 | ~~Fault injection: systematic → broken rule; isolated → data (statistical discriminator)~~ **Removed** with the statistical discriminator (H-210e); hash-level detection is covered by tests 3, 4 and 21 | — |
| 9 | Disagreement: arbitration narrows to the minimal cell | 4 |
| 10 | **Tens threshold**: `clean`→tens; `dirty`→back to GATE 2 | 4 |
| 13 | Kanban/WIP: `BLOCKED` does not stop the others | 10 |
| 14 | Re-entry: correct → comes back in order | 4 |
| 19 | **Property-based**: random A + random plan → invariants | 4 |
| 20 | **Auditor mutation**: mutate → the tests must fail | 4 |
| 21 | **Detection matrix**: 25 injected faults → 25 detected | 4 |
| 15 | Segregation: approving without the capability → rejected (code 7) | 5 |
| 16 | Rehearsal: test environment with report | 7 |
| 22 | Plan invalidation: `STALE` blocks → GATE 5 refuses | 7 |
| 23 | **Destination identity**: sign-off in rehearsal, execute in prod → does not write | 7 |
| 24 | Topological order / cycles | 7 |
| 27 | SQL sink under load | 7 |
| 28 | Partial load failure: kill at block 500 | 7 |
| 29 | Contract drift: change a field after the sign-off → blocks | 7 |
| 30 | Retention and deletion: `purge` leaves the audit verifiable | 7 |
| 25 | External oracle: 10⁴ cells recomputed by full `verifier-py` | 7 |
| — | `bench --profile scale` | 7 |

### 4.1 Tests added by the first audit (H-51)

| # | Test | Phase |
| --- | --- | --- |
| 36 | **Canonical vectors** RAW and INTERP: Rust and `verifier-py` produce the same bytes and digests | 0 / 5 |
| 37 | **Rulepack independence:** changing the rulepack changes no digest of A | 2 |
| 38 | **Source dialect:** CSV with `;`, quotes and CRLF (Phase 2); Excel with 1900 serials (including 29-02-1900) and 1904, and SQL with concurrent writes during extraction (Phase 6) | 2 / 6 |
| 39 | **Order without a key:** table with no PK and exact duplicates → `row_ordinal` stable across extractions and `DUPLICATE_ROW` | 2 |
| 40 | **DST and zones:** instants at the clock change of the declared zone; `UTC` versus `Local` | 3 |
| 41 | **P4 round-trip:** decimals and dates declared reversible → B→A′ reproduces the RAW layer (Phase 4). Escrow: recover K and verify (Phase 7) | 4 / 7 |
| 42 | **PHI in logs:** a build that fails if `CellValue` reaches a log `Display`; scan of a `dirty` run's log with no values | 0 |
| 43 | **Egress-broker:** the engine host (and its worker threads, H-210c) trying to connect is blocked by the OS; the broker cannot connect outside the allow-list | 7 |
| 44 | **`resolve_ref`:** parent in B (Phase 4); parent in V through `v_lookup/` and re-verification by identity; orphan → T5 (Phase 7) | 4 / 7 |
| 45 | **Stable idempotency:** re-planning and changing `rows_per_block` changes no idempotency key; reloading does not duplicate | 7 |
| 46 | **Intervention versus sign-off:** an intervention after sign-off 1 does **not** invalidate it and is reported at sign-off 2 (Phase 4); after sign-off 2 it invalidates it and GATE 5 refuses to load (Phase 7) | 4 / 7 |
| 47 | **Predicted = observed:** GATE 2's `manual_review_count` equals GATE 3.2's in `clean` and `dirty`; an injected mismatch is detected | 4 |
| 48 | **UI:** criteria U1–U22 of `docs/10` §33 | 8 |

### 4.2 Tests added by the second and third rounds

| # | Test | Origin | Phase |
| --- | --- | --- | --- |
| 49 | **`object_split`:** one table to two objects; row state **per pair**; a cell is `consumed` if any pair carries it into B; the row invariant balances per pair | H-17, H-105 | 4 |
| 50 | **`object_union`:** `LB` ∪ `LBLOC` (XP-301, `docs/25` §5) onto form `LB` with overlapping keys → distinct idempotency keys, B paths and tranche ids by `union_tag`; no collision. *(Previously `lab_1995` ∪ `lab_2010`; the old case is retired, H-222)* | H-54 | 4 |
| 51 | **`explode`:** 0, 1 and N elements; `exploded_empty` balances coverage; the `#<index>` identity is stable across runs | H-56 | 4 |
| 52 | **`value_set_extension` and re-baseline:** extension approved (`APPROVE_EXTENSION`), diff classified, re-baseline signed; GATE 4.5 rejects a rehearsal contract without the extension | H-13, H-71, H-117 | 4 / 7 |
| 53 | **`review-rows`:** T5 rows stay `pending_decision`; sign-off 2 refuses with pending rows; a batch decision emits **one** `ROWS_REVIEWED` | H-100 | 4 |
| 54 | **Amendments:** N policies in one amendment → `amend apply` is mechanical, with no separate signature (event `AMENDMENT_APPLIED`), and sign-off 2 shows it item by item (H-210b); only the pattern's tranches are re-queued; the rest keep their per-pair `policy_hash` (H-196) | H-102 | 4 |
| 55 | **Re-extraction:** new complete extract; per-key diff (`ADDED`, `REMOVED`, `CHANGED`) correct; interventions redirected by `key_hash` or `STALE`; removals "in V, absent from A" listed | H-106 | 7 |
| 56 | **Ledger:** two runs on the same identity → the ledger accumulates; GATE 5.5 closes against it; a record of V with the `cr1-` prefix absent from the ledger is detected; `reset-test` empties `identity_test` and refuses with `identity_prod` | H-108 | 7 |
| 57 | **Project close:** the act requires the two `APPROVE_CLOSE` signatures and the criteria of `docs/22` §6; every row has a `final_row_status`; `purge` refuses inside the purge hold (formerly the correction window, H-176); after the purge, `verifier-py` verifies what was declared verifiable | H-109, H-97 | 7 |
| 58 | **Named pipe and caller identity:** a remote client is rejected; the actor of each command is the client's account, not the engine host's; a client without the capability gets code 7; closing the UI does not stop the run; a fake server squatting the pipe name is refused by the client (H-174) | H-69, H-127 | 0 |
| 59 | **PHI canaries:** canary values in the `dirty` dataset; after forcing third-party errors, `Debug` and a *panic*, no canary appears in logs, events, error messages or dumps | H-135 | 0 / 4 |
| 60 | **Clipboard:** copying in the Inspector and in the queue leaves hashes and addresses, never values; the history-exclusion formats are present; GATE 0 detects the clipboard policy disabled | H-149 | 8 |
| 61 | **Parquet golden file:** a reference file of `crucible.parquet_layout.v1` is read with version N and N−1; content digests match even if `file.b3` changes | H-125, H-130 | 2 |
| 62 | **float→decimal:** vectors 2.675, 1.005, 0.1, subnormals and extremes give the same exact decimal in the transformer, Auditor 2 and `verifier-py` | H-131 | 4 / 6 |
| 63 | **Cast to instant:** precision reduction with `time_unit` and `rounding` (including ties and DST); `cast → text` by type | H-110 | 4 |
| 64 | **KEK loss:** without the TPM KEK, the procedure recovers from escrow on a clean machine and verifies a run; without escrow, the report declares what is no longer readable | H-128 | 7 |

### 4.3 Tests added by the fourth round

Each round-4 behaviour that changes what is written gets its test, in the phase in which everything it
tests exists (§1.2).

| # | Test | Origin | Phase |
| --- | --- | --- | --- |
| 65 | **Backup:** a scheduled backup copies the `.age` files as they are to a location off the volume, takes a chain-head snapshot plus an external anchor and emits `BACKUP_TAKEN`; the copy contains no plaintext | H-197 | 7 |
| 66 | **Restore:** restoring a backup verifies chains, anchors and the ledger hash chain, then reconciles the ledger against V and the broker chain and emits `RESTORE_VERIFIED`; a backup with an altered or missing file is refused | H-197 | 7 |
| 67 | **Machine move:** a planned move through escrow on a clean machine restores a project that verifies and can continue its run | H-197 | 7 |
| 68 | **Project-level GATE 0:** `extract` refuses while a project-level check (including, from Phase 7, the firewall/egress check) is not green, before reading any byte of A; the run-level checks run at `run start`; a second active coordinator job on the same project is refused (`run.lock`) | H-178 | 2 / 7 |
| 69 | **Delta load:** a run with `--scope delta` sends only the `ADDED` and `CHANGED` keys of the extract diff; `UNCHANGED` keys count as *not_resent*; `REMOVED` keys follow `docs/22` §4.4; the load invariant `\|B rows\| = sent + held + not_resent` balances | H-186, H-181 | 7 |
| 70 | **Source fingerprint:** the extract manifest records `source_freeze_ref`; changing A after the extract makes GATE 5.1 stop with `EXTRACT_MISMATCH` after `SOURCE_FINGERPRINT_CHECKED`; an unchanged A passes | H-187 | 7 |
| 71 | **`DEST_MODIFIED_SINCE_LOAD`:** a record edited in V after the load is held by the corrective reload with that `load_hold`; the field-by-field diff at the correction's sign-off 2 shows the current V value | H-188 | 7 |
| 72 | **Cascade inheritance:** a quarantined subject with 8 visits × 40 labs → its child rows are `quarantined` with `PARENT_QUARANTINED` (or `rejected` with `PARENT_REJECTED`), do not count toward `manual_review_count` and are listed grouped by parent at sign-off 2; a child of a `pending_decision` parent waits for the parent's decision. B_poor: `BP-11` children are `PARENT_QUARANTINED` and follow the parent's release before sign-off 2; `BP-10` children wait and then follow their visit into `UNS` (H-250) | H-183 | 4 |
| 73 | **Ledger segments:** each `DEST_RESPONSE` batch appends one segment hash-chained to the previous one, plus the segment manifest, with no rewrite of earlier segments; a removed or altered segment is detected; compaction at GATE 5.5, `purge-dest` and `reset-test` yields the same content; the per-run equation `\|ledger rows written by this run\| = created + updated + unchanged` holds | H-201, H-190 | 7 |
| 74 | **`accept-unloaded` two-person rule:** accepting `DEST_REJECTED`/`HELD` rows needs `ACCEPT_UNLOADED` from **both** Supervisor and Release; one of them alone is refused (code 7); `UNLOADED_ACCEPTED` records one reason per row | H-184 | 7 |
| 75 | **Re-authentication on the host:** every action in the reauth column of `docs/03` §12 is refused unless the host itself verified fresh credentials (SSPI/Negotiate over the pipe); a client that only claims a local check is refused; no password crosses the IPC | H-198 | 3 |
| 76 | **Sandbox-refresh ledger reset:** after a sandbox refresh the `test` ledger is stale; `crucible ledger reset --identity test --reason sandbox-refresh` emits `LEDGER_RESET` after re-checking `remote_id`; the same command is refused for the production identity | H-220 | 7 |
| 77 | **Validation package:** `crucible evidence export --profile validation` produces IQ, OQ and PQ evidence and the URS→FS→test matrix; every test in the OQ traces to at least one `REQ-<area>-<n>` of `docs/16` §7 | H-202 | 7 |

### 4.4 Tests added by the fifth round

Round 5 (Vault EDC target, migration factory, test sets) adds tests 78–101. Each names the test set it uses
(`docs/25` §10) and goes in the phase in which everything it tests exists (§1.2).

| # | Test | Origin | Phase |
| --- | --- | --- | --- |
| 78 | **Test-set generation:** `python -m crucible_testdata all` builds V_vault, A_control, B_poor and C_massive; `verify` run twice with different `PYTHONHASHSEED` gives byte-identical files (canonical dumps for SQLite) equal to every `MANIFEST.json`; A_control refuses an upstream file whose SHA-256 differs from `UPSTREAM.lock.json`; the generated packages contain no MedDRA or WHODrug columns; C_massive's figures equal `docs/10` §0.3 and its defect ratio is within 1–3 % | H-236, H-237 | 0.5 |
| 79 | **EDC design contract:** V_vault `cde.json` is read into the contract and `contract_hash` is stable across reads; an unknown construct is a reader error; a plan that maps onto an item, form, codelist code or unit that is not in the design does **not compile**; a mapping onto a derived item (`VSORRES_BMI`) does not compile; `value_set_extension` is refused for an EDC target | H-226 | 1 / 3 |
| 80 | **`generic_odm` source adapter:** the XPT v5 datasets, `odm.xml`, `queries.csv` and `attributes.csv` of A_control and B_poor are read into A with every file hashed in the extract manifest; SAS datetimes captured as serials; B_poor `truncated_xpt` stops GATE 1 with `EXTRACT_ABORTED`; `truncated_rows` stops with `EXTRACT_MISMATCH`; `BP-03` cells are `ENCODING_INVALID` | H-224 | 2 |
| 81 | **Hierarchy completeness and sequences:** every B row has a full structural key; B_poor `BP-08`–`BP-10` and C_massive's 37 orphans are T5 `HIERARCHY_INCOMPLETE` and never reach the package with a partial hierarchy; they are placed in `UNS` by `assign_unscheduled` or fixed by `CORRECT` (XP-301: 35 + 2; H-250), and `BP-11`'s children inherit `PARENT_QUARANTINED` until the release; sequences (`event_group_seq`, `form_seq`, `item_group_seq`) are identical across two runs and different `threads`; `item_group_seq` is set on every non-repeating item group; A_control's unscheduled visits get `UNS` sequences by (date, `VISITNUM`) | H-225 | 4 |
| 82 | **EDC value formats:** every value in B and in the package follows `docs/23` §4.1 — codes never labels, dates `yyyy-MM-dd` with `UN`, DateTime with `Z`, `HH:mm`, `true`/`false`, value + unit code, precision and length from the design; only ASCII hyphen-minus; UTF-8. B_poor `BP-04` and `BP-13`–`BP-25` give the expected code and profile; without the `ascii_hyphen` rule the package lint stops the sink | H-226 | 4 |
| 83 | **Loss and exclusion register:** `crucible.loss_register.v1` lists, item by item, every `NO_INFORMATION` column or row with its proof, every `SPONSOR_DECLINED` item with the sponsor's sign-off reference (H-249, H-250), every `QUERY_NOT_TRANSFERABLE`, orphan attribute, signature and query-author entry of A_control, B_poor and C_massive, with the counts of their `EXPECTED.json` (Phase 4); no entry is clinical data accepted as a loss; sign-off 2 is refused until `LOSS_REGISTER_SIGNED` (Phase 7) | H-228 | 4 / 7 |
| 84 | **`sink_edc_migrator_package`:** for A_control and B_poor the package has one UTF-8 CSV per form definition, `events.csv` and the YAML mapping files, validated against the versioned template schema; `crucible.migrator_package.v1` lists every file with rows, bytes and hash; `PACKAGE_WRITTEN` is emitted; rewriting from the same B gives byte-identical files; a form file that would exceed 4 GB and an eighth load for one study are refused (C_massive, Phase 7). Queries and attributes in the package: Phase 7 | H-223, H-240 | 5 / 7 |
| 85 | **Value-level reconciliation:** the package loaded by `vaultsim` into a fresh copy of `vault.db` (standalone) or into `work/resident.db` (resident run, H-253; there is no `vault_a.db`) is read back and compared item by item with B after `readback_normalize`, with counts per hierarchy level; A_control and B_poor give 0 `READBACK_MISMATCH`; the 20 pre-existing casebooks are listed as "only in V", never compared; B_poor `BP-31` is `DEST_COLLISION`, `BP-32` `DEST_REJECTED` + `PARENT_NOT_LOADED`; the `mutate` variant gives exactly 3 `READBACK_MISMATCH`, including the "missing, not reported" case | H-230 | 5 |
| 86 | **Rule effects:** with `vaultsim --rules on`, derived values (`R01`, `R02`) and system queries (`R03`) are classified `RULE_EFFECT` when the SDS lists the rule, and system queries are counted apart from migrated ones; with `V_vault/variants/no_sds/` every one is flagged for review and none is accepted silently | H-229 | 7 |
| 87 | **Legacy audit archive:** `crucible.audit_archive.v1` holds every `AuditRecord` and `Signature` of the source (A_control; C_massive's 2,904,118), with a join key from each legacy ODM path to the structural key and, after the load, the target identity; any data point re-joins with its history in both directions; `AUDIT_ARCHIVED` is emitted; B_poor `BP-29` lists 7 gaps | H-228 | 7 |
| 88 | **Query transformation:** B_poor's 120 legacy queries give 107 carried and 13 `QUERY_NOT_TRANSFERABLE` (`BP-28`); carried threads start Open, use statuses 1/2/3, never two Answered in a row, messages ≤ 500 characters (never truncated), ids ≤ 50 characters (long ids get a deterministic short id), site-local times; C_massive gives 9,558 carried and 312 not transferable | H-228 | 7 |
| 89 | **Attributes:** `SDV`, `FREEZE`, `LOCK`, `ESIG`, `DMR`, `ILB` are written to `attributes.csv` at the highest level true in the source, and propagation marks nothing the source did not; readback attribute counts match; B_poor `BP-30` orphan attributes are `ORPHAN_REFERENCE` and in the loss register | H-228 | 7 |
| 90 | **`sink_edc_api`:** against a mock built from the public API reference (and the spike fixtures when they exist), a B_poor top-up respects 100 subjects or events per call, 25 forms × 100 items per call, the burst limit and 20 logins per minute; no original user or date is sent; `change_reason` is set; attributes are refused and go to the loss register | H-223, H-240 | 9 |
| 91 | **`sink_edc_internal`:** a stub implementation of the interface passes the same `Sink` conformance suite as the other sinks (write report, idempotency, refusal on contract drift) | H-223 | 9 |
| 92 | **`sink_vault_objects` regression:** the Record Migration Mode, `/vobjects` bulk, `external_id` and VQL readback behaviours (H-212–H-216) are tested only on this sink, with the round-4 fixtures | H-240 | 9 |
| 93 | **Study state machine:** each study moves INTAKE → PROFILED → MAPPED → SIGNED_OFF_1 → REHEARSED → SIGNED_OFF_2 → CUTOVER → RECONCILED → CLOSED only by legal transitions, each with `STUDY_STATE_CHANGED`; BLOCKED and back; an illegal transition is refused | H-232 | 11 |
| 94 | **Portfolio scheduling:** with A_control, several B_poor copies and C_massive enqueued (`STUDY_ENQUEUED`), the capacity scheduler never exceeds the declared CPU, memory, disk and API budgets nor the loader limits per study (7 loads, 100 GB); one active run per project always holds; queue order follows priority and readiness; `PORTFOLIO_ADMIN` is required to change them | H-232 | 11 |
| 95 | **Failure isolation:** B_poor `truncated_xpt`, a `WORKER_OOM` and a killed run in one study leave the other studies running with intact evidence; no state, lock or ledger is shared across studies | H-232 | 11 |
| 96 | **Green-lane batch sign-off:** a session over three studies with zero open exceptions produces **one signature per study** over that study's own evidence and one `BATCH_SIGNOFF_SESSION`; a study with one open exception is refused from the batch; at least one other named identity than the operator signs per study (H-234); `SAME_ACTOR_BOTH_APPROVALS` is recorded where it applies | H-233, H-234 | 11 |
| 97 | **Mapping templates:** GATE 2 proposes from the template first and scores only what it does not cover; sign-off 1 shows the diff against the template; promoting a template needs `PROMOTE_TEMPLATE` and emits `TEMPLATE_PROMOTED`; a template change lists every study that uses it (impact matrix); B_poor `no_label_lookup` shows the template's effect (Phase 3 for the proposal, Phase 11 for promotion and impact) | H-227 | 3 / 11 |
| 98 | **A_control end to end:** A_control goes from package to value-level reconciliation with exactly the findings of `docs/25` §3.6 and the counts of its `EXPECTED.json`; any other finding fails the test. Its `QS` dataset (121,749 rows) is carried after the new-form design change (H-249); its sites are registered in the resident vault before the load (H-253) | H-236 | 5 |
| 99 | **B_poor detection matrix:** each of the 42 catalogue rows of `docs/25` §4.1 gives its expected `reason_code`, profile and outcome (GATE 1–4 rows in Phase 5, load and readback rows in Phase 7); `manual_review_count` = 45; the variants behave as `docs/25` §4.2 (`no_date_policy` 59, `no_label_lookup` 73, `design_gap`, `no_sponsor_signoff`; H-249, H-250) | H-236 | 5 / 7 |
| 100 | **C_massive at scale:** XP-301 runs end to end with every figure of `docs/10` §0.3 reproduced; T5 = 37, resolved as 35 placed in `UNS` (P-026) + 2 `CORRECT` (H-250); `DEST_REJECTED` 6 and `HELD` 23 with the `reject` inject, all loaded by `run_3`; the `ETHOTH` design change applied; both lineage closures computed (H-251); time per gate, peak memory and package size are measured and reported against §5; the run is the PQ evidence of the validation package (§8) | H-236, H-235 | 7 |
| 101 | **Portfolio rehearsal:** a full rehearsal with several studies in parallel measures throughput, lead time per stage, exception rate and human time per study, and the portfolio report shows them against the targets of §5.1 | H-235 | 11 |

### 4.5 Tests added by the design correction (H-249)

No source information is lost, and no item is added without proof (`docs/23` §3.3–§3.6). Tests 102–109.

| # | Test | Origin | Phase |
| --- | --- | --- | --- |
| 102 | **Triage:** for B_poor's `EMPTY`, `REDUNDANT`, `TECHNICAL` and `CLINICAL` columns (`docs/25` §4.1) the triage gives exactly the expected class over 100 % of rows; one counter-example row added to the `REDUNDANT` column makes it `CLINICAL`; a column on the source profile's technical list but holding clinical values is not `TECHNICAL` unless it is on the list; reclassifying a `CLINICAL` column to `REDUNDANT` or `TECHNICAL` by hand is refused, towards `CLINICAL` it is accepted; `ACCEPT` or `MARK_DROPPED` on a `CLINICAL` column is refused by the host | H-249 | 3 |
| 103 | **Exhaustive search evidence:** for every `CLINICAL` column the search scores every item of every form of the design (not only mapped forms), tries every closed transformation in the dry run, and records the five closest items with a rejection reason from the closed list; a column that a transformation can carry into an existing item yields a claimed pair, never a proposal | H-249 | 3 |
| 104 | **Proposal content:** a `crucible.design_change.v1` is one per source dataset; names follow the design convention and CDASH and pass the collision check against every existing name; type, length and precision match the observed values; a codelist only for a closed set, with the CDISC CT code when one matches; `required = false`; no rules; a whole dataset with no form gives `kind = new_form` (A_control `QS`); duplicates are merged; the file validates against `docs/20` §11.7 | H-249 | 3 |
| 105 | **Segregation and review:** the identity that submitted the proposal is refused `design_change.review` (`CAPABILITY_DENIED`); each review needs re-authentication and covers one item; there is no batch method and the change never enters a green-lane session; a rejection without a destination is refused; `design_change.export` is refused until every item is decided and the sponsor's external sign-off is attached; sign-off 1 is refused while a change is pending | H-249 | 3 |
| 106 | **Exact additions after apply:** `vaultsim apply-design-change` publishes the new casebook version; `design_change.verify` returns `EXACT` and re-baselines; a design with one extra item, one missing item, one altered property or one removed existing item each gives `MISMATCH`, no re-baseline and the study `BLOCKED`; `vaultsim` itself refuses a change that removes or alters an existing item; after the re-baseline the column is mapped to its new item and carried, and the readback finds its values (C_massive `ETHOTH`, A_control `QS`, B_poor) | H-249 | 5 |
| 107 | **`DESIGN_GAP_TOO_LARGE`:** B_poor's design-gap variant proposes more than `max_new_items_per_study` (default 10) items; the study is `BLOCKED` with `DESIGN_GAP_TOO_LARGE`, `design_change.propose` is refused, and the dashboard shows the exception; raising the setting is a recorded `CONFIG_CHANGED` | H-249 | 3 |
| 108 | **Sign-off 2 blocking and source outcomes:** with a `NEW_ITEM` not applied, or a `SPONSOR_DECLINED` waiting for the sponsor's sign-off, `approve.gate4` is refused (code 2); the source outcome invariant of `docs/04` §7.1 balances for every set; every `NO_INFORMATION` and `SPONSOR_DECLINED` column has exactly one register entry with its proof or sign-off reference; `verifier-py` re-runs the triage proofs independently | H-249 | 7 |
| 109 | **`design_change_spec` delivery:** the exported specification (human-readable and `crucible.design_change.v1`) lists exactly the approved items with their properties and evidence references, carries no cell values, and its hash is bound by the close act (`design_changes`); `design_sink_internal` passes the same conformance suite against a stub | H-249 | 7 |

### 4.6 Tests added for rows without loss, lineage closures, the resident vault and delivery (H-250–H-253)

Tests 110–118. Test sets and catalogue rows as in `docs/25` §10.

| # | Test | Origin | Phase |
| --- | --- | --- | --- |
| 110 | **Row outcomes and `SKIP`:** every source row of every set ends `LOADED`, `NO_INFORMATION` or `SPONSOR_DECLINED` (`docs/03` §2.5) and the row outcome invariant of `docs/04` §7.1 balances; `SKIP` of a row that is not an `EMPTY` row, an exact `DUPLICATE_ROW` of a loaded row or a `TECHNICAL` row of the source profile's list is refused (`review-rows` and `intervene`); B_poor `BP-05` rows are skipped with their proof and each has a register entry | H-250 | 4 |
| 111 | **`assign_unscheduled`:** B_poor `BP-08` (2 rows) and `BP-10` (4 visits whose 76 children follow them) and C_massive's 35 `LBLOC` orphans (P-026) are placed in the unscheduled event group `UNS` with deterministic `event_group_seq` across two runs and different `threads`; the original visit is kept in the RAW shadow and in the archive; with a design that has no unscheduled event group the operation does not compile and the study takes the design change path (H-249) | H-250 | 4 |
| 112 | **No row left behind at sign-off 2 and close:** `approve.gate4` is refused while any row is quarantined (B_poor `BP-11` before its release) and the close act is refused while any row is quarantined; `accept-unloaded` is refused without the sponsor's attached sign-off and, with it, the rows are `SPONSOR_DECLINED` with a register entry (B_poor `BP-06`, `BP-31` held rows); XP-301's 6 `VS` + 23 `LB` are loaded by `run_3` and the act's `row_outcomes` show 0 quarantined | H-250 | 7 |
| 113 | **B ↔ A one-to-one closure:** over 100 % of cells of A_control, B_poor and C_massive the engine and `verifier-py` give the same `lineage_root_ab`, with 0 unexplained cells; one altered B cell, one B cell without lineage, one A cell consumed by nothing and without an outcome, and one wrong rule reference are each detected and block sign-off 2; `APPROVAL_SIGNED` of sign-off 2 carries the root (Phase 5 with the 3 ops of `verifier-py`; all ops in Phase 6) | H-251 | 5 / 6 |
| 114 | **A → B → V end-to-end closure:** after the readback, for every cell of A the expected value equals the value read from V at its structural key, and every value CRUCIBLE wrote traces back to A; the `mutate` variant of `vaultsim` blocks the close; a classified `RULE_EFFECT` passes, an unclassified one does not; pre-existing casebooks are listed, never compared; the close act does not compile without `lineage_root_abv`; C_massive runs both closures within the SLO of §5 | H-251 | 5 / 7 |
| 115 | **Resident vault, non-regression:** the harness copies `vault.db` to `work/resident.db` and migrates A_control, then B_poor, then C_massive, each through its full lifecycle; after each step the per-casebook snapshot (`vaultsim snapshot`) shows every casebook not written by the step unchanged (the 20 pre-existing ones, earlier migrations' casebooks and the `BP-31` collision casebooks) and the state equals `RESIDENT_EXPECTED.json`; a change injected into one casebook not written by the step fails it. Steps 1–2 in Phase 5, all three to the close act in Phase 11 | H-253 | 5 / 11 |
| 116 | **Resident design and sites:** A_control's sites are registered with `vaultsim add-sites` before its load, and a load before that is refused; the design changes applied in one step (A_control `QS`, B_poor `SC`, `AECONTRT`, `MMOL_L`) are the resident design of the next (casebook versions 2, 3, 4), the next step's base `contract_hash` equals the previous step's post-change hash, and its mapping runs against that version | H-253 | 5 |
| 117 | **Standalone and resident modes agree:** each set run alone on a fresh copy of `vault.db` gives the standalone outcomes of its `EXPECTED.json`; the resident run gives the resident outcomes; the two differ only where `EXPECTED.json` declares it (casebook version, design changes already present) | H-253 | 0.5 / 5 |
| 118 | **Delivery package:** the folder of §2.5 has every listed content; one command on a clean machine rebuilds from source with byte-identical signed binaries, regenerates the four test sets equal to their `MANIFEST.json`, and re-verifies their evidence with `verifier-py` with equal roots; the plan documents are absent or in an appendix marked "design history" | H-252 | 12 |

---

## 5. SLOs (targets at 10⁹ cells)

| Gate | SLO | Max memory |
| --- | --- | --- |
| GATE 1 | ≤ 120 min: read into sorted runs ≤ 60 min + k-way merge ≤ 60 min (H-126) | ≤ 8 GB |
| GATE 2 (profile already done) | ≤ 30 min | ≤ 8 GB |
| GATE 3 | ≤ 90 min | ≤ 2 GiB per worker (`worker_mem_bytes`, H-211) |
| GATE 3.2 | ≤ 2 × GATE 3 | ≤ 2 GiB per worker (H-211) |
| GATE 4 | ≤ 45 min | ≤ 8 GB |
| GATE 4.5 | Measured in the rehearsal | — |
| GATE 5 / 5.5 | **Set by the destination** (rate limits). Measured in the rehearsal and projected: `t ≈ records / (batches_per_min × records_per_batch)` | ≤ 2 GB (broker) |
| Lineage closures (H-251): B ↔ A (`docs/04` §4.9) and A → B → V (`docs/04` §5.13), each | ≤ GATE 4 (≤ 45 min) per closure for the engine; `verifier-py` ≤ 3 × the engine. Streaming merge-joins by key, 100 % of cells, never sampled | ≤ 8 GB (engine); ≤ 8 GB (`verifier-py`) |

> **GATE 1 re-estimated (H-126).** The previous version asked for ≤ 60 min for "one pass". With ordering by
> total key there is no single pass: one has to **read A and write sorted runs** (encrypted, in `tmp\`) and
> then **merge them**, writing extract, index and profile. That is roughly twice the I/O of the extract. If
> the source engine already delivers sorted data and the order check passes, the first phase reduces to the
> read. **Disk:** GATE 0 and GATE 1 check that at least the estimated size of the runs plus the final
> extract is free; if not, `DISK_FULL` before starting, not halfway.

- **`crucible bench --profile scale`** emits time per gate, peak RSS, I/O, CPU and p95 per tranche.
- **XP-301 scale (H-236).** C_massive (≈ 1.28 M source rows, ≈ 8 M item values, `docs/25` §5) is the
  realistic-size workload: test 100 measures every gate on it and reports the figures with the SLOs above,
  which stay defined at 10⁹ cells.
- **A missed SLO is a finding** (`reason_code = SLO_VIOLATION`).
- **Hard memory budget:** admission control, counting file bytes (H-200); a work item that exceeds the budget
  fails cleanly with `WORKER_OOM` and its work is re-queued with half the batch (`docs/01` §7.2). (The
  per-worker Job Object limit was removed with worker processes, H-210c.)

### 5.1 Portfolio and human-time targets (H-235)

Targets, **measured, not promised**. Each is a figure of the portfolio report (`docs/24` §9), measured in
the full rehearsal (test 101) and on real studies; a miss is a finding (`SLO_VIOLATION`), not a design change.

| Target | Value | How it is measured |
| --- | --- | --- |
| Human time per **standard study** from a **mature template** | ≤ **1 working day**, excluding time spent waiting for external sign-offs | Sum of the time between opening and closing each human task of the study (decisions, reviews, sign-offs), from the event chain |
| Parallel studies | **Limited by host capacity**; no fixed number is promised | The capacity scheduler's admissions in the full rehearsal (test 101), reported with the host's CPU, memory and disk |
| Throughput | Reported, no target before the first rehearsal | Studies reaching `RECONCILED` per week |
| Lead time per stage | Reported per study-state transition | Time between `STUDY_STATE_CHANGED` events |
| Exception rate | Reported | Exceptions raised per study and per 10⁶ item values |

> **Honesty:** closing an SLO "by design" does not mean the number will be good. It means that **the design
> does not depend on it being good**, and that there is a harness that measures it. The figure is a fact of
> the rehearsal, not an unknown of the plan.

---

## 6. Over-engineering risk (declared)

| Risk | Mitigation |
| --- | --- |
| The plan is heavier than the idea | Small MVP (closes in **Phase 5**) and cut down (§1.1); nothing is implemented before the chain works. Round 4 removed scope instead of deferring it: worker processes, SPC and the statistical discriminator, the separate amendment signature (H-210) |
| Too many components | 8 crates with contract modules; they are split when compilation hurts |
| No short entry point for the implementer | The per-phase reading map (§2.4, H-252). Vendor reviewers get the delivery package of Phase 12 (§2.5), not the plan |
| Vendor formats guessed from partial public documentation | One replaceable module per unknown, fail closed, assumptions listed in every report, vendor verification list (`docs/23` §12.1, H-245) |
| The simulator mistaken for the real target | Fidelity matrix, `target_kind` label and banner, vendor conformance kit (`docs/25` §2.10, H-246) |
| MVP sign-off mistaken for a regulated e-signature | Part 11 / Annex 11 reading and the external sign-off path, enforced by `required_external_signoffs` (`docs/14` §1.3.1, H-247) |
| Too many tests | Numbered tests 1–118 (one removed, H-210e; 78–101 added by round 5, §4.4; 102–109 by H-249, §4.5; 110–118 by H-250–H-253, §4.6), each with its phase, none written before its code |
| Too many definitions | Concentrated in `docs/02`, `docs/03`, `docs/20`, `docs/21` and `docs/22`; all are needed for two implementations to agree |

**The rule:** if a decision does not change what is written in Phases 0–5, **it is not decided now**.

---

## 7. Before starting to code

### 7.1 Blocking

- [x] The contract documents written: `docs/02` (canonicalization), `docs/03` (taxonomy), `docs/04`
  (protocol), `docs/05` (contract and sink), `docs/20` (schemas), `docs/21` (operations), `docs/22`
  (projects and runs), `docs/13` §2–5 (rulepack format) and `docs/14` §1 (CLI).
- [x] Plan audit applied (`docs/19`, four rounds).
- [ ] `docs/02-canonicalization.md` reviewed and approved (it is the base of everything).
- [ ] Local `git init`, G10 hooks and first scaffolding commit.
- [ ] Code-signing certificate, or recorded decision to start with `dev_unsigned` (§2.1).

### 7.2 Recommended

- [ ] Veeva spike against a sandbox in Phase 1 (or an explicit decision to build the mock).
- [ ] SSPI re-authentication spike over the named pipe in Phase 0 (I15, `docs/17`, H-198).
- [ ] Confirm the open decisions of `docs/17`. ~~I13 is the only one without a default value; the client's
  Vault application must be confirmed before Phase 5 (H-219).~~ *I13 is closed by H-222: the target is Vault
  EDC casebook data. The round-5 items I16–I21 have defaults and are closed by the spike (§3, Part A).*
- [ ] Owner confirms the licence reading for A_control (CDISC pilot data used unmodified, not redistributed;
  `docs/25` §3.1, §9).

### 7.3 None of this blocks

The concrete values of `batch_rows`, `n_workers` and queue sizes are calibrated with `bench --smoke`.
The per-study rulepack content is written with the draft (`docs/13`).

---

## 8. Validation package (H-202)

Computer-system validation needs deliverables, not only passing tests. `crucible evidence export --profile
validation` (CLI in `docs/14` §1) assembles them from evidence that already exists:

| Deliverable | Content | Source |
| --- | --- | --- |
| **IQ** (installation qualification) | Installer manifest, firewall rule dump, GATE 0 output | Phase 7 installer; GATE 0 (`docs/04`) |
| **OQ** (operational qualification) | The tests of §4, each traced to the requirements it covers | §4; `docs/16` §7 |
| **PQ** (performance qualification) | Full rehearsal on production-like data (`k = 1`, H-185), with measured records per hour | GATE 4.5 |
| **Traceability matrix** | URS → FS → test: each requirement `REQ-<area>-<n>` → the normative section that specifies it → the tests that prove it | `docs/16` §7 |
| **Migration plan and report templates** | Templates filled from the project, the runs and the close act | `docs/22` |

QA and the clinical data owner are **not** tool roles. Their sign-offs are attached as `external_signoffs[]`
(reference, role, hash of the attached document; event `EXTERNAL_SIGNOFF_ATTACHED`, capability
`ATTACH_SIGNOFF`) to the sign-off 2 evidence and to the close act (`docs/22` §6, `docs/20` §3.6). Test 77
checks the package.
