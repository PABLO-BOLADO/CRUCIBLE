# Building a release bundle

These are build-machine steps, run by the release operator. They build files
and a folder only: nothing here changes the machine (no service, firewall,
registry, certificate or installer). The commands are not run by `xtask`.

## 1. Static C runtime (no VC++ Redistributable needed)

The workspace does not set `crt-static` (`.cargo/config.toml` must keep its
CI alias untouched). Build the release executables in a **separate target
directory** with `RUSTFLAGS` so that they do not depend on
`VCRUNTIME140.dll`:

```powershell
$target = Join-Path $env:TEMP "crucible-release-target"
$env:CARGO_TARGET_DIR = $target
$env:RUSTFLAGS = "-C target-feature=+crt-static"
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"

# Engine host and CLI (workspace root, offline and locked)
cargo build --release -p crucible-engine -p crucible-cli --locked --offline

# The interface is a separate workspace/crate graph (ui/)
$uiTarget = Join-Path $target "ui"
Push-Location ui
$env:CARGO_TARGET_DIR = $uiTarget
cargo build --release -p crucible-ui --locked --offline
Pop-Location

# Back to the workspace target for xtask
$env:CARGO_TARGET_DIR = $target
```

Verify with `dumpbin /dependents` (Developer Command Prompt) that
`crucible-engine.exe`, `crucible-cli.exe` and `crucible-ui.exe` do not import
`VCRUNTIME140.dll`; `api-ms-win-crt-*` are Windows 10/11 system components.
This build was **not executed** while preparing this document. The interface
still needs the WebView2 Runtime (included in Windows 11; on Windows 10 the
Microsoft Evergreen bootstrapper must be installed once).

## 2. Prepare the embedded Python runtime

`prepare-python-runtime.ps1` (same folder) builds a `runtime\python` directory
from an official CPython 3.12 "Windows embeddable package (64-bit)" zip that
you download from:

    https://www.python.org/ftp/python/3.12.10/python-3.12.10-embed-amd64.zip

The pinned release is **3.12.10**, the last 3.12 patch release with Windows
binaries (later 3.12 releases are source-only security releases). Its digests,
as checked for the delivered bundle:

| Digest | Value | Source |
| --- | --- | --- |
| MD5 | `fe8ef205f2e9c3ba44d0cf9954e1abd3` | python.org release page |
| SHA-256 | `4acbed6dd1c744b0376e3b1cf57ce906f9dc9e95e68824584c8099a63025a3c3` | the `messageDigest` of python.org's `.sigstore` bundle for the zip |

The SHA-256 must be passed to the script, which refuses a zip whose hash
differs. The script:

1. extracts the zip into the output directory;
2. edits `python312._pth` to add `..\..\share\verifier-py` and
   `..\..\share\vaultsim` relative to `runtime\python`, and enables
   `import site`. This is required because the Windows embeddable package
   ignores the `PYTHONPATH` environment variable when a `._pth` file is
   present, while the engine still passes the package directory through
   `PYTHONPATH`;
3. installs the wheels of a hashed requirements file into `Lib\site-packages`
   with `uv pip install --require-hashes --target`. For the product that file
   is `delivery/install/runtime-requirements.txt`, which holds one package:
   `tzdata`. `verifier-py` and `vaultsim` import only the standard library, but
   the standard library's `zoneinfo` (vaultsim's site-local times) needs the
   IANA time-zone database, which Windows does not provide.
   `testdata/requirements.lock` is for the test-data generators and is not part
   of a run-time bundle.

Command used for the delivered bundle:

```powershell
powershell -ExecutionPolicy Bypass -File delivery\install\prepare-python-runtime.ps1 `
  -EmbeddableZip C:\downloads\python-3.12.10-embed-amd64.zip `
  -Sha256 4acbed6dd1c744b0376e3b1cf57ce906f9dc9e95e68824584c8099a63025a3c3 `
  -OutputDir C:\build\runtime-python `
  -Requirements delivery\install\runtime-requirements.txt
```

## 3. Assemble the bundle

```powershell
cargo xtask bundle `
  --out C:\build\crucible-bundle `
  --bin-dir "$target\release" `
  --ui-exe "$uiTarget\release\crucible-ui.exe" `
  --python-runtime C:\build\runtime-python
```

Without `--python-runtime` the bundle is still written, `BUNDLE.json` carries
`"python_runtime": false`, and `INSTALL.md` says an external Python 3.11+ and
the `CRUCIBLE_VERIFIER_PYTHON` / `CRUCIBLE_VERIFIER_PY` variables are needed.

The result is a folder: copying it and filling `config\crucible.toml` and
`<data_root>\config\roles.toml` is the installation. Code signing, TPM and
firewall rules remain separate production steps (`scripts\machine-steps.ps1`,
dry-run by default).


## 4. Portable folder and ZIP (W8)

`delivery/release/build-portable.ps1` assembles the all-in-one portable package from the parts
built above. It does not compile anything and needs no administrator rights, registry, service,
firewall rule or installer:

```powershell
powershell -ExecutionPolicy Bypass -File delivery\release\build-portable.ps1 `
  -EngineExe "$target\release\crucible-engine.exe" `
  -CliExe "$target\release\crucible-cli.exe" `
  -UiExe "$uiTarget\release\crucible-ui.exe" `
  -PythonRuntime C:\build\runtime-python
```

Optional parameters: `-VerifierPy`, `-Vaultsim`, `-DemoStudy` (A_control by default),
`-DemoDesign` (V_vault by default), `-DemoVaultDb` (when omitted, the prepared
`V_vault\vault.db` is used if present; otherwise an empty simulated vault is initialised with the
embedded Python and `share\vaultsim`), `-Version`, `-OutDir` (must end in `CRUCIBLE-portable`),
`-Force`, and `-WhatIf`/`-DryRun` (lists every action without creating or changing anything;
missing inputs still fail with a clear message). The script produces:

```text
CRUCIBLE-portable\
  bin\                  crucible-ui.exe, crucible-engine.exe, crucible-cli.exe
  runtime\python\       the prepared embedded Python runtime
  share\verifier-py\    Auditor 2
  share\vaultsim\       the simulated target
  demo\                  demo study (A_control), its design and vault.db
  config\               crucible.toml (portable, relative paths), roles.example.toml
  README-FIRST.txt      copy of delivery\release\QUICKSTART.md
  SHA256SUMS.txt        SHA-256 of every file in the folder
CRUCIBLE-portable-<version>.zip   the folder zipped, with SHA256SUMS.txt beside it
```

The demo study (A_control) and the target design/vault (V_vault) are generated into a temporary
folder with `python -m crucible_testdata V_vault` then `python -m crucible_testdata A_control`
with `CRUCIBLE_TESTDATA_OUT` set to that folder (override the interpreter with `-GeneratorPython`;
otherwise `testdata\.venv` or `python` on PATH is used) whenever `source/package.json` or
`vault.db` is missing, and copied into `demo\`; the package never depends on generated data
already existing on the machine.

The portable config uses `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'` (a marker, no working-
directory-relative data root) and relative study/target paths. The engine contract stated in
`QUICKSTART.md` (implemented in the engine and the UI) is: expand `%VAR%` in `data_root`, the identity
`dsn` and the `[source]`/`[study]` paths, resolve every relative path against the config file's
directory, let the UI start the host hidden from `bin\` with `..\config\crucible.toml`, and on
first start create the data root, generate keys and open the demo. Never extract the ZIP or point
the data root into a synchronised folder (OneDrive, Desktop, Documents, Dropbox, Google Drive,
iCloud). Uninstall is deleting the bundle folder and the data root. The end-user instructions are
[`delivery/release/QUICKSTART.md`](../release/QUICKSTART.md), also copied into the package as
`README-FIRST.txt`.

## 5. MSI per user, aligned with the portable folder (W8)

`delivery/install/wix/` builds a per-user MSI from the same `CRUCIBLE-portable` folder. It needs no
administrator rights, installs into `%LOCALAPPDATA%\Programs\CRUCIBLE` with the same relative
layout, creates the Start Menu shortcut to `bin\crucible-ui.exe`, and uninstalls cleanly. It writes
no firewall rule, no service, no local group, no ACL change and no HKLM value; the data root
`%LOCALAPPDATA%\CRUCIBLE\data` is not created or removed by the MSI (the portable config marker and
the first-start contract (d) apply).

```powershell
# 1. Harvest the portable folder into BundleFiles.wxs
powershell -ExecutionPolicy Bypass -File delivery\install\wix\harvest-bundle.ps1 `
  -BundleDir C:\build\CRUCIBLE-portable -OutFile C:\build\wix\BundleFiles.wxs

# 2. Build the MSI (WiX 5; dotnet tool install --global wix --version 5.0.2 installs the CLI; the
#    release build on 2026-12-18 used 5.0.2 extracted from the wix NuGet package instead)
wix build C:\build\wix\Package.wxs C:\build\wix\BundleFiles.wxs `
  -arch x64 -d BundleDir=C:\build\CRUCIBLE-portable -d EngineVersion=0.1.0 `
  -o C:\build\out\CRUCIBLE-0.1.0-x64.msi

# 3. Add the MSI hash to the release folder SHA256SUMS.txt (the ZIP line is written by build-portable.ps1)
$h = (Get-FileHash C:\build\out\CRUCIBLE-0.1.0-x64.msi -Algorithm SHA256).Hash.ToLower()
Add-Content -Path C:\build\out\SHA256SUMS.txt -Value ("{0}  CRUCIBLE-0.1.0-x64.msi" -f $h)
```

`harvest-bundle.ps1` refuses a folder that lacks the portable pieces or whose `config\crucible.toml`
does not carry `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`. The exact WiX commands and the clean
uninstall expectations are in `delivery/install/wix/README.md`.

## 6. Test signing and the Windows Sandbox clean-room test (prepared, not run here)

`delivery/release/new-test-cert.ps1` writes a self-signed test code-signing certificate **only to a
`.pfx` file** (no certificate store is touched with the .NET `CertificateRequest` API; if that API is
unavailable it prints the manual `New-SelfSignedCertificate` commands to run inside a disposable
Windows Sandbox, because those do write to `Cert:\CurrentUser\My`). `delivery/release/sign-test.ps1`
signs the executables and the MSI with `signtool.exe` using the PFX and a password given as a
parameter (never in a file), then verifies them with `signtool verify /pa /v`; it fails with a clear
message when `signtool` is missing. Neither script was executed on the authoring machine.

`delivery/release/sandbox/CRUCIBLE-test.wsb` and `sandbox-test.ps1` prepare a clean-room test inside
Windows Sandbox: networking disabled, the input folder (ZIP, MSI, `SHA256SUMS.txt`, script) shared
read-only, an output folder for the report and MSI logs. The script verifies `SHA256SUMS.txt`,
extracts the ZIP, starts `bin\crucible-ui.exe`, waits for `\.\pipe\crucible`, checks that
`%LOCALAPPDATA%\CRUCIBLE\data` was created and opens the demo through `crucible-cli.exe`, then
installs the MSI per user, repeats the check from `%LOCALAPPDATA%\Programs\CRUCIBLE`, uninstalls and
checks that the installation, shortcut, Add/Remove entry, registry value and processes are gone
(recording that the data root is preserved by design and removing it as test cleanup). The portable
first-start contract (c)/(d) is implemented in the engine and the UI, so those checks are expected
to pass.

**Activating the Windows Sandbox optional feature is a step the user decides and performs** on their
machine (Windows Features: "Windows Sandbox"). Nothing in this repository enables it, installs
anything, or was run in it.

## 7. Offline verification of a built release folder

`delivery/release/verify-release.ps1` checks a finished release folder without network access and
without changing the machine. It is meant for the user as a last check before sharing or installing,
and `delivery/release/sandbox/sandbox-test.ps1` runs it inside Windows Sandbox when the script is
placed in the sandbox input folder.

```powershell
powershell -ExecutionPolicy Bypass -File delivery\release\verify-release.ps1 -ReleaseDir C:\build\out
# or check an already extracted folder without the ZIP:
powershell -ExecutionPolicy Bypass -File delivery\release\verify-release.ps1 -ReleaseDir C:\build\out -PortableDir C:\CRUCIBLE-portable
```

It prints PASS or FAIL for each check and exits 0 when all pass or 1 when any fails:

* **Outer `SHA256SUMS.txt`:** every listed file exists in the release folder and its SHA-256 matches;
  the portable ZIP is listed and, when an MSI is present, the MSI is listed too (`MSI present but not
  listed in SHA256SUMS.txt` is a FAIL).
* **Inner `SHA256SUMS.txt` of the ZIP:** the ZIP is extracted into a temporary folder; every listed
  file exists and matches, and every file of the package is listed (nothing unlisted).
* **Portable layout:** the required portable pieces are present (`bin\crucible-ui.exe`,
  `bin\crucible-engine.exe`, `bin\crucible-cli.exe`, `runtime\python\python.exe`,
  `share\verifier-py\crucible_verifier\__init__.py`, `share\vaultsim\vaultsim\__init__.py`,
  `demo\vault.db`, `demo\design\{cde.json,sites.csv}`, `demo\study\source\package.json`,
  `demo\study\template\{mapping_template.json,rulepack_seed.json,study_bindings.json}`,
  `demo\study\sites.csv`, `demo\study\design_changes\`, `config\crucible.toml`,
  `config\roles.example.toml`, `README-FIRST.txt`, `SHA256SUMS.txt`).
* **`data_root` marker:** `config\crucible.toml` sets `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`
  exactly; any other value is a FAIL.
* **Leak scan over every text file of the package:** user-profile paths (a drive letter, `Users`, then an account name), the account
  name of the computer that runs the check (read from `$env:USERNAME` at run time; the name is never
  written in the script), Windows SIDs `S-1-5-21-...`, e-mail addresses, and any `.env`, `.pfx` or
  `.key` file. A finding prints the file, the line and the kind (never the whole value) and fails the
  check.

The temporary extraction folder is removed at the end (`-KeepTemp` keeps it and prints the path).
The script was verified on temporary stubs in `%TEMP%`: a clean portable stub with ZIP, MSI and both
checksum files passes all checks (exit 0); a stub seeded with a user-profile path, the account name of
the executing computer, a SID, an e-mail address and `.env`/`.pfx`/`.key` files fails the leak and
secret-file checks (exit 1); a stub whose `data_root` is an absolute path fails the marker check.

## 8. Release orchestrator: `make-release.ps1`

`delivery/release/make-release.ps1` runs the whole release pipeline for the release operator at the
end of a build: it builds the three executables, packages the portable folder and ZIP, verifies the
release folder, optionally builds the per-user MSI, optionally signs, fills a copy of the release
notes with the real hashes and prints the final report. Every step is checked and the script stops
at the first failure (exit code 1); a usage or precondition error exits 2. Child processes are
started without a window (`CreateNoWindow`, `UseShellExecute = false`, no shell); nothing is
installed and no administrator rights are needed. It was **not executed** on the authoring machine
(no cargo run here): only its PowerShell parser check and `-DryRun` were run.

```powershell
# What would be done (prints the plan; executes nothing, creates nothing)
powershell -ExecutionPolicy Bypass -File delivery\release\make-release.ps1 -DryRun

# Real run with an explicit target, the prepared embedded Python runtime and a clean output folder
powershell -ExecutionPolicy Bypass -File delivery\release\make-release.ps1 `
  -CargoTargetDir C:\build\target -PythonRuntime C:\build\runtime-python `
  -OutDir C:\build\out -Force -Version 0.1.0

# Same, signing with a test certificate (only when both -Pfx and -Password are passed)
powershell -ExecutionPolicy Bypass -File delivery\release\make-release.ps1 `
  -CargoTargetDir C:\build\target -PythonRuntime C:\build\runtime-python `
  -OutDir C:\build\out -Force -Pfx C:\sandbox\CRUCIBLE-test.pfx -Password "<password>" `
  -AllowUntrustedTestCertificate
```

Parameters: `-CargoTargetDir` (CARGO_TARGET_DIR for the workspace: engine and CLI; default
`%TEMP%\crucible-release-target`), `-UiCargoTargetDir` (CARGO_TARGET_DIR for the separate `ui\`
workspace; default `<CargoTargetDir>\ui`), `-OutDir` (release output folder; default
`delivery\release\out`; it must not be `delivery\release` itself), `-PythonRuntime` (folder with
`python.exe` built by `delivery\install\prepare-python-runtime.ps1`; default
`%TEMP%\crucible-release-python`), `-Version` (default: version in `Cargo.toml`, else `0.1.0`),
`-Jobs` (cargo `-j`; default 4), `-RustFlags` (default `-C target-feature=+crt-static`, the static
C runtime of §1; pass `""` to leave it unset), `-RustupToolchain` (default
`stable-x86_64-pc-windows-msvc`), `-Offline` (adds `--offline` to cargo), `-Pfx` and `-Password`
(signing; both or neither), `-TimestampUrl`, `-AllowUntrustedTestCertificate`, `-Force` (replace a
non-empty output folder), `-DryRun`.

Steps and their checks:

* **(a) cargo build, in series** — `cargo build --release --locked -j <Jobs> -p crucible-engine`,
  then `-p crucible-cli` (both with `CARGO_TARGET_DIR=<CargoTargetDir>`), then `-p crucible-ui`
  in the `ui\` workspace with `CARGO_TARGET_DIR=<UiCargoTargetDir>`; `RUSTFLAGS` and
  `RUSTUP_TOOLCHAIN` are passed through the child environment, the parent environment is not
  changed. Check: exit 0 for each crate and the three executables exist
  (`<target>\release\crucible-engine.exe`, `crucible-cli.exe`,
  `<ui target>\release\crucible-ui.exe`).
* **(e1) optional signing of the built executables** — only when `-Pfx` and `-Password` are both
  passed: `sign-test.ps1` signs the three built executables **before** packaging, so the ZIP and
  the MSI embed the signed binaries (signing after packing would invalidate the inner
  `SHA256SUMS.txt` and the outer ZIP hash). Skipped otherwise. Check: exit 0 from `sign-test.ps1`.
* **(b) `build-portable.ps1`** — with the three executables, `-PythonRuntime`, `-Version`,
  `-OutDir <OutDir>\CRUCIBLE-portable` and `-Force`. Check: exit 0 and
  `<OutDir>\CRUCIBLE-portable-<Version>.zip` plus `<OutDir>\SHA256SUMS.txt` exist.
* **(c) `verify-release.ps1 -ReleaseDir <OutDir>`** — outer and inner `SHA256SUMS.txt`, portable
  layout, `data_root` marker and leak scan (§7). Check: exit 0.
* **(d) per-user MSI, only when `wix` is on PATH** — `harvest-bundle.ps1 -BundleDir
  <OutDir>\CRUCIBLE-portable -OutFile <OutDir>\wix\BundleFiles.wxs`, then
  `wix build <repo>\delivery\install\wix\Package.wxs <OutDir>\wix\BundleFiles.wxs -arch x64
  -d BundleDir=<OutDir>\CRUCIBLE-portable -d EngineVersion=<Version> -o
  <OutDir>\CRUCIBLE-<Version>-x64.msi`, then the MSI SHA-256 line is written to the outer
  `SHA256SUMS.txt` (replacing an existing MSI line, else appending) and `verify-release.ps1` is run
  again. Check: exit 0 from harvest, `wix` and verify-release; the MSI exists and its line in
  `SHA256SUMS.txt` matches. When `wix` is not found the step prints a **WARN** and the script
  continues without the MSI (it stays optional).
* **(e2) optional signing of the MSI** — only when `-Pfx` and `-Password` are passed and the MSI
  was built: `sign-test.ps1 -Msi <msi>` signs and verifies the MSI, its SHA-256 line in
  `SHA256SUMS.txt` is refreshed and `verify-release.ps1` is run again (signing changes the MSI
  bytes, so the line must be recomputed before the report). Skipped otherwise, with the reason.
* **(f) `RELEASE_NOTES.md` copy with real hashes** — the template
  `delivery\release\RELEASE_NOTES.md` is read and a **copy** is written to
  `<OutDir>\RELEASE_NOTES.md` with the table filled: version header, date/commit header, size and
  SHA-256 of the ZIP, of the MSI (or "not built in this run (wix not found on PATH)"), of the outer
  `SHA256SUMS.txt`, the git commit (`git rev-parse --short=12 HEAD`, with `(dirty)` when tracked
  files have uncommitted changes; untracked build output is ignored) and the engine version. The
  versioned template is never written: the script refuses an output folder equal to
  `delivery\release` and checks that the template SHA-256 is unchanged before and after. Check:
  the copy exists, has no `TODO` left in its table rows, contains the computed ZIP and
  `SHA256SUMS.txt` hashes, and the template hash is unchanged.
* **(g) final report** — prints the artefacts with sizes and SHA-256, the signing status, the step
  results and writes the same lines to `<OutDir>\make-release-report.txt` (also written when a
  step fails). Check: the report file exists. Exit 0 when every step passed (WARN/SKIP allowed).
* **`-DryRun`** prints the plan and exits 0 without executing or creating anything: the parameter
  values, the detected `cargo` and `wix` paths, the exact commands of each step, whether signing
  would run (with `-Password <redacted>`), what step (d) would do with or without `wix`, and where
  the notes copy and report would go. The password is never printed, logged or written to the
  report in any mode; parameter validation (version, paired `-Pfx`/`-Password`, safe output folder)
  still applies in `-DryRun`.

Checked here: Windows PowerShell 5.1 parser reports 0 errors for `make-release.ps1`; `-DryRun`
prints the complete plan and exits 0 with and without `-Pfx`/`-Password` inputs and with the
password absent from its output; `-Version bad/version`, `-Pfx` without `-Password` and
`-OutDir delivery\release` exit 2 with a clear message; the worktree is unchanged after
`-DryRun` (no output folder created). The real run (cargo, WiX, signing) is to be executed by the
release operator.
