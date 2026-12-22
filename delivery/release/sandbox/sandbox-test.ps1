#requires -Version 5.1
<#
.SYNOPSIS
Clean-room test of CRUCIBLE inside Windows Sandbox (prepared, not run by the project).

.DESCRIPTION
Runs inside the sandbox started by CRUCIBLE-test.wsb. The input folder is read-only and
contains the portable ZIP, the MSI, SHA256SUMS.txt, this script and, when the offline check is
wanted, verify-release.ps1; the output folder is the only writable shared folder and receives
CRUCIBLE-sandbox-report.txt and the MSI logs.

Steps (each result is recorded as PASS, FAIL, WARN, SKIP or INFO):
  0. When verify-release.ps1 is in the input folder, run the offline package check (outer and
     inner SHA256SUMS.txt, portable layout, data_root marker, leak scan) and record its result.
  1. Verify SHA256SUMS.txt for the ZIP and the MSI (both must be listed).
  2. Extract the ZIP, verify its inner SHA256SUMS.txt, start bin\crucible-ui.exe, wait for the
     engine host on \\.\pipe\crucible, check that %LOCALAPPDATA%\CRUCIBLE\data was created and
     open the demo project prj_demo through crucible-cli.exe.
  3. Install the MSI per user (msiexec /i ... /qn), check the installation under
     %LOCALAPPDATA%\Programs\CRUCIBLE, the Start Menu shortcut, the Add/Remove entry and that
     no firewall rule, service or HKLM value exists, repeat the first-start check from the
     installed folder, then uninstall and check that nothing is left.
     The data root is user data: the MSI keeps it on uninstall; the test records that and then
     removes it as test cleanup (pass -KeepUserData to keep it).

The portable contract (c)/(d) - the UI starting the host hidden and the host creating the data
root, keys and demo on first start - is implemented in the engine and the UI; a FAIL on those steps
is a real deviation and is reported with the exact reason.

Nothing here is executed by the project. The user decides whether to enable Windows Sandbox.

.PARAMETER InputDir
Shared read-only input folder inside the sandbox (default C:\Sandbox\input).

.PARAMETER OutputDir
Shared writable output folder inside the sandbox (default C:\Sandbox\output).

.PARAMETER TimeoutSeconds
Seconds to wait for the engine host named pipe after starting the UI (default 90).

.PARAMETER KeepUserData
Keep %LOCALAPPDATA%\CRUCIBLE\data after the MSI uninstall (default: remove it as test cleanup).
#>
param(
    [string]$InputDir = "C:\Sandbox\input",
    [string]$OutputDir = "C:\Sandbox\output",
    [int]$TimeoutSeconds = 90,
    [switch]$KeepUserData
)

$ErrorActionPreference = "Stop"

$dataRoot = Join-Path $env:LOCALAPPDATA "CRUCIBLE\data"
$dataRootLabel = "%LOCALAPPDATA%\CRUCIBLE\data"
$installDir = Join-Path $env:LOCALAPPDATA "Programs\CRUCIBLE"
$installDirLabel = "%LOCALAPPDATA%\Programs\CRUCIBLE"
$shortcutDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\CRUCIBLE"
$shortcutPath = Join-Path $shortcutDir "CRUCIBLE.lnk"
$workRoot = Join-Path $env:TEMP "CRUCIBLE-sandbox"

if (-not (Test-Path -LiteralPath $OutputDir -PathType Container)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}
$reportPath = Join-Path $OutputDir "CRUCIBLE-sandbox-report.txt"
$script:counts = @{ PASS = 0; FAIL = 0; WARN = 0; SKIP = 0; INFO = 0 }

function Add-Result([string]$status, [string]$name, [string]$detail) {
    $line = "{0}  {1}: {2}" -f $status, $name, $detail
    Write-Output $line
    Add-Content -LiteralPath $reportPath -Value $line -Encoding UTF8
    $script:counts[$status] = 1 + [int]$script:counts[$status]
}

function Check([string]$name, [bool]$ok, [string]$detail, [string]$failDetail = "") {
    if ($ok) { Add-Result "PASS" $name $detail; return $true }
    Add-Result "FAIL" $name $(if ($failDetail) { $failDetail } else { $detail })
    return $false
}

function Write-Header {
    Add-Content -LiteralPath $reportPath -Value "CRUCIBLE clean-room test (Windows Sandbox) - $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')" -Encoding UTF8
    Add-Content -LiteralPath $reportPath -Value ("OS: {0} | PowerShell: {1}" -f [System.Environment]::OSVersion.VersionString, $PSVersionTable.PSVersion) -Encoding UTF8
    Add-Content -LiteralPath $reportPath -Value ("Input: {0} | Output: {1} | Networking: disabled (WSB)" -f $InputDir, $OutputDir) -Encoding UTF8
    Add-Content -LiteralPath $reportPath -Value "" -Encoding UTF8
}

function Test-HostPipe {
    try {
        if (Test-Path -LiteralPath "\\.\pipe\crucible") { return $true }
    } catch { }
    try {
        $pipes = [System.IO.Directory]::GetFiles("\\.\pipe\")
        if ($pipes -match "[\\/]crucible$") { return $true }
    } catch { }
    return $false
}

function Stop-CrucibleProcesses {
    foreach ($name in @("crucible-ui", "crucible-engine", "crucible-cli")) {
        Get-Process -Name $name -ErrorAction SilentlyContinue | ForEach-Object {
            try { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue } catch { }
        }
    }
    Start-Sleep -Seconds 1
}

function Reset-DataRoot([string]$label) {
    if (Test-Path -LiteralPath $dataRoot) {
        Add-Result "INFO" "$label data root before first start" "$dataRootLabel already existed; removed for a clean first-start test"
        Remove-Item -LiteralPath $dataRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
    else {
        Add-Result "INFO" "$label data root before first start" "$dataRootLabel does not exist yet"
    }
}

function Read-Sums([string]$Dir, [string]$SumsName) {
    $sumsPath = Join-Path $Dir $SumsName
    $result = [pscustomobject]@{ ok = $false; checked = 0; failed = @(); names = @(); error = "" }
    if (-not (Test-Path -LiteralPath $sumsPath -PathType Leaf)) {
        $result.error = "$SumsName not found in $Dir"
        return $result
    }
    $failures = @()
    $names = @()
    $checked = 0
    foreach ($raw in @(Get-Content -LiteralPath $sumsPath -Encoding UTF8)) {
        $line = $raw.Trim()
        if (-not $line) { continue }
        $m = [regex]::Match($line, "^([0-9a-fA-F]{64})[ \t]+\*?(.+)$")
        if (-not $m.Success) { $failures += "bad line: $line"; continue }
        $expected = $m.Groups[1].Value.ToLowerInvariant()
        $rel = $m.Groups[2].Value.Trim()
        $names += ($rel -replace "\\", "/")
        $file = Join-Path $Dir ($rel -replace "/", "\")
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { $failures += "missing $rel"; continue }
        $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        $checked += 1
        if ($actual -ne $expected) { $failures += "hash mismatch $rel" }
    }
    $result.checked = $checked
    $result.failed = $failures
    $result.names = $names
    $result.ok = ($failures.Count -eq 0)
    return $result
}

function Test-SuiteRun([string]$label, [string]$root, [string]$configRel) {
    $ok = $true
    $ui = Join-Path $root "bin\crucible-ui.exe"
    $cli = Join-Path $root "bin\crucible-cli.exe"
    $uiProc = $null
    if (-not (Test-Path -LiteralPath $ui -PathType Leaf)) {
        Add-Result "FAIL" "$label UI executable" "bin\crucible-ui.exe not found under $label folder"
        return $false
    }
    try {
        $uiProc = Start-Process -FilePath $ui -WorkingDirectory (Join-Path $root "bin") -PassThru
        Add-Result "INFO" "$label UI started" "bin\crucible-ui.exe started; waiting up to $TimeoutSeconds s for \\.\pipe\crucible"
    }
    catch {
        Add-Result "FAIL" "$label UI started" ("could not start bin\crucible-ui.exe: {0}" -f $_.Exception.Message)
        return $false
    }
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $hostUp = $false
    while ($sw.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        if (Test-HostPipe) { $hostUp = $true; break }
        if ($uiProc.HasExited) { break }
        Start-Sleep -Milliseconds 1000
    }
    $sw.Stop()
    $uiExited = $true
    $uiCode = "?"
    try { $uiExited = $uiProc.HasExited; if ($uiExited) { $uiCode = $uiProc.ExitCode } } catch { }
    if ($hostUp) {
        Add-Result "PASS" "$label host responds" ("\\.\pipe\crucible available after {0:N0} s" -f $sw.Elapsed.TotalSeconds)
    }
    else {
        Add-Result "FAIL" "$label host responds" ("no \\.\pipe\crucible after {0} s (UI exited: {1}, code {2}). Pending from the engine: the UI starts the host hidden from bin\ with ..\config\crucible.toml (contract (c))." -f $TimeoutSeconds, $uiExited, $uiCode)
        $ok = $false
    }

    $dataOk = Test-Path -LiteralPath $dataRoot -PathType Container
    if ($dataOk) {
        $top = @(Get-ChildItem -LiteralPath $dataRoot -Force -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)
        $list = if ($top.Count) { $top -join ", " } else { "empty" }
        Add-Result "PASS" "$label data root created" "$dataRootLabel exists (top-level: $list)"
    }
    else {
        Add-Result "FAIL" "$label data root created" ("{0} was not created on first start. Pending from the engine: the host expands the marker and creates the data root, keys and demo (contract (d))." -f $dataRootLabel)
        $ok = $false
    }

    if ($hostUp -and (Test-Path -LiteralPath $cli -PathType Leaf)) {
        $binDir = Join-Path $root "bin"
        Push-Location $binDir
        try {
            $createOut = ""
            $createCode = -1
            try {
                $createOut = (& $cli project create --project prj_demo --config $configRel 2>&1 | Out-String).Trim()
                $createCode = $LASTEXITCODE
            }
            catch { $createOut = $_.Exception.Message }
            Add-Result "INFO" "$label demo project create via CLI" ("exit {0}: {1}" -f $createCode, (($createOut -replace "\r?\n", " | ") -replace "\s+", " "))
            $preOut = ""
            $preCode = -1
            try {
                $preOut = (& $cli preflight --project prj_demo 2>&1 | Out-String).Trim()
                $preCode = $LASTEXITCODE
            }
            catch { $preOut = $_.Exception.Message }
            if ($preCode -eq 0) {
                Add-Result "PASS" "$label demo opened via CLI" "crucible-cli preflight --project prj_demo exit 0"
            }
            else {
                Add-Result "FAIL" "$label demo opened via CLI" ("crucible-cli preflight --project prj_demo exit {0}: {1}" -f $preCode, (($preOut -replace "\r?\n", " | ") -replace "\s+", " "))
                $ok = $false
            }
        }
        finally { Pop-Location }
    }
    else {
        Add-Result "SKIP" "$label demo opened via CLI" "engine host did not respond; CLI cannot reach it"
        $ok = $false
    }

    Stop-CrucibleProcesses
    if ($uiProc -and -not $uiExited) {
        try { if (-not $uiProc.HasExited) { Stop-Process -Id $uiProc.Id -Force -ErrorAction SilentlyContinue } } catch { }
    }
    return $ok
}

function Find-ArpEntry {
    try {
        return @(Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq "CRUCIBLE" })
    }
    catch { return @() }
}

function Invoke-Msi([string]$arguments, [string]$logPath) {
    $full = @($arguments, "/qn", "/L*v", ('"' + $logPath + '"'))
    $p = Start-Process -FilePath "msiexec.exe" -ArgumentList $full -Wait -PassThru
    return $p.ExitCode
}

# ---------------------------------------------------------------- start
try {
    if (Test-Path -LiteralPath $reportPath) { Remove-Item -LiteralPath $reportPath -Force }
    Write-Header

    $zip = @(Get-ChildItem -LiteralPath $InputDir -Filter "CRUCIBLE-portable-*.zip" -File -ErrorAction SilentlyContinue)
    $msi = @(Get-ChildItem -LiteralPath $InputDir -Filter "CRUCIBLE-*.msi" -File -ErrorAction SilentlyContinue)
    $sumsFile = Join-Path $InputDir "SHA256SUMS.txt"
    $inputsOk = $true
    if ($zip.Count -ne 1) { Add-Result "FAIL" "input ZIP" ("expected one CRUCIBLE-portable-*.zip in input; found {0}" -f $zip.Count); $inputsOk = $false }
    if ($msi.Count -ne 1) { Add-Result "FAIL" "input MSI" ("expected one CRUCIBLE-*.msi in input; found {0}" -f $msi.Count); $inputsOk = $false }
    if (-not (Test-Path -LiteralPath $sumsFile -PathType Leaf)) { Add-Result "FAIL" "input SHA256SUMS.txt" "SHA256SUMS.txt not found in input"; $inputsOk = $false }
    if (-not $inputsOk) {
        Add-Result "INFO" "result" "inputs missing; test stopped"
        throw "inputs missing (see FAIL lines above); test stopped"
    }
    $zipPath = $zip[0].FullName
    $msiPath = $msi[0].FullName
    Add-Result "INFO" "inputs" ("{0} ({1} bytes) | {2} ({3} bytes)" -f $zip[0].Name, $zip[0].Length, $msi[0].Name, $msi[0].Length)

    $verifyScript = Join-Path $InputDir "verify-release.ps1"
    if (Test-Path -LiteralPath $verifyScript -PathType Leaf) {
        try {
            $verifyOut = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $verifyScript -ReleaseDir $InputDir 2>&1 | Out-String
            $verifyCode = $LASTEXITCODE
            if ($verifyCode -eq 0) {
                Add-Result "PASS" "verify-release.ps1" "offline package check passed (sums, layout, data_root marker, leak scan)"
            }
            else {
                Add-Result "FAIL" "verify-release.ps1" ("exit {0}: {1}" -f $verifyCode, (($verifyOut -replace "\s+", " ").Trim()))
            }
            foreach ($line in ($verifyOut -split "\r?\n")) {
                if ($line.Trim()) { Add-Content -LiteralPath $reportPath -Value ("    " + $line.Trim()) -Encoding UTF8 }
            }
        }
        catch {
            Add-Result "FAIL" "verify-release.ps1" ("could not run it: {0}" -f $_.Exception.Message)
        }
    }
    else {
        Add-Result "SKIP" "verify-release.ps1" "not found in the input folder (copy delivery\release\verify-release.ps1 there to include the offline package check)"
    }

    $outer = Read-Sums $InputDir "SHA256SUMS.txt"
    if ($outer.failed.Count -eq 0) {
        Add-Result "PASS" "outer SHA256SUMS.txt" ("checked {0} file(s): hashes match" -f $outer.checked)
    }
    else {
        Add-Result "FAIL" "outer SHA256SUMS.txt" ("{0} problem(s): {1}" -f $outer.failed.Count, ($outer.failed -join "; "))
    }
    $zipListed = @($outer.names | Where-Object { $_ -like "CRUCIBLE-portable-*.zip" }).Count -gt 0
    $msiListed = @($outer.names | Where-Object { $_ -like "CRUCIBLE-*.msi" }).Count -gt 0
    [void](Check "outer SHA256SUMS.txt lists the ZIP" $zipListed "ZIP listed" "SHA256SUMS.txt does not list the portable ZIP")
    [void](Check "outer SHA256SUMS.txt lists the MSI" $msiListed "MSI listed" "SHA256SUMS.txt does not list the MSI; add the MSI SHA-256 line to the release folder's SHA256SUMS.txt")

    # ---- Portable ZIP ------------------------------------------------
    $portableRoot = Join-Path $workRoot "portable"
    if (Test-Path -LiteralPath $workRoot) { Remove-Item -LiteralPath $workRoot -Recurse -Force -ErrorAction SilentlyContinue }
    New-Item -ItemType Directory -Path $portableRoot -Force | Out-Null
    try {
        Expand-Archive -LiteralPath $zipPath -DestinationPath $portableRoot -Force
        $root = Get-ChildItem -LiteralPath $portableRoot -Directory | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName "bin\crucible-ui.exe") } | Select-Object -First 1
        if (-not $root) { throw "no folder with bin\crucible-ui.exe inside the ZIP" }
        $zipRoot = $root.FullName
        Add-Result "PASS" "ZIP extracted" ("folder {0} with bin\crucible-ui.exe" -f $root.Name)
        $inner = Read-Sums $zipRoot "SHA256SUMS.txt"
        if ($inner.failed.Count -eq 0) { Add-Result "PASS" "inner SHA256SUMS.txt" ("checked {0} file(s): hashes match" -f $inner.checked) }
        else { Add-Result "FAIL" "inner SHA256SUMS.txt" ("{0} problem(s): {1}" -f $inner.failed.Count, ($inner.failed -join "; ")) }

        Stop-CrucibleProcesses
        Reset-DataRoot "portable"
        $portableOk = Test-SuiteRun "portable" $zipRoot "..\config\crucible.toml"
        Add-Result "INFO" "portable suite result" $(if ($portableOk) { "all checks passed" } else { "one or more checks failed (see above)" })
    }
    catch {
        Add-Result "FAIL" "portable ZIP test" ("{0}" -f $_.Exception.Message)
    }
    finally {
        Stop-CrucibleProcesses
    }

    # ---- MSI per user ------------------------------------------------
    $msiInstallLog = Join-Path $OutputDir "msi-install.log"
    $msiUninstallLog = Join-Path $OutputDir "msi-uninstall.log"
    try {
        Stop-CrucibleProcesses
        Reset-DataRoot "msi"
        if (Test-Path -LiteralPath $installDir) { Remove-Item -LiteralPath $installDir -Recurse -Force -ErrorAction SilentlyContinue }
        $installCode = Invoke-Msi ("/i " + '"' + $msiPath + '"') $msiInstallLog
        [void](Check "MSI installed per user" ($installCode -eq 0 -or $installCode -eq 3010) ("msiexec /i exit {0}; log copied to output" -f $installCode) ("msiexec /i exit {0}; see msi-install.log in the output folder" -f $installCode))
        if ($installCode -eq 0 -or $installCode -eq 3010) {
            [void](Check "MSI install folder" (Test-Path -LiteralPath (Join-Path $installDir "bin\crucible-ui.exe") -PathType Leaf) ("{0}\bin\crucible-ui.exe present" -f $installDirLabel) ("{0}\bin\crucible-ui.exe not found after install" -f $installDirLabel))
            $cfg = Join-Path $installDir "config\crucible.toml"
            $cfgOk = $false
            if (Test-Path -LiteralPath $cfg -PathType Leaf) {
                $cfgText = Get-Content -LiteralPath $cfg -Raw -Encoding UTF8
                $cfgOk = ($cfgText -match "data_root\s*=\s*['""]?%LOCALAPPDATA%\\CRUCIBLE\\data['""]?")
            }
            [void](Check "MSI portable config marker" $cfgOk "config\crucible.toml data_root is %LOCALAPPDATA%\CRUCIBLE\data" "installed config\crucible.toml is missing or has no %LOCALAPPDATA%\CRUCIBLE\data data_root marker")
            [void](Check "Start Menu shortcut" (Test-Path -LiteralPath $shortcutPath -PathType Leaf) "shortcut %APPDATA%\Microsoft\Windows\Start Menu\Programs\CRUCIBLE\CRUCIBLE.lnk present" "Start Menu shortcut not found")
            [void](Check "Add/Remove Programs entry" ((Find-ArpEntry).Count -gt 0) "per-user CRUCIBLE uninstall entry present" "no CRUCIBLE entry under HKCU Uninstall")

            $svc = @(Get-Service -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*CRUCIBLE*" })
            [void](Check "No CRUCIBLE service" ($svc.Count -eq 0) "no CRUCIBLE service" ("service found: {0}" -f (($svc | ForEach-Object { $_.Name }) -join ", ")))
            try {
                $fw = @(Get-NetFirewallRule -ErrorAction Stop | Where-Object { $_.DisplayName -like "CRUCIBLE*" })
                [void](Check "No CRUCIBLE firewall rule" ($fw.Count -eq 0) "no CRUCIBLE firewall rule" ("firewall rule found: {0}" -f (($fw | ForEach-Object { $_.DisplayName }) -join ", ")))
            }
            catch { Add-Result "SKIP" "No CRUCIBLE firewall rule" ("could not read firewall rules: {0}" -f $_.Exception.Message) }
            $hklm = (Test-Path "HKLM:\Software\CRUCIBLE") -or (Test-Path "HKLM:\Software\WOW6432Node\CRUCIBLE")
            [void](Check "No HKLM registry value" (-not $hklm) "no HKLM CRUCIBLE key" "HKLM CRUCIBLE key exists after a per-user install")

            $msiOk = Test-SuiteRun "msi" $installDir "..\config\crucible.toml"
            Add-Result "INFO" "msi suite result" $(if ($msiOk) { "all checks passed" } else { "one or more checks failed (see above)" })

            # ---- Uninstall --------------------------------------------
            Stop-CrucibleProcesses
            $uninstallCode = Invoke-Msi ("/x " + '"' + $msiPath + '"') $msiUninstallLog
            [void](Check "MSI uninstalled" ($uninstallCode -eq 0 -or $uninstallCode -eq 3010) ("msiexec /x exit {0}; log copied to output" -f $uninstallCode) ("msiexec /x exit {0}; see msi-uninstall.log in the output folder" -f $uninstallCode))
            [void](Check "Install folder removed" (-not (Test-Path -LiteralPath $installDir)) "$installDirLabel removed" "$installDirLabel still exists after uninstall")
            [void](Check "Start Menu folder removed" (-not (Test-Path -LiteralPath $shortcutDir)) "Programs\CRUCIBLE removed" "Start Menu folder CRUCIBLE still exists after uninstall")
            [void](Check "Add/Remove Programs entry removed" ((Find-ArpEntry).Count -eq 0) "no CRUCIBLE entry under HKCU Uninstall" "CRUCIBLE uninstall entry still present after uninstall")
            [void](Check "Per-user registry value removed" (-not (Test-Path "HKCU:\Software\CRUCIBLE")) "HKCU\Software\CRUCIBLE removed" "HKCU\Software\CRUCIBLE still exists after uninstall")
            $stillRunning = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -like "crucible-*" })
            [void](Check "No CRUCIBLE process left" ($stillRunning.Count -eq 0) "no crucible-ui, crucible-engine or crucible-cli process" ("process left: {0}" -f (($stillRunning | ForEach-Object { $_.ProcessName }) -join ", ")))
            $dataKept = Test-Path -LiteralPath $dataRoot
            if ($dataKept) {
                Add-Result "INFO" "Data root after uninstall" "$dataRootLabel is kept by the MSI (user data, documented default)"
                if (-not $KeepUserData) {
                    Remove-Item -LiteralPath $dataRoot -Recurse -Force -ErrorAction SilentlyContinue
                    $parent = Split-Path -Parent $dataRoot
                    if ((Test-Path -LiteralPath $parent -PathType Container) -and -not (Get-ChildItem -LiteralPath $parent -Force -ErrorAction SilentlyContinue)) {
                        Remove-Item -LiteralPath $parent -Force -ErrorAction SilentlyContinue
                    }
                }
            }
            else {
                Add-Result "INFO" "Data root after uninstall" "$dataRootLabel was not present"
            }
            if (-not $KeepUserData) {
                [void](Check "Nothing left after uninstall" (-not (Test-Path -LiteralPath $dataRoot)) "installation, shortcut, Add/Remove entry, registry key and the test data root are gone" "data root still exists after test cleanup")
            }
            else {
                Add-Result "SKIP" "Nothing left after uninstall" "-KeepUserData: %LOCALAPPDATA%\CRUCIBLE\data kept on purpose"
            }
        }
        else {
            Add-Result "SKIP" "MSI checks after install" "installation failed; uninstall and portable results above"
        }
    }
    catch {
        Add-Result "FAIL" "MSI test" ("{0}" -f $_.Exception.Message)
    }
    finally {
        Stop-CrucibleProcesses
    }

    # Copy the MSI logs if msiexec wrote them (they may hold machine paths; the report is local to the sandbox output)
    foreach ($f in @("msi-install.log", "msi-uninstall.log")) {
        $p = Join-Path $OutputDir $f
        if (Test-Path -LiteralPath $p) { Add-Result "INFO" $f ("copied to the output folder ({0} bytes)" -f (Get-Item -LiteralPath $p).Length) }
    }
}
catch {
    Add-Result "FAIL" "sandbox test" ("unexpected error: {0}" -f $_.Exception.Message)
}
finally {
    Add-Content -LiteralPath $reportPath -Value "" -Encoding UTF8
    Add-Content -LiteralPath $reportPath -Value ("SUMMARY: PASS={0} FAIL={1} WARN={2} SKIP={3} INFO={4}" -f $script:counts["PASS"], $script:counts["FAIL"], $script:counts["WARN"], $script:counts["SKIP"], $script:counts["INFO"]) -Encoding UTF8
    Write-Output ("SUMMARY: PASS={0} FAIL={1} WARN={2} SKIP={3} INFO={4}" -f $script:counts["PASS"], $script:counts["FAIL"], $script:counts["WARN"], $script:counts["SKIP"], $script:counts["INFO"])
    Write-Output ("Report: {0}" -f $reportPath)
}

if ($script:counts["FAIL"] -gt 0) { exit 1 }
exit 0
