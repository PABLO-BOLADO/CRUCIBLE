# CRUCIBLE — the interface, screen by screen

This guide describes the interface **as it is implemented** in `ui/crucible-ui/ui/`. It was written from
the running screens, not from the design documents.

## 1. What the interface is

A window that reads the engine host and shows where each study migration stands, what to do next, and
the evidence behind every figure. It holds no data of its own: every number on a screen is an answer of
the engine host. Closing the window never stops a run.

It has **two sources**, shown at the top left of every screen:

| Badge | What it means |
| --- | --- |
| **Live · engine host** | The window is connected to the engine host over the local named pipe `\\.\pipe\crucible`. Steps can be performed, if your role allows it. |
| **Recorded run · read-only** | The window replays answers that were recorded from the engine host for a finished run. Everything can be read; nothing can be changed. This is what opens when the interface is opened in a browser, with no engine host. |

It has **two ways of reading**, switched at the top right or with the key `t`:

| Mode | For whom | What changes |
| --- | --- | --- |
| **Guided** | A person who needs to know what to do now | Plain words. Digests are shortened. Identifiers, methods and raw documents are folded under *Technical detail* blocks, one click away. |
| **Technical** | A person who needs to check it | The same screens with every *Technical detail* block open, full digests, engine names next to the plain ones, and the technical columns of each table. |

Both modes show the same facts. Guided never removes a fact; it folds it.

## 2. Installing and starting it

### Portable package (no installer, no administrator rights)

1. **Download** `CRUCIBLE-portable-<version>.zip` and `SHA256SUMS.txt`.
2. **Verify** the ZIP digest before unzipping: `Get-FileHash .\CRUCIBLE-portable-<version>.zip -Algorithm SHA256`
   must equal the first column of `SHA256SUMS.txt` (every file inside the ZIP has its own line in the
   inner `SHA256SUMS.txt`). From the sources, one offline command checks everything at once:

   ```powershell
   powershell -ExecutionPolicy Bypass -File delivery\release\verify-release.ps1 -ReleaseDir C:\CRUCIBLE-release
   ```

   It prints PASS or FAIL for each point (outer and inner sums, complete portable layout, the
   `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'` marker and a leak scan of the text files) and exits
   0 or 1.
3. **Unzip** into a local folder that is not synchronised (OneDrive, Desktop, Documents, Dropbox,
   Google Drive, iCloud) or on a network share: GATE 0 refuses a data root inside a synchronised
   folder and real study data must never sync.
4. **Open CRUCIBLE** by starting `bin\crucible-ui.exe`.
5. **Welcome screen.** When the engine host reports no projects yet, the interface opens on
   *Welcome to CRUCIBLE*: **Open the demo study** (`prj_demo`, the generated A_control demo) or
   **New study** (the set-up screen). If the demo project has not been created yet, *Open the demo
   study* leads to the set-up screen so it can be registered from `config\crucible.toml`.
6. **Stop and uninstall:** close the interface, stop the engine host if it runs separately, and delete
   the folder and the data root `%LOCALAPPDATA%\CRUCIBLE\data` (or the configured data root). No
   service, task, registry key, shortcut, firewall rule or saved password is left behind.

The layout is `bin\` (UI, engine host, CLI), `runtime\python\` (embedded Python 3.12),
`share\verifier-py\`, `share\vaultsim\`, `demo\` (generated A_control study, target design and
`vault.db`), `config\crucible.toml` (with the `%LOCALAPPDATA%\CRUCIBLE\data` marker and relative
demo paths), `config\roles.example.toml`, `README-FIRST.txt` and `SHA256SUMS.txt`. Full steps:
`delivery/release/QUICKSTART.md`, copied into the package as `README-FIRST.txt`.

### Per-user MSI (optional alternative)

`CRUCIBLE-<version>-x64.msi` installs the same portable folder **per user, without administrator
rights**, into `%LOCALAPPDATA%\Programs\CRUCIBLE`, at the same relative paths, with a Start Menu
shortcut to `bin\crucible-ui.exe` and a clean uninstall. It writes no firewall rule, no service, no
local group, no ACL change and no HKLM registry value. It does not create or remove the data root
`%LOCALAPPDATA%\CRUCIBLE\data` (user data; delete it yourself to remove all user data). The MSI is
built from the WiX source under `delivery/install/wix/` by `delivery/release/make-release.ps1` and
listed in the release `SHA256SUMS.txt`. It was installed, first-started and uninstalled on the
build machine on 2026-12-22 with the IQ checks green (`delivery/RESULTS.md` §14.4); the Windows
Sandbox clean-room test is prepared under `delivery/release/sandbox/` (enabling Windows Sandbox is a
decision of the user).

**First start.** Opening `bin\crucible-ui.exe` starts `bin\crucible-engine.exe` hidden
(`CREATE_NO_WINDOW`) with `..\config\crucible.toml` when no host answers, and the host's first start
creates the data root, its keys and the demo project `prj_demo` on an empty data root
(`[runtime].first_start_project = true`), writes `config\roles.toml` for the starting account when
none exists, expands `%VAR%` and resolves relative paths against the configuration file's folder.

### Pending in this build

- **File chooser.** The New study form and the signed-document field of the Close act open an in-app
  file browser answered by the host (`fs.list`, read-only: folders, files and sizes, never a file's
  contents). The Backup and restore path fields still show a Browse button only when the shell provides
  `window.__TAURI__.dialog.open`: the Tauri dialog plugin is pending in the Rust shell, and without it
  the text field works exactly as before.
- **Exception dashboard.** The host answers `portfolio.status` (and `portfolio.add`, `portfolio.plan`,
  `portfolio.set`, `portfolio.report`; `portfolio.run` is refused: there is no scheduler), but the
  portfolio board still works from `project.list`, `run.list`, `run.state`, `audit.events` and
  `decisions.list`: the exception-first dashboard that reads it is not drawn in the interface yet.
  `grid.page`, `decisions.list`, `plan.edit_steps` and `plan.preview_column` are answered by the
  host and wired to the screens.

**With no engine host (a reviewer's first look).** Serve the folder and open it in a browser:

```text
cd ui/crucible-ui/ui
python -m http.server 8765 --bind 127.0.0.1
```

Then open `http://127.0.0.1:8765/`. The recorded run opens.

**As the application.** Build and start the Tauri shell (`ui/README.md`). It connects to the engine host.
If the host is not reachable, the screen says *The engine host is not available* with a clear message
(close CRUCIBLE and open it again; if it persists, contact the installer) — it does **not** ask you to
open a console — and offers *Try again* and, when a recording is present, *Open the recorded run*.

## 3. The screens

| Screen | Where | What it answers |
| --- | --- | --- |
| **Portfolio board (Kanban)** | `All studies` (default view) | One column per run stage (`CREATED` to `CLOSED`) and one card per study/run: project and run state badges, the last act (what, by whom, when), blockers (counts that must be zero and are not, a failed precondition, a stopped or aborted extract), pending decisions and how many steps are done, with a link to the run. Search by study, run, last act or blocker; filter by stage and run state, *With blockers* and *With pending decisions*; the **List** toggle keeps the one-line-per-study view (state, last act, what to do next). It reads only methods the host already answers (`project.list`, `run.list`, `run.state`, `audit.events`, `decisions.list`); the full exception queue and capacity scheduler need `portfolio.status`, which this host does not answer yet (shown in the Technical detail). Abandoned and superseded runs have their own `ENDED` column, never the `CLOSED` one. |
| **Welcome (first start)** | `/` when there are no projects | *Welcome to CRUCIBLE* with **Open the demo study** (opens `prj_demo`; if the demo project does not exist yet, the set-up screen opens) and **New study** (`#/new`). |
| **New study / Set-up** | `New study`, or a study with no run yet | The five acts that make a study ready to migrate: register the study (`project.create`) from the answers of the new-study wizard (the legacy export and its profile, the mapping template, the rulepack, the target design, the sites and the target database, each file picked with the in-app file browser; `project.draft` checks every answer, writes the study's configuration file and nothing is registered until you confirm) or from a hand-written configuration file, take the frozen copy after GATE 0 (`extract.start`), start a run (`run.create`), freeze the target's design for the run (`contract.snapshot`), register the sites in the target (`site.register`). Each act is a method of the engine host; the screen reads what is done back from the host. |
| **How it works** | `How it works` | The twelve steps, who does each, and the words used on the screens. Written for a person who has never run a migration. |
| **Overview** | a study | *What to do now*, the twelve steps with their status, the result at a glance, and what happened at each step and by whom. |
| **A step** | `Steps` | What the step is for, its key figures, what was recorded, and — folded — every figure, digest and evidence file of the step. |
| **Mapping plan** | `Evidence` | Where every legacy column goes in the target design, what each mapping may lose, and which mappings were flagged for a person. Technical mode adds the operations, scores, margins and evidence digests. A link opens the ordered plan steps. |
| **Plan steps (U5)** | `Evidence`, linked from the mapping plan | The ordered operations of the plan per mapping, one mapping after another in plan order, with its state (automatic or flagged for a person) and its proofs (evidence hash, conformance/score/margin in bp, lossy notes, template entry), paginated 15 per page with a *Flagged for a person* filter; the event-source steps (visit event, date, group) are listed too. The step editor is where the ordered steps change, only while the plan is unsigned (`PLANNED`): every step of one mapping is editable JSON (Up/Down/Remove, Add `{"op":"identity"}`), **Preview** shows up to 20 rows of RAW → result with flags and coverage (`plan.preview_column`, nothing saved) and **Save as draft** writes a draft plan with a new hash (`plan.edit_steps`). Saving returns the column to review, so sign-off 1 asks for its evidence again, and a re-plan keeps the edit. Both methods are refused after sign-off 1 or on a recorded run; the design-change card before sign-off 1 and the decisions editor remain. |
| **Data grid (U6)** | `Evidence` | The rows of one pair, served by `grid.page`: per legacy row its outcome, reason codes, address, RAW value and loaded value, read-only and paginated, with filters by pair, outcome and reason code, page size (25/50/100), *Go to row* and Previous/Next. A held row (`PENDING`) shows its defects and the digest of its RAW values, not the values. The host needs BOARD and READ_PHI and coalesces one `CELL_VALUE_VIEWED` per range; before GATE 3 the screen says that no transformed rows exist yet. |
| **Decisions** | `Evidence` | Everything a person decided: policies, accepted patterns, column, row and sponsor decisions, visits declared as not occurred, load dependencies. Each table shows the fields the engine's document carries; a field the document does not carry is shown as `—`, and a column decision without a column is shown as a decision on the whole dataset (`SC — whole dataset`). On a run that is still active, the section **Record a decision** records a row decision in a form of its own (`row.decide`, capability `INTERVENE`) and the other five kinds as the engine's JSON document, starting from an example with the engine's field names. A value typed in a row decision is never shown again on the screens. |
| **Sign-offs and cutover** | `Evidence` | Who signed the plan and the load, over which hashes; the cutover record with its checklist; external sign-offs by their document hash. |
| **Outcome** | `Evidence` | The readback from the simulated vault (vaultsim) and the rehearsal, cell by cell, and the final state of every legacy row per source-to-target pair. |
| **Loss register** | `Evidence` | Everything that did not reach the target as data: totals by kind and by reason, and every entry with its explanation, decision and digest. It can be filtered (key `/`). |
| **Close act** | `Evidence` | The signed document that closes the migration: the roots a reviewer checks, the runs it names, what is kept and what is purged. While the project is not closed, the panel **Close the project** attaches an external sign-off from the path of the signed document on this machine (`signoff.attach`; the host reads the file, computes its BLAKE3 fingerprint and keeps a copy), signs the act twice (`project.close`: the first signature builds the act, the second, by the other role for a different account, closes the project) and, once the act exists, offers backup, restore into a new folder, purge and data-key rotation. Path fields (archive, restore folder) get a **Browse…** button when the shell provides `window.__TAURI__.dialog.open`; the Tauri dialog plugin is pending, so the packaged app shows the text field there. The signed document is picked with the in-app file browser (`fs.list`). |
| **Audit trail** | `Evidence` | Every act on the study, in order, each entry chained to the one before. |
| **Preconditions** | `Evidence` | The checks the engine ran on the machine before reading any data. A check that was not evaluated is shown as *Deferred*, never as passed. |
| **Connection** | `Technical` | Who you are, your roles and capabilities, the engine version and the signature profile. |
| **Method console** | `Technical` | Calls a method of the engine host directly and shows the raw answer. It keeps the study you had open (the sidebar keeps its sections) and has a **Back to the run** link to return to it. |
| **Acceptance criteria** | `Technical` | The interface's own inventory of its acceptance criteria: enforced, waiting, or not started. Available inside the application. |

**Who did it.** An actor is shown by account name when it is the account of the current session (matched by Windows SID). Any other Windows SID is shortened (for example `S-1-5-21…1001`) with the full SID on hover; a name recorded as a name is shown as it is. This is how actors appear on the audit trail, the last act of each study, the steps and the decisions.

## 4. Performing a step (live only)

The *What to do now* card names the next step. One of three things is true:

- **Your turn.** The button is enabled. Pressing it opens a confirmation that says what the step does and,
  for a signature, the hash you are signing. Confirming calls the method of the engine host; the host
  writes the audit event under your Windows account. The act cannot be undone.
- **Waiting for another role.** The button is disabled and the card says which role and capability the
  step needs and which roles you hold.
- **Recorded run.** The button is disabled and the card says the run is read-only.

While an act is working — a step of the run, a set-up act, a decision or a sign-off — a band under the
top bar shows the name of the step (or act) and the time elapsed (`mm:ss`). The button you pressed reads
*Working…*, every other act button on the screen is disabled, and a screen refresh does not remove the
band or re-enable the buttons. The screen does not refresh by itself while an act runs or while you are
filling a form. You can close the window: the engine host carries on and records the result.

A disabled button always says why. When the engine host refuses an act, the screen explains it in plain
words: a title for the kind of refusal, the cause when the host sends one, a list of the checks that
failed when the host sends them, and what to do next. The panel stays next to the step (or in the panel
where the act was started) until you try the act again or close it with **Close**. The error code,
reason code, JSON-RPC code number and exit code are folded in *Technical detail* under the panel, open
in Technical mode. A refused set-up act and a refused decision use the same panel.

| Step | Method | Capability | Roles that hold it |
| --- | --- | --- | --- |
| Propose the mapping | `gate.plan` | `RUN` | Operator, Supervisor |
| Approve the mapping | `gate.signoff1` | `APPROVE_GATE2` | Supervisor |
| Transform and audit twice | `gate.transform` | `RUN` | Operator, Supervisor |
| Check against the target design | `gate.check` | `RUN` | Operator, Supervisor |
| Rehearse in the test environment | `gate.rehearse` | `RUN` | Operator, Supervisor |
| Approve the load | `gate.signoff2` | `APPROVE_GATE4` | Release |
| Record the go / no-go | `gate.cutover` | `APPROVE_CUTOVER` | Release |
| Write to the simulated vault (vaultsim) | `gate.load` | `LOAD` | Release |
| Read the simulated vault (vaultsim) back | `gate.verify` | `AUDIT_VERIFY` and `LOAD` (this step writes to the destination and reads it back) | Release |
| Sign the final report | `gate.report` | `REPORT` | all four |
| Close the run | `gate.close` | `APPROVE_CLOSE` | Supervisor, Release |

Setting up the study, recording decisions and closing the project are also done from the interface:

1. **Set up the study** (`New study`, or the study that has no run yet). Five acts, each a method of the
   host: register the study (`project.create`) from the wizard's answers, checked and written as a
   configuration file by `project.draft`, or from a hand-written configuration file; take the frozen
   copy of the legacy study after GATE 0 (`extract.start`); start a run from that copy (`run.create`);
   freeze the target's design for that run (`contract.snapshot`); and register the sites in the target
   (`site.register`). Each act needs its capability; what is done is read back from the host
   (`project.get`, `audit.events`, `run.list`).
2. **Perform the steps of the run** (`Overview`, *What to do now*). The twelve steps of a run, from
   reading the legacy study (which is where the run starts) to closing it. Before sign-off 1, the
   Approve-the-mapping step shows the required-evidence card (`evidence.required`, `evidence.ack`,
   capability `APPROVE_GATE2`): every date column and required item is acknowledged over the plan's
   hash, and `gate.signoff1` refuses until all are acknowledged. On the mapping plan and on the
   Approve-the-mapping step, a design-change card approves a change document by its BLAKE3 fingerprint
   (`design_change.approve`), applies it (`design_change.apply`, capability `APPROVE_DESIGN_CHANGE`)
   and proposes the mapping again (`gate.plan`); this is possible only before sign-off 1.
3. **Record a decision** (`Decisions`, for a run that is active). The section **Record a decision** has a
   form of its own for a row decision (`row.decide`, capability `INTERVENE`) and, for the other five
   kinds, a JSON document that starts from an example with the engine's field names: `plan.declare` (a
   visit that did not occur), `column.decide`, `policy.decide`, `amendment.apply` (capability `DECIDE`)
   and `sponsor.signoff` (capability `ATTACH_SIGNOFF`). A value typed in a row decision is sent to the
   host and is never shown again on the screens.
4. **Close the project** (`Close act`). While the project is not closed, the panel **Close the project**
   attaches an external sign-off (`signoff.attach`: role, reference and the path of the signed document
   on this machine, capability `ATTACH_SIGNOFF`); the engine host reads the file, computes its BLAKE3
   fingerprint, refuses a declared hash that differs and keeps a copy. It then signs the close act
   (`project.close`): the first signature builds the act, the second, by the other role and a
   **different Windows account**, closes the project (the same account is refused). Once the act
   exists, the screen offers backup (`backup.create`), restore into a new folder (`backup.restore`),
   purge (`purge.execute`, only after the project is closed and the hold has elapsed) and data-key
   rotation (`key.rotate`).

`migration.set`, `target.snapshot`, `run.supersede`, a standalone `preflight.run`,
`log.rotate`, `audit.verify`, the portfolio (`portfolio.add`, `portfolio.status`, `portfolio.plan`,
`portfolio.set`, `portfolio.report`) and reopening a project have no screen; they are done with the
command line or the method console. Backup, restore, purge and key rotation have cards on the Close
act screen once the close act exists. The portfolio board works from the methods the host answers
(`project.list`, `run.list`, `run.state`, `audit.events`, `decisions.list`) and names the exception
dashboard as not implemented instead of inventing it.

## 5. Values on the screens

The screens show counts, identifiers, states and digests. The one exception is the **Data grid**, which
shows the RAW value and the value loaded into the target of each legacy row to an account with `BOARD`
and `READ_PHI`, recording `CELL_VALUE_VIEWED` in the audit trail for every page with rows; a held row
shows its defects and the digest of its RAW values, never the values. The step editor preview also shows
the first rows of a column (`plan.preview_column`, `READ_PHI`). The one evidence document that holds
values a person typed — the row decisions — reaches the interface with those values withheld. Copying a
digest to the clipboard is allowed: a digest is not study data.

## 6. Keys

| Key | What it does |
| --- | --- |
| `t` | Switch between Guided and Technical |
| `h` | Go to the list of studies |
| `/` | Put the cursor in the search box of the current screen, where it has one (the loss register) |

## 7. Accessibility

Status is never carried by colour alone: every badge and state carries its word. Every control has a
visible focus ring and can be reached with the keyboard. Long tables scroll with the page: there is one
scroll bar, and the column headers stay pinned under the top bar while their table crosses it. In a
narrow window the cells wrap instead of scrolling sideways. The interface follows the light or dark
scheme of the system and reflows down to a narrow window.
