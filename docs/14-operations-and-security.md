# 14 — Operations and security

---

## 1. The CLI surface

**Closed** surface (H-49). Each command calls one JSON-RPC method of `docs/20` §7.2, with its capability
(`docs/03` §12). The CLI is a **client of the named pipe** of the engine host, the same as the UI
(`docs/01` §6.0): it runs nothing "in process".

**One engine host per installation (H-174).** A single long-lived engine host listens on the well-known
pipe `\\.\pipe\crucible`. It serves installation-, project- and run-scoped methods alike, is the **only
writer** of project state (`project.json`, the project ledger, ID counters, the project lock) and runs one
**coordinator job** per active run as a **task inside the host**, not as a separate process. The
egress-broker is the only other process (the only networked one, §6). The old per-run pipe
(`crucible-<project_id>-<run_id>`) could not serve project-level methods and is gone.

**Several projects in parallel (H-232).** The host runs the coordinator jobs of **several projects at
once** — one study each, in the migration factory of `docs/24` — under its **capacity scheduler**
(`docs/24` §3): worker threads, memory (worker byte semaphore and active-run slots), disk, API budget per
destination identity and the vendor loader's per-study load and volume limits. **One active run per
project** stays the rule (H-178). A study that blocks is parked and releases its capacity; it never blocks
another study (`docs/24` §3.5, §11). The portfolio queue and its settings (`crucible.portfolio.v1`) are
installation state with the same single writer, the host.

**`--project <p>` in every project- or run-scoped command and `--run <id>` in every run-scoped one**
(H-101). There is no implicit "default" project or run: a command without them fails with code 1. The
end-to-end sequence is in `docs/22` §8.

**This is the only CLI table (H-179).** It is generated from the method list in `docs/20` §7.2. Other
documents cite `docs/14` §1 and **never restate signatures**. The **Scope** column says what the command acts
on: **installation**, **project** (no run) or **run**. Which commands need re-authentication is not
listed here: the only list is the **reauth** column of `docs/03` §12 (H-198).

`…` = `--project <p> --run <id>`.

### Installation scope

| Command | Scope | Method | Capability |
| --- | --- | --- | --- |
| `crucible roles set …` | installation | `roles.change` (`roles.toml` under the data root, §1.3, H-207) | `ROLES_ADMIN` |
| `crucible bench --profile <smoke\|realistic\|scale>` | installation | `bench.run` (SLO) | `BENCH` |
| `crucible portfolio add --project <p> [--priority <n>] [--wave <w>]` | installation | `portfolio.add`: enqueues an existing project as a study (`docs/24` §3.1); event `STUDY_ENQUEUED` (H-232) | `PORTFOLIO_ADMIN` |
| `crucible portfolio status [--blocked] [--wave <w>]` | installation | `portfolio.status`: study states, exceptions only by default (`docs/24` §2, §5, H-233) | `BOARD` |
| `crucible portfolio plan [--horizon-days <n>]` | installation | `portfolio.plan`: dry schedule — admission order, capacity forecast, wave calendar conflicts, loader budgets. No side effects (`docs/24` §3, §8) | `BOARD` |
| `crucible portfolio run [--stop]` | installation | `portfolio.run`: starts or stops the scheduler's automatic steps (extract, contract snapshot, plan proposal, dry run, `run start`, test-package write, readback), on behalf of the caller; never a sign-off, decision, production write or purge (`docs/24` §3.3); event `CONFIG_CHANGED` | `PORTFOLIO_ADMIN` (+ `EXTRACT`, `PLAN_PROPOSE`, `RUN` for the steps it starts) |
| `crucible portfolio set --project <p> [--priority <n>] [--wave <w>] [--depends-on <q>:<state>] [--target-cutover <date>] [--hold <reason> \| --release]` / `portfolio set --capacity <key>=<value>` | installation | `portfolio.set`: queue fields, waves and capacity settings of `crucible.portfolio.v1` (`docs/24` §3.1, §3.6, §8); event `CONFIG_CHANGED` | `PORTFOLIO_ADMIN` |
| `crucible portfolio report [--from <date>] [--to <date>]` | installation | `portfolio.report`: measured metrics, targets and studies closed (`docs/24` §9, H-235); event `REPORT_SIGNED` | `REPORT` |
| `crucible template list [--profile <rave\|inform\|generic_odm\|generic_csv>]` | installation | `template.list`: source profiles and mapping templates with versions and maturity (`docs/24` §4) | `BOARD` |
| `crucible template draft --from-project <p> --run <r> --template <profile>/<name>` | installation | `template.draft`: a `crucible.mapping_template.v1` draft from a study's **signed** plan, with nothing study-specific and no value that is not a codelist term (`docs/24` §4.5, H-227) | `PLAN_PROPOSE` |
| `crucible template promote --template <profile>/<name> --draft <id>` | installation | `template.promote`: next version of the template, with its impact matrix over the studies that use it (`docs/24` §4.5, §4.6); event `TEMPLATE_PROMOTED` | `PROMOTE_TEMPLATE` |
| `crucible template impact --template <profile>/<name>@<version>` | installation | `template.impact`: which studies a template version or draft affects and what each needs (`docs/24` §4.6) | `BOARD` |
| `crucible approve batch --gate <2\|4> --projects <p1>,<p2>,…` | installation | `approve.batch`: green-lane batch sign-off — one re-authentication per session, **one signature per study** over its own evidence, only studies with zero open exceptions (`docs/24` §6); events `APPROVAL_SIGNED` per study (and `LOSS_REGISTER_SIGNED` for gate 4) + `BATCH_SIGNOFF_SESSION` (H-233) | That of the sign-off: `APPROVE_GATE2` or `APPROVE_GATE4` |
| `crucible backup create --output <file>` | installation | `backup.create`: writes a backup archive of the data root (`crucible.backup.v1`, signed and hashed manifest; W7, docs/14 §12.1); event `BACKUP_TAKEN` in each project chain | `BACKUP` |
| `crucible backup restore --archive <file> --target <dir>` | installation | `backup.restore`: verifies the signed manifest and every file, restores into a **new empty folder**, runs `audit verify` on each restored project and emits `RESTORE_VERIFIED` (W7, docs/14 §12.2) | `BACKUP` |
| `crucible log rotate` | installation | `log.rotate`: rotates the application log now (W7, docs/14 §4.1, §5) | `CONFIG_CHANGE` |

### Project scope

| Command | Scope | Method | Capability |
| --- | --- | --- | --- |
| `crucible project create --project <p> --config <cfg>` | project | `project.create` (records `idempotency_domain`, `target_application` and sink, `source_profile` and the pinned `mapping_template` in `project.json`, `docs/22` §1.1; H-175, H-222, H-224, H-227 — H-219 superseded) | `RUN` |
| `crucible config set --project <p> …` | project | `config.change` | `CONFIG_CHANGE` |
| `crucible runs --project <p>` | project | `run.list` | `BOARD` |
| `crucible preflight --project <p>` | project | `preflight.run` — **project-level GATE 0** (`docs/04` GATE 0 #1–5, 7, 8, 11–14, including the firewall/egress check). It must pass **before the first `extract`** (H-178) | `RUN` |
| `crucible connection test --project <p>` | project | `connection.test` (per identity, through the broker) | `EXTRACT` |
| `crucible extract --project <p> --config <cfg> [--previous <extract_hash>]` | project | `extract.start` (GATE 1, `docs/22` §4); event `EXTRACT_WRITTEN`. Extraction is **project-scoped**; `--previous` produces the extract diff. There is no separate `reextract` verb (H-177) | `EXTRACT` |
| `crucible rulepack draft --project <p> --from-profile <extract_hash>` | project | `rulepack.draft` (fixed output under `projects\<p>\rulepacks\drafts\`, encrypted; no `--out`, H-59, H-179) | `PLAN_PROPOSE` |
| `crucible rulepack sentinel decide --project <p> --draft <id> --candidate <id> --action <approve\|reject>` | project | `rulepack.edit` (one sentinel at a time, never in bulk; `docs/13` §6.2) (H-179) | `PLAN_PROPOSE` |
| `crucible rulepack promote --project <p> --draft <id> --rules <ids\|all>` | project | `rulepack.promote` (H-179) | `RULEPACK_PROMOTE` |
| `crucible run new --project <p> --extract <extract_hash> [--parent-run <r>] [--scope full\|delta]` | project | `run.create`; assigns `run_<n>` (`docs/20` §0.2). `--parent-run` makes a child run (`docs/22` §2.3); `--scope delta` sends only `ADDED` and `CHANGED` keys of the extract diff (H-177, H-186) | `RUN` |
| `crucible reset-test --project <p> [--run <id>]` | project / run | `reset_test` (`docs/22` §3). With `--run`, deletes only that run's own earlier test writes before a re-rehearsal (H-185) | `PURGE_TEST` |
| `crucible ledger reset --project <p> --identity test --reason sandbox-refresh` | project | `ledger.reset` (after a sandbox refresh, with a `remote_id` re-check; event `LEDGER_RESET`, H-220) | `PURGE_TEST` |
| `crucible purge --project <p>` | project | `purge.execute`: executes the purge the close act declares after `CLOSED` and the purge hold (`docs/22` §6.5; what is purged: §4.1); event `PURGE_EXECUTED` with the deleted paths and their hashes (W7) | `PURGE` |
| `crucible key rotate --project <p>` | project | `key.rotate`: generates a new project data key, re-encrypts every `.age` file of the project and stores the new key wrapped by the KEK; event `DATA_KEY_ROTATED` (W6, §4.3) | `KEY_ROTATE` |
| `crucible purge-dest …` | run | `purge_dest` (`docs/04` §5.8; irreversible) — Release executes (H-194) | `PURGE_DEST` |
| `crucible purge-dest confirm --project <p> --purge <event>` | project | `purge_dest.confirm` — Supervisor confirms; event `PURGE_CONFIRMED`. Nothing is deleted in V before the confirmation (two-person rule, `docs/03` §12, H-194) | `PURGE_DEST` (Supervisor) |
| `crucible close --project <p> [--correction-window-days <n>] [--retain-extract]` | project | `project.close` (close act, `docs/22` §6; signed by Supervisor and Release, one call each). The window is now only a **purge hold** (H-176) | `APPROVE_CLOSE` |
| `crucible project reopen --project <p> --reason <r>` | project | `project.reopen`; event `PROJECT_REOPENED`; both signers are notified (`docs/22` §6, H-176) | `REOPEN_PROJECT` |
| `crucible signoff attach --project <p> [--run <id>] --role <role> --ref <ref> --file <doc>` | project / run | `signoff.attach`: records an `external_signoffs[]` entry (QA, clinical data owner, UAT; hash of the attached document); event `EXTERNAL_SIGNOFF_ATTACHED` (H-202) | `ATTACH_SIGNOFF` |
| `crucible study state --project <p>` | project | `study.state`: the study's derived `study_state` (`docs/03` §11.7, `docs/24` §2) with the event that set it (H-232; row added in the round-5 final review) | `BOARD` |
| `crucible audit verify --project <p> [--run <id>]` | project / run | `audit.verify` (chains, anchors, signatures, ledger segments) | `AUDIT_VERIFY` |
| `crucible evidence export --project <p> --profile validation` | project | `evidence.export`: IQ/OQ/PQ package and traceability matrix, no PHI (H-202) | `REPORT` |

### Run scope

| Command | Scope | Method | Capability |
| --- | --- | --- | --- |
| `crucible run abandon … --reason <r>` | run | `run.abandon` | `RUN` |
| `crucible preflight …` | run | `preflight.run` — **run-level GATE 0** checks (`docs/04` GATE 0 #6, 9, 10, 15, 16); they also run at `run start` (H-178) | `RUN` |
| `crucible contract snapshot …` | run | `contract.snapshot` (the contract of each identity **only**; the V sample stays in GATE 2, H-178) | `EXTRACT` |
| `crucible contract diff …` / `contract rebaseline …` | run | `contract.diff` / `contract.rebaseline` (`docs/04` §2.14) | `BOARD` / `CONTRACT_REBASELINE` |
| `crucible extension approve … --field <obj.field> --change-ref <ref>` | run | `extension.approve` | `APPROVE_EXTENSION` |
| `crucible plan propose … [--rulepack <name@version>]` | run | `plan.propose` (GATE 2). Default: the latest promoted version of the project's rulepack (H-179) | `PLAN_PROPOSE` |
| `crucible plan review …` / `plan diff <a> <b>` / `plan impact …` | run | `decisions.list` / `plan.diff` / `plan.impact` | `BOARD` |
| `crucible plan edit … [--union <obj>=<t1>,<t2>] [--split <table>=<o1>,<o2>] [--step …]` | run | `plan.edit_steps` (draft; manual `object_union`/`object_split`, `docs/04` §2.2) | `PLAN_PROPOSE` |
| `crucible plan import-spec … <csv>` | run | `plan.import_spec` (`docs/04` §2.15) | `OVERRIDE_MAPPING` |
| `crucible ack … --item <id>` | run | `evidence.ack` | That of the sign-off it prepares |
| `crucible approve --gate 2 … --plan <hash>` | run | `approve.gate2` (sign-off 1) | `APPROVE_GATE2` |
| `crucible approve withdraw --project <p> [--run <id>] --approval <evt>` | run / project | `approval.withdraw` (`docs/22` §7). For the close act, only **before both signatures exist** (H-176) | That of the sign-off |
| `crucible run start …` / `resume …` | run | `run.start` / `run.resume` (GATE 3 → 4.5; `docs/10` §20.3). The coordinator job stays alive and **re-runs GATE 3–4.5 automatically** for re-queued tranches (H-185) | `RUN` |
| `crucible decide … --pattern <id> --action <a> --reason <r>` / `decide … --loss-entry <n> --action <a> --reason <r> [--reason-text "<text>"]` / `decide revoke --override <id>` | run | `decisions.decide` / `decisions.revoke`. `--loss-entry` decides one entry of the run's loss and exclusion register (`docs/20` §11.1; `docs/11` §3.7; H-228) | `DECIDE` |
| `crucible removals decide … --decisions <file>` | run | `removals.decide` (source rows `REMOVED` in the extract diff, `docs/22` §4.4); event `REMOVALS_DECIDED` (H-194) | `DECIDE` |
| `crucible amend propose …` / `amend apply … --amendment <id>` | run | `amendment.propose` / `amendment.apply`. `amend apply` is mechanical (event `AMENDMENT_APPLIED`); there is no separate amendment signature: sign-off 2 shows it item by item (H-210b) | `DECIDE` |
| `crucible review-rows … --decisions <file> --reason <code> --reason-text "<text>" [--filter pattern=<id>]` | run | `rows.review` (`pending_decision` rows, in a batch; the `docs/11` §3.5 form; actions only from `docs/03` §10: `CORRECT`, `SKIP`, `QUARANTINE`, `RELEASE_QUARANTINE`) (H-179) | `DECIDE` |
| `crucible arbitrate … --tranche <id> --class <c>` | run | `arbitration.resolve` | `ARBITRATE` |
| `crucible intervene …` | run | `intervene` (`docs/11`) | `INTERVENE` |
| `crucible approve --gate 4 …` | run | `approve.gate4` (sign-off 2) | `APPROVE_GATE4` |
| `crucible cutover record … --decision <GO\|NO_GO> …` | run | `cutover.record` (go/no-go after sign-off 2; artifact `crucible.cutover.v1`; event `GO_NO_GO_RECORDED`, `docs/22` §9) | `APPROVE_CUTOVER` |
| `crucible load …` / `load pause …` / `load resume …` | run | `load.start` / `load.pause` / `load.resume` (GATE 5) | `LOAD` |
| `crucible package write … --identity <test\|prod>` | run | `package.write`: with `sink_edc_migrator_package`, writes the next loader package and its manifest `crucible.migrator_package.v1` (`docs/20` §11.4, `docs/23` §5.1); event `PACKAGE_WRITTEN`. Same preconditions as `load` for that identity; with this sink `crucible load …` writes the package through the same method (H-223) | `LOAD` |
| `crucible readback import … --identity <test\|prod> --extract <dir> --audit-export <file>` | run | `readback.import`: registers the study data extract and the audit trail export taken from the target, by hash, as GATE 5.5 input (`docs/23` §8.2, H-230) | `LOAD` |
| `crucible verify …` | run | `verify.postload` (GATE 5.5) | `LOAD` |
| `crucible archive write … [--phase <pre_load\|post_load>]` | run | `archive.write`: writes the legacy audit archive `crucible.audit_archive.v1` or completes its join index after GATE 5.5 (`docs/20` §11.2, `docs/23` §6.1); event `AUDIT_ARCHIVED` (H-228) | `RUN` |
| `crucible loss-register show … [--entry <n>]` | run | `loss_register.get`: the run's loss and exclusion register item by item (`docs/20` §11.1, `docs/23` §7); it is signed inside `approve --gate 4` (`LOSS_REGISTER_SIGNED`, H-228) | `BOARD` (+ `READ_PHI` for archived values) |
| `crucible accept-unloaded … --decisions <file>` | run | `rows.accept_unloaded` (`DEST_REJECTED`/`HELD` rows accepted at close, one reason per row); event `UNLOADED_ACCEPTED` (`docs/22` §6.2, H-184) | `ACCEPT_UNLOADED` (Supervisor **and** Release) |
| `crucible status …` / `board … [--watch]` / `inbox …` | run | `run.status` / `inbox.list` | `BOARD` |
| `crucible goto … --key <obj.col=value> \| --addr <addr> \| --remote-id <id>` | run | `goto` (`docs/02` §B.8; inspection mode, H-170) | `BOARD` |
| `crucible inspect … --addr <addr>` | run | `cell.inspect` | `BOARD` (+ `READ_PHI` to see values) |
| `crucible cell diff-runs … --against <run_id> [--addr <addr>]` | run | `cell.diff_runs` (two runs of the same extract; computed on the fly, no artifact) (H-179) | `BOARD` + `READ_PHI` |
| `crucible report …` / `evidence export …` | run | `report.build` / `evidence.export` (package without PHI) | `REPORT` |
| `crucible materialize … --as sqlite [--out <name>]` / `--verify <mat_id>` | run | `materialize` (`docs/12`) | `MATERIALIZE` |
| `crucible materialize … --print-key <mat_id>` | run | `materialize.print_key` | `MATERIALIZE_KEY` |
| `crucible job cancel … --job <id>` | run | `job.cancel` | That of the job |

**Methods without their own command.** These are read or helper methods used by the UI or by the engine
itself; they add no action the CLI lacks: `session.hello`, `project.get`, `source.preview`,
`explorer.profile`, `board.heatmap`, `grid.page`, `plan.get`, `plan.preview_column`, `intervene.preview`,
`load.requests`, `config.get`, `inbox.ack`, `request.cancel`, and `source.fingerprint` (read-only; run by
GATE 5.1, event `SOURCE_FINGERPRINT_CHECKED`, H-187).

### 1.1 Exit codes (scripting contract)

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Configuration or argument error |
| 2 | **Gate stopped** — finding that requires a decision |
| 3 | **Invariant broken** |
| 4 | **SLO missed** |
| 5 | **Destination does not match** the sign-off |
| 6 | **Stale plan**: the tranche's `plan_hash`, `policy_hash` or `exec_hash` differ from the signed ones |
| 7 | **Capability denied** |
| 8 | **GATE 0 precondition not met** |
| 9 | **Engine version incompatible with the run** (§11) |
| 10 | Internal error |

Single source: `docs/03` §13.

### 1.2 CLI rules

- **Every command emits JSON on stdout with `--json`**, with the same schema as the `result` of the
  JSON-RPC method (`docs/20` §7). The stdout is the **CLI**'s, not the host's, which has none (`docs/01`
  §6.0).
- **There is no `--actor`.** The actor is the Windows account of the client process, which the host reads
  from the pipe (§1.3).
- The actor's **capability** is checked in the engine (`docs/03` §12), not in the UI or the CLI.
- **If no host is listening on `\\.\pipe\crucible`**, the CLI (or the UI) starts it as a **detached
  process** and connects to it (MVP, H-174). It does not keep it as a child, passes it no keys and no
  actor: the actor of each method is read afterwards, through the pipe. The host keeps running when every
  client closes. The scheduled-task launcher of the earlier design is dropped (H-174, H-210f).
- Before sending anything, the client **verifies the server**: `GetNamedPipeServerProcessId` and the
  Authenticode signature of that executable (§7), so a fake server cannot squat the pipe name (H-174).

### 1.3 Actor identity, accounts and signature (H-41, H-128, H-151, H-174, H-198)

**MVP (what is implemented now):**

| Account | What it does | What it holds |
| --- | --- | --- |
| **Host account** (MVP: the account that started the host) | Runs the engine host (with its coordinator jobs and worker threads) and the egress-broker | Holds the **KEK** (§4.3). The host is the only process that unwraps `K`, the data key and the signing key |
| **Each person's account** (Operator, Supervisor, Auditor, Release) | Uses the UI or the CLI | No keys. It is a **pipe client**; its SID decides its capabilities |

> **Origin (H-128).** The earlier version said "the actor is the Windows account that runs the process"
> and also that only the coordinator unwrapped `K`. With several roles, that required every person to hold
> the KEK, or everyone to use the same account. Now the account that holds the keys acts through the host,
> and people act with their own account through the pipe.

> **Origin (H-174).** Round 3 had a dedicated local "run account" created by the installer and a
> scheduled task, running as that account, to start one coordinator per run. Passing per-call arguments to
> a task, its ACL and DPAPI under that account were fragile and unverified, and a per-run process could not
> serve project-level methods. Both are dropped: one host per installation, started by the user in the MVP
> and by the Service Control Manager in the target model.

- **The actor is the client's account**: SID + `DOMAIN\user`, read by the host from the pipe at the
  **`SecurityIdentification`** level (`docs/20` §7.1). The host needs the caller's SID, not to act as
  the caller, so it never takes full impersonation. It cannot be typed by hand. ⚠️ unverified (exact API
  sequence), Phase 0.
- **Roles** are assigned by SID in `roles.toml`, which lives **under the data root**
  (`C:\CRUCIBLE-data\config\roles.toml`), not in the project folder that OneDrive syncs. It changes
  **only** through `roles.change` (`ROLES_ADMIN`, `docs/03` §12); its hash enters the run (H-207).
- **Pipe DACL:** the SIDs of `roles.toml`, the host account and the **installation administrators
  group**. That group gets **only** `ROLES_ADMIN`: it can reach the pipe to change roles and nothing else
  (H-207).
- **Being the host account grants no role.** Capabilities come only from `roles.toml`; whoever logs on
  with the host account cannot sign or intervene unless that SID has the role.
- **Starting the host (MVP):** the CLI or the UI starts `crucible-engine` as a detached process under
  the account that launches it (§1.2). On a single machine this is normally the only user.
- **Declared limitation (MVP, H-174):** the host runs under the account that started it, and that
  account can technically read the data root directly. Such access is not prevented; tampering is
  **detected** by the hash chains and the external anchors (`docs/20` §1.2). It goes in every report
  (`docs/20` §6).
- Artifacts and the report are signed by **the tool** with its Ed25519 key (§4.3): this proves the
  artifact did not change, **not** who approved it.
- A sign-off is an **event signed by the tool** that records the SID that requested it.

**Re-authentication and inactivity lock (H-151, H-198), already in the MVP:**

- **Which actions:** those marked in the **reauth** column of `docs/03` §12. That column is the only
  list; this document does not restate it (H-198).
- **Verified by the host, not by the client (H-198).** For such an action the client collects **fresh
  credentials through the Windows credential prompt** and runs an **SSPI/Negotiate** exchange with the host
  over the pipe. The host accepts the action only if the exchange succeeds now, is bound to that request,
  and authenticates **the same SID** as the pipe caller. The password never travels as a field of a
  JSON-RPC message and the host never stores it. **Implemented** (`crates/crucible-engine/src/reauth.rs`):
  `auth.begin` opens a session bound to the caller's SID, the method and the JCS digest of the parameters
  (5 minutes); `auth.step` carries the SSPI tokens; the act names the session in `reauth` and spends it.
  The events of the act carry `data.reauth`. The CLI and the interface prompt with
  `CredUIPromptForWindowsCredentials`. ⚠️ The exchange is tested in one process with the credentials of
  the current logon; the prompt and the exchange over the pipe have not been run by a person
  (`docs/19` §11.6). Test harnesses set `[runtime.security] reauth_bypass_for_tests`; their events record
  `bypassed-for-tests`.
- **The client-side Windows Hello check is removed (H-198).** A check done by the client could be skipped
  by any program running as the user that calls the method directly over the pipe. Hello returns only in
  the target model, where a per-user key signs a host challenge.
- **Fixed signature text.** What is signed carries its meaning in writing, always the same per sign-off
  type ("I approve plan `<plan_hash>` for transformation"), and it goes in the event.
- **Inactivity lock:** after `inactivity_lock_minutes` without activity (default 10), the UI hides every
  cell value and asks for re-authentication to return. The host keeps working.

**Personal signing key, implemented without the TPM** (`crates/crucible-engine/src/personal.rs`). Each
person can hold an ECDSA P-256 key in the **Microsoft Software Key Storage Provider** of their own Windows
profile (CNG, not exportable; `crucible signer key` creates it and prints its public key). A Supervisor
enrols it with `signer.enroll` in `<data_root>\config\signers.toml`; `SIGNER_ENROLLED` is written to the
chain of every open project. From then on every sign-off act of that person (`gate.signoff1`,
`gate.signoff2`, `gate.cutover`, `gate.close`, `project.close`) needs their signature over a host
challenge (`signer.challenge`): a text of fixed meaning per act that names the project, the run, the JCS
digest of the parameters, the SID and a fresh nonce, valid 5 minutes and spent once. The host checks it
with CNG against the enrolled key; the events of the act carry `data.personal_signature` (text,
signature, key id). `[runtime.security] require_personal_signature = true` makes it required of everyone.
What it is **not**: the key is not in the TPM and not behind Windows Hello (this machine's rules leave the
TPM untouched), so whoever is logged on as the person can use it; `verifier-py` does not check these
signatures yet; the engine does not refuse one key signing both sign-offs.

**Declared limitation (goes in every report, `docs/20` §6):** in the MVP a sign-off is **not a personal
electronic signature**. Re-authentication reduces the risk of someone else using an open session, but
there is no personal key: whoever knows another person's password acts as that person. It must not be
presented as an electronic signature with regulatory value.

**Target model (post-MVP, documented so it is not improvised later):**

| Element | Design |
| --- | --- |
| Engine host | **Windows service** with a **virtual account** (`NT SERVICE\crucible`), no interactive session (H-174) |
| Tool keys | Wrapped with a TPM **machine key** in the service's name (not a person's) |
| Personal key | Ed25519 key pair (or ECDSA P-256 if a platform key is used) per user, in the TPM through CNG / Windows Hello, non-exportable |
| Enrolment | The Supervisor registers the user's public key in `signers.toml` (under the data root), with a signed event |
| Signing a sign-off | Re-authentication (Windows Hello / PIN) at signing time; the per-user key signs a **host challenge** plus the hash of the plan or report and the fixed signature text, and the host checks it against `signers.toml` (H-198) |
| Verification | `verifier-py` verifies each sign-off against `signers.toml` |
| Segregation | The engine rejects the same key signing both sign-offs if the config requires it |

Moving to the target model does not change formats: the event already has the optional `signature` field
(`docs/20` §1).

### 1.3.1 Electronic records and signatures: what the MVP meets and what it does not (H-247)

This is the plan's own reading, written so that a reviewer does not have to infer it. It is **not a legal
opinion**; the sponsor's QA decides. References are to 21 CFR Part 11 and EU GMP Annex 11 (§14 Electronic
signature).

| Requirement | MVP | How | Target model |
| --- | --- | --- | --- |
| Audit trail of who did what and when (11.10(e); Annex 11 §9) | **Met by design** | Every action is an event in a hash chain with external anchors (`docs/20` §1); tampering is detected, not only prevented | Same |
| Signature bound to the record it signs (11.70) | **Met by design** | A sign-off is bound to the hash it approves (plan hash, Merkle root of the tranche set, loss register hash) and chained; it cannot be moved to another record | Same, plus the personal signature over the same hash |
| Signature shows signer, date and time, meaning (11.50) | **Partly** | The event holds the SID and `DOMAIN\user`, the time and the fixed signature text. It does not hold the printed full name | `signers.toml` holds the full name shown with the signature |
| Unique to one person; identity verified before assignment (11.100) | **Delegated** | Depends on the customer's account policy (no shared accounts) and on who is added to `roles.toml`; CRUCIBLE cannot check it | Same, plus enrolment of a personal key with a signed event |
| Two distinct components at signing (11.200) | **Partly** | Host-side re-authentication with fresh Windows credentials at every signing (SSPI, H-198): user ID and password, bound to the request | Personal non-exportable key in the TPM, unlocked by Windows Hello or PIN, signing a host challenge |
| Password controls (11.300) | **Delegated** | Windows or Active Directory policy | Same |
| System validation (11.10(a)) | **Supported** | Validation package: IQ, OQ, PQ, traceability matrix (`docs/15` §8); executed by the customer | Same |

**The supported path for regulated use, already in the MVP.** Because a CRUCIBLE sign-off is not claimed
as a personal electronic signature, the signatures that carry regulatory weight are given **in the
sponsor's or vendor's own validated system**, over CRUCIBLE's evidence:

1. CRUCIBLE produces the evidence package and its hash (sign-off 2 evidence, close act).
2. The QA or data owner signs that hash, or a document that cites it, in their validated e-signature
   system.
3. The signed document is attached with `crucible signoff attach` (`ATTACH_SIGNOFF`, event
   `EXTERNAL_SIGNOFF_ATTACHED`, H-202). Sign-off 2 and the close act can be configured to require it
   (`required_external_signoffs`, `docs/22` §6).

So the MVP never asks anyone to accept a Windows-account sign-off as a regulated signature. It records who
approved what, inside the tool, and links the regulated signature given elsewhere.

---

## 2. Configuration (H-107)

`config/crucible.toml` has **two sections with different effects**, plus the source declaration, which
belongs to the extract:

| Section | What it holds | Does it enter the plan? | Changing it after sign-off 1 |
| --- | --- | --- | --- |
| `[semantics]` | Everything that can change a result: gate thresholds, blocks, checked versions | **Yes** (`config_hash`, `docs/20` §2) | Follows the impact matrix in `docs/22` §5 (H-196) |
| `[runtime]` | How it runs: memory, workers, paths, security, UI | **No** | Invalidates nothing; recorded as `CONFIG_CHANGED` |
| `[source]` | The source declaration: encoding, time zone, dialect | **No**: it is part of the **extract** (`extract_hash`, `docs/22` §5.1) | It is a new extract (`docs/22` §4) (H-196) |

> **Origin (H-107).** Before, "the config hash enters the plan" applied to everything: raising
> `n_workers` invalidated approvals, and nobody knew which changes were harmless.

> **Origin (H-196).** Round 3 kept the source declaration under `[semantics]` (so in the plan) while
> `docs/22` §5.1 made it part of the extract, and `max_rss_bytes` was still listed. The source now lives
> in `[source]` and is read by `extract`; `max_rss_bytes` is gone.

```toml
[semantics]
rows_per_block = 1000000          # fixed in the extract; changing it requires re-extraction
max_manual_review_records = 50
max_decisions_per_run = 120
tau_auto_bp = 3500                # minimum auto-approval margin, in basis points
s_min_assign_bp = 4000            # below this, "no destination" is better than a wrong assignment
max_null_rate_required_bp = 500
v_sample_rows = 100000
unicode_version = "16.0.0"        # only CHECKED against the engine's (docs/02 §A.5b)
tzdb_version = "2025b"            # likewise (docs/21 §0.4)

[source]                          # part of the extract, not of the plan (docs/22 §5.1, H-196)
encoding = "utf-8"                # NEVER "auto"
timezone = "Europe/Madrid"        # NEVER "auto"
# CSV dialect, Excel date system, SQL isolation and sort key: docs/04 §1.0.1

[runtime]
project = "prj_xp-301"                # reference study XP-301 (docs/10 §0.3, H-222)
data_root = "C:\\CRUCIBLE-data"
n_workers = 0                     # worker threads; 0 = automatic: min(cores − 2, (RAM − 4 GiB) / worker_mem_bytes)
batch_rows = 65536                # ceiling; admission control lowers it (docs/01 §7.2)
worker_mem_bytes = 2147483648     # 2 GiB per worker thread, enforced by admission control (H-210c)
coordinator_mem_bytes = 1073741824 # per coordinator job inside the host
profile_mem_bytes = 1073741824    # 1 GiB before the exact count spills to disk
oom_max_halvings = 4
max_bytes_per_block = 268435456   # 256 MB: warning only (docs/04 §1.1)
min_free_disk_bytes = 21474836480 # 20 GiB margin over each step's estimate
availability_mode = "hold"        # hold | proceed_flagged
inactivity_lock_minutes = 10
first_start_project = false       # portable demo only: register [project] on an empty data root

[runtime.security]
require_bitlocker = true
require_firewall_block = true
disallow_synced_data_root = true
allow_dev_unsigned = false        # development only; marks the report (§7)
```

- **Realistic memory values (H-133).** The earlier ones (`max_rss_bytes = 8 GiB` × 6 workers) required
  48 GiB. With these, a 32 GiB, 8-core machine runs 6 workers with a peak of about 13 GiB (`docs/01`
  §7.2). `max_rss_bytes` no longer exists (H-196).
- **Workers are threads, permanently (H-210c).** The memory budget per worker is enforced by
  admission control (`docs/01` §7.2), not by per-worker processes or Job Objects.
- `profile_mem_bytes` was earlier, by mistake, inside `[blocks]` (H-93).
- The SPC parameters (`config/spc.toml`) are removed together with SPC (H-210e).

---

## 3. Local Git (user requirement)

**History lives INSIDE `<repo>`. No remote until the user decides
explicitly.**

> The original brief says GitHub will be used for change control **later**, "but I don't want to upload
> it yet". The earlier version said "no remote, ever", which is more than was asked (H-40). The rule now
> is: no remote today; the day one is added, the barriers that stop any data leaving are already in place.

| Step | Action |
| --- | --- |
| G1 | `git init` in the project folder |
| G2 | **No `git remote add`** until the user decides it explicitly |
| G3 | `core.autocrlf=false` + `.gitattributes` with `* text=auto eol=lf` |
| G4 | `.gitignore` from the first commit: `target/`, `*.tmp`, **every data artifact** |
| G5 | Commits signed with the SSH key already configured |
| G6 | `attrib +P -U "<folder>\.git" /S /D` so OneDrive does not dehydrate it |
| G7 | After each milestone: `git bundle create %USERPROFILE%\Backups\CRUCIBLE-<date>.bundle --all` |
| G8 | After each backup: `git fsck --full` |
| G9 | Junctions and hard links in the synced tree are **forbidden** |
| G10 | `pre-commit` and `pre-push` hooks that **reject** `*.parquet`, `*.age`, `*.db`, `*.jsonl` outside `tests/vectors/` and `testdata/` and any path under `CRUCIBLE-data`, plus a scan of PHI and credential patterns in the diff. Under `testdata/` only files listed in a test set's manifest (generator, seed, licence; `docs/25` §6, §7) are accepted (H-237, §4.5) |
| G11 | The Veeva spike fixtures are committed **only** after redacting credentials and vault ids, with manual review |
| G12 | The `pre-push` hook runs `cargo xtask ci` (§3.2) and lets nothing out if it fails |

### 3.1 Known and accepted risk

OneDrive already destroyed a `.git` on this machine (2026-10-29) by replacing it with an empty folder
restored from the cloud, and it loops on hard links.

**The mitigation is G6 + G7:** pin `.git` locally and keep a bundle outside. History stays in the folder;
the copy is only a safety net. **If `.git` is corrupted, it is restored from the bundle.**

**It is created as the first step of Phase 0, before writing a line of code.**

### 3.2 Local CI: `cargo xtask ci` (H-142)

> **Origin (H-142).** The plan said "checked in CI" in several places (`cargo deny`, veraPDF, vectors,
> crate graph), but without a remote there is no CI service. CI is now a local command.

`cargo xtask ci` runs, in this order and without network:

| Step | What it checks |
| --- | --- |
| 1 | `cargo fmt --check` and `cargo clippy -D warnings` |
| 2 | `cargo deny` (bans per crate, licences, `yanked`) and the dependency-graph test (`docs/01` §2) |
| 3 | Rust tests (`--locked`, with `vendor/`) |
| 4 | Vectors (`tests/vectors/*.jsonl`) with Rust **and** with `verifier-py` |
| 5 | PHI canary test (§5.1, `docs/15` test 59, H-211) |
| 6 | Validation of a sample report with **veraPDF**, with its **vendored JRE** (nothing is downloaded) |
| 7 | Hash of `Cargo.lock`, `rust-toolchain.toml` and `vendor/` against the recorded ones |

- **When:** in the `pre-push` hook (G12) and **before each release**; the result (commit hash, steps and
  version of each tool) goes in the signed release manifest.
- The day there is a remote, the same command is the CI service's job: there are not two definitions.

---

## 4. Data lifecycle and encryption

### 4.1 What contains PHI, and retention: the single table (H-59, H-126, H-144, H-205)

> **Origin (H-59, H-126, H-144).** The earlier table had seven rows and left out the profile, the
> rulepacks, the interventions, the load batches, the GATE 1 temporaries and the WebView2 folder. Now it
> has **every** path of the data root.

> **Origin (H-205).** Retention contradicted itself across `docs/14`, `docs/22` §6.5, `docs/20` §3.6 and
> `docs/18` (interventions "retained" here and "purged" there; `verdicts\a1\` "never" deleted here and
> purged there; `cellindex\` missing from the act's retained list). **This table is the only retention
> rule** for every artifact. `docs/22` §6.5, `docs/20` §3.6 (`retained` / `purge_after` of the close act)
> and `docs/18` reference it and never restate it.

Paths relative to `C:\CRUCIBLE-data\` unless stated. `<P>` = `projects\<project_id>\`;
`<R>` = `<P>runs\<run_id>\`; `<E>` = `<P>extracts\<extract_hash>\`. "Purge hold" = the days after
`PROJECT_CLOSED` during which `purge` refuses to delete anything with PHI (the old correction window,
H-176). "Regulatory retention" = the organisation's retention period for migration evidence.

| Path | PHI | Protection | Life | Deletion |
| --- | --- | --- | --- | --- |
| `keys\` | No (wrapped keys) | KEK (§4.3) | Installation; per-project keys for the project's regulatory retention | Decommission procedure. Destroying a project's data key crypto-shreds that project (H-175) |
| `config\roles.toml` (and `signers.toml` in the target model) | No (SIDs, public keys) | — | Installation | **Never**: each change is a new version with a `ROLES_CHANGED` event (H-207) |
| `tmp\<job_id>\` (GATE 1 sorted runs, temporaries) | **Yes** | age | As long as the job | When the job ends, when the host restarts, and in `purge` |
| `logs\app\` (host and broker) | No (§5) | — | Days or weeks | Rotation |
| `<P>project.json`, `<P>close_act.json` and each later act (`sequence`, `supersedes`, H-176) | No | — | Regulatory retention | **Never** |
| `<P>rulepacks\<name>\<version>\` | **Yes** (value sets, corpus) | age | Project | `purge`, after the close act and the purge hold; its hash stays in the plan and the chain |
| `<P>rulepacks\drafts\` | **Yes** (real examples) | age | Until promoted or discarded | On promotion and in `purge` |
| `<P>ledger\<identity>\seg-<n>.parquet.age` + `manifest.json` (append-only segments, H-201) | No (idempotency keys, `remote_id`, final state, `policy_hash`) | age (project data key) | Regulatory retention | **Never**. Compaction replaces segments with one hash-chained version and records both (`docs/22` §3) |
| `<E>manifest.json`, `<E>cellindex\` (incl. `keymap`, `key_hash` only), `<E>preclass\` | No (shape, type, length, counts, keyed digests) | — | Regulatory retention | **Never** |
| `<E>snapshot\` (the extract of A) | **Yes**, all of A | age | **Regulatory retention** by default (§8, H-97) | Only if the organisation requires it, declared in the close act (`--retain-extract` not given) |
| `<E>profile\` (extremes, quantiles, distinct values) | **Yes** | age | Until the close act + purge hold | `purge` |
| `<R>run.lock`, `<R>run_manifest.json`, `<R>contract\` | No | — | Regulatory retention | **Never** |
| `<R>v_sample\`, `<R>v_lookup\` | **Yes** (data and keys of V) | age | Until the close act + purge hold | `purge` |
| `<R>plan\`, `<R>overrides\`, `<R>amendments\`, `<R>rebaseline\` | No (hashes, reasons; free text carries no values) | — | Regulatory retention | **Never** |
| `<R>interventions\` | **Yes** (corrected value, free text) | age | **Same as the extract**: it is evidence, and B cannot be re-derived without it | Only together with the extract; its hash stays in the chain |
| `<R>tranches\assign\` | No (ordinals and profiles) | — | Regulatory retention | **Never** |
| `<R>B\blocks\…\*.parquet.age`, `<R>B\held\` | **Yes** | age | Until the close act + purge hold | `purge --after-load` or `purge` |
| `<R>B\blocks\…\*.manifest.json`, block `manifest.json` | No (counts and digests, `docs/20` §3) | — | Regulatory retention | **Never** |
| `<R>coverage\`, `<R>defects\` | **Yes** (exception addresses, samples) | age | Until the close act + purge hold | `purge` |
| `<R>audit\chains\` (incl. `*.torn`) | No (hashes, reasons, addresses) | — | Regulatory retention | **Never** |
| `<R>verdicts\` (incl. `a1\`) | No | age (project data key). Auditor 1 blindness comes from the hash commitment in the coordinator chain and from the host not serving the verdict before `VERDICT_A2`, not from encryption (H-210d) | Regulatory retention | **Never** |
| `<R>load\batches\`, `<R>load\responses\` | **Yes** (values sent; destination messages that echo them) | age | Until the close act + purge hold | `purge` |
| `<R>load\holds\`, `<R>load\keymap\` | No (keys, `remote_id`, reason) | — | Regulatory retention | **Never** |
| `<R>cutover\` (`crucible.cutover.v1`, H-189) | No | — | Regulatory retention | **Never** |
| `<P>audit_archive\` — legacy audit archive (`crucible.audit_archive.v1`: ODM 1.3.2 with `AuditRecord`s, plus the join-key index source record ID ↔ Vault identity; H-228, `docs/23` §6) | **Yes** (legacy values, users, reasons) | age (project data key) | **Regulatory retention**: it is the certified copy of the legacy audit trail (EMA guideline §6.10, §6.12) | **Never** by `purge`; only at the end of the regulatory retention, by crypto-shredding the project (§4.3). Its hash is in the close act (`docs/22` §6.2 #10–11) |
| `<R>loss_register\` — loss and exclusion register (`crucible.loss_register.v1`, signed at sign-off 2; H-228, `docs/23` §7) | **Yes** (subject and item identifiers, query text) | age | Regulatory retention: it is the evidence of what was not carried | **Never** by `purge`; as the audit archive. Its hash and counts are in the close act |
| `<R>load\packages\` — the EDC Migrator load package written by `sink_edc_migrator_package` (CSV per form, events, `queries.csv`, `attributes.csv`, YAML mapping files; H-223, `docs/23` §5.1) | **Yes** (values sent) | age at rest. The copy handed over to the vendor's loader leaves CRUCIBLE's control; how it is handed over is in `docs/23` §5.1 | Until the close act + purge hold | `purge --after-load` or `purge` |
| `<R>load\packages\…\manifest.json` (`crucible.migrator_package.v1`: files, sizes, hashes, row counts; event `PACKAGE_WRITTEN`) | No | — | Regulatory retention | **Never** |
| `templates\` — source profiles and mapping templates (`crucible.mapping_template.v1`), every promoted version and its drafts (H-224, H-227, `docs/24` §4) | No (mappings, transformations, codelist terms only; the host refuses any other value, `docs/24` §4.5) | — | Installation; regulatory retention of the longest study that pinned a version | **Never**: a new version is a new file with `TEMPLATE_PROMOTED`; drafts not promoted are discarded with an event |
| `portfolio\portfolio.json` (`crucible.portfolio.v1`: queue, waves, capacity settings, derived study states; H-232, `docs/24` §3.6) | No | — | Installation | **Never**; each change is an event, and the file can be rebuilt from the chains (`docs/24` §11.2) |
| `<R>reports\`, `<R>evidence\` | No | — | Regulatory retention | **Never** |
| `<R>materialized\` | **Yes** | SQLCipher, one key per materialization | That of B | With B, and in `purge` |
| `<R>state\state.db` | No (cache) | — | The run | Regenerable |
| **Outside the data root:** `%LOCALAPPDATA%\CRUCIBLE\webview2\` in each user's profile (WebView2 user data, H-199) | **Yes** (screen cache) | User profile on the BitLocker volume; disk cache and crash reports disabled | UI session | When the UI closes; at the next UI start if the close was not clean |
| **Outside the data root:** `%LOCALAPPDATA%\CRUCIBLE\logs\ui\` (UI logs, H-199) | No (§5) | — | Days or weeks | Rotation |
| **Backup copies** off the volume (§12) | As the copied file (`.age` copied as is) | age, as at the source | As the artifact copied | A `purge` also deletes the backup copies of what it purges and lists them in `PURGE_EXECUTED` (§12.1) |
| Escrow of `K`, `K_idem` and the data key (§4.3) | No (keys wrapped to the escrow key) | Escrow key, off the machine | Regulatory retention | **Never** while anything of the project is retained |

- **No PHI outside the data root, except the WebView2 cache in the user's own profile (H-199).**
  Rulepacks, drafts, materializations and temporaries can no longer be written to the project folder
  (OneDrive, git): their paths are fixed (H-59). The synthetic and open test sets under `testdata/` in the
  repository contain no PHI and are not data-root artifacts (§4.5, H-237).
- **The data root is written only by the host and the broker (H-199).** The UI writes nothing there:
  its WebView2 data and its logs live in each user's profile, so the data-root ACL does not have to admit
  each person's UI process.
- **Deleting B does not break auditability:** keyed digests and signed manifests prove that B existed and
  was correct. What can be verified after each purge is in §8. (The earlier version said "and the RAW is
  still in A"; A is a system that goes away, H-97.)

### 4.2 Encryption and random access (H-136, H-200)

- **Volume:** BitLocker (AES-XTS-256).
- **Files with PHI:** each one encrypted with **age/X25519** (the project's data key, §4.3). A file copied
  off the volume stays unreadable.
- **Materialized database:** SQLCipher with one key per materialization (`docs/12` §5.4).

**age and Parquet.** age encrypts as a stream; Parquet is read by seeking to the file footer and to the
row groups. No random access that age does not promise is faked:

- **One age stream per Parquet row group (H-200).** Each row group of a Parquet file is encrypted as its
  own age stream; a **sidecar index** records, per row group, its offset, its length and the hash of its
  plaintext (`crucible.parquet_layout.v1`, `docs/20` §10). The footer goes in its own stream. A reader
  decrypts the footer and then only the row groups it needs, **to memory**, never to disk in plaintext.
- **Admission control counts bytes (H-200).** It reserves memory for the bytes of the row groups being
  decrypted and decoded, not only for rows (`docs/01` §7.2). A block is no longer read whole, so
  `max_bytes_per_block` stays a warning (`docs/04` §1.1) and halving the batch after `WORKER_OOM` does
  shrink what is held in memory.

> **Origin (H-200).** The earlier version decrypted every `.age` file **whole into memory**. At the stated
> scale (1 M rows × 50 text columns) a snapshot block is 1 GB or more before decoding, and a worker has
> 2 GiB: infeasible, and halving the batch could not shrink a file that had to be read whole.

- The GATE 1 temporaries are **sorted runs** read in sequence during the k-way merge: they need no random
  access (H-126).
- `verifier-py` reads the same way: it decrypts each row-group stream to memory with its **own age
  decryptor in Python** (§10), tested with vectors. Before, it had nothing to open a `.age` with.
- Integrity hashes are computed over the **plaintext** (`docs/20` §0).

### 4.3 Key custody

Full inventory (H-33, extended by H-65, H-73, H-114, H-128, H-140, H-175). A platform key (the **KEK**)
**wraps** all the others; the **host** holds it (§1.3).

| Key | What for | Where it lives | Escrow | Who needs it to verify |
| --- | --- | --- | --- | --- |
| **KEK** | Wrap all the others | TPM through CNG, non-exportable, in the name of the host's account (target: the service's virtual account, §1.3). **In the MVP, DPAPI** of the account that runs the host (`docs/15` §1, H-143, H-174) | No (by design) | Nobody |
| **K** (32 B, BLAKE3), **one per project** (H-175) | Keyed digests, `key_hash` (derived) | Wrapped by the KEK in `keys\` | **Yes**, per project, wrapped with the escrow public key | `verifier-py`, to verify **data** |
| **`K_idem`**, **one per `idempotency_domain`** (study × target vault, recorded in `project.json`, H-175) | Idempotency key (`docs/02` §A.7, `docs/04` §5.3) | Derived with `derive_key("crucible idempotency v1", …)` by the first project of the domain; wrapped by the KEK. A later project or wave **of the same domain imports it from escrow** instead of generating a new one | **Yes**, per domain | `verifier-py`, to recompute idempotency keys |
| **Data key** (age X25519), **one per project** (H-175) | Encrypt extract, B, samples, batches, temporaries, ledger segments | Wrapped by the KEK | **Yes**, per project | Whoever has to re-read the archive |
| **Signing key** (Ed25519, installation) | Sign manifests, reports and sign-off events | Wrapped by the KEK | **No** (H-73): to verify, the **public** key, published out of band, is enough; holding it in escrow would only serve to forge | Nobody |
| **Destination credentials** (per identity) | Authenticate to V (`docs/04` §5.0, H-65) | Wrapped by the KEK; the broker unwraps them only while it lives | No: they are requested again from the destination owner | Nobody |
| **Key of each materialization** | SQLCipher (`docs/12` §5.4) | Wrapped by the KEK, one per `mat_id` | No: the database is regenerated | — |
| **Escrow key** (age X25519) | Long-term recovery | **Private key off the machine** (held by the person responsible) | — | Only for recovery |

- **The project data key at rest (W6, 2026-12-15).** `keys\<project>.data` holds the age
  X25519 identity wrapped with DPAPI by the KEK, exactly as the signing key and `K` are. The
  extract (`snapshot/*.parquet.age`, `profile/*.parquet.age` and the profile tables), the GATE 1
  `tmp\` sorted runs and spills, the sealed B (`runs\<run>\b\outcomes.json.age`,
  `events.json.age`) and the signed decisions are encrypted with it. The manifest keeps
  `file.plain_b3` and `file.bytes` of the **plaintext** (docs/20 §0), so `extract_hash` does not
  change and `verify_extract` decrypts to verify. The engine reads transparently through the
  host's process key registry; the data key never appears in a log, an event or an artifact.
  For Auditor 2 the host decrypts the snapshot files into a process-temporary folder under
  `tmp\` for the duration of the verifier process and deletes it when Auditor 2 ends (the verifier's
  pure-Python age decryptor is too slow for a large study such as A_control); the signed decisions
  file stays encrypted and the verifier decrypts it with its own decryptor using the project data
  key passed in the child process's environment (`CRUCIBLE_DATA_KEY`), never in `argv` or a log.
  `key.rotate` generates a new age identity, re-encrypts every `.age` file of the project (the
  certified `archive\` stays under the archive identity), stores the new key wrapped by the KEK
  and records `DATA_KEY_ROTATED` with the old and new **fingerprints** (BLAKE3 of the recipient,
  never the key). The materialised SQLite database remains behind the SQLCipher feature of
  IMPLEMENTATION_NOTES.md D-156; a build without it refuses to write it.
- **The per-run age recipient is removed (H-210d).** Round 3 (H-114, H-140) encrypted the Auditor 1
  verdict to a per-run recipient that Auditor 2 did not hold. Auditor 1 now keeps only the **hash
  commitment** `H(verdict ‖ nonce)` in the coordinator chain, and the host holds the verdict unrevealed
  until `VERDICT_A2` (`docs/04` §3.2.1). If the host stops, the verdict is still on disk under the
  project data key and the run resumes without losing verdicts.
- **Why one K and one data key per project (H-175).** Per installation, pseudonyms would be linkable
  across studies, a project could not move to another machine, and one compromise would hit everything.
  Per run, idempotency across runs, extract diffs and child reloads would break. One data key per project
  lets the end of a project's retention crypto-shred it, and keeps escrow per project.
- **Why `K_idem` belongs to the domain (H-175).** A second wave, or a re-done project, against the same
  study and target vault must **upsert the same records**, not duplicate them. It can only do so with the
  same idempotency keys, so it imports `K_idem` from escrow (`KEY_RECOVERED`).
- **What `verifier-py` verifies without K:** signatures, chains, anchors, Merkle roots, coverage and
  counts.
- **With K (under custody):** also the data digests against the extract or B.
- Escrow is **tested** in Phase 7 (`docs/15` test 41, H-211): recover K and the data key from escrow on a
  clean machine and verify a run.

**Loss of the KEK** (TPM cleared, motherboard changed, host account deleted or its password reset by an
administrator, which destroys its DPAPI keys; H-128, H-197). Tested by `docs/15` test 64 (H-211):

1. Nothing encrypted can be opened on that machine. Running jobs stop.
2. On a new installation, **K**, **`K_idem`** and the **data key** of each project are recovered from
   escrow, with the escrow private key (held by the person responsible), and wrapped with the new KEK.
   Event `KEY_RECOVERED`.
3. The **signing key** is not recovered: a new one is generated, its public key is published out of band
   and the rotation is recorded (`SIGNING_KEY_ROTATED`). What was signed before is still verified with the
   old public key.
4. The **destination credentials** are entered again.
5. Auditor 1 verdicts not yet revealed are on disk under the project data key, recovered in step 2:
   nothing needs re-auditing (H-210d).
6. The whole procedure is recorded in the new host's chain and in the report.

### 4.4 K cannot be rotated; compromise procedure (H-175)

- **K and `K_idem` cannot be rotated.** The idempotency keys derived from `K_idem` already live in Vault
  as external IDs; a new key would make every record look new and duplicate it.
- **What a compromise of K leaks:** the **linkability of pseudonyms** only (`key_hash`, keyed digests and
  idempotency keys can be recomputed and matched by whoever also holds the clear values). K encrypts
  nothing; the data stay protected by the data key.
- **Procedure:**
  1. Record the incident with the date and scope.
  2. If linkability is acceptable for the rest of the project, carry on, and the report declares it.
  3. If not, **re-key**: a new `idempotency_domain` with a new K and `K_idem`, a new extract and a **full
     reload** into V (the old records are removed with `purge-dest`, `docs/04` §5.8). Nothing can be
     re-keyed in place.
- **A compromise of the data key** is a PHI incident: every `.age` of the project is exposed to whoever
  also holds the files. It is handled by the organisation's incident procedure; the project gets a new
  data key and its files are re-encrypted as new artifacts (the old ones are never rewritten, `docs/01`
  §5).

### 4.5 Test data in the repository (H-237)

> **Origin (H-237).** The rule "no data in synced folders or in git" blocked shipping the test sets that
> let others validate the package. The rule exists to protect **real study data** (PHI); test sets carry
> none.

| Data | Where it lives | Rule |
| --- | --- | --- |
| **Real study data** (any extract, B, package, archive or register of a real study) | Only under the data root (§4.1), on the BitLocker volume, never synced | **Never** in the repository, in the project folder that OneDrive syncs, or in a backup to a synced folder. G10 (§3) rejects it |
| **Test sets** V_vault, A_control, B_poor, C_massive (`docs/25`) | In the repository under **`testdata/`** (layout: `docs/25` §6) | Synthetic or open, **no PHI**. Each set has a manifest listing its files, its generator, its **fixed seed** and its licence and attribution (`docs/25` §7, §9). Large generated files are reproducible from generator + seed; **the generator and its seed are the source of truth**, and a large file may be left out of git and regenerated (`docs/25` §7) |
| Test vectors (`tests/vectors/`) | In the repository | As before (§3.2) |

- A test set is loaded into CRUCIBLE like any source: it is **extracted into the data root** and from then
  on follows §4.1. The engine does not read `testdata/` directly in a project.
- Open data is used **unmodified** and attributed; dictionaries whose licence forbids redistribution
  (MedDRA, WHODrug) are never committed: placeholders only (`docs/25` §9, H-236).
- Nothing real is ever turned into a test set. A defect seen in a real study is reproduced in the B_poor
  generator with synthetic values (`docs/25` §4.1).

---

## 5. No PHI in logs or errors

**Two logs, with different roles and no overlap:**

| | Application log | Audit log |
| --- | --- | --- |
| What it is | Technical diagnosis: errors, retries, timings | Evidence: decisions, verdicts, signatures |
| Format | Structured text, rotated, **no PHI** | Chained and signed JSONL |
| Integrity | None | Hash chain + Merkle + signature |
| Retention | Days/weeks; rotated at 10 MiB, keeping 5 files (`FileLogSink`, W7) | Regulatory retention |
| Cell values? | **Never** | **Never** |

**Rule:** the application log **references** audit events by `event_id`; it does not duplicate them.
Neither travels over the JSON-RPC channel (`docs/20` §7.5).

**Type prohibition:** the `CellValue` type **does not implement `Display` or `Serialize` in the log
path**, and its `Debug` prints only type and length. Only `CellDigest` (type + length + digest) can be
logged. A type prohibition is a control; a regex filter is not.

### 5.1 PHI through third-party errors, `Debug` and panics (H-135)

> **Origin (H-135).** The type prohibition did not cover what is not our type: the error of a date
> parser or a Parquet reader can carry the value in its message (`invalid digit found in
> "1987-03-1x"`), a `{:?}` of a struct prints its fields, and a panic prints its message to stderr.

| Path | Control |
| --- | --- |
| Dependency errors (`parquet`, `rusqlite`, `calamine`, `odbc-api`, `serde_json`, date library…) | **Conversion at the boundary**: every call to a dependency that touches values returns a typed `CrucibleError` (code, `reason_code`, address). The original message **is discarded**; at most its hash is kept |
| Destination errors | Their message goes only into the encrypted `dest_response` (`docs/20` §9.2); in the log and the chain, the code and the hash |
| `Debug` | `{:?}` of types with values is forbidden in the log path (own lint in `cargo xtask ci`) |
| Panics | Own `panic hook`: records location and message hash, never the message; `panic = "abort"`. Workers are threads of the host (H-210c), so a panic stops the host and its jobs resume from their last sealed state (`run.resume`) |
| Crash dumps | WER disabled for every executable (`docs/04` GATE 0 #11) |
| Errors to the client | `data.reason_code` and address; never the value (`docs/20` §7.4) |
| Logs | **Typed**: every log event is a struct with fields of allowed types (codes, counts, digests, addresses). No free `format!` into the log |

**Canary test** (`docs/15` test 59, H-211): marked values (`CANARIO-7f3a…`) are seeded in fixtures of
every type, errors are forced in every dependency and panics in every worker, and the canary is searched
for in logs, chains, pipe responses and process output. A single occurrence breaks CI (§3.2).

---

## 6. Proof that nothing leaves the machine (egress attestation)

An **egress attestation** is signed at **project-level GATE 0, before the first read of A** (H-178), and
again for each run:

| # | Control | Evidence |
| --- | --- | --- |
| 1 | **Per-executable** firewall rules (H-66, H-72): engine host (including its worker threads), UI, **WebView2** (the application's own, Fixed Version) and **CLI** with outbound traffic **fully blocked**; the egress-broker, **only** to the ports of the identities' `hosts`. There are no per-worker rules: workers are threads (H-210c) | Dump of the rules |
| 2 | Assertion at start-up that the rules are active | Check + event |
| 3 | In the broker, **every** connection to a host of the allow-list, validated by the TLS certificate name. OAuth/OIDC profiles add `login.veevavault.com` (§9.2, H-215) | `broker` chain |
| 4 | Data root **not** synced | Query of the sync state |
| 5 | Defender cloud protection disabled, or risk accepted | Recorded config |
| 6 | Windows Search indexing excluded | Dump of options |
| 7 | Zero listening sockets; the host's pipe `\\.\pipe\crucible` rejects remote clients (H-174) | Assertion |
| 8 | Signed executables (Authenticode, checked without network revocation, §7, H-204) or declared `dev_unsigned` profile | `WinVerifyTrust` result per executable |
| 9 | Crash dumps (WER) disabled for every executable | Policy query |
| 10 | Clipboard: history and cloud sync disabled by policy (H-149) | Policy query |

> **What is not promised (H-66).** The Windows firewall filters by program, port and IP, not by host name.
> That is why the allow-list **of hosts** is enforced by the broker, in code, validating the certificate;
> and "zero outbound connections" for everything else is guaranteed by the block rule, not by a socket
> counter (counting them requires privileges the application does not have).

> **The strongest control is #1 + #2.** It turns "we promise nothing leaves" into "the operating system
> prevented it and we have the receipt". For cloud destinations the attestation tells the whole truth:
> **only** the broker talks to the network, **only** to the destination, and only with the destination's
> fields (never shadow columns or the extract).

### 6.1 Clipboard and screen captures (H-149)

The network is not the only way out: a copied value ends up in the clipboard history, which Windows can
sync to the cloud, and a screenshot can leave through any application.

- **What is copied is hashes and addresses, not values.** "Copy" in the UI copies `LB!C301877` (study XP-301) or a
  hash; there is no button to copy a value.
- What the application puts on the clipboard carries the **history and cloud exclusion formats**
  (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`,
  `CanUploadToCloudClipboard = 0`; ⚠️ unverified).
- Windows that show PHI are marked with `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`
  (⚠️ unverified): they appear black in screenshots and recordings.
- GATE 0 checks the clipboard **policy** (history and cross-device sync disabled); if they are not, it
  does not start unless the risk is accepted and recorded (`docs/04` GATE 0).

---

## 7. Windows perimeter (real environment)

- **Installation and privileges:** an **installer** run once as administrator creates the
  per-executable firewall rules (engine host, UI, WebView2, CLI and broker; none per worker, H-210c),
  the data folder with an ACL for the host's account only, and disables WER for the executables. The KEK
  is created by the host on its first start (MVP: DPAPI of its account, §4.3; target: TPM key of the
  service). The application runs **without privileges** and GATE 0 only checks (H-35). There is no
  "run account" and no scheduled task any more (H-174).
- **Who writes the data root (H-199):** only the host and the broker. WebView2 data and UI logs live in
  each user's profile (§4.1), so the data-root ACL never has to admit a person's UI process.
- **Who reaches the pipe (H-207):** the pipe DACL admits the SIDs of `roles.toml`, the host's account and
  the installation administrators group, which gets only `ROLES_ADMIN` (§1.3).
- **Per-project administrative step:** since the `hosts` and their ports belong to the project
  (`docs/05` §1.1), the broker rule is created or widened in a privileged step when the identities are
  registered; it is recorded.
- **Executable signatures (H-132, H-204):**
  - The **host** verifies with `WinVerifyTrust` the Authenticode signature of the broker it launches
    and of each client that connects to it, against the expected publisher.
  - **Each client** verifies the host before sending anything (`GetNamedPipeServerProcessId` and the
    signature of that image, §1.2, H-174).
  - The **host** cannot verify itself (it would be circular): the **installer** verifies it at install
    time and, if the organisation uses it, **WDAC** at each start.
  - **No network revocation (H-204).** The host's outbound traffic is fully blocked (§6), so a CRL/OCSP
    fetch would time out. Signatures are verified with **`WTD_REVOKE_NONE`**, plus a **pinned publisher
    thumbprint** (the signing certificate must match the one recorded at installation) and the
    **release-manifest hashes** (each executable's hash must match the signed release manifest). The
    report declares that revocation is not checked online.
  - The release includes a signed manifest with the executables' hashes, as evidence for the report.
  - **`dev_unsigned` profile:** in development, with `allow_dev_unsigned = true`, unsigned executables
    are accepted, **and the report declares it on its cover** (`docs/20` §6). A `dev_unsigned` report is
    not valid as production evidence.
  - ⚠️ `WinVerifyTrust` and WDAC, unverified (`docs/19` §8).
- **WebView2 (H-144, H-199):** the **Fixed** version inside the application folder is used (so the
  firewall rule is only for it). Its user data folder lives **outside the data root**, in each user's
  profile (`%LOCALAPPDATA%\CRUCIBLE\webview2\`), with disk cache and crash reports disabled, and is
  deleted when the UI closes. A WebView2 patch ships as a same-line security release (§11, H-203).
- **Long runs:** the host requests `SetThreadExecutionState` so the machine does not sleep; GATE 0
  checks that no reboot is pending (`docs/04` GATE 0, H-167) and Windows Update is deferred for the load
  window (§11, H-203).
- **Long paths:** enable `LongPathsEnabled` and use the `\\?\` prefix on ledger paths; hashes in folder
  names bring paths close to the 260-character limit.
- **Antivirus:** the data root is excluded from real-time scanning, or the measured cost is documented.
  At 10⁹ cells there are on the order of 10³ data files (`docs/20` §8), not 10⁶, but the JSONL chains,
  the ledger segments and the temporaries are rewritten often.
- **File locking:** no ledger file is kept open between phases; writing rules in `docs/01` §6.2.
- **ODBC drivers** for SQL Server/Oracle: an external dependency that can block; that is why the MVP
  uses Parquet/CSV/SQLite first.

---

## 8. File formats and 25-year verifiability (H-97, H-147)

- **Parquet** (data, layout of `docs/20` §10), **JSONL** (audit), **signed JSON + PDF/A** (reports).
- The **schema version** and the **re-reading procedure** are documented.
- **Tested key-escrow procedure**: without it, the encrypted archive is unreadable in 25 years.

### 8.1 What can be verified after each purge (H-97)

> **Origin (H-97).** The earlier version promised 25-year verifiability and at the same time purged the
> extract, arguing that "the RAW is still in A". A is the system being retired: without the extract, the
> digests of A cannot be recomputed even with `K` in escrow.

**Default decision: the extract is retained encrypted** during regulatory retention (§4.1). If the
organisation requires purging it, the close act declares it (`docs/20` §3.6) and the report says what
stops being verifiable:

| After… | Can be verified | No longer |
| --- | --- | --- |
| Nothing purged | Everything: signatures, chains, anchors, counts and digests of A and B (with `K`) | — |
| `purge` of B (the normal case after the close act) | Signatures, chains, anchors, counts, coverage; digests of A against the extract (with `K`); the load, against the `ledger` and a re-read of V | Recomputing the digests of B |
| Purge of the extract (only if required) | Signatures, chains, anchors, counts, coverage, and that the manifests are consistent with each other | Recomputing **any** data digest |

### 8.2 Archive package (H-147)

A `verifier-py` that depends on "whatever Python is around" will not run in 25 years. Each run's evidence
package carries:

| Content | Why |
| --- | --- |
| **Embeddable CPython** for Windows x64 (official zip) of the version it was tested with | No installer and no network |
| **Wheels** of every dependency, with their hash, **and their sources** (sdist) | If a wheel stops working, it is rebuilt |
| Source code of `verifier-py` of **the run's engine version** (§11) | A verifier of another version could read differently |
| `schemas/`, `tests/vectors/` and `compat.toml` | The verifier checks itself before verifying |
| Signing public keys (all rotations) and the escrow procedure | Verify signatures; recover `K` |
| Plain-text instructions | For whoever arrives without context |

No PHI and no private keys. Test 41 (`docs/15`) runs it on a clean machine without network.

---

## 9. Toolchain and reproducibility

| Element | Decision |
| --- | --- |
| Language | **Rust** (only), target `x86_64-pc-windows-msvc` |
| Why not GNU | The GNU linker on Windows is documented as **non-deterministic** |
| Build Tools | **Visual Studio Build Tools** (not Community: its licence does not cover commercial use) + Windows SDK |
| Binary reproducibility | `--locked`, `vendor/` with its own hash, `debuginfo=0` in the hashed artifact, `/Brepro` |
| `cargo deny` | `yanked = "deny"`, restricted licences and sources |
| CI | Local, `cargo xtask ci` (§3.2) |
| Verifier | Python 3.14, with **vendored** dependencies (hashed wheels) and archive package (§8.2) |
| UI | Tauri 2 + WebView2 Fixed Version (`docs/10` §22) |

### 9.1 Two levels of data reproducibility (H-130)

> **Origin (H-130).** The plan promised a "bit-identical data artifact (Parquet and manifests)". The
> Parquet file depends on the library version (encodings, metadata, page size): it cannot be promised
> across versions.

| Level | What is equal | Promise |
| --- | --- | --- |
| **Content** (normative) | Keyed column and row digests, counts, coverage, JSON manifests | **Bit-identical** across executions, machines and engine versions that read the same schema. It is what the auditors and `verifier-py` verify |
| **File** (integrity only) | `file.plain_b3` of the plaintext Parquet | Equal **with the same version** of the engine and the enumerated `WriterProperties` (`docs/20` §10.2). Across versions it may change without being a failure |

> **Honest note:** on Windows a bit-identical binary is **not** promised across different directories.
> **Content** is promised bit-identical, which is where auditability lives.

### 9.2 Egress-broker: Vault session settings (H-215)

The broker is the only process that talks to the network (§6). Against Veeva Vault it applies these
rules (detail in `docs/09`):

| Rule | Detail |
| --- | --- |
| Client ID | Every call sends `X-VaultAPI-ClientID` with a generic value per installation (e.g. `crucible-migration-client-<version>`); never a person's or the client organisation's name |
| Vault check | After `/auth`, the broker compares the returned `vaultId` with `Identity.remote_id`. A different Vault stops with `IDENTITY_MISMATCH` before any write |
| Session cap | Sessions have a hard 48 h cap: the broker keeps the session alive and **re-authenticates before 48 h**, never in the middle of a batch |
| OAuth/OIDC | Identities that authenticate through OAuth/OIDC add `login.veevavault.com` to the broker's allow-list (§6 #3) |
| Throttling | No daily-quota model; the broker reads the burst-limit headers and backs off (`docs/09`, H-208) |

---

## 10. Dependency inventory (⚠️ versions unverified)

> crates.io was unreachable while this plan was written, so **no version is verified**. When the project
> is created: `cargo add`, pin with `cargo update -p <crate> --precise <ver>`, and record `Cargo.lock`
> with its hash in the first commit.

| Role | Crate | Note |
| --- | --- | --- |
| Hash | `blake3` | `keyed_hash` / `derive_key` |
| Hash (archive) | `sha2` | — |
| Signature | `ed25519-dalek` | Check `verify_strict` |
| Canonical | **Own JCS (~80 lines)** | RFC 8785; no dependency; integers ≤ 2^53−1 (`docs/02` Part C) |
| Merkle | **Own (~50 lines)** | No dependency; construction of `docs/20` §1.2 |
| Columnar | `arrow` / `parquet` | `WriterProperties` of `docs/20` §10.2; `set_created_by` fixed; defaults changed in 56.0.0 |
| Decimal | `arrow` Decimal128/256 | Scale semantics |
| Big integer | Own or vendored crate | Float → exact decimal (`docs/21` §0.5.1) |
| Regex | `regex` | `RegexSet` with ordered match; always through the dialect translator (`docs/21` §0.4.1) |
| Dates | `chrono` or `jiff` (decision I9) | Explicit format, no locale; **only in `pipeline`** |
| Time zones | **Vendored** tzdb at a pinned version | The same in the three implementations (`docs/01` §2.1) |
| Unicode | Pinned normalisation crate | Its version **is** the Unicode version (`docs/02` §A.5b) |
| SQLite | `rusqlite` | WAL |
| SQLCipher | `rusqlite` with SQLCipher | Only for materializing (`docs/12`) |
| Encryption | `age` | One stream per Parquet row group (§4.2, H-200) |
| Windows APIs | `windows` | Named pipe, caller SID at `SecurityIdentification`, SSPI/Negotiate (H-198), `WinVerifyTrust`, clipboard (⚠️ unverified). No Job Objects (H-210c) |
| TOML | `toml` | — |
| CLI | `clap` | — |
| Excel | `calamine` | Read-only; dates as serial |
| ODBC | `odbc-api` | SQL Server / Oracle |
| PDF/A | Decision I10 (`docs/17`) | Validated with veraPDF in `cargo xtask ci`, with vendored JRE |
| JSON-RPC | Own, over `serde_json` | **Local named pipe** (`docs/20` §7.1), no network or stdio |
| UI | `tauri` 2 | See `docs/10` §22 |

**`verifier-py`** (Python 3.14, vendored with hash):

| Role | Dependency | Note |
| --- | --- | --- |
| Hash | `blake3` | Pure-Python fallback, slow |
| Parquet | `pyarrow` | Reads only the `BINARY` columns of the layout; ignores `__view_*` |
| Signature | `cryptography` (Ed25519) | Pure-Python fallback |
| **age** | **Own decryptor in Python** over `cryptography` (X25519, HKDF-SHA256, ChaCha20-Poly1305, HMAC) | H-136. Reads one stream per row group through the sidecar index (H-200). Tested with the official age vectors (⚠️ unverified) and with files written by the engine |
| Unicode, tzdb | **Vendored** tables of the extract's version | Does not use the system's `unicodedata` or `zoneinfo` without checking the version |
| Big integers | Native `int` | `docs/21` §0.5.1 |

The absence of a native dependency must **not** prevent verifying signatures and chains (pure-Python
fallback implementation, slow).

**Implementing JCS and Merkle in-house is deliberate:** it removes two dependencies from a path that has
to be auditable, and they are small enough to review in one sitting.

---

## 11. Versions and updates (H-129)

> **Origin (H-129).** There was no rule for updating the program in the middle of a project. A new engine
> could read an old artifact differently, or write a new one into a run signed with the previous version,
> and the evidence would stop being coherent.

| Rule | Detail |
| --- | --- |
| **A run is pinned to one version** | `engine_version` is recorded in `RUN_CREATED` and in the run manifest (`docs/20` §3.3). An engine of another version **does not continue** that run: it exits with code **9** and `ENGINE_VERSION_MISMATCH` |
| **Signed `compat.toml`** | Ships with each release: which versions of each schema (`crucible.<type>.vN`) it reads and writes, and which engine versions can **read** (not continue) the runs of others |
| **vN and vN−1 readers** | Each engine reads the current and the previous version of each schema. It never rewrites an old artifact: if needed, it produces a new one and records the relation (`docs/01` §5) |
| **Side-by-side installation** | Each version is installed in its own folder (`C:\Program Files\CRUCIBLE\<version>\`), with its firewall rules. **Only one host listens on `\\.\pipe\crucible` at a time** (H-174): to continue a run pinned to another installed version, that version's host is started in place of the current one |
| **Project in progress** | New runs use the new version; open ones finish, are abandoned or are closed with their own (`docs/22` §2) |
| **Evidence** | The evidence package carries the `verifier-py` **of the run's version** (§8.2) |
| **Unicode or tzdb change** | It is an engine version change (`docs/02` §A.5b, `docs/21` §0.4), with these same rules |
| **Vault API version (H-203)** | Pinned in each `Identity` (`api_version`) and included in `contract_hash` (`docs/05` §1). A Vault release triggers an automatic contract snapshot; a changed snapshot follows the re-baseline flow (`docs/04` §2.14). A regression run on the pre-release vault precedes each Vault General Release (`docs/09`) |
| **Windows updates (H-203)** | Windows Update is **deferred** for the load window by policy; GATE 0 already checks that no reboot is pending (`docs/04` GATE 0 #13) |
| **WebView2 patch (H-203)** | A patch of the Fixed-Version WebView2 ships as a **same-line security release** (below): it changes no schema, so pinned runs continue |

- Uninstalling a version with open runs is refused.
- An urgent security update of a version with open runs is a new version of that same line (same read
  and write `compat.toml`); if any schema changes, it is a different version and the table applies.

---

## 12. Backup and continuity (H-197)

> **Origin (H-197).** A project of several weeks kept its chains, ledger, extract (A may already be
> retired) and keys on a single BitLocker volume. Losing the ledger alone makes GATE 5.5 and the close
> impossible, and in the MVP an administrator resetting the host account's password destroys its DPAPI
> keys. Only "loss of the KEK" (§4.3) was covered. This section adds backup, restore, disaster recovery
> and a planned machine move.

### 12.1 Backups

| Rule | Detail |
| --- | --- |
| **What** | The data root (§4.1), except what is regenerable: `tmp\`, `<R>state\`, `<R>materialized\` |
| **Where** | **Off the volume**: another physical disk, a share or removable media of the organisation. Never a synced folder (OneDrive or similar). The target is itself encrypted (BitLocker To Go or an encrypted share) and declared in the config |
| **How** | Files with PHI are already `.age` and are **copied as they are**: a copy stays unreadable without the project's data key. Files without PHI (manifests, chains, ledger manifests, reports) are copied as they are too. `keys\` is copied for a restore on the same machine; on another machine it is useless without the KEK, and keys come from escrow (§12.3) |
| **When** | **Scheduled**, at least once every 24 h while a project is open (RPO, §12.4), and also before a load (GATE 5), after GATE 5.5 and before `close` |
| **Consistency** | Artifacts are immutable and chains append-only (`docs/01` §5): a backup is consistent up to the chain heads recorded at its start. Anything written after those heads is not part of the backup set and is ignored on restore |
| **Evidence** | At each backup the host records a **chain-head snapshot** (head hash of every chain of every open run and of the project, plus the hash of each ledger segment manifest), signs a backup manifest with the list of files copied and their hashes, anchors it **externally** (same mechanism as `docs/20` §1.2) and emits **`BACKUP_TAKEN`** |
| **Implementation (W7)** | `backup.create` writes one archive file (`CRUCIBLE-BACKUP-V1\n` + length + sealed `crucible.backup.v1` manifest + concatenated files), excluding `tmp\`, `runs\<run>\state\` and `materialized\`; `backup.restore` verifies the signature, `files_root` and every file hash, restores into a new empty folder, runs `audit verify` on each restored project with the restored public key and appends `RESTORE_VERIFIED`; a tampered file or manifest is refused and leaves no folder |
| **Purge** | A `purge` also deletes the backup copies of what it purges and lists them in `PURGE_EXECUTED` (§4.1). A purge that cannot reach a backup target stops with code 2 |

### 12.2 Restore (disaster recovery)

Used after the loss or corruption of the data root, or of part of it (disk failure, ransomware, a
damaged ledger).

1. Stop the host. Restore the latest backup into an **empty** data root. On another machine, recover the
   keys first (§12.3).
2. **Verify before use:** the hash chains, Merkle roots and signatures; the external anchor of the
   backup's `BACKUP_TAKEN` against the restored chain heads; the **hash chain of the ledger segments**
   and their manifests. A failed check stops the restore: nothing resumes, and the incident is recorded
   and declared in the report.
3. **Find what was lost:** everything after the backup's chain heads. Jobs then running restart from the
   last sealed state contained in the backup (`run.resume`).
4. **Reconcile the ledger against V and against the broker chain:** for every identity, read back from V
   the records carrying idempotency keys of the project (`docs/04` GATE 5.5 readback). A record present in
   V but missing from the restored ledger, written after the backup, is added to a new ledger segment that
   cites the restore; a mismatch with the restored broker chain is listed. Upsert by idempotency key makes
   re-sending a batch after restore safe (`docs/04` §5.5).
5. Emit **`RESTORE_VERIFIED`** with the backup manifest hash, the result of each check and the
   reconciliation counts (records found, added, mismatched). Only then do runs resume.

### 12.3 Planned machine move

1. On the old machine: pause any load (`load pause`), take a backup (`BACKUP_TAKEN`).
2. On the new machine: install the same engine version(s) as the open runs (§11) and restore the files
   (§12.2 step 1).
3. Recover `K`, `K_idem` and the data key of each project **from escrow** and wrap them with the new
   machine's KEK (`KEY_RECOVERED`, §4.3).
4. The signing key is not in escrow (H-73): generate a new one, publish its public key out of band and
   record the rotation (`SIGNING_KEY_ROTATED`).
5. Enter the destination credentials again. If roles used local-account SIDs, which differ on another
   machine, update `roles.toml` through `roles.change` (domain SIDs do not change).
6. Run §12.2 steps 2–5 (`RESTORE_VERIFIED`).
7. On the old machine: delete the data root and the wrapped keys, and record it in the new host's chain.

### 12.4 Targets

| Target | Value |
| --- | --- |
| **RPO** (data that may be lost) | ≤ 24 h of work; nothing written in V is lost, because §12.2 step 4 recovers it from V |
| **RTO** (time to resume) | ≤ 1 working day, from a backup and escrow |

Both are **targets**, measured in the tests below; the report states the measured values.

### 12.5 Tests

One test per procedure, in `docs/15` (tests 65, 66 and 67): backup with `BACKUP_TAKEN` and external anchor; restore of a data
root lost **during a load**, with reconciliation against V and `RESTORE_VERIFIED`; and a planned machine
move through escrow to a clean machine. Each test measures its time against §12.4. The loss of the KEK
alone is test 64 (§4.3).
