# CRUCIBLE — Release notes

**Version:** 0.1.0 (`Cargo.toml`; replace with the version passed to `build-portable.ps1 -Version` and to
`wix build -d EngineVersion` when it differs)
**Date / commit:** 2026-12-22 / `3026a860ae23`
**Status:** demonstration and evaluation build — not a validated production installation

## 1. What is in this release

| Artefact | Description |
| --- | --- |
| `CRUCIBLE-portable-<version>.zip` | The all-in-one portable package: `bin\` (UI, engine host, CLI), `runtime\python\` (embedded Python 3.12 with `tzdata`), `share\verifier-py\`, `share\vaultsim\`, `demo\` (generated A_control study, target design and `vault.db`), `config\crucible.toml` (portable: `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`, relative study paths), `config\roles.example.toml`, `README-FIRST.txt` and `SHA256SUMS.txt` |
| `SHA256SUMS.txt` | SHA-256 of the ZIP (and of the MSI once the build adds its line) |
| `CRUCIBLE-<version>-x64.msi` (optional) | Per-user MSI built from the same portable folder: installs into `%LOCALAPPDATA%\Programs\CRUCIBLE` without administrator rights, Start Menu shortcut to `bin\crucible-ui.exe`, clean uninstall; no firewall rule, service, ACL change or HKLM value. Source in `delivery/install/wix/`; built, signed with a test certificate, installed and uninstalled on the build machine on 2026-12-22 (`delivery/RESULTS.md` §14.4) |
| Documentation | `QUICKSTART.md` (also `README-FIRST.txt` in the ZIP), `KNOWN_LIMITATIONS.md`, `TRANSPARENCY.md`, the operator/user/security guides, `BUILD_BUNDLE.md` and the validation package in the repository |

Uninstall of the portable folder is deleting the folder and `%LOCALAPPDATA%\CRUCIBLE\data` (or the
configured data root). The MSI uninstall removes the program files, shortcut and Add/Remove entry
and keeps the data root as user data.

## 2. Highlights

### H-265 — every column can reach the target

A source column with at least one non-empty value that has no casebook item is no longer left
archive-only: it goes to the **supplemental form** of its dataset (`<FORM>SUPP`), one item per source
column, its source name and label, the value carried as RAW-exact text, the same subject, event and
repeat keys as the source row (`docs/23` §3.7). The change reaches the design through the existing
design-change path with outcome `NEW_ITEM`; the supplemental form is non-casebook (no edit checks, no
queries, no SDV). `max_new_items_per_study` still blocks the automatic proposal above the cap so a
person checks the design version and the template first, but it never turns a column into
archive-only. Columns proven `EMPTY` remain `NO_INFORMATION`; `REDUNDANT` and `TECHNICAL` columns
already reach the target through their mapped source or the audit archive and provenance fields.
Across the portfolio, supplemental columns seen in a study are recorded in the template library and
proposed as standard casebook items after three studies of the same profile.

### H-266 — rows the casebook cannot take go to the supplemental form

A row the casebook cannot take is loaded whole into the supplemental form of its dataset with
`SUPPREASON` and `SUPPSRCKEY`. Collisions never overwrite the site's casebooks: the legacy rows are
added to the existing subject as supplemental form instances (top-up of supplemental forms only).
Where the supplemental form is missing, a design change creates it. No source datum with information
ends `ARCHIVED_ONLY`. Current expectations in `testdata/B_poor/EXPECTED.json`: 50 of 50 subjects
written (48 new, 2 topped up), 99,335 values equal, 515 rule effects, five design changes
`DC-B_poor-01`–`DC-B_poor-05`, 31 loss-register entries, `SPONSOR_DECLINED` 0, casebook version 6.
The resident sequence A_control → B_poor → C_massive publishes casebook versions 1 → 2 → 7 → 8.

### W0 — integrity of approvals and sealed files

* `design_change.approve` (Supervisor) records `DESIGN_CHANGE_APPROVED` over the BLAKE3 of the change
  document; `design_change.apply` requires that event with the same hash and refuses otherwise
  (`PRECONDITION_FAILED` / `HASH_MISMATCH`).
* `signoff.attach` takes the document path, computes its BLAKE3 itself, refuses a different declared
  hash and archives the document under `projects/<id>/signoffs/`.
* `evidence.required` / `evidence.ack` record `EVIDENCE_ACKNOWLEDGED` over the plan's evidence hash;
  sign-off 1 requires every date-column and required-item acknowledgement and refuses `DEFERRED`
  mappings.
* The close act refuses the same account for both signatures (`SAME_ACTOR_BOTH_APPROVALS`) unless the
  explicit test-only switch `allow_single_identity_close_for_tests` is set (declared in the event).
* Auditor 1 and Auditor 2 compute their verdicts from their own reconciliation instead of committing
  to constants.
* Sealed writes use durable atomic writes (temporary, fsync, rename); unreadable side streams, plan
  reads and design paths return errors instead of silently returning empty values.
* Second-audit engine items: DST rules for Chile/Israel/New Zealand, mandatory `century_pivot` and
  partial-date checks, readback recomputes derived values and classifies `RULE_EFFECT` only when
  equal, events/queries/attributes are read back, `audit verify` requires the project chain and each
  run act its machine state requires, `root_verifier_py` is not a copy of the root, tranche totals
  are computed, XPT multi-member/all-blank records are refused, coverage origins are per target
  item, and GATE 0 #6 blocks `gate.plan`.

### W2 — random defect detection

GATE 3 re-verifies the source row: declared ranges (`ranges.toml`, numeric and ISO-date bounds,
optional test-code condition, unit awareness) become soft defects on loaded rows;
`required.toml` holds an empty row with `REQUIRED_MISSING`; surrounding whitespace/non-printable
characters, mojibake (`ENCODING_INVALID`) and decimal commas (`TYPE_MISMATCH`) are reported; event
dates report parse/ambiguity/range defects; identical RAW rows beyond the first are `DUPLICATE_ROW`;
undecided rows with the same natural key and values but different content are `KEY_CONFLICT`; a
subject key whose shape differs from the dominant shape is `TYPE_MISMATCH`; a form row whose subject
has no event instance is `ORPHAN_REFERENCE`; `map_enum` failures are `CODELIST_CODE_UNKNOWN`. The same
rules are implemented in `verifier-py`, so both auditors recompute the same B and event table.
Detection results for seeds 7 and 11 are in `docs/25` §11.3. The classes that remain undetectable
without external knowledge (±1 h timezone shifts, truncated free text, censor markers in a text
result, optional missing values, exact unit conversions when both units are allowed) are listed in
[KNOWN_LIMITATIONS](../statements/KNOWN_LIMITATIONS.md) §2c.

### W6 / W7 — data at rest and operations

* **W6:** every project has an age/X25519 data key (`keys\<project>.data`), wrapped by DPAPI like the
  signing key. Extract snapshots and profile tables (`*.parquet.age`), GATE 1 `tmp\` runs and spills,
  sealed B (`b/outcomes.json.age`, `b/events.json.age`) and signed decisions are encrypted; the host
  reads them transparently, Auditor 2 receives decrypted snapshots in a temporary folder and the data
  key through the child environment (never argv or logs). `extract_manifest.unencrypted` is `false`.
  `key.rotate` generates a new data key, re-encrypts every `.age` file of the project and records
  `DATA_KEY_ROTATED` with old/new fingerprints.
* **W7:** `backup.create` writes one archive with a signed, hashed `crucible.backup.v1` manifest and
  records `BACKUP_TAKEN` in each project chain; `backup.restore` verifies signature, manifest root and
  every file hash, restores into a **new empty folder**, runs `audit verify` and appends
  `RESTORE_VERIFIED`; `purge.execute` deletes only what a CLOSED close act declares after the purge
  hold (`PURGE_EXECUTED`); `log.rotate` and `FileLogSink` rotate the application log (10 MiB, 5
  files). These operations are available as host methods, CLI verbs (`key rotate`, `backup create`,
  `backup restore`, `purge`, `log rotate`) and, for backup/restore/purge/key rotation, in the closed-
  project screen of the interface.

### W10 — interface

* **Portfolio board (Kanban):** one column per run stage (`CREATED` … `CLOSED`), one card per
  study/run with state badges, last act, blockers and pending decisions; search, filters by stage/run
  state, `with blockers`, `with pending decisions`, Board/List toggle, guided and technical readings.
  Built only from methods the host already answers (`project.list`, `run.list`, `run.state`,
  `audit.events`, `decisions.list`); abandoned and superseded runs have their own `ENDED` column.
* **Plan steps (U5):** the ordered operations of the mapping plan per mapping, with state and proofs,
  paginated; the step editor changes the ordered steps only while the plan is unsigned (`PLANNED`):
  every step of one mapping is editable JSON, **Preview** shows up to 20 rows of RAW → result with
  flags and coverage (`plan.preview_column`, nothing saved) and **Save as draft** writes a draft plan
  with a new hash (`plan.edit_steps`). The column returns to review and sign-off 1 asks for its
  evidence again; a re-plan keeps the edit. Design changes and decisions remain.
* **Data grid (U6):** the rows of one pair served by `grid.page`, read-only and paginated: outcome,
  reason codes, address, RAW value and loaded value per legacy row, with filters by pair, outcome and
  reason code, page size 25/50/100, Go to row and Previous/Next; a held row shows its defects and the
  digest of its RAW values, not the values. Needs BOARD and READ_PHI and coalesces `CELL_VALUE_VIEWED`;
  before GATE 3 the screen says that no transformed rows exist yet.
* **Path chooser:** where a path is typed (external sign-off document, New study configuration file,
  backup restore archive/folder), a Browse button uses `window.__TAURI__.dialog.open` when the shell
  provides it; otherwise the text field stays as before. The Tauri dialog plugin is pending in the
  Rust shell.
* **First start and host unavailable:** a welcome screen when the host answers that there are no
  projects, with **Open the demo study** (project `prj_demo`) and **New study**; when the engine host
  cannot be started, a clear message asks the user to reopen CRUCIBLE or contact the installer,
  without asking them to open a console.
* **Portable plug-and-play first start (portable contract, implemented in the engine and the UI):**
  opening `bin\crucible-ui.exe` is the whole first start. If no host answers, the interface starts
  `bin\crucible-engine.exe` hidden (no console, its own folder as working directory) and waits up to
  15 s for the pipe; a host already running is reused. The host expands `%VAR%` references and
  resolves relative paths against the configuration file's folder for `data_root` (created with its
  keys on first start if missing), `[source].path` and, in `File` identities, `dsn`, `cde_file` and
  `sds_dir` (`[study]` paths resolve against the configuration file too); a missing or empty
  variable is an error, never a literal folder name. On a data root without `roles.toml` the host
  writes `<data_root>\config\roles.toml` giving Operator, Supervisor, Auditor and Release to the
  account that started it, and never overwrites an existing file. With
  `[runtime].first_start_project = true` (set only in the portable configuration) and no project in
  the data root, the host registers the declared project (`prj_demo`) as `project.create` would;
  every later act is still signed by a person. Closing the window never stops a run (U9): the host
  stays in the background and a later window reuses it; stop it from Task Manager
  (`crucible-engine.exe` → End task). `QUICKSTART.md` and `README-FIRST.txt` describe this flow and
  keep the manual steps only as Troubleshooting.
* Also in this line: the W8 portable packaging (`build-portable.ps1`, generating the demo when
  missing) and the W11 executable OQ/PQ runners (`delivery/validation/run_oq.ps1`, `run_pq.ps1`,
  `validation_common.ps1`) with parse-only report verification; the real validation runs remain to be
  executed by the owner.

## 3. Build hashes

These are the artefacts built and signed on 2026-12-22 (`delivery/RESULTS.md` §14.4), from the commit in
the table; later commits are not in them. The next build writes its own values in its copy of this file.

| Artefact | Size (bytes) | SHA-256 |
| --- | --- | --- |
| `CRUCIBLE-portable-0.1.0.zip` | 46,958,873 | `dbc97107e849a9b1a6691b6bd61f0dd69b30d8f5c15ce32edb4b7c5d8f7712a6` |
| `CRUCIBLE-0.1.0-x64.msi` (optional) | 36,478,976 | `545936690e2de49971ec8f43cbd99af2f11ff02b3e7eea2db8e29de652728597` |
| `SHA256SUMS.txt` (outer) | 183 | `042d48359eadb1243b0622e22335d58e5eabc36784b02fa46fd62195c18873ab` |
| Git commit | — | `3026a860ae23` |
| Engine version (`Cargo.toml`) | — | `0.1.0` |
| Python runtime | — | CPython 3.12.10 embeddable, SHA-256 `4acbed6dd1c744b0376e3b1cf57ce906f9dc9e95e68824584c8099a63025a3c3` (see `delivery/install/BUILD_BUNDLE.md` §2) |

Signing: the portable ZIP and the MSI of this build are signed with a self-signed test certificate
(`CN=CRUCIBLE Test Code Signing`), which verifies the signature is present but is not trusted on a
machine that does not trust it; a real release needs the publisher's certificate. The signing steps
are `delivery/release/new-test-cert.ps1` and `sign-test.ps1` (passed to `make-release.ps1` with
`-Pfx` and `-Password`). The C runtime is static; WebView2 is required for the UI.

## 4. Known limitations in force

Read the full, code-referenced list in [KNOWN_LIMITATIONS.md](../statements/KNOWN_LIMITATIONS.md).
The main ones for this release:

* **Target is the simulated vault (vaultsim), never a real Veeva Vault.** Sinks are marked
  `implemented: false`; the package format is vaultsim's own, built from public documentation and not
  validated against the real EDC Migrator; the design reader accepts only CRUCIBLE's own
  `crucible-cde-like` format.
* **Source profiles:** the engine host reads `generic_odm` (ODM 1.3.2 + SAS XPT), `rave`,
  `inform` and `generic_csv`, all four from public documentation and never checked against a customer
  export; `sas7bdat` is not implemented; Excel/SQLite/Parquet/ODBC readers are library-only and the
  re-extraction diff by key is written but the host refuses re-extraction with `--previous`.
* **Security and installation:** keys are wrapped with Windows DPAPI, not a TPM; the portable ZIP and
  the per-user MSI are built, signed with a test certificate and checked offline
  (`delivery/release/make-release.ps1`), and the MSI was installed, first-started and uninstalled on
  the build machine on 2026-12-22 (`delivery/RESULTS.md` §14.4); the Windows Sandbox clean-room run
  is not made (Windows Sandbox is not available on that machine) and there is no commercial
  certificate; the firewall check of GATE 0 is reported as
  Deferred, never passed; the three `[runtime.security]` keys cannot be turned off (a configuration
  that sets one to `false` is refused); every audit event is signed with the installation key. A
  person can enrol a personal ECDSA P-256 signing key in the Windows software key store (not the
  TPM) and the acts of the reauth list need a Windows re-authentication through SSPI. The egress
  broker executable (`crucible-broker`) exists but sends only to the vaultsim HTTP double on
  `127.0.0.1`: TLS and the certificate-name allow-list are not built.
* **Encryption scope:** package data files and readback extracts are sealed in place with the
  project data key; the copy the test double loads under `tmp\` is plaintext during the load and
  removed after it. SQL materialisation needs the SQLCipher feature, built and tested here but not
  enabled in release builds. The backup archive adds no encryption of its own; `backup.restore`
  restores only into a new folder. The extract side streams (`sidestreams/*.csv.age`) are encrypted
  with the project data key like the snapshots.
* **Portfolio and interface:** the host answers `portfolio.add`, `portfolio.status`, `portfolio.plan`,
  `portfolio.set` and `portfolio.report` (`portfolio.run` is refused: there is no scheduler), and the
  CLI has the verbs; the interface board still reads `project.list`, `run.list`, `run.state`,
  `audit.events` and `decisions.list`, and the exception-first dashboard is not drawn yet.
  `decisions.list`, `grid.page`, `plan.edit_steps` and `plan.preview_column` are answered and wired.
  The Tauri dialog plugin is pending in the Rust shell
  (a Browse button appears only when the shell provides `window.__TAURI__.dialog.open`); the host
  started hidden by the interface stays in the background when the window closes (U9) and is stopped
  from Task Manager (`crucible-engine.exe`); first start gives all four roles to the account that
  started the host until a second account is added by editing `config\roles.toml` (no `roles.change`
  method exists); `portfolio.*` scheduling,
  template library and wave scheduling are library-only.
* **Scale:** the GATE 3 peak memory on C_massive misses the 6 GB target of the plan: 11,243.1 MiB peak
  working set and 14,046.0 MB peak private commit in the resident run of 2026-12-21/22
  (`delivery/RESULTS.md` §7, §14.2).
* **Validation:** executed on this machine on 2026-12-22 and recorded in `delivery/RESULTS.md` §14:
  portable IQ 11 checks, MSI IQ 17 after install and 11 after uninstall, OQ 13 suites (1,294 passed,
  0 failed, 65 ignored, 0 deviations), PQ 14 suites (the same counts) and the end-to-end host runs
  (A_control, B_poor, C_massive, N_nhanes real and seeded, injected variants, R_ist, the three-set
  resident). Not signed by an independent reviewer, the inventory/matrix keep status `to be executed`,
  and no run on production-like clinical data was
  made. No regulatory text beyond the two cited in `docs/23` §11 has been checked against its official
  source.

## 5. Upgrading, verifying and getting help

1. Download the ZIP (and optional MSI) and `SHA256SUMS.txt`; verify the digests.
2. Follow `QUICKSTART.md` (or `README-FIRST.txt` inside the package). Do not extract into a
   synchronised folder (OneDrive, Desktop, Documents, Dropbox, Google Drive, iCloud) or a network
   share; the default data root is `%LOCALAPPDATA%\CRUCIBLE\data`.
3. Read `delivery/validation/VALIDATION_PACKAGE.md` for the validation status and protocols, and
   `delivery/statements/TRANSPARENCY.md` for what the product does not do.
