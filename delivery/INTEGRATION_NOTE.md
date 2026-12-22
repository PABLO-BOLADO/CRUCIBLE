# Integration note — bringing CRUCIBLE into a Veeva Vault environment (or another EDC)

This note is for the engineering and quality team that receives the package and has to decide, in
detail, what it would take to use CRUCIBLE against a real Veeva Vault study or another EDC system.
It states plainly what arrives working, where the integration boundary is, what work each step
requires, who supplies what, and how each step is proven. Nothing here is a sales estimate: the
size figures come from the modules that exist, and the acceptance tests are the ones written for the
delivery.

Read alongside: `EXECUTIVE_SUMMARY.md` (what it is, in five minutes), `statements/KNOWN_LIMITATIONS.md`
(what it does not do), `ROADMAP_TO_PRODUCTION.md` (the workstreams and their state),
`RESULTS.md` §14 (the measured runs, the signed release and the IQ/OQ/PQ records) and
`validation/VALIDATION_PACKAGE.md` (the qualification protocols and the static inventory).

## 1. What arrives working, with no integration

The portable folder (`CRUCIBLE-portable-0.1.0.zip`) and the per-user MSI install and run on
Windows 10/11 x64 with no administrator and no network socket. They carry the whole migration
engine, the interface and the command line, and they migrate the synthetic and open studies from a
legacy extract to the simulated target end to end: GATE 0 to GATE 5.5, the two auditors, the audit
ledger, the loss and exclusion register, the design-change proposals, the readback and the signed
close act.

The target exercised is `vaultsim`, a local Python test double built from public documentation.
CRUCIBLE has never connected to a real Vault and never loads into one. The executed records
(IQ, OQ and PQ of 2026-12-22) are on the machine that produced them; the protocols and runners are
in `validation/`.

What is proven on this machine, and how: one signed linear history; 1,294 tests passed in the
OQ and PQ records (0 failed, 65 `#[ignore]` end-to-end host runs executed separately); the three-set
resident run closed through the host on the full C_massive study (1,279,000 source rows, 10,818,150
values read back equal); the release built, signed with a test certificate, installed, first-started,
uninstalled and qualified.

## 2. The boundary: three adapters, and everything else stays

The whole of CRUCIBLE except three adapters is independent of the vendor's system and needs no
change when the target becomes real:

| Boundary | What exists today | What the integration adds |
| --- | --- | --- |
| **Target destination** (sink) | Seven sinks declared in `crates/crucible-load/src/sinks.rs`, all marked `implemented: false`: `sink_edc_migrator_package`, `sink_edc_api`, `sink_edc_internal`, `sink_vault_objects`, `sink_file`, `sink_sql`, `sink_generic`. The engine accepts only `target_kind = "simulated"` (`crates/crucible-engine/src/gates.rs:359`). The egress broker (`crates/crucible-broker`) sends plain HTTP to `127.0.0.1` only; TLS and the certificate-name allow-list are not built | One sink implemented against the vendor API (recommended: `sink_vault_objects` or `sink_edc_api`), credentials from the wrapped store, TLS and host allow-list in the broker, and a target kind other than `simulated` accepted by the gates |
| **Study design** | Only CRUCIBLE's own `crucible-cde-like` format is read (`crates/crucible-load/src/cde.rs`, `CDE_FORMAT`); a vendor Casebook Design Export is refused, and so is an SDS | A reader that turns the vendor's design export (Casebook Design Export, optionally the SDS) into the same internal design model, or an exporter on the vendor's side |
| **Source exports** | Readers for `generic_odm` (CDISC ODM 1.3.2 metadata + SAS XPT), `rave` (ODM with Medidata `mdsol:` shape), `inform` and `generic_csv`, wired to the host from public documentation; tested on synthetic sets and on public IST-1 in the Rave shape. `sas7bdat`, Excel, SQLite, Parquet and ODBC are library only | Verification against real exports; `sas7bdat` and any other export shape the first study uses; a host profile for the reader each study needs |

Everything else is target-agnostic and already tested: canonical encoding and hashing, the mapping
plan and its triage, the 17 transform operations and the rulepack, Auditor 1 and Auditor 2 (Python,
independent), GATE 4 checks against the design, the rehearsal, the value-level readback comparison,
the loss register, the design-change lifecycle, the signed hash-chained ledger, the role model and
the capability checks, the close act, the interface and the CLI.

## 3. Work packages

Sizes are order-of-magnitude engineering effort for one developer familiar with the Rust code,
anchored to the modules that already exist; they exclude vendor-side approval, legal review and
formal sign-off. The vendor's own estimate replaces them.

### I-1 — Design ingestion (do this first)

- **Why first:** GATE 4 checks every value against the study design and GATE 5 builds the package
  from it, so nothing is more than a rehearsal until the real design is read.
- **Today:** `cde.rs` (812 lines) reads `crucible-cde-like`; fixtures `testdata/V_vault` and
  `testdata/V_ist` are written in it.
- **Work:** obtain a design export from a vendor sandbox and write the adapter into the internal
  model (`crates/crucible-load/src/cde.rs`, `sds.rs`): dataset and item definitions, code lists,
  edit-check references, repeating forms, site structure.
- **Proven when:** the real design loads without hand-editing; the golden fixtures still load; the
  design-change path (`DC-…`) still applies and verifies; GATE 4 reports the same classes of
  finding on a synthetic study as before.
- **Indicative size:** 3–8 days, of which most is reading the vendor format.

### I-2 — Destination sink and the network path

- **Today:** `edc_api.rs` (686 lines) and `vault_objects.rs` (393 lines) shape the calls and parse
  the answers of the public Vault API without sending them; `internal.rs` (344 lines) is the
  interface for the vendor's own loader; `gate5.rs` (390 lines) and `gate55.rs` (162 lines) drive
  load and readback against the double; the broker is 968 lines on loopback HTTP.
- **Work:** choose one sink (the design supports four; a first delivery needs one). Implement
  authentication and session handling for the vendor API, create/upsert/exists/readback of
  casebooks and items, error and retry handling; take credentials from the KEK-wrapped store
  instead of the environment; add TLS and the certificate-name allow-list to the broker; let the
  gates accept a real `target_kind`; decide whether the load goes through the broker or through the
  vendor's own loader (`sink_edc_internal`).
- **Proven when:** a synthetic study (A_control is the smallest) loads into a vendor sandbox through
  the host, reads back with 0 differences, `audit verify` passes, and the close act closes. The
  same run against a sandbox with study rules on and off gives the rule-effect classification.
- **Indicative size:** 10–20 days, plus the vendor's sandbox availability and API user.

### I-3 — Source exports

- **Today:** the host reads the four profiles above; `rave.rs` (1,303 lines), `odm.rs` (765) and
  `sas.rs` (1,097) are tested on synthetic and public data; nothing has been checked against a real
  customer export; the re-extraction diff by key is written but nothing reads it yet.
- **Work:** run a real (sponsor-supplied, in the sponsor's environment) Rave or InForm export through
  the reader, fix what it reveals, add `sas7bdat` and the library readers as the first study needs
  them, and add the reader of the diff if re-extraction with a delta is wanted.
- **Proven when:** the first study's extract produces the same set of subjects, events and item
  values as the sponsor's own count for that export, with the loss register explaining any
  difference.
- **Indicative size:** 3–10 days, depending on the export shape the sponsor provides.

### I-4 — Signing, identity and the precondition on signatures

- **Today:** the release executables and the MSI are signed with a self-signed **test** certificate
  (`CN=CRUCIBLE Test Code Signing`, thumbprint `A7A10EF6C07D90AE33511A38030171AF58B1D423`, valid
  until 2027-12-22, not trusted on a machine that does not trust it). The engine's Authenticode
  chain verification is not implemented, so GATE 0 keeps reporting the `dev_unsigned` profile and
  the shipped config sets `allow_dev_unsigned = true`; every report is therefore marked NOT VALID
  FOR PRODUCTION. Per-user signatures already exist: an ECDSA P-256 key in the Windows software key
  store (not a TPM) and Windows re-authentication (SSPI) before the acts of the reauth list.
- **Work:** a commercial code-signing certificate, `WinVerifyTrust` in `crates/crucible-engine/src/platform.rs`
  (812 lines) with the publisher thumbprint pinned, the precondition rejecting an unsigned or
  foreign binary, `allow_dev_unsigned = false` in the production configuration; optionally TPM or
  HSM wrapping for the keys.
- **Proven when:** a signed build passes GATE 0 with `allow_dev_unsigned = false`, a binary with a
  different signer or a tampered file is refused, and the reports are no longer marked draft.
- **Indicative size:** 2–5 days after the certificate exists.

### I-5 — Memory at the largest scale

- **Today:** measured, and above the target: peak working set **11,243.1 MiB** and peak private
  commit **14,046.0 MB** on C_massive (1,279,000 rows, 10,818,150 values), against the 6 GB target
  of the plan (`RESULTS.md` §7, §14.2). The three-set resident run also stayed resident overnight.
- **Work:** stream GATE 3 instead of holding B in memory, spill the large joins to disk, chunk the
  readback comparison; or, if the deployment machine has the memory, revise the target. That is a
  decision for the deployment owner, not for the code.
- **Proven when:** the same host test (`test_run_from_host::the_three_sets_migrate_into_one_resident_vault`)
  passes with a sampled peak below the agreed budget and the same step roots and vault figures.
- **Indicative size:** 5–15 days, then one long run to confirm.

### I-6 — Deployment and formal qualification

- **Today:** IQ of the portable folder and of the per-user MSI run on this machine (11 checks,
  17 checks, 11 after uninstall); OQ and PQ have 13 and 14 suites, 1,294 tests passed, 82 of 83
  requirements (one, `REQ-ENG-3`, has no test), 0 deviations. No independent reviewer has signed
  them; the Windows Sandbox clean-room test is prepared (`delivery/release/sandbox/`) and not run
  because Windows Sandbox is not available here.
- **Work:** run the IQ on a clean VM in the customer's environment (the same `iq_verify.ps1`
  commands), run the OQ and PQ under the customer's procedures, obtain the reviewer sign-off and
  sign the records. The protocols are written and the runners are in `delivery/validation/`.
- **Proven when:** the three records carry the reviewer's signature and the inventory/matrix move
  from `to be executed` to executed.
- **Indicative size:** 3–5 days of engineering plus the reviewer's time.

### I-7 — Study onboarding (every study, repeatable)

Each study needs its inputs, supplied by the operator or the sponsor. Nothing about this changes
for a real target except the quality bar of the documents:

| Study input | What it is | Who owns it |
| --- | --- | --- |
| mapping template | Which source column goes to which item, proposed first by template (`mapping_template.json`) | Sponsor / migration team |
| rulepack seed | Declared ranges, required columns, text checks (`rulepack_seed.json`, units) | Sponsor / migration team |
| study bindings | The identity of the study, dataset and event names (`study_bindings.json`) | Migration team |
| design | The target design in the format of I-1 (`design`), or the vendor export once I-1 is done | Vendor / study designer |
| site table | Site identifiers and names (`sites.csv`) | Sponsor |
| design-change folder | Approved design-change documents (empty at the start) | Migration team |
| configuration | `crucible.toml` (`[runtime]`, `[source]`, `[project]`, `[study]`) and `config/roles.toml` with the real Windows SIDs of the four roles | Operations |

Roles: `Operator` and `Supervisor` run the steps and sign the mapping; `Auditor` verifies; `Release`
approves the load, records go/no-go and signs the close with a second identity. The twelve acts and
their evidence are in `guides/OPERATOR_GUIDE.md` and `guides/USER_GUIDE.md`.

Indicative effort per study: 0.5–2 days of the migration team, plus the sponsor's decisions on the
mapping and the loss register.

## 4. Who supplies what

| Item | Author / CRUCIBLE | Vendor engineering | Sponsor / study team |
| --- | --- | --- | --- |
| A sandbox Vault tenant and an API user with the rights of a migration | — | Supplies | — |
| A Casebook Design Export for a sandbox study | — | Supplies | — |
| A real export (or sample) of a legacy study in the sponsor's environment | — | — | Supplies |
| The exchange format for the design export | — | Confirms | — |
| The chosen sink (Migrator package / API / objects / internal loader) | — | Decides | — |
| Code-signing certificate | — | Supplies (their certificate or the author's) | — |
| Credentials handling policy for the destination | — | Decides | — |
| Which roles are who in the customer's organisation | — | — | Decides |
| Acceptance for the first pilot, and the formal validation plan | — | Agrees | Signs |
| The reference rules, mappings and regression data for the target | — | Supplies | Supplies |

## 5. Deployment checklist for the target machine

- Windows 10 or 11 x64; Microsoft WebView2 Runtime (included in Windows 11); no external Python
  is needed (the bundle embeds CPython 3.12 with `tzdata`).
- A **BitLocker-encrypted volume** for the data root and a folder **outside synchronised storage**
  (OneDrive, Dropbox, Google Drive, iCloud). GATE 0 refuses anything else; the three
  `[runtime.security]` keys cannot be turned off in the configuration.
- A data root outside the program folder (default `%LOCALAPPDATA%\CRUCIBLE\data`) with enough free
  disk for the study; for C_massive the run wrote several GB of working files.
- Install the per-user MSI (`%LOCALAPPDATA%\Programs\CRUCIBLE`, Start Menu shortcut, no
  administrator, no service, no firewall rule, no HKLM value) or run the portable folder.
- On first start the host creates the data root: `config\roles.toml` for the account that started it
  (replace with the real SIDs of the four roles), `keys\` (DPAPI-wrapped), `state\host.db` and
  `projects\prj_demo`. An engine log is at `logs\app\engine.log`.
- Outbound network: **this build opens no socket** (dependency policy in `deny.toml`); the firewall
  check of GATE 0 is reported as `DEFERRED`, never as passed. A production install adds the
  outbound rule for the destination host once I-2 lands.
- Operations: backup and restore (`backup.create` / `backup.restore`), purge after close
  (`purge.execute`), log rotation, key rotation (`key.rotate`). Controls are in `guides/OPERATOR_GUIDE.md`.

## 6. Questions to settle before starting

Answers to these decide the shape of the work; leaving them open would waste both teams' time.

1. **Which way into the vault?** Through the vendor's Migrator package (the shape CRUCIBLE writes
   today), through the Vault API, through the objects API, or through the vendor's own loader called
   as a service. The design supports all four; the first integration should pick one.
2. **What design export can the vendor give?** Format, version and whether an SDS accompanies it.
   (Today only CRUCIBLE's own `crucible-cde-like` is read.)
3. **What does the first legacy export look like?** The source system, the export shape, and
   whether `sas7bdat` or an Excel file is needed for the first study.
4. **Which version of the Vault API and which sandbox?** A sandbox tenant, an API user, the API
   version, and the rate and size limits of one migration job.
5. **Who are the four roles in the customer's organisation?** Two different people for the close
   act are mandatory (the same actor is refused unless the test-only switch is used).
6. **What memory budget does the deployment machine have?** Whether the 6 GB target stands or the
   deployment machine has more.
7. **What does the vendor's validation require?** Which SOP, which record format, who signs, and
   whether the reviewer's sign-off can be on the documents in `delivery/validation/`.

## 7. Suggested sequence and go/no-go

| Phase | What proves it | Decision |
| --- | --- | --- |
| A — Review on a workstation | Read, install the portable folder or the MSI, run the demo study and the guides, rebuild from source (`RESULTS.md` §14, `validation/`) | Continue if the approach fits your migration process |
| B — Sandbox connectivity | I-1 (design) and I-2 (sink) proven on a sandbox tenant with A_control | Continue to a pilot if a synthetic study closes with 0 readback differences |
| C — Sponsor pilot | I-3 (the sponsor's real export), one study, in the sponsor's environment, under I-6 protocols | Continue to validation if the sponsor accepts the loss register and the rule-effect classification |
| D — Validation and sign-off | IQ on a clean VM, OQ/PQ under the vendor's procedures, reviewer sign-off, production certificate | Ready for production use under the vendor's own procedures |

## 8. Where the code is

| Area | Where | Size |
| --- | --- | --- |
| Engine host, gates, preflight, ledger wiring, interface back end | `crates/crucible-engine/` | ~35,000 lines |
| Readers, mapping plan, transform, gate 2 to 4, lineage, package | `crates/crucible-pipeline/` | ~59,000 lines |
| Canonical encoding, taxonomy, contracts, schemas, portfolio | `crates/crucible-core/` | ~15,000 lines |
| Sinks, design reader, package writer, readback | `crates/crucible-load/` | ~7,400 lines |
| Independent Python verifier (Auditor 2) | `verifier-py/` | ~9,900 lines |
| Egress broker (loopback HTTP) | `crates/crucible-broker/` | ~1,000 lines |
| Command line | `crates/crucible-cli/` | ~1,400 lines |
| Interface (Tauri 2 shell and web UI) | `ui/` | ~9,000 lines |
| Test data, generators, simulated target | `testdata/` | — |
| Delivery documents, guides, deck and video | `delivery/` | — |
| Design documents, kept as written | `docs/` | — |

The three adapters of §2 are `crates/crucible-load/` (sink and design) and
`crates/crucible-pipeline/src/source/` (readers). The rest of the code needs no change to run
against a real target once those three exist.
