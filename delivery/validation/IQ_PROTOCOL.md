# IQ protocol — Installation Qualification (W11)

> **Status: portable and MSI layouts executed 2026-12-22 on the signed build of `3026a86` (portable 11
> checks passed, MSI after install 17 passed, after uninstall 11 passed; `RESULTS.md` §14.4); the
> clean-room run and a signature under a trusted certificate remain to be executed.** `iq_verify.ps1`
> ran on the portable folder and on the per-user MSI installed and uninstalled on the authoring machine
> (reports `iq-report-portable.txt`, `iq-report-msi-signed.txt`, `iq-report-msi-uninstall-signed.txt` in
> `C:\Users\josep\Projects\crucible-release-out`). The three executables and the MSI are signed with a
> self-signed test certificate only (`A7A10EF6C07D90AE33511A38030171AF58B1D423`, valid until
> 2027-12-22); Windows Sandbox is not available on this machine, and every step that needs a clean IQ VM
> remains **to be executed**. No result is claimed or invented here.

## 1. Purpose and scope

Qualify that the real CRUCIBLE delivery — the **portable folder/ZIP** built by
`delivery/release/build-portable.ps1` and its **per-user MSI** built from the same folder by
`delivery/install/wix/` — places the expected layout on the target machine, keeps the portable
configuration contract (`data_root = '%LOCALAPPDATA%\CRUCIBLE\data'` marker), registers the
per-user Start Menu shortcut and Add/Remove Programs entry only in MSI mode, creates nothing
machine-wide (no service, no firewall rule, no HKLM value), and uninstalls cleanly.

The delivery model is **portable + per-user**, never per-machine:

* **In scope:** the portable layout and the per-user MSI layout, their inner `SHA256SUMS.txt`, the
  `data_root` marker, the per-user shortcut and Add/Remove Programs entry (MSI), the absence of
  services, firewall rules and HKLM values, and the clean uninstall (data root preserved).
* **Out of scope:** the clinical workflow (PQ), the test suite (OQ), the TPM sealing and Authenticode
  verification not implemented in this build (declared in `delivery/install/INSTALL.md` §5), and real
  study data (never used during validation). **Removed from the old per-machine model:** checks of
  `C:\ProgramData\CRUCIBLE`, local group `CRUCIBLE Operators`, data-root ACLs, per-executable
  firewall block rules, current-user WER exclusions and the per-machine `HKLM` Uninstall entry. The
  real installer creates none of those; the IQ script no longer expects or checks them.
* **Data root:** `%LOCALAPPDATA%\CRUCIBLE\data` (the marker in `config\crucible.toml`). Neither the
  portable folder nor the MSI creates it: the engine host creates it on first start (portable
  contract (d), implemented in the engine and the UI). The IQ smoke test records how it was created,
  and the uninstall step expects it to exist and be preserved.
* References: `docs/15` §8 (validation package, H-202), `docs/04` GATE 0, `delivery/release/QUICKSTART.md`,
  `delivery/install/BUILD_BUNDLE.md`, `delivery/release/RELEASE_NOTES.md`,
  `delivery/install/wix/README.md`, `delivery/validation/iq_verify.ps1` (the executable check list).

## 2. Roles and responsibilities

| Role | Responsibility |
| --- | --- |
| Build owner | Produces the portable ZIP, `SHA256SUMS.txt` and the optional per-user MSI; records commit, version, SHA-256 of every artefact and, when signed, the signer certificate thumbprint |
| IQ executor | Performs the steps on a clean VM, runs `iq_verify.ps1`, keeps the logs and reports |
| Independent reviewer | Reviews the evidence and the deviations; signs the IQ record; is not the executor |
| QA / process owner | Approves the IQ record and the deviations before the OQ and PQ runs are accepted |

People and roles are external to the product; none of them is a CRUCIBLE tool role.

## 3. Entry criteria (to be executed)

1. The portable ZIP and (when built) the per-user MSI come from a named commit and the same version;
   the release folder passes `delivery/release/verify-release.ps1` (outer and inner
   `SHA256SUMS.txt`, portable layout, `data_root` marker, leak scan).
2. When the MSI is Authenticode-signed, its signer thumbprint is recorded; an unsigned build is
   recorded as `dev_unsigned` and does not pass production IQ (see step 6).
3. The VM is a clean Windows 10 or 11 x64 machine (prompt fresh snapshot), fully patched, with no
   previous CRUCIBLE installation, no CRUCIBLE entry under `HKCU\Software\Microsoft\Windows\
   CurrentVersion\Uninstall`, no `HKCU\Software\CRUCIBLE`, no `Programs\CRUCIBLE` Start Menu folder
   and no `%LOCALAPPDATA%\CRUCIBLE\data`, with:
   * WebView2 Runtime (included in Windows 11; on Windows 10 install the Evergreen runtime once);
   * the embedded Python runtime is inside the package (`runtime\python\`), no separate Python
     installation is needed;
   * a local, non-synchronised folder for the portable extraction (not OneDrive, Desktop, Documents,
     Dropbox, Google Drive, iCloud) and a local %LOCALAPPDATA% profile;
   * a standard user account (no administrator rights are needed for either layout) for the
     installation and the smoke test;
   * all expected inputs recorded by hash: portable ZIP, MSI (when present), `SHA256SUMS.txt`,
     expected version and this protocol version.
4. `iq_verify.ps1` is available from the same commit and its own SHA-256 is recorded.

## 4. Procedure (every step **to be executed**)

Record for each step: date/time, VM identifier, account, command/action, output file, result (pass/fail).

1. **Baseline snapshot.** Record OS build, computer name, disk/volume and BitLocker state, whether
   `%LOCALAPPDATA%\CRUCIBLE\data`, `%LOCALAPPDATA%\Programs\CRUCIBLE`, `%APPDATA%\Microsoft\Windows\
   Start Menu\Programs\CRUCIBLE`, `HKCU\Software\CRUCIBLE`, any `CRUCIBLE*` service or firewall rule,
   any HKLM `Software\CRUCIBLE` key and any HKCU/HKLM Uninstall entry for CRUCIBLE exist. Save
   `baseline.json`.
2. **Portable layout.** Copy the portable ZIP and `SHA256SUMS.txt` to the local folder, verify the
   digest, extract the ZIP and keep the `CRUCIBLE-portable` folder. Save the extraction log. Then run
   `powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout portable -Root '<extracted CRUCIBLE-portable>' -ExpectedVersion '<version>' [-ExpectedSignerThumbprint '<thumbprint>'] -ReportPath C:\iq\iq_portable.json`.
   Acceptance: exit code 0, every check `PASS` (inner `SHA256SUMS.txt` matches and covers every
   file, complete portable layout, `data_root` marker, no service/firewall rule/HKLM value).
3. **Per-user MSI (when built).** From a standard (non-elevated) prompt run
   `msiexec /i CRUCIBLE-<version>-x64.msi /qn /L*v install.log` (or without `/qn` for the
   interactive wizard). Acceptance: exit code 0 (3010 accepted), no elevation prompt. Then run
   `powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout msi -ExpectedVersion '<version>' [-ExpectedSignerThumbprint '<thumbprint>'] -ReportPath C:\iq\iq_msi.json`.
   The default root is `%LOCALAPPDATA%\Programs\CRUCIBLE`. Acceptance: exit code 0 and every check
   `PASS`: the same checks as the portable layout plus the Start Menu shortcut
   (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE\CRUCIBLE.lnk`, target
   `bin\crucible-ui.exe`), the per-user Add/Remove Programs entry (`HKCU\Software\Microsoft\Windows\
   CurrentVersion\Uninstall`: `DisplayName` `CRUCIBLE`, `DisplayVersion` equal to the expected
   version, `InstallLocation` equal to the installation folder, `UninstallString` present),
   `HKCU\Software\CRUCIBLE\Install` value `StartMenuShortcut=1`, and no `CRUCIBLE*` service, no
   `CRUCIBLE*` firewall rule, no HKLM `Software\CRUCIBLE` key and no HKLM Uninstall entry.
4. **Smoke test (standard user).** Run `<root>\bin\crucible-cli.exe --help` (exit 0). Start
   `bin\crucible-ui.exe`; the welcome screen must appear when the engine host reports no projects.
   The UI starts the host hidden with `..\config\crucible.toml`, and the host creates
   `%LOCALAPPDATA%\CRUCIBLE\data`, its keys and the demo project `prj_demo` on first start; a
   failure of either is recorded as a deviation. If the host responds, open the demo through `crucible-cli.exe` (`preflight
   --project prj_demo`); stop the UI and the host afterwards. Confirm that the data root
   `%LOCALAPPDATA%\CRUCIBLE\data` exists (created by the host or by the operator as in
   `QUICKSTART.md`), that no CRUCIBLE executable owns a listening socket
   (`Get-NetTCPConnection -State Listen`), and that no `CRUCIBLE*` service, firewall rule or HKLM
   key appeared. Save the commands and outputs.
5. **Machine-state review (same script output, reviewed item by item).** `machine:no_service`,
   `machine:no_firewall_rule`, `machine:no_hklm_key`, `machine:no_hklm_uninstall_entry` must all be
   `PASS` in both layouts; the MSI must not have added a `CRUCIBLE Operators` group, ACL change,
   ProgramData folder or WER value.
6. **Optional unsigned build path.** If the artefacts are not signed, record `dev_unsigned` and the
   reason; an unsigned build does not pass production IQ. A signed build with a thumbprint runs the
   `signature:*` check of `iq_verify.ps1`.
7. **Uninstall (clean).** Portable: delete the extracted `CRUCIBLE-portable` folder. MSI:
   `msiexec /x CRUCIBLE-<version>-x64.msi /qn /L*v uninstall.log` (or the Add/Remove Programs
   entry). Acceptance: exit code 0. Then run
   `powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout msi -AfterUninstall -ReportPath C:\iq\iq_uninstall.json`
   (or `-Layout portable -Root '<deleted folder>' -AfterUninstall`). Acceptance: exit code 0;
   program files removed; Start Menu folder and shortcut removed; HKCU Uninstall entry removed;
   `HKCU\Software\CRUCIBLE` removed; no service, no firewall rule and no HKLM value; the data root
   `%LOCALAPPDATA%\CRUCIBLE\data` is preserved (user data; neither layout removes it — pass
   `-ExpectDataRootRemoved` only when the procedure deliberately deletes it).
8. **Reboot / repeat check (optional for IQ).** Reboot and repeat the baseline and step 3/4 checks
   when a reboot is part of the deployment procedure; record.

## 5. Acceptance criteria

IQ passes only when:

* the release folder passes `verify-release.ps1` and the extraction/installation exits 0;
* `iq_portable.json` (and `iq_msi.json` when the MSI is built) has `failed = 0`;
* every file of the layout matches the inner `SHA256SUMS.txt` (which lists every file), the
  portable layout is complete and `config\crucible.toml` carries the
  `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'` marker exactly;
* in MSI mode the per-user shortcut and Add/Remove Programs entry exist and point at the
  installation folder, and the `HKCU\Software\CRUCIBLE\Install` value is present;
* no `CRUCIBLE*` service, no `CRUCIBLE*` firewall rule, no HKLM `Software\CRUCIBLE` key and no HKLM
  Uninstall entry exist in either layout;
* the smoke test starts and stops the UI/CLI/host without a listening socket (a portable first-start
  failure is recorded as a deviation, not as a pass);
* the uninstall exits 0 and `iq_uninstall.json` has `failed = 0`, with the data root preserved;
* every deviation has a record, an owner and an accepted disposition; unaccepted failures block the
  OQ and PQ sign-off.

## 6. Installation verification script — specification

`delivery/validation/iq_verify.ps1` is the contractual check list for the portable package and the
per-user MSI. It is read-only (it creates nothing except the optional JSON report) and was verified
on temporary stubs in `%TEMP%`: a clean portable stub passes all checks (exit 0); tampering with a
file or adding an unlisted file fails `sums:inner`/`sums:coverage`; an absolute `data_root` fails
`config:data_root_marker`; `-Layout msi` without the MSI installed fails the shortcut, Add/Remove
and registry checks; `-AfterUninstall` checks the absence of installation state and the preserved
data root; `-Layout portable` without `-Root` exits 2.

Usage:

```powershell
powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout portable -Root <extracted folder> `
  [-ExpectedVersion <version>] [-ExpectedSignerThumbprint <sha1>] [-ReportPath <json>]
powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout msi [-Root <folder; default %LOCALAPPDATA%\Programs\CRUCIBLE>] `
  [-ExpectedVersion <version>] [-ExpectedSignerThumbprint <sha1>] [-ReportPath <json>]
powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout msi -AfterUninstall [-ExpectDataRootRemoved] [-ReportPath <json>]
```

Parameters: `-Layout` (mandatory: `portable` or `msi`), `-Root`, `-ExpectedVersion`,
`-ExpectedSignerThumbprint`, `-ReportPath`, `-AfterUninstall`, `-ExpectDataRootRemoved`,
`-SkipFirewall`, `-SkipRegistry`. Exit codes: 0 all passed, 1 any failed, 2 usage/precondition.

| Script check | Installer obligation |
| --- | --- |
| `sums:inner`, `sums:coverage` | The inner `SHA256SUMS.txt` of the portable folder is installed unchanged; every listed file matches its SHA-256 and every file of the folder is listed |
| `layout:portable` | Both layouts install the same portable layout: `bin\crucible-ui.exe`, `bin\crucible-engine.exe`, `bin\crucible-cli.exe`, `runtime\python\python.exe`, `share\verifier-py\crucible_verifier\__init__.py`, `share\vaultsim\vaultsim\__init__.py`, `demo\vault.db`, `demo\design\{cde.json,sites.csv}`, `demo\study\source\package.json`, `demo\study\template\{mapping_template.json,rulepack_seed.json,study_bindings.json}`, `demo\study\sites.csv`, `demo\study\design_changes\`, `config\crucible.toml`, `config\roles.example.toml`, `README-FIRST.txt`, `SHA256SUMS.txt`; the MSI installs it under `%LOCALAPPDATA%\Programs\CRUCIBLE` |
| `config:data_root_marker` | `config\crucible.toml` carries exactly `data_root = '%LOCALAPPDATA%\CRUCIBLE\data'`; the installer never replaces it with an absolute path and does not create the data root itself |
| `signature:*` | When `-ExpectedSignerThumbprint` is given, the three executables keep a valid Authenticode signature from that certificate (sign before harvesting/packing; the installer does not modify them) |
| `msi:start_menu_shortcut`, `msi:shortcut_target` | Per-user Start Menu folder `%APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE` with `CRUCIBLE.lnk` targeting `bin\crucible-ui.exe`; removed on uninstall |
| `msi:arp_entry`, `msi:arp_install_location`, `msi:arp_version` | Per-user Add/Remove Programs entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall`: `DisplayName` `CRUCIBLE`, `DisplayVersion` = version, `InstallLocation` = installation folder, `UninstallString` present |
| `msi:hkcu_registry` | `HKCU\Software\CRUCIBLE\Install` value `StartMenuShortcut=1` (shortcut component key path); removed on uninstall |
| `machine:no_service` | No Windows service and no scheduled task |
| `machine:no_firewall_rule` | No `CRUCIBLE*` firewall rule (the product opens no socket; the portable folder has none either) |
| `machine:no_hklm_key`, `machine:no_hklm_uninstall_entry` | No HKLM `Software\CRUCIBLE` / `WOW6432Node\Software\CRUCIBLE` key and no HKLM Uninstall entry: the installation is per-user, never per-machine |
| `uninstall:*` | After uninstall: program files, Start Menu folder/shortcut, HKCU Uninstall entry and `HKCU\Software\CRUCIBLE` removed; no service, firewall rule or HKLM value; `%LOCALAPPDATA%\CRUCIBLE\data` preserved (user data) |

Its own SHA-256 is part of the IQ record; any change to it is a new protocol version.

## 7. Evidence to produce (to be executed)

| Evidence | Content |
| --- | --- |
| `iq_plan.json` | Commit, portable ZIP SHA-256, MSI SHA-256 (when built), `SHA256SUMS.txt` SHA-256, signer thumbprint, VM image, protocol version, script SHA-256 |
| `baseline.json` | Pre-install operating system and per-user/machine state (HKCU Uninstall, `HKCU\Software\CRUCIBLE`, shortcut folder, data root, CRUCIBLE* service/firewall/HKLM) |
| `install.log`, `msi_install_exit.txt` (MSI) | MSI log and exit code |
| `iq_portable.json`, `iq_msi.json` | Output of `iq_verify.ps1` for each layout (every check plus pass/fail) |
| `smoke/` | CLI `--help`, UI/welcome screen start, host start/second-host refusal/stop, socket check, data-root creation, operator account outputs, portable contract (c)/(d) status |
| `uninstall.log`, `msi_uninstall_exit.txt` (MSI), `iq_uninstall.json` | Uninstall evidence and post-uninstall report |
| `iq_record.md` | Signed record: environment, steps, results, deviations, reviewer and QA disposition |

## 8. Record template (filled only when executed; **to be executed**)

```text
IQ record — CRUCIBLE <version>
Commit / build:                        <hash, date>
Portable ZIP SHA-256 / outer sums:     <hash> / <hash>
MSI SHA-256 / (when built):            <hash> / <not installed>
Signer thumbprint / status:            <thumbprint> / valid|unsigned
VM image / OS build / account:         <id> / <build> / <standard user account>
iq_verify.ps1 SHA-256:                 <hash>
Portable layout / iq_portable.json:    <extracted|failed> / <passed, failed>
Install exit / iq_msi.json:            <exit> / <passed, failed>  (or "MSI not built")
Smoke test:                            <result, portable contract status>
Uninstall exit / iq_uninstall.json:    <exit> / <passed, failed>
Deviations:                            <id, description, disposition>
Executed by / date:                    <name, role, date>
Reviewed by / date:                    <name, role, date>
QA disposition:                        <accepted / rejected / conditional>
```
