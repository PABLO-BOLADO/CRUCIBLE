# Installing the CRUCIBLE portable bundle

> For the all-in-one portable folder and ZIP (no installation at all: unzip and run
> `bin\crucible-ui.exe`), start with [`delivery/release/QUICKSTART.md`](../release/QUICKSTART.md);
> the packaging script is [`delivery/release/build-portable.ps1`](../release/build-portable.ps1)
> (see [`BUILD_BUNDLE.md`](BUILD_BUNDLE.md) §4).

This folder is a **portable bundle**: copied to a Windows machine it needs no
installer, no service, no registry change and no administrator rights. It opens
no network socket. This document states what the bundle does and does not
contain; nothing here is done automatically by `cargo xtask bundle`.

The installation layout is: the bundle folder is the parent of `bin\`.

```text
<bundle>\
  bin\                  crucible-engine.exe, crucible-cli.exe, crucible-ui.exe
  config\               crucible.toml (you create it from the example)
  runtime\python\       embedded Python interpreter (only when BUNDLE.json says python_runtime: true)
  share\verifier-py\    Auditor 2, the independent Python verifier
  share\vaultsim\       the simulated destination (demo only)
  share\guides\, share\statements\
  scripts\machine-steps.ps1
  INSTALL.md, BUNDLE.json
```

## 1. Contents

| Path | What it is |
| --- | --- |
| `bin\crucible-engine.exe` | The engine host. One per machine; owns the data root and serves the local named pipe `\\.\pipe\crucible` |
| `bin\crucible-cli.exe` | The command line, a client of the host |
| `bin\crucible-ui.exe` | The Tauri 2 interface, when it was included in the bundle |
| `runtime\python\` | The embedded CPython 3.12 interpreter, when `BUNDLE.json` has `"python_runtime": true` |
| `share\verifier-py` | Auditor 2, the independent Python verifier (`crucible_verifier`) |
| `share\vaultsim` | The local Python test double of the destination (demo / simulated target only) |
| `share\guides`, `share\statements` | The operator, user and security guides and the known limitations |
| `config\crucible.example.toml` | Example study configuration |
| `config\roles.example.toml` | Example role assignment |
| `scripts\machine-steps.ps1` | Prints the machine steps a production installation would apply (dry-run only) |
| `BUNDLE.json` | Every file with its size, SHA-256 and BLAKE3 digest, the engine version and `python_runtime` |

The JSON Schemas of `schemas/` are **not** in the bundle: the engine embeds
the ones it validates against at build time (`include_str!`), and neither
`verifier-py` nor `vaultsim` reads them at run time. The Unicode tables and the
pinned time-zone table are compiled into the executables.

## 2. Requirements

| Requirement | Why | In the bundle? |
| --- | --- | --- |
| Windows 10 or 11, x64 | Only Windows APIs are implemented (named pipe, DPAPI, registry) | — |
| WebView2 Runtime | The Tauri 2 interface uses it. It is included in Windows 11; on Windows 10 it may need Microsoft's Evergreen bootstrapper | **No** |
| Microsoft Visual C++ 2015-2022 Redistributable (x64) | Only if the executables were built with the default dynamic C runtime (`VCRUNTIME140.dll`). A production bundle built with `+crt-static` (`BUILD_BUNDLE.md`) does not need it | **No** |
| A Windows account | The actor of every act is the caller's Windows account, read from the pipe | — |
| A BitLocker-encrypted volume | GATE 0 checks it (BitLocker probe). The extract does not start on a volume that is not encrypted, and `require_bitlocker = false` is refused | — |
| A data root outside synced folders | GATE 0 refuses OneDrive, Dropbox, Google Drive, iCloud and similar paths | — |
| Free disk space | Checked by GATE 0 #14 | — |
| Python 3.11 or newer | Only if `BUNDLE.json` has `"python_runtime": false`. When the runtime is embedded (`runtime\python\python.exe`) no external Python is needed. Auditor 2 and `vaultsim` use `tomllib`, so 3.11+ is required | **Optional**: `runtime\python\` when built with `--python-runtime` |

`verifier-py` and `vaultsim` import **only the Python standard library** (the
verifier carries its own BLAKE3 in `blake3.py`; `vaultsim` uses `sqlite3`,
`csv`, `json`, `zoneinfo`, ...). The one third-party package is `tzdata`
(pure data): `zoneinfo` needs the IANA time-zone database and Windows does not
ship one. The embedded runtime includes it; with an external Python, run
`python -m pip install tzdata` once. The
`testdata\requirements.lock` of the repository is for the test-data generators
(pytest, pandas, pyarrow/pyreadstat, faker), not for the product.

## 3. Setting it up without administrator privileges

Pick a folder that is not synchronised, for example `C:\CRUCIBLE`, and a data
root on a BitLocker volume, for example `C:\CRUCIBLE-data`. The host creates
the data root if it can.

1. Copy the bundle folder and note its absolute path (`<bundle>` below).
2. **Configuration.** Copy `config\crucible.example.toml` to
   `config\crucible.toml` and edit at least `[runtime].data_root`, `[source]`
   and `[project]`. The host finds `<exe dir>\..\config\crucible.toml`
   automatically, so with the bundle layout no `--config` is needed.
3. **Roles.** On the first start the engine host writes
   `<data_root>\config\roles.toml` for the Windows account that started it,
   with Operator, Supervisor, Auditor and Release (a one-account demo setup; an
   existing file is never overwritten). For more than one account, copy
   `config\roles.example.toml` to `<data_root>\config\roles.toml` and replace
   the placeholder SIDs with the real Windows SIDs (`whoami /user`). The host
   reads `roles.toml` **only** under the data root, never from the bundle.
4. **Start the engine host:**

   ```text
   <bundle>\bin\crucible-engine.exe
   ```

   The host keeps running when every client closes. It is a console program:
   started from a console it stays attached to it, writes its start-up errors
   there (a missing or invalid configuration, a second host) and ends when
   that console is closed; its log is `<data_root>\logs\app\engine.log`. A second host on the same machine exits with code 10. To stop it,
   end the process.

   How the host finds its configuration: `--config`, then the environment
   variable `CRUCIBLE_CONFIG`, then `<exe dir>\config\crucible.toml`,
   `<exe dir>\..\config\crucible.toml` (the bundle layout), and the repository
   layout `<exe dir>\..\..\config\crucible.toml` and one folder above.
   The CLI starts the host itself when none is listening. If the command
   received `--config`, it passes that same file to the host as `--config`;
   otherwise the host resolves its configuration as above.
5. **Python parts.** When `BUNDLE.json` has `"python_runtime": true`, nothing
   has to be configured: Auditor 2 resolves the interpreter and the verifier
   package in this order:
   (a) `CRUCIBLE_VERIFIER_PYTHON` and `CRUCIBLE_VERIFIER_PY` if set;
   (b) the installation layout `<exe dir>\..\runtime\python\python.exe` and
       `<exe dir>\..\share\verifier-py` when those files exist;
   (c) the development fallback (`python` on `PATH` and the repository's
       `verifier-py` path compiled into the host).

   If the bundle has no embedded runtime, install Python 3.11+ and set:

   ```text
   set CRUCIBLE_VERIFIER_PYTHON=C:\Python312\python.exe
   set CRUCIBLE_VERIFIER_PY=<bundle>\share\verifier-py
   ```

   For the simulated target, set in `[study]` of `crucible.toml`:
   `target_kind = "simulated"`, `target_module = "vaultsim"`,
   `target_pythonpath = "..\\share\\vaultsim"` and `target_python` to the
   Python interpreter. **`target_pythonpath` is resolved relative to the
   configuration file** (`gates.rs`), so `..\share\vaultsim` from
   `config\crucible.toml` is the bundle's `share\vaultsim`.
   **`target_python` is passed as written to the process launcher (`gates.rs`
   does not resolve it), so it must be an absolute path or a name on `PATH`;
   a path relative to the TOML is not resolved.** With the embedded runtime,
   use an absolute path to `<bundle>\runtime\python\python.exe`.
6. **Interface.** Start `<bundle>\bin\crucible-ui.exe`. It looks for
   `crucible-engine.exe` next to its own executable, the same name the CLI and
   the host use; `CRUCIBLE_ENGINE_IMAGE` overrides the expected image path if
   the host lives elsewhere. There is no second host name.
7. **Command line.** Run `<bundle>\bin\crucible-cli.exe --help`. (Earlier
   guides named it `crucible.exe`; the compiled name is `crucible-cli.exe`.)

## 4. Connectors: what the product reads and writes

CRUCIBLE opens no network socket. The "connectors" it needs are local
read/write paths:

- **Source (legacy package), read-only.** `extract.start` reads the profile the project declares:
  `generic_odm` (CDISC ODM 1.3.2 metadata XML plus SAS XPT datasets), `rave` (ODM with the Medidata
  `mdsol:` shape), `inform` and `generic_csv`. The operator declares the location in `[source].path`
  (or the study package). They are tested on synthetic sets and on the public IST-1 trial data in
  the Rave shape; none has been checked against a customer export. The Excel, SQLite, Parquet and
  ODBC readers are library-only and have no host profile. ODBC, if ever used, would also need the
  vendor driver installed (`odbc32.dll` is a Windows component).
- **Destination, write.** The engine writes a package in `vaultsim`'s own
  template format (`crucible-vaultsim-template/1`), built from public
  documentation and never validated against the real EDC Migrator (and the
  rehearsal/readback results) under the data root. All seven declared sinks
  are marked `implemented: false`: **no real Vault or destination API is
  implemented**. Rehearsal, load and readback run only against the local
  `vaultsim` Python double (`target_kind = "simulated"`); any other
  `target_kind` is refused. The target directory must be writable. The design
  reader accepts only CRUCIBLE's own `crucible-cde-like` format
  (`crates/crucible-load/src/cde.rs:44`); a real Vault Casebook Design Export
  is refused.

The mapping template, rulepack, design, bindings and site table are study
inputs supplied and declared by the operator in `[study]`; none is shipped in
the bundle.

## 5. What a production installation adds (NOT included)

None of the following is in this bundle, and nothing in it changes the machine.
`scripts\machine-steps.ps1` only **prints** the steps below (dry-run by
default; it refuses to apply anything). The commands sketched there are for a
disposable machine or a signed-off production install.

- **Code signing.** This delivery signs the executables and the MSI with a self-signed **test**
  certificate (signature present, chain not trusted). Authenticode chain verification
  (`WinVerifyTrust`) is not implemented in this build (the probe reports `UNAVAILABLE` when a
  thumbprint is set), so GATE 0 still reports the `dev_unsigned` profile, accepts it only with
  `allow_dev_unsigned = true`, and marks the reports NOT VALID FOR PRODUCTION. A production
  installation signs every executable with the publisher's certificate and pins the publisher
  thumbprint.
- **TPM-backed key protection.** Keys (the installation signing key, project
  and idempotency keys, the archive identity) are wrapped with the Windows
  DPAPI of the account that runs the host. TPM sealing/KEK is not implemented.
- **Firewall rules.** GATE 0 reports the per-executable egress firewall block
  as `DEFERRED`, never as passed. A production install adds outbound and
  inbound block rules for the executables (the product opens no socket, so the
  rule is defence in depth).
- **Windows Error Reporting exclusions.** GATE 0 checks the WER registry
  policy; it is not changed by the bundle.
- **Windows service, ACLs.** There is no Windows service and the MSI of
  `delivery/install/wix/` is a per-user demonstration installer: it writes under
  `%LOCALAPPDATA%` and HKCU only, with no firewall rule, ACL change or HKLM value. Its
  installation qualification, and that of the portable folder, is recorded in
  `delivery/validation/` (see `IQ_PROTOCOL.md` and `delivery/RESULTS.md` §14.4).

## 6. Building the production bundle and its Python runtime

`BUILD_BUNDLE.md` in `delivery/install/` of the sources has the exact release
build commands with the static C runtime (`RUSTFLAGS=-C
target-feature=+crt-static`) and `prepare-python-runtime.ps1` builds
`runtime\python` from the official CPython 3.12 Windows embeddable package.

## 7. Checking the bundle

`BUNDLE.json` lists every file with its byte size, SHA-256 and BLAKE3 digest,
the engine version and `"python_runtime": true|false`. It is deterministic:
the same inputs give the same manifest, with no dates or machine paths. If
`"python_runtime"` is `false`, `runtime\python` is absent and an external
Python 3.11+ plus the two environment variables of §3.5 are required.
