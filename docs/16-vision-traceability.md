# 16 — Traceability to the original vision

> This document exists because the plan went through several audit rounds (full register in `docs/19`). The
> real risk is not that the plan is bad: it is that **it has drifted from the original brief**. Here it is
> compared, requirement by requirement, with what was asked at the start, separating what **is met**, what
> **you authorized to change**, and what **I deviated for the worse** (with its remedy).
>
> Quotations of the original brief and of the owner's later instructions are translated from the original
> Spanish brief.

---

## 1. Literal compliance with the original brief

| Requirement of the brief | Status | Where |
| --- | --- | --- |
| Index **all** of A, column by row, including null/error/blank | ✅ and stronger | Lossless RAW layer + `raw_kind` with 9 classes: NULL, empty, whitespace, text, number, date, boolean, binary, error (`docs/02`, `docs/03`) |
| Every datum identifiable in the RAW | ✅ | A1 address (for example `LBLOC!K1207` in XP-301) + `keymap` by natural key (`docs/02`) |
| GATE 2 **never by name, always by context** | ✅ | Name weight = **0**; the name is only **shown** as a hint (`docs/04` §2.5–2.6) |
| GATE 2 reads "columns and **background data of the vault**" | ✅ (corrected) | Read-only sample of V in the destination profile (`docs/04` §2.1) |
| Automatic preselection + manual change | ✅ | Jonker–Volgenant assignment with a canonical solution (`docs/04` §2.6) + auto-approval + overrides |
| Split, concat, format change | ✅ | Atomic decomposition + closed vocabulary of 17 operations (`docs/04` §2.11) |
| **Do NOT open new columns in V** | ✅ and structural, **refined by the owner (H-249)** | The plan **does not compile** if it references a field that does not exist in the contract. For Vault EDC the contract is the study design: CRUCIBLE never adds a form, item, codelist value or unit silently or by itself (H-226). The owner later fixed the balance: **no source information may be lost, and no item may be added without proof** (D16). A new item exists only as a design change proposed with evidence (exhaustive search, triage), approved one item at a time by a Supervisor and the sponsor, applied by the study designer through a design sink and verified (`docs/23` §3.3–§3.6) |
| **No loss of original data** (owner requirement, H-249) | ✅ and structural | Every source column, dataset and codelist value has exactly one outcome: `MAPPED`, `NO_INFORMATION` (proven on 100 % of rows: `EMPTY`, `REDUNDANT`, `TECHNICAL`), `NEW_ITEM` (design change applied, then carried) or `SPONSOR_DECLINED` (sponsor's signed decision only); no CRUCIBLE role can drop clinical data; sign-off 2 is blocked while a `NEW_ITEM` is unapplied (`docs/03` §2.3; `docs/04` §2.17.5, §4.5.1, §7.1; tests 102–109) |
| **No loss of original data: rows** (owner requirement, H-250) | ✅ and structural | Every source row ends `LOADED`, `NO_INFORMATION` (proven: empty row, exact duplicate, technical row) or `SPONSOR_DECLINED` (sponsor's signed decision only); `SKIP` only for `NO_INFORMATION` rows; a row whose event is missing goes to the design's unscheduled event group (`assign_unscheduled`); quarantine is empty at sign-off 2 and close; `ACCEPT_UNLOADED` needs the sponsor's sign-off (`docs/03` §2.5; `docs/21` §0.7; `docs/04` §4.5.1, §7.1; `docs/22` §6.2; tests 110–112) |
| **Every datum of A reaches V, every value of V comes from A** (owner requirement, H-251) | ✅ and structural | Two cell-level closures on 100 % of cells, computed by the engine and by `verifier-py`: B ↔ A before the load (`lineage_root_ab`, signed at sign-off 2) and A → B → V after the readback (`lineage_root_abv`, required by the close act) (`docs/04` §4.9, §5.13; `docs/20` §11.8; tests 113–114) |
| Transformation in scalable blocks | ✅ | D4 + tranches (`docs/06`) |
| B→A lineage and "not one bit" | ✅ and stronger | Shadow columns `__src_*` + digests + **bidirectional** coverage |
| Flag per line on an incongruity | ✅ | Defect register indexed by cell (`docs/07`) |
| Repeated failure per column ≠ data → regenerate block | ✅ (changed in round 4) | Defect patterns `(column, reason_code, shape signature)`, the hard level-1 hash check and the three-way decision (`docs/04` §3.2.5). The statistical 3-test discriminator was removed from scope: it never decided anything (H-210e) |
| GATE 3.2: second auditor "with the 3 databases" | ✅ (clarified) | A and B in full; V through contract and sample (`docs/08` §2) |
| Mechanical **and manual** approval in GATE 4 | ✅ | Signed report + sign-off 2 |
| GATE 4: "compare B with V" | ✅ (corrected) | Against the contract **and** against the records that already exist in V (`docs/04` §4.6) |
| Complete mapping A→B→V | ✅ | Lineage chain `docs/02` §B |
| GATE 5 in blocks, without saturating | ✅ | Token bucket + topological order; the broker reads Vault's burst-limit headers and backs off (H-208) |
| GATE 5 "only when B has been fully completed" | ✅ | GATE 5 requires every block sealed (`docs/04` GATE 5) |
| GATE 5 "with the possibility of overwriting if the load was done wrong" | ✅ (corrected) | Corrective reload with a stable idempotency key (`docs/04` §5.8); records that business users edited in V since the load are held (`DEST_MODIFIED_SINCE_LOAD`, H-188) |
| Deterministic, no AI | ✅ | 0 AI, 0 ML, 0 decision trees |
| "Rust and/or C++" | ✅ | **Rust only** + MSVC: a single language reduces the audit surface and avoids mixing two memory models; C++ brings nothing that is missing (`docs/14` §9) |
| Local Git, **not pushed yet**; GitHub in the future | ✅ (corrected) | No remote until an explicit decision, with anti-data hooks (`docs/14` §3) |
| UI "clean and functional", "PowerQuery-like" | ✅ | Tauri 2 + step editor (`docs/10`) |
| Clean, auditable code, optimizable per gate | ✅ | 8 crates with contracts, 101 numbered tests (one removed by H-210e; 78–101 added by round 5; `docs/15` §4, H-211) |

---

## 2. Deviations **you authorized later** (not my invention)

| Original brief | Change | Your later instruction |
| --- | --- | --- |
| "**semi-manual** processes" | Move to **automatic with 2 sign-offs** | *"Minimal human intervention is required and desired"* |
| "**two** human **auditors** line by line, blind" | Blind **programmatic auditors** | *"the auditors have to be programs"* |
| "migrate (…) to the **vault**" | Agnostic core; Veeva = adapter | *"the program is fully all-terrain and agnostic"* |

> **Origin (H-90).** The previous table had a fourth row, "compare B with V before loading → pre-load
> against contract; post-load against content", which contradicted D-8: GATE 4 already compares B with the
> records that exist in V (`docs/04` §4.6). It is no longer a deviation; it is in §1 as met.

---

## 3. **My** deviations, for the worse — with remedy

You did not ask for these. I introduced them and I close them.

| # | Deviation | Why it is worse | Remedy |
| --- | --- | --- | --- |
| **D-1** | **"Intervene in any part of the process"** was reduced to a *read-only board* + 2 sign-offs | The brief asked to be able to intervene at **any** point. A board that cannot be touched does not meet that | **Intervention mode** (`docs/11`): any tranche, block or cell can be forced into a state with a reason, an actor and an audit event. The board stays read-only **by default**, but the power exists and is auditable |
| **D-2** | **B stopped being a "DB"**: it is immutable Parquet files + manifests | The brief says "DB B put in the same format as the vault". An auditor may expect to **open B with a SQL client** and cannot | **Materializable B** (`docs/12`): `crucible materialize --as sqlite` projects B into a queryable, read-only database, without changing the canonical artifacts |
| **D-3** | **"Quite a few independent components"** → **6 crates** | The brief valued component independence | `docs/01`: independence as a **contract, not a folder**; 8 crates with contract modules and separate processes, with an invariant checkable in CI (`crucible-audit` does not depend on `crucible-pipeline`) |
| **D-4** | **Not "PowerQuery-like"**: there was no visual step editor with live preview | It is the biggest UX difference from your reference. PowerQuery = see table, add step, see result | **Step editor in GATE 2** (`docs/10` §7): per column, a list of operations + a 20-row preview **on the right**, updated when a step is added and viewable **after each step**, with the step that failed, the impact of the change and undo |
| **D-5** | **"Plug in study DBs quickly"** → requires writing rulepack content per study | Real friction against the plug-and-go vision | **Automatic rulepack draft** (`docs/13`): `crucible rulepack draft` generates a draft from the profiling; the human reviews it. It is not zero-config, but it takes minutes, not days |
| **D-6** | **"The idea is simple"** → 89 corrections, 19 definitions, 35 tests | The plan is now much heavier than the initial idea | The **MVP stays small** (1 object, 2 blocks). The weight is on paper, not in the first milestone. Risk declared and mitigated with the MVP checkpoint in Phase 5 (`docs/15` §1 and §6) |

---

## 3b. Deviations found in the audit (`docs/19`)

The audit compared the plan with the literal brief and found five points where the plan had drifted
without declaring it:

| # | Brief | The plan said | Remedy |
| --- | --- | --- | --- |
| **D-7** | GATE 2 reads "the background data of the vault" | Data of V only in GATE 5 | Read-only sample of V in GATE 2 (`docs/04` §2.1) |
| **D-8** | GATE 4 "compares B with V" | Only against the contract | Comparison with existing records (`docs/04` §4.6) |
| **D-9** | GATE 5 "with the possibility of overwriting" | No procedure | Corrective reload (`docs/04` §5.8) |
| **D-10** | GitHub "later on" | "No remote, ever" | No remote until decided (`docs/14` §3) |
| **D-11** | Auditor 2 "with the 3 databases" | A + plan + B | Declared how V takes part (`docs/08` §2) |

## 3c. What the third round changes in the experience (`docs/19` §6)

The brief asked for **minimal human intervention** and, at the same time, the ability to **intervene at any
point**. The audit found that the plan met both on paper, but not in the experience:

| Brief | What happened | Now |
| --- | --- | --- |
| Minimal intervention | Every policy decided in GATE 3 required its own sign-off 1 of the diff (about 120 signatures per run) and there was no screen to sign it: the run had no way out | **Amendment**: the decisions are grouped in the "Pending amendment" tray and only the pattern's tranches are re-queued (H-102, `docs/10`). Since round 4 the amendment has **no separate signature**: `amend apply` is mechanical and sign-off 2 shows it item by item; a full sign-off 1 stays for mapping and operation changes (H-210b) |
| Minimal intervention | T5 rows were rejected automatically, without anyone looking at them; reviewing them one by one does not scale | **Batch decision**: the row stays `pending_decision` and is decided in the Pending row review screen, N rows with a single `ROWS_REVIEWED` event; sign-off 2 is not signed with pending rows (H-100) |
| Minimal intervention | Nobody knew what was theirs to do or since when the run was waiting | **My work** per role, notifications with a target role and "waiting for X since…" (H-152, H-171) |
| Intervene at any point | One could only move forward or force; there was no way to **undo** a process decision | **Rollback actions**: withdraw a sign-off, abandon a run, cancel a job and re-extract, each with its capability and its event (H-106, H-166, `docs/22` §4 and §7) |
| Intervene at any point | An intervention after sign-off 1 invalidated it and forced a full re-sign | It does not invalidate it: it is reported at sign-off 2 (H-100); the screen says who will have to sign (H-164) |
| Auditable by third parties | One could not go from a record of V to its origin nor see a sign-off as it was signed | **Inspection mode**: V → B → A view and sign-off rebuilt from its hashes (H-170) |

## 4. What was kept, what was strengthened, what drifted

| Dimension | Result |
| --- | --- |
| **Kept** | The five gates, their order and their purpose. The three databases A/B/V. "Never by name". "Do not open columns". Determinism. No AI. Rust. Local Git, not pushed |
| **Strengthened** | Indexing (9 `raw_kind` classes), lineage (bidirectional coverage), detection of systematic errors (defect patterns and hard hash checks; the statistical 3-test discriminator was removed, H-210e), auditability (chains + signatures), GATE 2 quality threshold (the tens) |
| **Drifted for the worse and being corrected** | Intervention at any point (D-1), B as a queryable database (D-2), PowerQuery experience (D-4), quick plug-in (D-5), component granularity (D-3), plan weight (D-6), and D-7 to D-11 (§3b) |
| **Drifted for the better** | The programmatic auditors verify **100 %** of the cells, which was impossible with humans (~317 person-years at 10⁹ cells) |
| **Open risk** | **D-6: over-engineering.** It is the only risk that is not closed with documentation; it is closed by measuring at the MVP checkpoint (Phase 5, `docs/15`) |

---

## 5. What the brief asked for and this plan does **not** do (declared)

| Does not do | Why |
| --- | --- |
| Generate the destination schema | The destination (Veeva) already exists and is not touched. If the destination does not have the field, the plan does not compile. For Vault EDC the study design is built in the vendor's study designer; CRUCIBLE never changes it by itself (H-226) and only proposes, with proof, the items clinical data needs (H-249) |
| Decide clinically which datum is valid | It is not a medical tool. It applies ranges that the human declares (`docs/13` §5) |
| Learn from previous runs | That would be AI. The knowledge lives in the rulepack, versioned and reviewed |
| Guarantee that the datum in A is true | It guarantees that **what is in A reaches V intact or it is justified why not**. It does not validate the source |
| Work as an online service | It is a local migration tool, not a scheduled ETL |

---

## 6. Note on data realism

The user decided: **everything synthetic, but with the real realism of a study.**

> **Round 5 (H-236, H-237).** The data of the tests are now the **four test sets of `docs/25`**: V_vault
> (the target study design and a test vault), A_control (built from the open CDISC pilot study, used
> unmodified as input and attributed), B_poor (catalogued defects) and C_massive (study XP-301). The
> generic generator below stays for engine tests. Test sets contain no PHI and live under `testdata/`;
> large files are regenerated from a fixed seed. "Everything synthetic" now reads "synthetic **or open**".

| Aspect | How it is met |
| --- | --- |
| Structure of A | Real shapes of a study: a legacy-EDC export (XPT + ODM 1.3.2 with audit trail, queries, attributes) of demographics, visits, vital signs, central and local labs, adverse events and medications (`docs/25`; `docs/15` §2, Phase 0.5) |
| Dirt | Two variants: `clean` and `dirty`. The `dirty` one includes date ambiguity, mixed sentinels, orphans, broken encoding, inconsistent units |
| Temporal drift | 15–30 years of data with **encoding drift** (a code that changes meaning halfway through the study) |
| Ground truth | The generator knows the correct result and emits it, so the auditors can be **measured** against it |
| Scale | Three profiles: `smoke`, `realistic` (10⁷), `scale` (10⁹) |
| Against the destination | V_vault's design and the `vaultsim` test double (`docs/25` §2.9) for the MVP; the Vault EDC sinks against the spike fixtures and a sandbox when available |

Everything is labelled **synthetic** in every report. No real patient data enters this project during
development.

---

## 7. Requirement IDs and URS → FS → test traceability (H-202)

Each requirement has an ID `REQ-<area>-<n>`. The **URS** column is the user requirement (from the brief and
the owner's later instructions, §1–§3); **FS** is the normative section that specifies it; **Tests** are the
tests of `docs/15` §4 that prove it. This table is the traceability matrix of the validation package
(`docs/15` §8); the OQ cites these IDs. Areas: `IDX` indexing, `MAP` mapping, `TRF` transformation, `AUD`
auditors, `REC` reconciliation, `LOAD` load, `HUM` human control, `ENG` engineering, `UI` interface, `OPS`
operation, `VEEVA` fit with the Veeva workflow (§8), `EDC` the Vault EDC target, `PORT` the portfolio
(migration factory) and `DATA` the test sets (§9, round 5).

| ID | URS | FS | Tests |
| --- | --- | --- | --- |
| REQ-IDX-1 | Index all of A, column by row, including null, error and blank | `docs/02` Part A; `docs/03` §2.1; `docs/04` GATE 1 | 5, 26, 36, 38, 39 |
| REQ-IDX-2 | Every datum identifiable (address and natural key) | `docs/02` | 32, 33, 34, 35 |
| REQ-IDX-3 | Evidence of A does not depend on the rules (D15) | `docs/02` §A | 37 |
| REQ-MAP-1 | Map by context, never by name | `docs/04` §2.5–2.6 | 11, 31 |
| REQ-MAP-2 | GATE 2 reads the background data of the vault | `docs/04` §2.1 | 44 |
| REQ-MAP-3 | Automatic preselection with manual change | `docs/04` §2.6 | 31, 46 |
| REQ-MAP-4 | Never open new columns in V | `docs/05`; `docs/04` GATE 2 §2.8 (compile check); `docs/23` §3.3 | 79 (added by round 5) |
| REQ-TRF-1 | Split, concat and format change with a closed vocabulary | `docs/04` §2.11; `docs/21` | 36, 49, 50, 51, 62, 63 |
| REQ-TRF-2 | Transformation in scalable blocks | `docs/06`; `docs/04` §3.2 | 6, 18, 28 |
| REQ-TRF-3 | B→A lineage; not one bit lost | `docs/02` §B; `docs/04` §7 | 3, 4, 41 |
| REQ-TRF-4 | Flag per line on an incongruity | `docs/07`; `docs/03` | 53, 72 |
| REQ-TRF-5 | A repeated failure per column is a rule, not data: regenerate | `docs/04` §3.2.5 | 14, 21, 47 |
| REQ-AUD-1 | Two blind auditors, implemented as programs | `docs/08` | 7, 9, 20, 21 |
| REQ-AUD-2 | The second auditor works "with the 3 databases" | `docs/08` §2 | 7, 44 |
| REQ-REC-1 | Mechanical and manual approval before the load | `docs/04` GATE 4/4.5 | 15, 16, 53 |
| REQ-REC-2 | GATE 4 compares B with V | `docs/04` §4.6 | 23, 44 |
| REQ-REC-3 | Complete mapping A→B→V | `docs/02` §B | 34 |
| REQ-LOAD-1 | Load in blocks without saturating the destination | `docs/04` GATE 5; `docs/09` | 24, 27, 28 |
| REQ-LOAD-2 | Load only when B is complete | `docs/04` GATE 5 | 22 |
| REQ-LOAD-3 | Overwrite if the load was done wrong | `docs/04` §5.8 | 45, 71 |
| REQ-LOAD-4 | Every written record accounted for after the load | `docs/04` GATE 5.5; `docs/22` §3 | 56, 73 |
| REQ-HUM-1 | Minimal human intervention: two sign-offs | `docs/04`; `docs/10` | 10, 46, 53, 54 |
| REQ-HUM-2 | Intervene at any point | `docs/11` | 46 |
| REQ-HUM-3 | Segregation of duties, capabilities and re-authentication | `docs/03` §12; `docs/14` §1.3 | 15, 58, 74, 75 |
| REQ-ENG-1 | Deterministic, no AI | `docs/00` D2; `docs/14` §9 | 1, 2, 19 |
| REQ-ENG-2 | Rust | `docs/14` §9 | 1 |
| REQ-ENG-3 | Local Git, not pushed; no data committed | `docs/14` §3 | No dedicated test yet (G10 hooks, Phase 0) |
| REQ-ENG-4 | Nothing leaves the machine except through the broker; no PHI in logs | `docs/01` §6.3; `docs/14` §7 | 17, 42, 43, 59 |
| REQ-ENG-5 | Clean, auditable code with independent components | `docs/01` §2 | 1 (crate-graph check in `cargo xtask ci`, `docs/15` §2.2) |
| REQ-UI-1 | Clean, functional, PowerQuery-like UI | `docs/10` | 48, 60 |
| REQ-UI-2 | B queryable as a SQL database (D-2) | `docs/12` | Phase 10 (SQLCipher test, H-211); no numbered test yet |
| REQ-OPS-1 | Project close, retention and purge | `docs/22` §6; `docs/14` §4.1 | 30, 57 |
| REQ-OPS-2 | Backup, restore and machine move | `docs/14` §12 | 65, 66, 67 |
| REQ-OPS-3 | Key escrow and KEK loss | `docs/14` §4.3 | 41, 64 |
| REQ-OPS-4 | Re-extraction of A | `docs/22` §4 | 55 |
| REQ-OPS-5 | No byte of A is read before the egress check | `docs/04` GATE 0 | 68 |
| REQ-OPS-6 | Validation deliverables (IQ/OQ/PQ, traceability) | `docs/15` §8 | 77 |
| REQ-OPS-7 | The vendor receives a delivery package written from the implemented and tested system, rebuildable and re-verifiable with one command; the plan is not the deliverable (H-252) | `docs/15` §2.5 (Phase 12) | 118 |

---

## 8. Fit with the Veeva migration workflow (round 4)

The fourth round compared the plan with the practice Veeva documents for migrations (`docs/19` §11.4;
<https://limited.veevavault.dev/migrations/references/migration-best-practices/>). This is a requirement
the brief did not state, but a real migration to Vault has to meet it.

| ID | Veeva practice | CRUCIBLE | FS | Tests |
| --- | --- | --- | --- | --- |
| REQ-VEEVA-1 | Migrate most data early in batches, then a **delta run at cutover** | `run new --scope delta`: only `ADDED` and `CHANGED` keys are sent; `UNCHANGED` count as *not_resent* (H-186) | `docs/22` §4, §9 | 69 |
| REQ-VEEVA-2 | Freeze the legacy system before the final load | Declared `source_freeze_ref` and source fingerprint re-checked at GATE 5.1 (H-187) | `docs/04` GATE 5.1; `docs/22` §4 | 70 |
| REQ-VEEVA-3 | Dry runs in a sandbox built from prod | GATE 4.5 rehearsal, optional full rehearsal with measured throughput (H-185); test ledger reset after a sandbox refresh (H-220) | `docs/04` GATE 4.5; `docs/22` §3 | 16, 76 |
| REQ-VEEVA-4 | Cutover go/no-go; block other users during the load; avoid General Release week and the weekend after | Cutover runbook and screen, `GO_NO_GO_RECORDED` by Release after sign-off 2, calendar check; access control during the load declared by the destination owner, outside CRUCIBLE (H-189, H-203) | `docs/22` §9 | No dedicated test yet |
| REQ-VEEVA-5 | Dedicated migration user with the Record Migration permission | Migration mode is a declared, per-object plan choice approved at sign-off 1; `no_triggers` separate and off by default; permission checked at run-level GATE 0 and in the rehearsal (H-212) | `docs/09` §3.3; `docs/05` §1 | Phase 9 (spike fixtures) |
| REQ-VEEVA-6 | Load reference data and picklists first, under change control | Value-set extensions and reference data are applied by the destination owner; the contract diff is the engine's check (H-217) | `docs/09`; `docs/04` §2.14 | 52 |
| REQ-VEEVA-7 | Verify counts, field values and lookups with VQL after the load | GATE 5.5 readback at 100 %, `CONTAINS` batches, `readback_normalize` (H-208, H-216) | `docs/04` GATE 5.5; `docs/09` | 56, 73 |
| REQ-VEEVA-8 | Set a client ID and watch the rate limits on every call | `X-VaultAPI-ClientID`, burst-limit headers, `vaultId` check after `/auth` (H-208, H-215) | `docs/09`; `docs/14` §9 | Phase 9 (spike fixtures) |
| REQ-VEEVA-9 | Deleted object records cannot be recovered | `purge-dest` is irreversible; the ledger is the only record of what was deleted (H-218; the object-record facts now apply to `sink_vault_objects`, H-240) | `docs/09`; `docs/04` §5.8 | 56 |
| REQ-VEEVA-10 | Fix issues after go-live without losing business users' edits | Hypercare screen; corrective reload holds `DEST_MODIFIED_SINCE_LOAD` (H-188, H-209) | `docs/22` §6; `docs/03` §6.2 | 71 |

~~Declared out of scope in v1: migrating legacy audit history (H-218) and an EDC/CDMS casebook target (H-219)
(`docs/00` §4).~~ *Superseded in round 5:* **H-219 is superseded by H-222** — Vault EDC casebook data is the
primary target, and the `/vobjects` practice of this section applies to the secondary sink
`sink_vault_objects` (H-240). **H-218 is superseded by H-228** — the legacy audit trail is in scope as a
certified archive with join keys, not replayed into Vault. Both are traced in §9.

---

## 9. Round 5: Vault EDC target, migration factory and test sets

The owner's round-5 instruction (`docs/19` §12): CRUCIBLE is for the team that migrates **live clinical
studies from legacy EDC systems into Vault EDC casebooks**, a backlog of about 170 studies, with **one
operator running many migrations in parallel**, consistent quality and full evidence, **built from public
information only**. These requirements are not in the original brief; they are the owner's later
instructions (like those of §2), and they change what "migrate to the vault" means.

| Earlier plan | Change | Owner's round-5 instruction |
| --- | --- | --- |
| Target: Vault object records; EDC casebook out of scope (H-219) | **Vault EDC casebook data is the primary target** (H-222); `/vobjects` becomes `sink_vault_objects` (H-240) | Migrate legacy EDC studies into Vault EDC |
| Legacy audit trail out of scope (H-218) | **Certified archive with join keys** (H-228) | Regulators expect it (EMA 2023, FDA 2024) |
| One project at a time | **Portfolio** of studies under a capacity scheduler (H-232) | About 170 studies, one operator, several in parallel |
| Test data: a generic generator and an old clinical case | **Four test sets** in the repository (H-236, H-237); reference case XP-301 | The package must be handed over and validated by others |

### 9.1 Vault EDC target (`REQ-EDC-*`)

| ID | URS | FS | Tests |
| --- | --- | --- | --- |
| REQ-EDC-1 | Migrate legacy EDC study data into Vault EDC casebooks, keyed by the full casebook hierarchy | `docs/23` §2; `docs/04` §2.17.3 | 81, 84, 98 |
| REQ-EDC-2 | The study design is the contract and is never changed silently or by CRUCIBLE itself; a new form, item, codelist value or unit only through an approved, applied and verified design change (H-226, H-249) | `docs/23` §3; `docs/04` §2.17.1, §2.17.5 | 79, 104–107, 109 |
| REQ-EDC-18 | No source information is lost (D16, H-249): every source column, dataset and codelist value ends `MAPPED`, `NO_INFORMATION` with proof, `NEW_ITEM` applied, or `SPONSOR_DECLINED` by the sponsor's signed decision | `docs/23` §3.3, §3.5; `docs/03` §2.3–§2.4; `docs/04` §7.1 | 102, 103, 108 |
| REQ-EDC-19 | No source row is lost (D16 applied to rows, H-250): `SKIP` only for proven `NO_INFORMATION` rows, missing events placed in the unscheduled event group, no quarantine at sign-off 2 or close, unloaded rows only `SPONSOR_DECLINED` with the sponsor's sign-off | `docs/03` §2.5; `docs/21` §0.7; `docs/23` §2.3, §7.2; `docs/22` §6.2 | 110, 111, 112 |
| REQ-EDC-20 | One-to-one, cell-level proof that every datum of A reaches V and every value CRUCIBLE wrote to V comes from A, computed twice independently (H-251) | `docs/04` §4.9, §5.13; `docs/20` §11.8; `docs/23` §8 | 113, 114 |
| REQ-EDC-3 | Values in the target's public formats (codes, `UN` dates, `Z` instants, `HH:mm`, booleans, value + unit code) | `docs/23` §4 | 82 |
| REQ-EDC-4 | No partial hierarchy reaches the loader (it drops them silently) | `docs/23` §2.3; `docs/03` §5.2 | 81, 99 |
| REQ-EDC-5 | Read legacy exports: CDISC ODM 1.3.2, SAS datasets, CSV; per-system source profiles as configuration | `docs/04` §1.8; `docs/24` §4.2 | 80 |
| REQ-EDC-6 | Keep the existing load operation working: write a package in vaultsim's own format, written from public documentation and never validated against the real EDC Migrator | `docs/23` §5.1 | 84 |
| REQ-EDC-7 | Load small volumes and top-ups through the public Clinical Data API within its limits | `docs/23` §5.2, §10 | 90 |
| REQ-EDC-8 | Let an internal loader plug in without changing the engine | `docs/23` §5.3 | 91 |
| REQ-EDC-9 | Keep non-casebook Vault objects as a secondary path | `docs/23` §5.4; `docs/09` | 92 |
| REQ-EDC-10 | Preserve the legacy audit trail as a certified, re-joinable archive | `docs/23` §6.1; `docs/04` §1.9 | 87 |
| REQ-EDC-11 | Carry legacy queries under the target's rules; list what cannot be carried | `docs/23` §6.2 | 88 |
| REQ-EDC-12 | Carry signatures, freeze, lock, SDV, review and left-blank states as attributes; keep original signers | `docs/23` §6.3 | 89 |
| REQ-EDC-13 | Nothing is lost silently: a signed loss and exclusion register | `docs/23` §7 | 83 |
| REQ-EDC-14 | Value-level reconciliation after the load (the vendor reports give counts only) | `docs/23` §8 | 85, 98, 100 |
| REQ-EDC-15 | Rule effects are told apart from migration differences and never accepted silently | `docs/23` §9 | 86 |
| REQ-EDC-16 | Built from public information only; unverified points marked; no vendor internals | `docs/23` §1.2, §12; README | No dedicated test (documentation review) |
| REQ-EDC-17 | Align with the EMA guideline (2023) §6.10 and §6.12 and the FDA Q&A (2024) on migration and decommissioning | `docs/23` §11 | 83, 85, 87 |

### 9.2 Migration factory (`REQ-PORT-*`)

| ID | URS | FS | Tests |
| --- | --- | --- | --- |
| REQ-PORT-1 | One operator runs many studies, several in parallel, within host and loader capacity | `docs/24` §3 | 94, 101 |
| REQ-PORT-2 | Every study follows one state machine from intake to close | `docs/24` §2 | 93 |
| REQ-PORT-3 | The operator sees only what needs a human (exception-based dashboard) | `docs/24` §5; `docs/10` (Portfolio screen) | 48 |
| REQ-PORT-4 | Clean studies are signed in a batch session, still with one signature per study | `docs/24` §6 | 96 |
| REQ-PORT-5 | Segregation of duties holds at portfolio scale (another named identity signs per study) | `docs/24` §7; `docs/03` §12 | 15, 74, 96 |
| REQ-PORT-6 | Mapping is reused through versioned templates; sign-off 1 reviews the diff | `docs/24` §4; `docs/04` §2.17.2 | 97 |
| REQ-PORT-7 | Live studies are cut over one by one inside waves (freeze, delta, go/no-go) | `docs/24` §8; `docs/22` §9 | 55, 69, 70 |
| REQ-PORT-8 | Efficiency claims are measured, not promised | `docs/24` §9; `docs/15` §5.1 | 101 |
| REQ-PORT-9 | A failing study does not affect the others | `docs/24` §11 | 95 |

### 9.3 Test sets (`REQ-DATA-*`)

| ID | URS | FS | Tests |
| --- | --- | --- | --- |
| REQ-DATA-1 | Four test sets (target design, control, poor, massive) exist and are generated by scripts in the repository | `docs/25` §1–§6 | 78 |
| REQ-DATA-2 | Test sets are deterministic and reproducible from a fixed seed | `docs/25` §7 | 78 |
| REQ-DATA-3 | Test sets contain no PHI and respect the licences of open data and dictionaries | `docs/25` §9; `docs/14` §4 | 78 |
| REQ-DATA-4 | Each set has golden outcomes computed independently of CRUCIBLE | `docs/25` §8 | 98, 99, 100 |
| REQ-DATA-5 | The target design rules: sources are mapped onto it, never the reverse | `docs/25` §2 | 79 |
| REQ-DATA-6 | The target vault is resident: the three source sets are migrated into it one at a time, each through its full lifecycle, with non-regression of every casebook a migration did not write; each set still runs alone (H-253) | `docs/25` §1, §2.9, §8.4; `docs/24` §8.1 | 115, 116, 117 |

### 9.4 Superseded decisions

| Decision | Status | Replaced by | Where traced |
| --- | --- | --- | --- |
| H-219 — EDC/CDMS casebook data out of scope; target = object records through `/vobjects` | **Superseded** | H-222 (casebook = primary target); H-240 (`/vobjects` = secondary sink `sink_vault_objects`) | §8 (closing note); REQ-EDC-1, REQ-EDC-9 |
| H-218 — legacy audit-history migration out of scope | **Superseded** | H-228 (certified archive with join keys; not replayed) | REQ-EDC-10, REQ-EDC-13 |
| H-241 — a new item only through a design change request outside CRUCIBLE; clinical data accepted as a loss when rejected | **Superseded** | H-249 (design change path with proof; `SPONSOR_DECLINED` only by the sponsor) | REQ-EDC-2, REQ-EDC-18 |
| H-226 — CRUCIBLE never changes the design | **Narrowed** to "never silently, never as a side effect" | H-249 | REQ-EDC-2 |
| H-212–H-216 — Vault object-record behaviours | **Narrowed** to `sink_vault_objects` | H-240 | REQ-VEEVA-5, -7, -8, -9; REQ-EDC-9 |
