#requires -Version 5.1
<#
.SYNOPSIS
Offline check of a built CRUCIBLE release folder (portable ZIP, optional MSI, SHA256SUMS).

.DESCRIPTION
Checks a release folder without a network and without changing the machine:
  - the outer SHA256SUMS.txt: every listed file exists and its SHA-256 matches; the portable ZIP
    and, when present, the MSI are listed;
  - the ZIP (extracted into a temporary folder) and its inner SHA256SUMS.txt: every listed file
    exists and matches, and every file of the package is listed;
  - the complete portable layout expected by the MSI and the sandbox test (bin\, runtime\python\,
    share\verifier-py\, share\vaultsim\, demo\, config\, README-FIRST.txt, SHA256SUMS.txt);
  - the data_root marker in config\crucible.toml is exactly '%LOCALAPPDATA%\CRUCIBLE\data';
  - a leak scan over every text file of the package: user-profile paths (drive letter, Users, account name), the account name of
    the computer that runs the check (read from $env:USERNAME at run time, never written to this
    file), SIDs S-1-5-21-..., e-mail addresses, and any .env, .pfx or .key file. The placeholder
    SIDs of roles.example.toml (three all-zero fields) are not findings. Contact addresses inside
    the vendored CPython runtime (runtime\python\, its LICENSE.txt and the tzdata package metadata)
    belong to the upstream authors: they are counted and reported, not treated as leaks.

Prints PASS or FAIL for each check, with the reason on FAIL, and exits 0 when every check passes
or 1 when any check fails. The temporary extraction folder is removed at the end (use -KeepTemp to
keep it for inspection).

.PARAMETER ReleaseDir
The release folder that holds CRUCIBLE-portable-<version>.zip and SHA256SUMS.txt (and optionally
CRUCIBLE-<version>-x64.msi).

.PARAMETER SumsFile
Outer checksum file; default: <ReleaseDir>\SHA256SUMS.txt.

.PARAMETER ZipPath
Portable ZIP; default: the single CRUCIBLE-portable-*.zip in ReleaseDir.

.PARAMETER MsiPath
Optional MSI; default: the CRUCIBLE-*.msi in ReleaseDir when there is one.

.PARAMETER PortableDir
An already extracted portable folder to check instead of the ZIP (layout, marker and leak scan).
The outer and inner checksum checks are skipped when no ZIP is given.

.PARAMETER KeepTemp
Keep the temporary extraction folder and print its path.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\verify-release.ps1 -ReleaseDir C:\release\out

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\verify-release.ps1 -ReleaseDir C:\Sandbox\input
#>
param(
    [Parameter(Mandatory = $true)][string]$ReleaseDir,
    [string]$SumsFile = "",
    [string]$ZipPath = "",
    [string]$MsiPath = "",
    [string]$PortableDir = "",
    [switch]$KeepTemp
)

$ErrorActionPreference = "Stop"
$script:pass = 0
$script:fail = 0

function Report([string]$status, [string]$name, [string]$detail) {
    $line = "{0}  {1}: {2}" -f $status, $name, $detail
    # Written straight to the console so the report lines never mix with a function's return value.
    [Console]::Out.WriteLine($line)
    if ($status -eq "PASS" -or $status -eq "INFO") {
        if ($status -eq "PASS") { $script:pass += 1 }
    }
    else { $script:fail += 1 }
}

function Check([string]$name, [bool]$ok, [string]$okDetail, [string]$failDetail) {
    if ($ok) { Report "PASS" $name $okDetail }
    else { Report "FAIL" $name $(if ($failDetail) { $failDetail } else { $okDetail }) }
}

function Get-LineHash([string]$path) {
    # .NET hasher: Get-FileHash lives in Microsoft.PowerShell.Utility, which
    # Windows PowerShell 5.1 started without a profile from a PowerShell 7 host
    # can fail to autoload (it resolves the PowerShell 7 copy of the module first).
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $stream = [System.IO.File]::OpenRead($path)
        try { $hash = $sha.ComputeHash($stream) } finally { $stream.Dispose() }
        return ([System.BitConverter]::ToString($hash) -replace "-", "").ToLowerInvariant()
    }
    finally {
        $sha.Dispose()
    }
}

# Extracts a ZIP with the .NET ZIP API instead of Expand-Archive: that cmdlet
# lives in the Microsoft.PowerShell.Archive module, whose PowerShell 7 copy is
# unusable from Windows PowerShell 5.1 when the module path is inherited.
function Expand-ZipFile([string]$zipPath, [string]$destination) {
    [void][System.Reflection.Assembly]::Load("System.IO.Compression.FileSystem, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089")
    $archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        foreach ($entry in $archive.Entries) {
            $target = Join-Path $destination ($entry.FullName -replace "/", "\")
            if ($entry.FullName.EndsWith("/") -or $entry.FullName.EndsWith("\")) {
                New-Item -ItemType Directory -Path $target -Force | Out-Null
            }
            else {
                $parent = Split-Path -Parent $target
                if ($parent -and -not (Test-Path -LiteralPath $parent -PathType Container)) {
                    New-Item -ItemType Directory -Path $parent -Force | Out-Null
                }
                [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target, $true)
            }
        }
    }
    finally {
        $archive.Dispose()
    }
}

# Reads SHA256SUMS.txt and verifies every line against the folder. Returns counts and problems.
function Test-SumsFile([string]$dir, [string]$name, [string]$label) {
    $sumsPath = Join-Path $dir $name
    $out = [pscustomobject]@{ exists = $false; lines = 0; checked = 0; problems = @(); names = @() }
    if (-not (Test-Path -LiteralPath $sumsPath -PathType Leaf)) {
        $out.problems += "$name not found"
        return $out
    }
    $out.exists = $true
    $problems = @()
    $names = @()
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
        $relPosix = $rel -replace "\\", "/"
        $names += $relPosix
        $file = Join-Path $dir ($rel -replace "/", "\")
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { $problems += "missing $rel"; continue }
        $checked += 1
        if ((Get-LineHash $file) -ne $expected) { $problems += "SHA-256 mismatch: $rel" }
    }
    $out.lines = $lines
    $out.checked = $checked
    $out.problems = $problems
    $out.names = $names
    if ($problems.Count -eq 0) {
        Report "PASS" $label ("{0}: {1} line(s), {2} file(s), every SHA-256 matches" -f $name, $lines, $checked)
    }
    else {
        Report "FAIL" $label ("{0}: {1} problem(s): {2}" -f $name, $problems.Count, ($problems -join "; "))
    }
    return $out
}

function Test-TextFile([string]$path) {
    try {
        $bytes = [System.IO.File]::ReadAllBytes($path)
    }
    catch {
        return $null
    }
    if ($bytes.Length -eq 0) { return "" }
    $checkLen = [Math]::Min($bytes.Length, 8192)
    for ($i = 0; $i -lt $checkLen; $i++) {
        if ($bytes[$i] -eq 0) { return $null }
    }
    return [System.Text.Encoding]::UTF8.GetString($bytes)
}

function Find-Leaks([string]$root, [string]$accountName) {
    $findings = New-Object System.Collections.Generic.List[string]
    $badFiles = New-Object System.Collections.Generic.List[string]
    $rootFull = (Resolve-Path -LiteralPath $root).Path.TrimEnd("\")
    $all = @(Get-ChildItem -LiteralPath $rootFull -Recurse -File -Force -ErrorAction SilentlyContinue | Sort-Object FullName)
    $textFiles = 0
    $upstreamEmails = 0
    $userPattern = $null
    if ($accountName -and $accountName.Length -ge 2) {
        $userPattern = New-Object System.Text.RegularExpressions.Regex(
            ("(?i)(?<![A-Za-z0-9._-])" + [regex]::Escape($accountName) + "(?![A-Za-z0-9._-])"),
            [System.Text.RegularExpressions.RegexOptions]::Compiled)
    }
    foreach ($f in $all) {
        $rel = $f.FullName.Substring($rootFull.Length).TrimStart("\")
        $leaf = $f.Name.ToLowerInvariant()
        if ($leaf -eq ".env" -or $leaf -like ".env.*" -or $leaf -like "*.env" -or $f.Extension.ToLowerInvariant() -eq ".pfx" -or $f.Extension.ToLowerInvariant() -eq ".key") {
            $badFiles.Add($rel)
        }
        $text = Test-TextFile $f.FullName
        if ($null -eq $text) { continue }
        $textFiles += 1
        # The vendored CPython runtime (runtime\python\) is upstream software: the CPython LICENSE.txt
        # and the tzdata package metadata carry contact addresses of their authors. Those are counted
        # as upstream and not reported; the other rules (path, account name, SID) still apply there.
        $vendored = ($rel -replace "/", "\").ToLowerInvariant().StartsWith("runtime\python\")
        $lines = $text -split "`r?`n", 0
        for ($ln = 0; $ln -lt $lines.Length; $ln++) {
            $line = $lines[$ln]
            if (-not $line) { continue }
            $lineNo = $ln + 1
            $hit = $false
            if ($line -match "(?i)[A-Z]:[\\/]Users[\\/][^\\/\s`"'<>|*?]+") { $findings.Add(("{0}:{1}: user-profile path" -f $rel, $lineNo)); $hit = $true }
            if ($userPattern -and $userPattern.IsMatch($line)) { $findings.Add(("{0}:{1}: account name of this computer" -f $rel, $lineNo)); $hit = $true }
            foreach ($m in [regex]::Matches($line, "\bS-1-5-21-\d+(?:-\d+)+\b")) {
                # S-1-5-21-<a>-<b>-<c>-<rid>: three all-zero fields are the placeholder of
                # roles.example.toml, not the SID of an account.
                $parts = $m.Value -split "-"
                $placeholder = ($parts.Length -ge 7) -and (@($parts[4..6] | Where-Object { $_ -notmatch "^0+$" }).Count -eq 0)
                if (-not $placeholder) { $findings.Add(("{0}:{1}: Windows SID S-1-5-21-..." -f $rel, $lineNo)); $hit = $true }
            }
            if ($line -match "[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+") {
                if ($vendored) { $upstreamEmails += 1 }
                else { $findings.Add(("{0}:{1}: e-mail address" -f $rel, $lineNo)); $hit = $true }
            }
            if ($findings.Count -ge 25 -and $hit) { break }
        }
        if ($findings.Count -ge 25) { break }
    }
    return [pscustomobject]@{ findings = $findings; badFiles = $badFiles; scanned = $textFiles; total = $all.Count; upstreamEmails = $upstreamEmails }
}

function Get-LeakLine([string]$text) {
    # Never print the whole matched value: enough to find it in the file.
    $short = $text.Trim()
    if ($short.Length -gt 140) { $short = $short.Substring(0, 140) + "…" }
    return $short
}

# ---------------------------------------------------------------- start
if (-not (Test-Path -LiteralPath $ReleaseDir -PathType Container)) {
    Report "FAIL" "release folder" ("not found: {0}" -f $ReleaseDir)
    Write-Output ("verify-release: FAIL ({0} failed)" -f $script:fail)
    exit 1
}
$releaseFull = (Resolve-Path -LiteralPath $ReleaseDir).Path
if (-not $SumsFile) { $SumsFile = Join-Path $releaseFull "SHA256SUMS.txt" }
elseif (-not (Test-Path -LiteralPath $SumsFile -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $releaseFull $SumsFile) -PathType Leaf)) {
    $SumsFile = Join-Path $releaseFull $SumsFile
}
Report "INFO" "release folder" $releaseFull

# Locate the ZIP / MSI when not given explicitly.
$zipFound = $null
if ($ZipPath -ne "") {
    if (Test-Path -LiteralPath $ZipPath -PathType Leaf) { $zipFound = (Resolve-Path -LiteralPath $ZipPath).Path }
    else { Report "FAIL" "portable ZIP" ("not found: {0}" -f $ZipPath) }
}
elseif ($PortableDir -eq "") {
    $zips = @(Get-ChildItem -LiteralPath $releaseFull -Filter "CRUCIBLE-portable-*.zip" -File -ErrorAction SilentlyContinue)
    if ($zips.Count -eq 1) { $zipFound = $zips[0].FullName }
    elseif ($zips.Count -gt 1) { Report "FAIL" "portable ZIP" ("more than one CRUCIBLE-portable-*.zip in the release folder ({0}); pass -ZipPath" -f (($zips | ForEach-Object { $_.Name }) -join ", ")) }
    else { Report "FAIL" "portable ZIP" "no CRUCIBLE-portable-*.zip found in the release folder (or pass -PortableDir)" }
}

$msiFound = $null
if ($MsiPath -ne "") {
    if (Test-Path -LiteralPath $MsiPath -PathType Leaf) { $msiFound = (Resolve-Path -LiteralPath $MsiPath).Path }
    else { Report "FAIL" "MSI" ("not found: {0}" -f $MsiPath) }
}
else {
    $msis = @(Get-ChildItem -LiteralPath $releaseFull -Filter "CRUCIBLE-*.msi" -File -ErrorAction SilentlyContinue)
    if ($msis.Count -eq 1) { $msiFound = $msis[0].FullName }
    elseif ($msis.Count -gt 1) { Report "FAIL" "MSI" ("more than one CRUCIBLE-*.msi in the release folder ({0}); pass -MsiPath" -f (($msis | ForEach-Object { $_.Name }) -join ", ")) }
    else { Report "INFO" "MSI" "no MSI in the release folder (optional)" }
}

# ---- Outer checksums --------------------------------------------------
$outer = $null
if ($zipFound -or $msiFound -or (Test-Path -LiteralPath $SumsFile -PathType Leaf)) {
    $outer = [pscustomobject]@{ ok = $false; lines = 0; checked = 0; problems = @(); names = @() }
    if (-not (Test-Path -LiteralPath $SumsFile -PathType Leaf)) {
        Report "FAIL" "outer SHA256SUMS.txt" ("not found: {0}" -f $SumsFile)
        $outer = $null
    }
    else {
        $sumsDir = Split-Path -Parent (Resolve-Path -LiteralPath $SumsFile).Path
        $outer = Test-SumsFile $sumsDir (Split-Path -Leaf $SumsFile) "outer SHA256SUMS.txt"
        if ($zipFound) {
            $zipLeaf = (Split-Path -Leaf $zipFound)
            $listed = @($outer.names | Where-Object { $_ -eq $zipLeaf -or ($_ -replace "\\", "/") -eq $zipLeaf }).Count -gt 0
            Check "outer SHA256SUMS.txt lists the portable ZIP" $listed ("{0} listed" -f $zipLeaf) ("SHA256SUMS.txt does not list {0}" -f $zipLeaf)
        }
        if ($msiFound) {
            $msiLeaf = (Split-Path -Leaf $msiFound)
            $listed = @($outer.names | Where-Object { $_ -eq $msiLeaf -or ($_ -replace "\\", "/") -eq $msiLeaf }).Count -gt 0
            Check "outer SHA256SUMS.txt lists the MSI" $listed ("{0} listed" -f $msiLeaf) ("MSI present but not listed in SHA256SUMS.txt: {0}" -f $msiLeaf)
        }
    }
}

# ---- Extract the ZIP (or use the given portable folder) ---------------
$tempRoot = $null
$packageRoot = $null
if ($zipFound) {
    $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("crucible-verify-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
    try {
        Expand-ZipFile $zipFound $tempRoot
        $candidate = Get-ChildItem -LiteralPath $tempRoot -Directory | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName "bin\crucible-ui.exe") -PathType Leaf } | Select-Object -First 1
        if ($candidate) { $packageRoot = $candidate.FullName }
        else { $packageRoot = $tempRoot }
        Check "portable ZIP extracted" $true ("{0} ({1} bytes) -> {2}" -f (Split-Path -Leaf $zipFound), (Get-Item -LiteralPath $zipFound).Length, (Split-Path -Leaf $packageRoot))
    }
    catch {
        Report "FAIL" "portable ZIP extracted" ("could not extract {0}: {1}" -f (Split-Path -Leaf $zipFound), $_.Exception.Message)
        if ($tempRoot -and -not $KeepTemp) { Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue }
        [Console]::Out.WriteLine(("verify-release: FAIL ({0} failed, {1} passed)" -f $script:fail, $script:pass))
        exit 1
    }
}
elseif ($PortableDir -ne "") {
    if (Test-Path -LiteralPath $PortableDir -PathType Container) {
        $packageRoot = (Resolve-Path -LiteralPath $PortableDir).Path
        Report "INFO" "portable folder" $packageRoot
    }
    else {
        Report "FAIL" "portable folder" ("not found: {0}" -f $PortableDir)
    }
}

try {
    if ($packageRoot -and (Test-Path -LiteralPath $packageRoot -PathType Container)) {
        # ---- Inner checksums ------------------------------------------
        $inner = Test-SumsFile $packageRoot "SHA256SUMS.txt" "inner SHA256SUMS.txt"
        if ($inner.exists) {
            $rootFull = (Resolve-Path -LiteralPath $packageRoot).Path.TrimEnd("\")
            $files = @(Get-ChildItem -LiteralPath $rootFull -Recurse -File -Force -ErrorAction SilentlyContinue | Sort-Object FullName)
            $listedSet = @{}
            foreach ($n in $inner.names) { $listedSet[($n -replace "\\", "/")] = $true }
            $unlisted = @()
            foreach ($f in $files) {
                $rel = ($f.FullName.Substring($rootFull.Length).TrimStart("\") -replace "\\", "/")
                if ($rel -eq "SHA256SUMS.txt") { continue }
                if (-not $listedSet.ContainsKey($rel)) { $unlisted += $rel }
            }
            Check "inner SHA256SUMS.txt covers every file" ($unlisted.Count -eq 0) ("every file of the package is listed ({0} file(s))" -f ($files.Count - 1)) ("not listed in inner SHA256SUMS.txt: {0}" -f (($unlisted | Select-Object -First 10) -join ", "))
        }

        # ---- Portable layout ------------------------------------------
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
            if (-not (Test-Path -LiteralPath (Join-Path $packageRoot $rel) -PathType Leaf)) { $missing += $rel }
        }
        if (-not (Test-Path -LiteralPath (Join-Path $packageRoot "demo\study\design_changes") -PathType Container)) { $missing += "demo\study\design_changes\" }
        Check "portable layout" ($missing.Count -eq 0) ("{0} required files and folders present" -f ($requiredFiles.Count + 1)) ("missing: {0}" -f ($missing -join ", "))

        # ---- data_root marker -----------------------------------------
        $cfgPath = Join-Path $packageRoot "config\crucible.toml"
        if (Test-Path -LiteralPath $cfgPath -PathType Leaf) {
            $cfgText = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8
            $m = [regex]::Match($cfgText, "(?m)^\s*data_root\s*=\s*['""]?([^'""\r\n#]*)")
            $value = if ($m.Success) { $m.Groups[1].Value.Trim() } else { "<not set>" }
            $ok = ($value -eq "%LOCALAPPDATA%\CRUCIBLE\data")
            Check "data_root marker" $ok ("config\crucible.toml sets data_root = '%LOCALAPPDATA%\CRUCIBLE\data'") ("config\crucible.toml data_root is '{0}', expected '%LOCALAPPDATA%\CRUCIBLE\data'" -f $value)
        }
        else {
            Check "data_root marker" $false "config\crucible.toml present" "config\crucible.toml not found"
        }

        # ---- Leak scan ------------------------------------------------
        $scan = Find-Leaks $packageRoot $env:USERNAME
        if ($scan.findings.Count -eq 0) {
            $upstream = if ($scan.upstreamEmails -gt 0) { (" ({0} upstream contact address(es) inside the vendored runtime\python\ counted as third-party)" -f $scan.upstreamEmails) } else { "" }
            Report "PASS" "leak scan" ("{0} text file(s) of {1} scanned: no user-profile path, account name, SID or e-mail address{2}" -f $scan.scanned, $scan.total, $upstream)
        }
        else {
            Report "FAIL" "leak scan" ("{0} finding(s) in text files: {1}" -f $scan.findings.Count, ($scan.findings -join " | "))
        }
        if ($scan.badFiles.Count -eq 0) {
            Report "PASS" "secret files" "no .env, .pfx or .key file in the package"
        }
        else {
            Report "FAIL" "secret files" ("found: {0}" -f ($scan.badFiles -join ", "))
        }
    }
}
finally {
    if ($tempRoot) {
        if ($KeepTemp) { Report "INFO" "temporary folder" $tempRoot }
        else { Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue }
    }
}

if ($script:fail -gt 0) {
    [Console]::Out.WriteLine(("verify-release: FAIL ({0} failed, {1} passed)" -f $script:fail, $script:pass))
    exit 1
}
[Console]::Out.WriteLine(("verify-release: PASS ({0} checks passed)" -f $script:pass))
exit 0
