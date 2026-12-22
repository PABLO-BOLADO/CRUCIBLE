# CRUCIBLE MSI — WiX v5 source, aligned with the portable package (W8)

Installer source for the **per-user** CRUCIBLE installation. It installs the same folder that
`delivery/release/build-portable.ps1` produces (`CRUCIBLE-portable`, see
`delivery/install/BUILD_BUNDLE.md` §4 and `delivery/release/QUICKSTART.md`), with the same relative
layout, into `%LOCALAPPDATA%\Programs\CRUCIBLE` and needs **no administrator rights**.

> **Built with WiX Toolset 5.0.2 on 2026-12-22, signed with a test certificate, installed and
> uninstalled on the build machine; the Windows Sandbox clean-room run is to be executed.**
> `delivery/release/make-release.ps1` harvested the portable folder with `harvest-bundle.ps1`, built
> `CRUCIBLE-0.1.0-x64.msi` with `wix build`, added its SHA-256 to the outer `SHA256SUMS.txt`,
> signed it with `sign-test.ps1` and `verify-release.ps1` passed with the MSI listed. The source
> needed the WiX 5 schema (`Bitness="always64"` and `AllowAbsent="no"` on the Package side,
> `StandardDirectory` for the standard folders, and Ids of 70 characters or fewer and unique after
> sanitising, for the tzdata zone names). On 2026-12-22 the signed MSI was installed quietly on the
> build machine (`iq_verify.ps1 -Layout msi`: 17 checks passed), the installed engine's first start
> registered `prj_demo` and the MSI was uninstalled cleanly (after-uninstall check: 11 checks
> passed; `delivery/RESULTS.md` §14.4). Windows Sandbox is not available on that machine, so
> `sandbox-test.ps1` is **to be executed** on a machine that has it.

## 1. Files

| File | Purpose |
| --- | --- |
| `Package.wxs` | WiX v5 product: **perUser** installation (`Scope="perUser"`) under `%LOCALAPPDATA%\Programs\CRUCIBLE`, Start Menu shortcut to `bin\crucible-ui.exe`, Add/Remove Programs entry, MajorUpgrade, clean uninstall. No firewall rule, no service, no scheduled task, no local group, no ACL custom action and no HKLM value |
| `harvest-bundle.ps1` | Reads the `CRUCIBLE-portable` folder (`bin\`, `runtime\python\`, `share\verifier-py\`, `share\vaultsim\`, `demo\`, `config\`, `README-FIRST.txt`, `SHA256SUMS.txt`) and writes a deterministic `BundleFiles.wxs` (Components, Directories and the `BundleFiles` ComponentGroup) with File/Component Ids and GUIDs derived from the relative path. Refuses a folder that lacks the portable pieces or whose `config\crucible.toml` does not set `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`. A previous production bundle (`BUNDLE.json` + three executables) is still accepted |
| `package.wixproj` | WiX SDK-style project (`WixToolset.Sdk/5.0.2`) for the optional `dotnet build` path; no WiX extension is referenced |
| `BundleFiles.wxs` | **Generated** by `harvest-bundle.ps1` from the portable folder; not committed |

## 2. Prerequisites (build machine or Windows Sandbox)

* Windows 10/11 x64 with the .NET SDK (the `wix` tool is a .NET global tool).
* WiX Toolset 5 (`wix.exe`; the release build on 2026-12-18 ran 5.0.2 extracted from the `wix` NuGet
  package without installing anything; a global .NET tool is the documented alternative):

  ```text
  dotnet tool install --global wix --version 5.0.2
  ```

  Make sure `%USERPROFILE%\.dotnet\tools` is on `PATH` and check `wix --version`. If another
  version is installed, update `WixToolset.Sdk` in `package.wixproj` to match.
* The portable folder produced by `delivery/release/build-portable.ps1` (see
  `delivery/install/BUILD_BUNDLE.md` §4), for example `C:\build\CRUCIBLE-portable`. It already
  contains the generated demo (`demo\`), the embedded Python runtime (`runtime\python\`),
  `share\verifier-py\`, `share\vaultsim\`, the portable `config\crucible.toml` with
  `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`, `config\roles.example.toml`,
  `README-FIRST.txt` and `SHA256SUMS.txt`.
* Optionally `signtool.exe` (Windows SDK) for signing the executables before harvesting and the MSI
  after the build; `delivery/release/sign-test.ps1` is a test-signing helper.

No WiX extension is needed: the per-user MSI has no `util:FirewallException`, no custom actions and
no service.

## 3. Build the MSI — exact commands

The portable folder must exist before harvesting. Paths are examples; the build was run on the
authoring machine with WiX Toolset 5.0.2 (see the note at the top).

```text
powershell -ExecutionPolicy Bypass -File delivery\install\wix\harvest-bundle.ps1 ^
    -BundleDir C:\build\CRUCIBLE-portable ^
    -OutFile C:\build\wix\BundleFiles.wxs

wix build C:\build\wix\Package.wxs C:\build\wix\BundleFiles.wxs ^
    -arch x64 ^
    -d BundleDir=C:\build\CRUCIBLE-portable ^
    -d EngineVersion=0.1.0 ^
    -o C:\build\out\CRUCIBLE-0.1.0-x64.msi
```

Notes:

* `-d EngineVersion` becomes the MSI `DisplayVersion`; use the version in `Cargo.toml` /
  `build-portable.ps1 -Version` (the same value in the ZIP and MSI names).
* `wix build` restores `WixToolset.Sdk` from NuGet; the build machine or sandbox needs the package
  available (the sandbox has no network, so build the MSI on the build machine, not inside the
  sandbox that tests it; or pre-seed the NuGet cache).
* Equivalent MSBuild path (optional), with `BundleFiles.wxs` generated next to `package.wixproj`:

  ```text
  dotnet build delivery\install\wix\package.wixproj -p:EngineVersion=0.1.0 -p:BundleDir=C:\build\CRUCIBLE-portable -c Release
  ```

* `BUNDLE.json` is not part of the portable layout; the inner `SHA256SUMS.txt` of the portable folder
  is installed unchanged, so every file can still be checked against it after installation.
* The executables inside the folder are signed before harvesting; the MSI does not modify them. The
  MSI itself can be signed after the build with `signtool` (see `delivery/release/sign-test.ps1` for a
  test certificate).
* After the MSI is built, add its SHA-256 to the release folder's `SHA256SUMS.txt` so the clean-room
  test can verify both artefacts:

  ```text
  $h = (Get-FileHash C:\build\out\CRUCIBLE-0.1.0-x64.msi -Algorithm SHA256).Hash.ToLower()
  Add-Content -Path C:\build\out\SHA256SUMS.txt -Value ("{0}  CRUCIBLE-0.1.0-x64.msi" -f $h)
  ```

## 4. What the MSI does (and does not do)

**Layout.** Every file of `CRUCIBLE-portable` is installed under
`[LocalAppDataFolder]\Programs\CRUCIBLE` (`%LOCALAPPDATA%\Programs\CRUCIBLE`) at the same relative
path:

```text
%LOCALAPPDATA%\Programs\CRUCIBLE\
  bin\                 crucible-ui.exe, crucible-engine.exe, crucible-cli.exe
  runtime\python\      embedded Python 3.12
  share\verifier-py\   Auditor 2
  share\vaultsim\      the simulated target test double
  demo\                 demo study (A_control), target design and vault.db
  config\               crucible.toml (data_root '%LOCALAPPDATA%\CRUCIBLE\data', relative paths),
                        roles.example.toml
  README-FIRST.txt      the quick start
  SHA256SUMS.txt        SHA-256 of every file in the folder
```

**Installed by the MSI:**

* the files above, byte for byte;
* the Start Menu shortcut `%APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE\CRUCIBLE.lnk`,
  targeting `%LOCALAPPDATA%\Programs\CRUCIBLE\bin\crucible-ui.exe`, working directory the
  installation folder;
* the per-user Add/Remove Programs entry (`DisplayName=CRUCIBLE`, `DisplayVersion=$(var.EngineVersion)`,
  `InstallLocation`, `UninstallString`) and one per-user registry value
  `HKCU\Software\CRUCIBLE\Install` (`StartMenuShortcut=1`, the component key path), removed with
  the component.

**Deliberately not done by the MSI:**

* no firewall rule (the product opens no socket; the portable package has none either);
* no Windows service, no scheduled task, no auto-start entry;
* no local group, no ACL custom action, no HKLM registry value, no elevation prompt;
* **no data root creation**: `config\crucible.toml` carries the marker
  `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`; the data root, its keys and the demo project
  `prj_demo` are created by the engine host on first start (verified by the first-start step of the
  IQ, `delivery/RESULTS.md` §14.4); the operator can also create them beforehand as in
  `QUICKSTART.md` §3;
* no change to the configuration file; the MSI is signed after building with the test certificate
  (`delivery/release/sign-test.ps1`) and the executables inside it are signed before packaging;
* no removal of the data root on uninstall (it is user data; delete
  `%LOCALAPPDATA%\CRUCIBLE\data` separately if the procedure requires it).

## 5. Install, test and uninstall

Per-user installation needs no elevation. For an unattended run add `/qn` and a verbose log:

```text
msiexec /i C:\build\out\CRUCIBLE-0.1.0-x64.msi /L*v install.log
msiexec /i C:\build\out\CRUCIBLE-0.1.0-x64.msi /qn /L*v install.log
```

Per-user uninstall (no elevation):

```text
msiexec /x C:\build\out\CRUCIBLE-0.1.0-x64.msi /qn /L*v uninstall.log
```

The clean-room test is prepared in `delivery/release/sandbox/` (`CRUCIBLE-test.wsb` and
`sandbox-test.ps1`): it verifies `SHA256SUMS.txt`, extracts the ZIP, checks the portable start, then
installs this MSI per user, repeats the check, uninstalls and checks what is left. Activating the
Windows Sandbox feature is a step the user decides and performs; the scripts are not run here.

## 6. Clean uninstall — expected state

After `msiexec /x`:

* `%LOCALAPPDATA%\Programs\CRUCIBLE` removed (no installed file left);
* `%APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE` and its shortcut removed;
* the CRUCIBLE entry in Add/Remove Programs (`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall`)
  removed;
* `HKCU\Software\CRUCIBLE\Install` removed;
* no CRUCIBLE firewall rule, service, scheduled task or HKLM value was ever created;
* `%LOCALAPPDATA%\CRUCIBLE\data` is **preserved** (user data) — this is the documented default;
  the sandbox test records it and removes it only as test cleanup.

## 7. Not done on the authoring machine (and what to check first)

The source was built with WiX Toolset 5.0.2 (a local extraction of the `wix` NuGet package, so
nothing was installed on the machine), signed with a test certificate, installed, first-started and
uninstalled on 2026-12-22 (`delivery/RESULTS.md` §14.4). Still to be done on a machine with Windows
Sandbox, check in this order:

1. `wix --version` and the SDK version in `package.wixproj`;
2. `harvest-bundle.ps1` on the real `CRUCIBLE-portable` folder (it fails fast on a missing portable
   piece or a wrong `data_root` marker);
3. `wix build` (any WiX v4/v5 schema difference in `Package` attributes, `LocalAppDataFolder` or
   `Shortcut` will appear here);
4. `msiexec` install/uninstall in Windows Sandbox with `sandbox-test.ps1`, and the IQ script with a
   trusted certificate, before a production IQ record is signed.

The WiX source, the Start Menu shortcut and the clean-uninstall expectations above are the complete
specification for the per-user MSI; the sandbox run is the evidence that the built MSI meets it.
