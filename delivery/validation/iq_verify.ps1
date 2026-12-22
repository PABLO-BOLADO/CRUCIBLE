#requires -Version 5.1
<#
.SYNOPSIS
Read-only Installation Qualification (IQ) check for CRUCIBLE, aligned with the real install.

.DESCRIPTION
Verifies an installed CRUCIBLE folder in either layout:
  -Layout portable  the CRUCIBLE-portable folder extracted from the ZIP (or an installed copy)
  -Layout msi       the per-user MSI installation in %LOCALAPPDATA%\Programs\CRUCIBLE

It changes nothing on the machine (read-only) and is not run on the authoring machine; it is the
executable part of delivery/validation/IQ_PROTOCOL.md and is meant for the IQ VM / clean test
machine.

Checks common to both layouts:
  1. Inner SHA256SUMS.txt: every listed file exists with its SHA-256, and every file of the folder
     (except SHA256SUMS.txt itself) is listed.
  2. Portable layout: bin\crucible-ui.exe, bin\crucible-engine.exe, bin\crucible-cli.exe,
     runtime\python\python.exe, share\verifier-py\crucible_verifier\__init__.py,
     share\vaultsim\vaultsim\__init__.py, demo\vault.db, demo\design\{cde.json,sites.csv},
     demo\study\source\package.json, demo\study\template\{mapping_template.json,
     rulepack_seed.json,study_bindings.json}, demo\study\sites.csv, demo\study\design_changes\,
     config\crucible.toml, config\roles.example.toml, README-FIRST.txt, SHA256SUMS.txt.
  3. data_root marker: config\crucible.toml sets data_root = '%LOCALAPPDATA%\CRUCIBLE\data'
     exactly (relative %VAR% marker, never an absolute path).
  4. Optional Authenticode signature of the three executables matches -ExpectedSignerThumbprint.
  5. Nothing machine-wide was created: no CRUCIBLE* Windows service, no CRUCIBLE* firewall rule, no
     HKLM CRUCIBLE key (Software\CRUCIBLE or WOW6432Node\Software\CRUCIBLE) and no HKLM Uninstall
     entry for CRUCIBLE.

Additional checks in -Layout msi:
  6. Start Menu shortcut %APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE\CRUCIBLE.lnk
     exists (and, when the shortcut target can be read, points to bin\crucible-ui.exe of the
     installation folder).
  7. Add/Remove Programs entry (DisplayName CRUCIBLE*, UninstallString present, InstallLocation
     equal to -Root when Windows Installer wrote one, DisplayVersion equal to -ExpectedVersion
     when given). Windows Installer publishes the ARP entry of a per-user (unmanaged) MSI under
     HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\<ProductCode> on Windows 11 while the
     product registration stays in the user's Installer context, so the entry is looked for under
     HKCU first and then HKLM, and check 5 accepts an HKLM entry only when the product is
     registered under UserData\<the current user's SID> and not under S-1-5-18 (machine).
  8. msi:per_user_context: the product is registered in the current user's Windows Installer
     context (UserData\<SID>\Products) and not in the machine context (S-1-5-18).
  9. HKCU\Software\CRUCIBLE\Install value StartMenuShortcut = 1 (the shortcut component key path).

Checked with -AfterUninstall (both layouts; typically -Layout msi):
  program files removed, Start Menu folder/shortcut removed, any HKCU and HKLM Uninstall CRUCIBLE
  entry removed, the Windows Installer registration removed from both contexts,
  HKCU\Software\CRUCIBLE removed, no service, no firewall rule and no HKLM value; the data root
  %LOCALAPPDATA%\CRUCIBLE\data is preserved (user data; the MSI does not remove it) unless
  -ExpectDataRootRemoved is given.

The old per-machine model was removed from this script: there are no checks of ProgramData, local
groups, data-root ACLs, WER exclusions or firewall rules that the installer was expected to create,
because the real delivery is the portable folder and the per-user MSI (no firewall rule, no service,
no ACL change, no local group, no HKLM value, data root created by the host on first start).

.PARAMETER Layout
portable (extracted folder) or msi (%LOCALAPPDATA%\Programs\CRUCIBLE).

.PARAMETER Root
Folder to check. Portable: the extracted CRUCIBLE-portable folder (required). Msi: defaults to
%LOCALAPPDATA%\Programs\CRUCIBLE.

.PARAMETER ExpectedVersion
Optional expected version; compared with DisplayVersion of the Add/Remove Programs entry in msi
layout and recorded in the report.

.PARAMETER ExpectedSignerThumbprint
Optional SHA-1 thumbprint; when given, the three executables must carry a valid Authenticode
signature from that certificate.

.PARAMETER AllowUntrustedTestCertificate
With -ExpectedSignerThumbprint: accept a signature whose certificate chain is not trusted on this
machine when the signer is that certificate (a self-signed test certificate). The check reports the
signer as untrusted.

.PARAMETER ReportPath
Optional JSON report path.

.PARAMETER AfterUninstall
Check the state left by an uninstall instead of an installation.

.PARAMETER ExpectDataRootRemoved
With -AfterUninstall: require %LOCALAPPDATA%\CRUCIBLE\data to be gone (the default expects it
preserved).

.PARAMETER SkipFirewall
Skip the firewall-rule absence check (when the firewall API is not available).

.PARAMETER SkipRegistry
Skip the registry checks (Uninstall entries and HKCU\Software\CRUCIBLE).

.EXAMPLE
powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout portable -Root C:\CRUCIBLE-portable `
  -ReportPath C:\iq\iq_portable.json

.EXAMPLE
powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout msi -ExpectedVersion 0.1.0 `
  -ReportPath C:\iq\iq_msi.json

.EXAMPLE
powershell -ExecutionPolicy Bypass -File iq_verify.ps1 -Layout msi -AfterUninstall `
  -ReportPath C:\iq\iq_msi_uninstall.json

Exit codes: 0 = every check passed; 1 = at least one check failed; 2 = usage/precondition error.
#>
param(
    [Parameter(Mandatory = $true)][ValidateSet("portable", "msi")][string]$Layout,
    [string]$Root = "",
    [string]$ExpectedVersion = "",
    [string]$ExpectedSignerThumbprint = "",
    [switch]$AllowUntrustedTestCertificate,
    [string]$ReportPath = "",
    [switch]$AfterUninstall,
    [switch]$ExpectDataRootRemoved,
    [switch]$SkipFirewall,
    [switch]$SkipRegistry
)

$ErrorActionPreference = "Stop"
$script:results = New-Object System.Collections.Generic.List[object]
$script:failed = 0
# HKLM Uninstall keys that belong to the per-user product itself: Windows Installer
# publishes the ARP entry of a per-user (unmanaged) MSI under HKLM\Software\Microsoft\
# Windows\CurrentVersion\Uninstall\<ProductCode> while the product registration stays
# in the user's Installer context (UserData\<SID>). Set only when that context holds.
$script:allowedHklmArp = @()

$dataRootLabel = "%LOCALAPPDATA%\CRUCIBLE\data"
$dataRoot = Join-Path $env:LOCALAPPDATA "CRUCIBLE\data"
$shortcutDirLabel = "%APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE"
$shortcutDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\CRUCIBLE"
$shortcutLnk = Join-Path $shortcutDir "CRUCIBLE.lnk"

if ($Root -eq "") {
    if ($Layout -eq "msi") {
        $Root = Join-Path $env:LOCALAPPDATA "Programs\CRUCIBLE"
    }
    else {
        [Console]::Error.WriteLine("iq_verify: -Root is required with -Layout portable (the extracted CRUCIBLE-portable folder).")
        exit 2
    }
}

function Write-Line([string]$text) {
    # Written straight to the console so lines never mix with a function's return value.
    [Console]::Out.WriteLine($text)
}

function Add-Check {
    param([string]$Name, [bool]$Ok, [string]$Detail)
    $script:results.Add([pscustomobject]@{ check = $Name; ok = $Ok; detail = $Detail })
    if (-not $Ok) { $script:failed += 1 }
    $tag = if ($Ok) { "PASS" } else { "FAIL" }
    Write-Line ("[{0}] {1}: {2}" -f $tag, $Name, $Detail)
}

function Add-Info([string]$Name, [string]$Detail) {
    $script:results.Add([pscustomobject]@{ check = $Name; ok = $true; info = $true; detail = $Detail })
    Write-Line ("[INFO] {0}: {1}" -f $Name, $Detail)
}

function Get-Sha256Hex([string]$FilePath) {
    # .NET hasher: no Microsoft.PowerShell.Utility autoload (Get-FileHash), which
    # Windows PowerShell 5.1 can miss when it inherits a PowerShell 7 module path.
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $stream = [System.IO.File]::OpenRead($FilePath)
        try { $hash = $sha.ComputeHash($stream) } finally { $stream.Dispose() }
        return ([System.BitConverter]::ToString($hash) -replace "-", "").ToLowerInvariant()
    }
    finally {
        $sha.Dispose()
    }
}

function Normalize-Path([string]$Path) {
    if (-not $Path) { return "" }
    try { return [System.IO.Path]::GetFullPath($Path).TrimEnd('\').ToLowerInvariant() }
    catch { return $Path.TrimEnd('\').ToLowerInvariant() }
}

function Get-RegistryProp($Key, [string]$Name) {
    if ($null -eq $Key) { return $null }
    $p = Get-ItemProperty -LiteralPath $Key.PSPath -ErrorAction SilentlyContinue
    if ($null -eq $p) { return $null }
    return $p.$Name
}

function Get-CurrentUserSid() {
    try { return [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value }
    catch { return "" }
}

# Windows Installer registers every MSI product per context under
# HKLM\Software\Microsoft\Windows\CurrentVersion\Installer\UserData\<SID>\Products:
# S-1-5-18 is the machine (per-machine) context, any other SID is that user's
# (per-user) context. Returns the DisplayNames that match the pattern.
function Get-InstallerContextProducts([string]$Sid, [string]$NamePattern) {
    $found = @()
    if (-not $Sid) { return $found }
    $root = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Installer\UserData\$Sid\Products"
    if (-not (Test-Path -LiteralPath $root)) { return $found }
    foreach ($k in Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue) {
        $props = Join-Path $k.PSPath "InstallProperties"
        if (-not (Test-Path -LiteralPath $props)) { continue }
        $name = (Get-ItemProperty -LiteralPath $props -ErrorAction SilentlyContinue).DisplayName
        if ($name -and $name -like $NamePattern) { $found += $name }
    }
    return $found
}

# Uninstall entries for CRUCIBLE under either HKCU (per-user) or HKLM (should be absent).
function Find-UninstallEntry([string]$Hive) {
    if ($Hive -eq "HKCU") {
        $roots = @("HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall")
    }
    else {
        $roots = @(
            "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
        )
    }
    $found = @()
    foreach ($root in $roots) {
        if (-not (Test-Path -LiteralPath $root)) { continue }
        foreach ($k in Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue) {
            $name = Get-RegistryProp $k "DisplayName"
            if ($name -and $name -like "CRUCIBLE*") {
                $found += [pscustomobject]@{
                    hive            = $Hive
                    keyPath         = ($root + "\" + $k.PSChildName)
                    DisplayName     = $name
                    DisplayVersion  = Get-RegistryProp $k "DisplayVersion"
                    InstallLocation = Get-RegistryProp $k "InstallLocation"
                    UninstallString = Get-RegistryProp $k "UninstallString"
                    Publisher       = Get-RegistryProp $k "Publisher"
                }
            }
        }
    }
    return $found
}

function Test-SumsFile([string]$RootDir) {
    $sumsPath = Join-Path $RootDir "SHA256SUMS.txt"
    if (-not (Test-Path -LiteralPath $sumsPath -PathType Leaf)) {
        Add-Check "sums:inner" $false "SHA256SUMS.txt not found in $RootDir"
        return
    }
    $problems = @()
    $listed = @{}
    $checked = 0
    $lines = 0
    foreach ($raw in @(Get-Content -LiteralPath $sumsPath -Encoding UTF8)) {
        $line = $raw.Trim()
        if (-not $line) { continue }
        $lines += 1
        $m = [regex]::Match($line, "^([0-9a-fA-F]{64})[ \t]+\*?(.+)$")
        if (-not $m.Success) { $problems += "malformed line: $line"; continue }
        $expected = $m.Groups[1].Value.ToLowerInvariant()
        $rel = $m.Groups[2].Value.Trim()
        $relPosix = ($rel -replace "\\", "/")
        $listed[$relPosix] = $true
        $file = Join-Path $RootDir ($rel -replace "/", "\")
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { $problems += "missing $rel"; continue }
        $actual = Get-Sha256Hex $file
        $checked += 1
        if ($actual -ne $expected) { $problems += "SHA-256 mismatch: $rel" }
    }
    Add-Check "sums:inner" ($problems.Count -eq 0) $(
        if ($problems.Count -eq 0) { "SHA256SUMS.txt: $lines line(s), $checked file(s), every SHA-256 matches" }
        else { "SHA256SUMS.txt: $($problems.Count) problem(s): " + (($problems | Select-Object -First 10) -join "; ") })

    $rootFull = (Resolve-Path -LiteralPath $RootDir).Path.TrimEnd("\")
    $files = @(Get-ChildItem -LiteralPath $rootFull -Recurse -File -Force -ErrorAction SilentlyContinue | Sort-Object FullName)
    $unlisted = @()
    foreach ($f in $files) {
        $rel = ($f.FullName.Substring($rootFull.Length).TrimStart("\") -replace "\\", "/")
        if ($rel -eq "SHA256SUMS.txt") { continue }
        if (-not $listed.ContainsKey($rel)) { $unlisted += $rel }
    }
    Add-Check "sums:coverage" ($unlisted.Count -eq 0) $(
        if ($unlisted.Count -eq 0) { "every file of the folder is listed ($($files.Count - 1) file(s))" }
        else { "not listed in SHA256SUMS.txt: " + (($unlisted | Select-Object -First 10) -join ", ") })
}

function Test-Layout([string]$RootDir) {
    $requiredFiles = @(
        "bin\crucible-ui.exe",
        "bin\crucible-engine.exe",
        "bin\crucible-cli.exe",
        "runtime\python\python.exe",
        "share\verifier-py\crucible_verifier\__init__.py",
        "share\vaultsim\vaultsim\__init__.py",
        "demo\vault.db",
        "demo\design\cde.json",
        "demo\design\sites.csv",
        "demo\study\source\package.json",
        "demo\study\template\mapping_template.json",
        "demo\study\template\rulepack_seed.json",
        "demo\study\template\study_bindings.json",
        "demo\study\sites.csv",
        "config\crucible.toml",
        "config\roles.example.toml",
        "README-FIRST.txt",
        "SHA256SUMS.txt"
    )
    $missing = @()
    foreach ($rel in $requiredFiles) {
        if (-not (Test-Path -LiteralPath (Join-Path $RootDir $rel) -PathType Leaf)) { $missing += $rel }
    }
    if (-not (Test-Path -LiteralPath (Join-Path $RootDir "demo\study\design_changes") -PathType Container)) {
        $missing += "demo\study\design_changes\"
    }
    Add-Check "layout:portable" ($missing.Count -eq 0) $(
        if ($missing.Count -eq 0) { "portable layout: $($requiredFiles.Count + 1) required files and folders present" }
        else { "missing from the portable layout: " + ($missing -join ", ") })
}

function Test-DataRootMarker([string]$RootDir) {
    $cfgPath = Join-Path $RootDir "config\crucible.toml"
    if (-not (Test-Path -LiteralPath $cfgPath -PathType Leaf)) {
        Add-Check "config:data_root_marker" $false "config\crucible.toml not found"
        return
    }
    $cfgText = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8
    $m = [regex]::Match($cfgText, "(?m)^\s*data_root\s*=\s*['""]?([^'""\r\n#]*)")
    $value = if ($m.Success) { $m.Groups[1].Value.Trim() } else { "<not set>" }
    $ok = ($value -eq $dataRootLabel)
    Add-Check "config:data_root_marker" $ok $(
        if ($ok) { "config\crucible.toml sets data_root = '$dataRootLabel'" }
        else { "config\crucible.toml data_root is '$value', expected '$dataRootLabel'" })
}

function Test-Signatures([string]$RootDir) {
    foreach ($exe in @("bin\crucible-engine.exe", "bin\crucible-cli.exe", "bin\crucible-ui.exe")) {
        $path = Join-Path $RootDir $exe
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            Add-Check ("signature:" + $exe) $false "file missing"
            continue
        }
        $sig = Get-AuthenticodeSignature -LiteralPath $path
        $thumb = if ($sig.SignerCertificate) { $sig.SignerCertificate.Thumbprint } else { "" }
        $ok = ($sig.Status -eq "Valid") -and ($thumb -ieq $ExpectedSignerThumbprint)
        $detail = "status=$($sig.Status) thumbprint=$thumb"
        if (-not $ok -and $AllowUntrustedTestCertificate -and ($sig.Status -eq "UnknownError") -and ($thumb -ieq $ExpectedSignerThumbprint)) {
            $ok = $true
            $detail = "status=$($sig.Status) thumbprint=$thumb (test certificate, chain not trusted on this machine)"
        }
        Add-Check ("signature:" + $exe) $ok $detail
    }
}

function Test-NoMachineWide {
    $services = @(Get-Service -Name "CRUCIBLE*" -ErrorAction SilentlyContinue)
    Add-Check "machine:no_service" ($services.Count -eq 0) $(
        if ($services.Count -eq 0) { "no CRUCIBLE* Windows service" }
        else { "CRUCIBLE* services found: " + (($services | ForEach-Object { $_.Name }) -join ", ") })

    if (-not $SkipFirewall) {
        try {
            $rules = @(Get-NetFirewallRule -DisplayName "CRUCIBLE*" -ErrorAction Stop)
            Add-Check "machine:no_firewall_rule" ($rules.Count -eq 0) $(
                if ($rules.Count -eq 0) { "no CRUCIBLE* firewall rule" }
                else { "CRUCIBLE* firewall rules found: " + (($rules | ForEach-Object { $_.DisplayName }) -join ", ") })
        }
        catch {
            Add-Check "machine:no_firewall_rule" $false ("could not read firewall rules: " + $_.Exception.Message)
        }
    }

    $hklmKeys = @("HKLM:\Software\CRUCIBLE", "HKLM:\Software\WOW6432Node\CRUCIBLE")
    $presentKeys = @($hklmKeys | Where-Object { Test-Path -LiteralPath $_ })
    Add-Check "machine:no_hklm_key" ($presentKeys.Count -eq 0) $(
        if ($presentKeys.Count -eq 0) { "no HKLM CRUCIBLE key" }
        else { "HKLM key present: " + ($presentKeys -join ", ") })

    $hklmArp = @(Find-UninstallEntry "HKLM")
    $machineArp = @($hklmArp | Where-Object { $script:allowedHklmArp -notcontains $_.keyPath })
    Add-Check "machine:no_hklm_uninstall_entry" ($machineArp.Count -eq 0) $(
        if ($machineArp.Count -gt 0) { "HKLM Uninstall entry present: " + (($machineArp | ForEach-Object { $_.keyPath }) -join ", ") }
        elseif ($hklmArp.Count -gt 0) { "only the ARP entry Windows Installer publishes for the per-user product: " + (($hklmArp | ForEach-Object { $_.keyPath }) -join ", ") }
        else { "no HKLM Uninstall entry for CRUCIBLE" })
}

function Test-ShortcutTarget([string]$RootDir) {
    $ui = Join-Path $RootDir "bin\crucible-ui.exe"
    $shell = $null
    try {
        $shell = New-Object -ComObject WScript.Shell
        $lnk = $shell.CreateShortcut($shortcutLnk)
        $readTarget = [string]$lnk.TargetPath
        if ($readTarget) {
            $ok = ((Normalize-Path $readTarget) -eq (Normalize-Path $ui))
            Add-Check "msi:shortcut_target" $ok ("shortcut target=$readTarget expected=$ui")
        }
        else {
            Add-Info "msi:shortcut_target" "shortcut target could not be read; link file exists"
        }
    }
    catch {
        Add-Info "msi:shortcut_target" ("shortcut target could not be read: " + $_.Exception.Message)
    }
    finally {
        if ($shell) { try { [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($shell) } catch { } }
    }
}

# ---------------------------------------------------------------- start
Write-Line "CRUCIBLE IQ verification (read-only)"
Write-Line ("Layout: {0}; Root: {1}; DataRoot: {2}; mode: {3}" -f $Layout, $Root, $dataRootLabel,
    $(if ($AfterUninstall) { "after-uninstall" } else { "after-install" }))

if (-not $AfterUninstall) {
    if (-not (Test-Path -LiteralPath $Root -PathType Container)) {
        [Console]::Error.WriteLine("iq_verify: Root does not exist: $Root")
        exit 2
    }
    $rootFull = (Resolve-Path -LiteralPath $Root).Path

    Test-SumsFile $rootFull
    Test-Layout $rootFull
    Test-DataRootMarker $rootFull

    if ($ExpectedSignerThumbprint) {
        Test-Signatures $rootFull
    }

    if ($Layout -eq "msi") {
        if (-not $SkipRegistry) {
            $hkcArp = @(Find-UninstallEntry "HKCU")
            $hklmArp = @(Find-UninstallEntry "HKLM")
            $entry = $null
            if ($hkcArp.Count -gt 0) { $entry = $hkcArp[0] }
            elseif ($hklmArp.Count -gt 0) { $entry = $hklmArp[0] }
            # The registration context decides what kind of installation it is:
            # the product must be in the current user's Installer context and not in
            # the machine one (S-1-5-18), whichever hive holds the ARP entry.
            $sid = Get-CurrentUserSid
            $userProducts = @(Get-InstallerContextProducts -Sid $sid -NamePattern "CRUCIBLE*")
            $machineProducts = @(Get-InstallerContextProducts -Sid "S-1-5-18" -NamePattern "CRUCIBLE*")
            Add-Check "msi:per_user_context" ($userProducts.Count -gt 0 -and $machineProducts.Count -eq 0) (
                "per-user registration under UserData\${sid}: $($userProducts.Count) product(s); " +
                "machine context (S-1-5-18): $($machineProducts.Count)")
            if ($null -ne $entry -and $entry.hive -eq "HKLM" -and $userProducts.Count -gt 0 -and $machineProducts.Count -eq 0) {
                $script:allowedHklmArp += $entry.keyPath
            }
            Add-Check "msi:arp_entry" ($null -ne $entry -and $entry.UninstallString) $(
                if ($entry) {
                    "$($entry.hive) Uninstall entry: DisplayName=$($entry.DisplayName) DisplayVersion=$($entry.DisplayVersion) " +
                    "InstallLocation=$($entry.InstallLocation)"
                }
                else { "no CRUCIBLE entry under the HKCU or HKLM Uninstall key" })
            if ($entry -and $entry.InstallLocation) {
                Add-Check "msi:arp_install_location" ((Normalize-Path $entry.InstallLocation) -eq (Normalize-Path $rootFull)) (
                    "InstallLocation=$($entry.InstallLocation)")
            }
            if ($entry -and $ExpectedVersion) {
                Add-Check "msi:arp_version" ([string]$entry.DisplayVersion -eq $ExpectedVersion) (
                    "DisplayVersion=$($entry.DisplayVersion) expected=$ExpectedVersion")
            }
            $installKey = "HKCU:\Software\CRUCIBLE\Install"
            $shortcutValue = $null
            if (Test-Path -LiteralPath $installKey) {
                $shortcutValue = (Get-ItemProperty -LiteralPath $installKey -ErrorAction SilentlyContinue).StartMenuShortcut
            }
            Add-Check "msi:hkcu_registry" ([string]$shortcutValue -eq "1") (
                "HKCU\Software\CRUCIBLE\Install StartMenuShortcut=$shortcutValue (expected 1)")
        }

        $shortcutExists = Test-Path -LiteralPath $shortcutLnk -PathType Leaf
        Add-Check "msi:start_menu_shortcut" $shortcutExists $(
            if ($shortcutExists) { "$shortcutDirLabel\CRUCIBLE.lnk present" }
            else { "$shortcutDirLabel\CRUCIBLE.lnk not found" })
        if ($shortcutExists) { Test-ShortcutTarget $rootFull }
    }
    else {
        Add-Info "msi_checks" "layout portable: Start Menu shortcut and Add/Remove Programs entry are not applicable (the per-user MSI checks them with -Layout msi)"
    }

    Test-NoMachineWide
}
else {
    # ---- after uninstall -------------------------------------------------------------
    if (Test-Path -LiteralPath $Root) {
        $left = @(Get-ChildItem -LiteralPath $Root -Recurse -Force -ErrorAction SilentlyContinue)
        Add-Check "uninstall:program_files_removed" ($left.Count -eq 0) ("$($left.Count) entries remain under $Root")
    }
    else {
        Add-Check "uninstall:program_files_removed" $true "installation folder removed"
    }

    Add-Check "uninstall:start_menu_shortcut_removed" (-not (Test-Path -LiteralPath $shortcutLnk) -and -not (Test-Path -LiteralPath $shortcutDir)) (
        "$shortcutDirLabel absent=$(-not (Test-Path -LiteralPath $shortcutDir))")

    if (-not $SkipRegistry) {
        $hkc = @(Find-UninstallEntry "HKCU")
        Add-Check "uninstall:arp_entry_removed" ($hkc.Count -eq 0) $(
            if ($hkc.Count -eq 0) { "no HKCU Uninstall entry for CRUCIBLE" }
            else { "still present: " + (($hkc | ForEach-Object { $_.DisplayName }) -join ", ") })
        $hklmAfter = @(Find-UninstallEntry "HKLM")
        Add-Check "uninstall:hklm_arp_entry_removed" ($hklmAfter.Count -eq 0) $(
            if ($hklmAfter.Count -eq 0) { "no HKLM Uninstall entry for CRUCIBLE" }
            else { "still present: " + (($hklmAfter | ForEach-Object { $_.keyPath }) -join ", ") })
        $sidAfter = Get-CurrentUserSid
        $regUser = @(Get-InstallerContextProducts -Sid $sidAfter -NamePattern "CRUCIBLE*")
        $regMachine = @(Get-InstallerContextProducts -Sid "S-1-5-18" -NamePattern "CRUCIBLE*")
        Add-Check "uninstall:installer_registration_removed" ($regUser.Count -eq 0 -and $regMachine.Count -eq 0) (
            "CRUCIBLE products registered: per-user=$($regUser.Count) machine=$($regMachine.Count)")
        $hkcuKey = Test-Path -LiteralPath "HKCU:\Software\CRUCIBLE"
        Add-Check "uninstall:hkcu_registry_removed" (-not $hkcuKey) ("HKCU\Software\CRUCIBLE present=$hkcuKey")
    }

    Test-NoMachineWide

    if ($ExpectDataRootRemoved) {
        Add-Check "uninstall:data_root_removed" (-not (Test-Path -LiteralPath $dataRoot)) (
            "$dataRootLabel exists=$(Test-Path -LiteralPath $dataRoot)")
    }
    else {
        $dataExists = Test-Path -LiteralPath $dataRoot -PathType Container
        Add-Check "uninstall:data_root_preserved" $dataExists $(
            if ($dataExists) { "$dataRootLabel preserved (user data; the installer does not own it)" }
            else { "$dataRootLabel not found after uninstall (expected it to exist and be preserved; create it in the smoke test or pass -ExpectDataRootRemoved)" })
    }
}

$counted = @($script:results | Where-Object { $null -eq $_.PSObject.Properties['info'] })
$infoCount = $script:results.Count - $counted.Count
$passed = $counted.Count - $script:failed
$report = [pscustomobject]@{
    script      = "iq_verify.ps1"
    layout      = $Layout
    mode        = if ($AfterUninstall) { "after-uninstall" } else { "after-install" }
    generatedAt = (Get-Date).ToString("o")
    root        = $Root
    dataRoot    = $dataRootLabel
    passed      = $passed
    failed      = $script:failed
    results     = $script:results
}
if ($ReportPath) {
    $dir = Split-Path -Parent $ReportPath
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
    $report | ConvertTo-Json -Depth 6 | Out-File -LiteralPath $ReportPath -Encoding UTF8
    Write-Line "Report written: $ReportPath"
}
Write-Line ("IQ check result: {0} passed, {1} failed, {2} info" -f $passed, $script:failed, $infoCount)
if ($script:failed -gt 0) { exit 1 } else { exit 0 }
