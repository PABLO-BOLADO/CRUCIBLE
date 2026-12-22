# Operator guide

Written from the implemented system. Where a file is named, that file is the evidence.

## 1. The parts

| Part | What it is |
| --- | --- |
| `crucible-engine.exe` | The **engine host**. One per machine. It owns the data root, serves the local named pipe `\\.\pipe\crucible`, checks the caller's role on every method and writes the audit trail |
| `crucible-cli.exe` | The command line. A client of the host |
| The interface | A Tauri 2 window. A client of the host (`guides/USER_GUIDE.md`) |
| `verifier-py` | The second auditor, in Python. The host starts it during the transformation step |
| `vaultsim` | The local test double of the target. The host starts it for the rehearsal, the load and the readback |

## 2. Starting the host

```text
crucible-engine.exe --config <path to crucible.toml>
```

The configuration is looked for in this order: `--config`, the environment variable `CRUCIBLE_CONFIG`,
then `config\crucible.toml` next to the executable or up to three folders above it. With no configuration
the host exits with code 1. `--version` prints the version.

At start the host reads the configuration, checks its versions, creates the data root if needed, loads
the roles, loads or creates the installation's signing key, and opens the pipe. A second host on the same
machine does not start (exit code 10). The host has no stop method: end the process. It stays up when
every client closes, and serves up to 8 clients at a time.

If no host is running, the command line starts one and retries for about ten seconds.

## 3. Configuration

The example is `config/crucible.toml`. Unknown keys are refused.

| Section | What it holds |
| --- | --- |
| `[semantics]` | The figures that change results: `rows_per_block`, review and decision limits, the mapping thresholds (basis points), `unicode_version`, `tzdb_version`. Their hash is the `config_hash` every plan is bound to |
| `[source]` | Where A is (`path`) and how to read it: `encoding` and `timezone` are always declared, never guessed |
| `[runtime]` | `project`, `data_root`, worker and memory limits, `min_free_disk_bytes`, `availability_mode` |
| `[runtime.security]` | `allow_dev_unsigned` accepts unsigned executables in the preconditions. `allow_single_identity_close_for_tests` (test harness only, default `false`) lets one identity sign both close signatures and declares it in the event. The other three keys — `require_bitlocker`, `require_firewall_block` and `disallow_synced_data_root` — are declared but **not read**: the checks they name always run (firewall #3 is reported `DEFERRED`) |
| `[project]` | What `project.create` records: `idempotency_domain`, `target_application`, `sink`, `source_profile`, `mapping_template`, `identity_prod`, `identity_test`, `required_external_signoffs` |
| `[study]` | The inputs of a run's gates, including `target_python`, `target_module` and `target_kind` (must be `simulated`) for the test double |

The second auditor's interpreter is `CRUCIBLE_VERIFIER_PYTHON` (default `python`), and its package is
`CRUCIBLE_VERIFIER_PY` (default the `verifier-py` folder of the repository). If it cannot start, the
transformation step fails; there is no fallback to a single auditor.

## 4. Roles

`<data_root>\config\roles.toml`:

```toml
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-…"
roles = ["Operator"]
```

On the first start of a data root with no `roles.toml` the host writes it for the Windows account that
started it, with `Operator`, `Supervisor`, `Auditor` and `Release` (a one-account demo configuration;
an existing file is never overwritten). An administrator replaces it to add accounts or to split the
roles. That single-account setup is why the close act refuses the same account twice unless the test-only
`[runtime.security].allow_single_identity_close_for_tests` is set: add a second account for the two
signatures.

The roles are `Operator`, `Supervisor`, `Auditor` and `Release`. The actor of every act is the Windows
account of the caller, taken from the pipe; a message cannot name another actor. An account that is not
listed can call nothing: every method answers `CAPABILITY_DENIED` (exit code 7). With no roles file and
no way to write it, nobody can call anything. There is no `roles.change` method: roles change by editing
the file and restarting the host. The role-to-capability matrix is `Capability::roles()` in
`crates/crucible-core/src/taxonomy.rs`; the capabilities each run step needs are in
`guides/USER_GUIDE.md` §4.

## 5. A migration, step by step

| # | Step | How |
| --- | --- | --- |
| 1 | Create the project | The interface (`New study`): the wizard asks for the legacy export and its profile, the mapping template, the rulepack, the target design, the sites and the target database; `project.draft` checks every answer and writes the study's configuration file (`studies\<id>.toml`) from the installation's own configuration, then `project.create` registers it; the hand-written configuration file is still accepted in the folded form. Or `crucible-cli project create --project <id> --config <toml>` |
| 2 | Check the machine | `crucible-cli preflight --project <id>` |
| 3 | Take the extract (A is read once, read-only) | The interface (`New study`: `extract.start`, which runs GATE 0 first), or `crucible-cli extract --project <id> --config <toml>` |
| 4 | Create the run | The interface (`New study`: `run.create`), or `crucible-cli run new --project <id> --extract <hash>` |
| 5 | Freeze the target's contract | The interface (`Set-up`: *Freeze the design*, `contract.snapshot`), or `crucible-cli contract snapshot --project <id> --run <id>` |
| 6 | The steps of a run, from the plan to the close of the run | The interface, the host methods `gate.*`, or `crucible-cli gate <step> --project <id> --run <id>` with `<step>` = `plan`, `signoff1 --plan-hash <h>`, `transform`, `check`, `rehearse`, `signoff2`, `cutover --declaration <json>`, `load`, `verify`, `report`, `close`. Before sign-off 1, `crucible-cli evidence required` lists the evidence to acknowledge and `crucible-cli evidence ack` acknowledges each item. The sign-offs and the cutover are signed by the account that runs the command |
| 7 | Decisions on the way: policies, amendments, row and column decisions, the sponsor's sign-off, visits declared as not occurred, design changes | The interface: `Decisions`, section `Record a decision` on an active run (`row.decide`, `plan.declare`, `column.decide`, `policy.decide`, `amendment.apply`, `sponsor.signoff`); and the design-change card on the mapping plan and on the Approve-the-mapping step (`design_change.approve` over the BLAKE3 fingerprint of the change document, then `design_change.apply`; only before sign-off 1, then the mapping is proposed again with `gate.plan`). Or the host methods themselves |
| 8 | Attach the external sign-offs | Interface (`Close act`, panel `Close the project`: role, reference and path of the signed document) or host method `signoff.attach` with `document_path`: the host reads the file, computes its BLAKE3 fingerprint, refuses a declared `document_hash` that differs and archives a copy under `projects\<id>\signoffs\` |
| 9 | Close the project: two signatures over the same act hash, one by a Supervisor and one by a Release, by **two different Windows accounts** (the same actor is refused with `SAME_ACTOR_BOTH_APPROVALS` unless the test-only `[runtime.security].allow_single_identity_close_for_tests` is set and declared in the event) | Interface (`Close act`, panel `Close the project`) or `crucible-cli project close --project <id>` once by each (the first names the extract decision: `--purge-extract --test-records-reason "<why>"` or `--retain-extract`) |
| 10 | Verify the audit trail at any time | `crucible-cli audit verify --project <id>` |

Several studies: `crucible-cli portfolio add --project <id> [--priority <1-9>] [--wave <w>]` enqueues a
project; `portfolio status [--blocked]` shows each study's derived state and next step (with `--blocked`, only
the studies that need a person); `portfolio set` changes priority, wave, dependencies (`--depends-on
<project>:<state>`), target cutover, hold (`--hold "<reason>"` / `--release`), capacity keys and wave windows
(`--wave-window W1=2027-03-01..2027-03-31`); `portfolio plan` is the dry schedule and writes nothing;
`portfolio report` writes a signed report. Nothing starts a step on its own: `portfolio run` is refused.

Other commands: `crucible-cli runs --project <id>` lists the runs; `crucible-cli goto` resolves an address or a
key to its row; `crucible-cli key rotate --project <id>` rotates the project data key (`key.rotate`);
`crucible-cli backup create --output <file>` writes a backup archive (`backup.create`);
`crucible-cli backup restore --archive <file> --target <new folder>` verifies and restores it into a new
folder (`backup.restore`); `crucible-cli purge --project <id>` executes the purge the close act declares
(`purge.execute`); `crucible-cli log rotate` rotates the application log (`log.rotate`). Every command
takes `--json`. The interface shows backup, restore, purge and key rotation on the Close act screen once
the close act exists.

The end-to-end tests in `crates/crucible-engine/tests/test_run_from_host.rs` run exactly this sequence
through the host's dispatch and are the worked example of every parameter.

## 6. Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Configuration or argument |
| 2 | A gate stopped |
| 3 | An invariant is broken |
| 4 | A service level was missed |
| 5 | The destination does not match |
| 6 | The plan is stale |
| 7 | Capability denied |
| 8 | A precondition of GATE 0 failed |
| 9 | Engine version incompatible |
| 10 | Internal |

### Refusals over the pipe

A failed call answers with a JSON-RPC error object: `code` (`-32000` for an application error; protocol
errors use `-32700`, `-32600`, `-32601`, `-32602`, `-32603`), `message` (the closed error code, such as
`PRECONDITION_FAILED`, never a cell value) and `data`. `data` always carries `exit_code` (the code of the
table above) and may carry `reason_code` and `address`. It also carries these fields when they apply
(absent when empty):

| Field | Shape | What it is |
| --- | --- | --- |
| `reason` | closed error code or reason code | Stable reason of the failure (`PRECONDITION_FAILED`, `CAPABILITY_DENIED`, …), else the closed error code |
| `detail` | English sentence | Names the check that failed; never a cell value. A refused GATE 0 reads for example `GATE 0: 1 blocking assertion failed: #2 bitlocker` |
| `failed` | list of `{ "id": number, "name": text }` | The blocking GATE 0 assertions that failed, in assertion order |

None of these fields carries a cell value. The engine host logs the refusal as a `METHOD_REFUSED` record
with the method, the actor's SID, the error and reason codes and, when present, the `detail` sentence as
its address. The interface keeps the structured fields, explains the refusal in plain words (title,
cause, the failed checks and the next step) and folds the codes into the technical detail of the panel
(`guides/USER_GUIDE.md` §4).

## 7. The data root

| Path | What it is |
| --- | --- |
| `config\roles.toml` | The roles |
| `keys\` | The installation's signing key (`signing.key`, `signing.pub`), each project's digest key (`<project>.k`) and age data key (`<project>.data`), the idempotency keys and the archive identity, each wrapped with the Windows account's DPAPI |
| `state\host.db` | A cache. It can be rebuilt from the chains |
| `studies\<id>.toml` | The configuration of a study written by the new-study wizard (`project.draft`); `project.json` records its path |
| `logs\app\engine.log` | One `key=value` line per event, closed vocabulary, no free text and no cell value. Rotating `FileLogSink`: at 10 MiB `engine.log` becomes `engine.log.1`, up to 5 rotated files are kept; `log.rotate` rotates it on demand |
| `projects\<id>\project.json` | The project |
| `projects\<id>\audit\chains\project.jsonl` | The audit chain |
| `projects\<id>\preflight\<n>.json`, `audit\<n>.json` | Sealed, signed results of the preconditions and of each verification |
| `projects\<id>\extracts\<hash>\` | The immutable extract. Snapshot, profile tables and the side streams (`sidestreams/queries.csv.age`, `attributes.csv.age`, `signatures.csv.age`) are encrypted with age to the project data key (`*.age`), as are the GATE 1 tmp runs and spills under `tmp\`; `manifest.json` keeps plaintext hashes and lengths (`unencrypted: false`). The load-package CSVs and the `vaultsim` readback extracts remain plaintext (see `statements/KNOWN_LIMITATIONS.md`) |
| `projects\<id>\runs\<run>\` | The run: its state machine, plan, decisions, sign-offs, sealed B (`b\outcomes.json.age`, `b\events.json.age`), the load package, the rehearsal and the readback. Sealed B and signed decisions are encrypted with age to the project data key; package CSVs and readback extracts of `vaultsim` are currently plaintext |
| `projects\<id>\archive\` | The loss register, the audit archive document and the legacy trail as `.age` files |
| `projects\<id>\signoffs\` and `signoffs.json` | External sign-off documents archived under their BLAKE3 digest, and the list of attached sign-offs (role, reference, document hash) |
| `projects\<id>\close_act.json` | The close act; a superseded act is kept as `close_act.<n>.json` |

The data root must not be in a synchronised folder; the first precondition refuses it.

## 8. What the preconditions check

Sixteen assertions, always listed. Evaluated and blocking: the data root is not synchronised, the volume
is BitLocker-protected, the executables' signature profile, the project key unwraps, Windows Error
Reporting is off, free disk space, and at run level the contracts, the run lock and the destination's
identity. **Reported as `DEFERRED`, never as passed:** the egress firewall, listening sockets, clock
synchronisation, the clipboard policy, a pending restart and the release calendar.

At run level, assertion #6 (`identity_contracts`, blocking) is evaluated at `gate.plan`: the plan is
refused until `contract.snapshot` has recorded a contract for each destination identity that matches the
project's accepted contract (`crates/crucible-engine/src/preflight.rs`, `contract_assertion`).

## 9. Operations, data at rest and what does not exist

W6 and W7 are implemented as host methods and CLI verbs:

| Operation | Host method | Command line | What it does |
| --- | --- | --- | --- |
| Key rotation | `key.rotate` (`KEY_ROTATE`, Supervisor or Release) | `crucible-cli key rotate --project <id>` | Generates a new age data key for the project, re-encrypts every project `.age` file, replaces `keys\<project>.data` and records `DATA_KEY_ROTATED` with the old and new fingerprints |
| Backup | `backup.create` (`BACKUP`, Operator, Supervisor or Release) | `crucible-cli backup create --output <file>` | Writes one archive with a signed `crucible.backup.v1` manifest (size and BLAKE3 of every file, chain heads, signing public key) and records `BACKUP_TAKEN`. The archive adds no encryption of its own: files are copied as stored on disk |
| Restore | `backup.restore` (`BACKUP`) | `crucible-cli backup restore --archive <file> --target <new folder>` | Verifies the manifest signature against the installation's signing key and every file, refuses a non-empty target, writes into the new folder, runs `audit verify` on each project and records `RESTORE_VERIFIED` |
| Purge | `purge.execute` (`PURGE`, Release) | `crucible-cli purge --project <id>` | Only on a CLOSED project and after the purge hold: deletes what the close act lists for purge, keeps the retention set (chains, manifests, plans, reports, acts, ledger, archive, signatures), cleans `tmp\` and records `PURGE_EXECUTED` |
| Log rotation | `log.rotate` (`CONFIG_CHANGE`, Operator or Supervisor) | `crucible-cli log rotate` | Rotates `logs\app\engine.log` now; `FileLogSink` also rotates automatically at 10 MiB keeping 5 rotated files |

The interface shows backup, restore, purge and key rotation on the Close act screen once the close act
exists.

Still not implemented: moving an installation to another machine by restoring over a live data root
(`backup.restore` only writes into a new folder; the keys stay wrapped by the DPAPI of the account that
runs the host and the manifest must be signed by the installation's own signing key), an egress broker
executable, and a built or installed MSI (the per-user WiX source and the portable bundle script are
under `delivery/install/` and `delivery/release/`). The load-package CSVs and the `vaultsim` readback
extracts are still written in plaintext; see `statements/KNOWN_LIMITATIONS.md` for the full list.

## 10. Validation listings

`tools/listings/` is a separate validation kit for a closed migration run. It reads the legacy source
package (SAS XPT, CSV queries and attributes, ODM XML), the host workspace (destination `vault.db`,
close act, loss register, run decisions) and the destination extract, and builds one SQLite review
database. Plain SQL listings then produce a CSV and a summary per listing. It is standard-library
Python and SQLite only, independent of the Rust engine.

Three commands, from `tools/listings/`:

```bash
python build_review_db.py --source <package_dir> --run-root <workspace_dir> --project <project_id> --out <review.db>
python run_listings.py --db <review.db> --sql sql --out <output_dir>
python -m pytest test_listings.py --basetemp <temp_dir>
```

Each listing has `severity` (ERROR, WARNING, INFO) and `expect` (empty or rows). Status meanings:

- `PASS`: an `expect: empty` listing returned no rows.
- `FINDING`: an `expect: empty` listing returned rows, or an `expect: rows` listing returned none.
- `INFO`: an `expect: rows` inventory listing returned rows as expected.

Exit code of `run_listings.py` is 0 unless an `expect: empty` listing at or above the failure threshold
returned rows. The default threshold is `ERROR`; `--fail-on WARNING` includes warnings. `build_review_db.py`
exits non-zero if an XPT file cannot be parsed or its row count differs from `package.json`.
`tools/listings/README.md` lists the 60 listings (S, R, V) and their limits.

## 11. Installing from the bundle

The portable bundle folder needs no installer or administrator rights. Its layout, requirements,
configuration steps (including the configuration search order and the Python resolver order), and what
it does not contain are in `delivery/install/INSTALL.md`. Building the bundle and its optional embedded
Python runtime is described in `delivery/install/BUILD_BUNDLE.md`.
