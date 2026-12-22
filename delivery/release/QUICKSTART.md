# CRUCIBLE portable — quick start

CRUCIBLE portable is a ZIP with no installer. It needs no administrator
rights, writes no registry key, installs no service or firewall rule and opens
no network socket. Everything is a folder; removing the folder and the data
root removes it.

## 1. Download and verify

1. Download `CRUCIBLE-portable-<version>.zip` and its `SHA256SUMS.txt`.
2. Check the ZIP digest in PowerShell:

   ```powershell
   Get-FileHash .\CRUCIBLE-portable-<version>.zip -Algorithm SHA256
   ```

   The value must equal the first column of `SHA256SUMS.txt`. The ZIP also
   contains its own `SHA256SUMS.txt` with the SHA-256 of every file inside;
   check any file the same way.

   **One offline check of the whole release folder.** If you have the sources,
   `delivery\release\verify-release.ps1` checks everything at once, with no
   network: the outer `SHA256SUMS.txt`, the ZIP and its inner `SHA256SUMS.txt`
   (extracted to a temporary folder), the complete portable layout, the
   `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'` marker in
   `config\crucible.toml`, and a leak scan of every text file of the package
   (no user-profile path, no account name of this computer, no Windows SID, no
   e-mail address, no `.env`/`.pfx`/`.key` file). It prints PASS or FAIL per
   point and exits 0 or 1:

   ```powershell
   powershell -ExecutionPolicy Bypass -File delivery\release\verify-release.ps1 -ReleaseDir C:\CRUCIBLE-release
   ```

## 2. Unzip

Extract to a local folder, for example `C:\CRUCIBLE-portable`. Do **not**
extract it into a synchronised folder (OneDrive, Desktop, Documents,
Dropbox, Google Drive, iCloud) or a network share:

- GATE 0 refuses a data root inside a synchronised folder (`disallow_synced_data_root`);
- real study data must never be replicated to a cloud folder.

The layout is:

```text
CRUCIBLE-portable\
  bin\                 crucible-ui.exe, crucible-engine.exe, crucible-cli.exe
  runtime\python\      embedded Python 3.12 (no system Python needed)
  share\verifier-py\   Auditor 2 (independent Python verifier)
  share\vaultsim\      the simulated target test double
  share\               (also guides and statements when built with them)
  demo\                demo study, target design and vault.db
  config\              crucible.toml (portable: %LOCALAPPDATA% data root, relative paths), roles.example.toml
  README-FIRST.txt     this quick start
  SHA256SUMS.txt       SHA-256 of every file in the folder
```

Requirements: Windows 10 or 11 x64 and the Microsoft WebView2 Runtime (included
in Windows 11; on Windows 10 install Microsoft's Evergreen bootstrapper once).
No Python, no Visual C++ Redistributable, no administrator account is needed.

### Optional per-user installer (MSI)

The same portable folder can also be installed from `CRUCIBLE-<version>-x64.msi`
(built from `delivery/install/wix/` in the sources; see its README). It installs
per user, **without administrator rights**, into `%LOCALAPPDATA%\Programs\CRUCIBLE`
with the same layout, adds a Start Menu shortcut to `bin\crucible-ui.exe`, and
uninstalls cleanly. It writes no firewall rule, no service and no HKLM value, and
it leaves `%LOCALAPPDATA%\CRUCIBLE\data` in place on uninstall (delete it yourself
to remove all user data).

## 3. First start

**Open `bin\crucible-ui.exe` (double-click). That is the whole first start.**

- The interface first looks for the engine host on the local named pipe. If no host is
  running and `crucible-engine.exe` sits next to it in `bin\`, it starts it **hidden**
  (no console window, its own folder as working directory) and waits up to 15 seconds
  for the pipe. A host that is already running is reused.
- The host reads `..\config\crucible.toml`. The portable configuration names
  `%VAR%` references such as `%LOCALAPPDATA%` and paths relative to the folder of the
  configuration file: `%VAR%` is expanded and a relative path is resolved against the
  configuration file's folder (not the working directory) for `data_root`,
  `[source].path` and, in `File` identities, `dsn`, `cde_file` and `sds_dir`; the
  `[study]` paths resolve against the configuration file the same way. A variable that
  is not set or is empty is an error, never a literal folder name.
- On a data root without `roles.toml` the host writes
  `<data_root>\config\roles.toml` giving the four roles (Operator, Supervisor,
  Auditor, Release) to the Windows account that started it — a one-account
  installation. An existing `roles.toml` is never overwritten.
- The data root `%LOCALAPPDATA%\CRUCIBLE\data` and its keys are created on first
  start if they do not exist.
- With `[runtime].first_start_project = true` (set only in the portable
  configuration) and a data root that holds no project, the host registers the project
  its configuration declares — `prj_demo`, the demo study — exactly as
  `project.create` would. Every later act is still signed by a person. The flag is off
  by default; other installations register projects by hand.

**The host stays in the background.** Closing the interface window never stops a run
(U9): the host started by the interface is not a child of it, and a window opened later
reuses the running host. To stop the host, open **Task Manager** (`Ctrl+Shift+Esc`),
select `crucible-engine.exe` and choose **End task**.

### Troubleshooting

Use these only if the automatic first start did not work (the window reports that the
engine host is not available, or the demo project does not appear):

1. **Check the engine image.** The interface starts only `crucible-engine.exe`
   installed next to it in `bin\`. Start it in a console from `bin\` to read its
   messages and keep that window open while using the interface:

   ```powershell
   cd C:\CRUCIBLE-portable\bin
   .\crucible-engine.exe
   ```

   A message naming a `%VARIABLE%` means that variable is not set in the account that
   starts the host: `%LOCALAPPDATA%` is set for every interactive Windows account; a
   custom variable in a copied configuration must be set too (missing or empty is an
   error, never a literal folder name). Close the console or end the task to stop it.

2. **Roles file.** Normally the host writes `<data_root>\config\roles.toml` for the
   account that starts it on first start and never touches an existing file. To add a
   second account or restore the file, create it yourself: copy
   `config\roles.example.toml` to `%LOCALAPPDATA%\CRUCIBLE\data\config\roles.toml`,
   replace the placeholder SIDs with real Windows account SIDs (`whoami /user` prints
   yours) and restart the host. The host reads `roles.toml` only from under the data
   root, never from the bundle, and refuses every act without it. For a one-account
   demo, put your own SID in both entries (the close act then records that the same
   account signed both roles unless a second account signs).

3. **Register the demo by hand.** `first_start_project` does nothing when the data root
   already holds a project or when the configuration declares no `[project]`/`[study]`.
   With the host running, register `prj_demo` from `bin\`:

   ```powershell
   cd C:\CRUCIBLE-portable\bin
   .\crucible-cli.exe project create --project prj_demo --config ..\config\crucible.toml
   .\crucible-cli.exe preflight --project prj_demo
   ```

## 4. Open the demo

The package always carries the demo: the build generates the A_control demo study and
the XP-301 target design with its simulated vault (`demo\vault.db`) when the generated
files are missing, so nothing has to exist on the machine that downloads it. The
portable configuration `config\crucible.toml` already points at `demo\study`,
`demo\design\cde.json` and `demo\vault.db` with relative paths, and sets
`[runtime].first_start_project = true`.

On the first start the host registers `prj_demo` from that configuration and the
interface opens on it; the portfolio also offers the demo through **Open the demo
study** on the welcome screen or the `prj_demo` card. The guided journey continues with
the run steps (propose the plan, sign-off 1, transform and audit twice, check, rehearse,
sign-off 2, cutover, write to and read back the simulated vault, report, close). The
demo target is the local `vaultsim` test double, not a real Vault.

No command is needed for the demo; the command line is the troubleshooting route of §3.
For a study of your own, copy `config\crucible.toml`, edit its `[project]` and
`[study]` sections and register it with **New study** in the interface (or
`crucible-cli.exe project create`).

## 5. Where the data stays

- **Default data root:** `%LOCALAPPDATA%\CRUCIBLE\data` — written as the marker
  `'%LOCALAPPDATA%\CRUCIBLE\data'` in `config\crucible.toml` (`runtime.data_root`).
  The host expands `%VAR%` references and resolves a relative `data_root` against the
  folder of the configuration file, so the data root is a per-user folder in the local
  profile, outside the bundle and outside the user's synchronised folders (OneDrive,
  Desktop, Documents, Dropbox, Google Drive, iCloud) on a normal Windows profile. A
  missing or empty variable is an error, never a literal folder called
  `%LOCALAPPDATA%`. Never point `data_root` at a synchronised folder: GATE 0 refuses it
  and real data must not sync.
- **Why there:** it is the standard per-user location for application data; it survives
  replacing the portable folder and never sits inside a cloud folder by default. It
  holds the projects (including `projects\prj_demo`, registered on first start),
  encrypted extracts and runs, keys, state, logs (`logs\app\engine.log`) and
  `config\roles.toml`.
- **Created on first start:** the host creates the data root and its keys, writes
  `config\roles.toml` for the account that started it (only when the file does not
  exist, never overwriting one) and registers `prj_demo` when the data root holds no
  project (`first_start_project = true`).
- **Demo data:** `demo\vault.db` is the simulated target vault shipped in the bundle;
  the loaded copy of the demo project under the data root (`projects\prj_demo`) is
  separate.
- **Certificates, permissions, registry:** nothing is written outside the bundle folder
  and the data root. `config\crucible.toml` accepts unsigned binaries for the portable
  demo (`allow_dev_unsigned = true`); the three `[runtime.security]` keys keep their
  required value, because the engine refuses a configuration that turns any of them off.
  The demo project is registered and opens on any local folder; a run needs GATE 0
  green, which includes a BitLocker-encrypted data-root volume.

## 6. Stop and uninstall

1. Close the interface window (`crucible-ui.exe`). Closing it never stops a run (U9);
   the engine host started by the interface stays in the background, and a new window
   reuses it.
2. To stop the host, open **Task Manager** (`Ctrl+Shift+Esc`), select
   `crucible-engine.exe` and choose **End task** (a host you started by hand in a
   console stops when its console is closed).
3. Delete the `CRUCIBLE-portable` folder **and** the data root
   `%LOCALAPPDATA%\CRUCIBLE\data` (or the data root you configured).

No service, task, registry key, shortcut, firewall rule or saved password is left
behind. Back up anything under the data root you want to keep before deleting it.

## Testing a package in Windows Sandbox

The sources include a prepared clean-room test (`delivery\release\sandbox\CRUCIBLE-test.wsb`
with `sandbox-test.ps1`). Inside a disposable Windows Sandbox with networking disabled it
runs `verify-release.ps1` (when that script is placed in the shared input folder), extracts the
ZIP, tries the portable first start, installs the MSI per user, repeats the first-start check from
the installed folder, uninstalls, and writes a report to its output folder. **Enabling the optional
Windows Sandbox feature is a decision of the user** and is done on their machine; CRUCIBLE neither
enables it nor installs anything.

## Limits to know

- The destination is the local `vaultsim` test double built from public
  documentation, not Veeva Vault; CRUCIBLE never connects to a real Vault.
- The executables are not code-signed and the ZIP carries hashes, not a
  signature. This is a demonstration and evaluation build, not a validated
  production installation (see `delivery\statements\KNOWN_LIMITATIONS.md` and
  the guides under `delivery\guides\` in the CRUCIBLE sources).
- The portable `config\crucible.toml` enables the demo project with relative
  paths and the `%LOCALAPPDATA%\CRUCIBLE\data` marker; for another study copy
  the configuration and edit its `[source]` and `[study]` sections.
