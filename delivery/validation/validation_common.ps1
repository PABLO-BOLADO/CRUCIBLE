#requires -Version 5.1
<#
Shared functions for delivery\validation\run_oq.ps1 and run_pq.ps1 (W11).

The capture format written by the runners and consumed by -ParseOnly <file> is:

    # optional comment lines
    @@suite {"kind":"cargo","name":"crucible-core","exit":0,"command":"cargo test -p crucible-core --offline --locked"}
    <raw combined stdout/stderr of the suite, unchanged except line endings>
    @@end
    @@suite {"kind":"pytest","name":"testdata","exit":0,"command":"..."}
    ...
    @@end

Kinds: cargo (one crate/package), pytest (testdata suite), vectors
(python -m crucible_verifier vectors), verify (python -m crucible_testdata
verify). The metadata is one JSON object on the @@suite line.
#>

$script:ValidationSkillVersion = "W11-1"

function Get-RepoRoot {
    return [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
}

function Get-Sha256Hex([string]$text) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($text)
        $hash = $sha.ComputeHash($bytes)
        return ([System.BitConverter]::ToString($hash) -replace "-", "").ToLowerInvariant()
    }
    finally {
        $sha.Dispose()
    }
}

function Get-FileSha256([string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return $null }
    # Computed with .NET instead of Get-FileHash: Windows PowerShell 5.1 started
    # without a profile from another shell can inherit a PowerShell 7 module
    # path and fail to autoload Microsoft.PowerShell.Utility ("Get-FileHash is
    # not recognized"). The .NET hasher has no module dependency.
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

function Redact-Text([string]$text) {
    if ($null -eq $text) { return "" }
    $t = [string]$text
    # Any Windows user profile path (with either slash) becomes %USERPROFILE%.
    $t = [regex]::Replace($t, '(?i)\b[A-Z]:[\\/]Users[\\/][^\\/\s"''<>|,;:]+', '%USERPROFILE%')
    # POSIX-style home folders, in case a log carries one.
    $t = [regex]::Replace($t, '(?i)(?<![A-Za-z0-9])/(?:home|Users)/[^/\s"''<>|,;:]+', '%USERPROFILE%')
    if ($env:USERNAME -and $env:USERNAME.Length -ge 3) {
        $t = [regex]::Replace($t, [regex]::Escape($env:USERNAME), '%USERNAME%', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
    }
    if ($env:COMPUTERNAME -and $env:COMPUTERNAME.Length -ge 3) {
        $t = [regex]::Replace($t, [regex]::Escape($env:COMPUTERNAME), '%COMPUTERNAME%', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
    }
    return $t
}

function Get-AnonymizedMachine {
    $os = [System.Environment]::OSVersion.VersionString
    $arch = ""
    try { $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() } catch { $arch = "unknown" }
    $memory = $null
    try {
        $cs = Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop
        $memory = [Math]::Round(($cs.TotalPhysicalMemory / 1GB), 1)
    }
    catch { $memory = $null }
    $fingerprint = "sha256:" + (Get-Sha256Hex ("" + $env:COMPUTERNAME + "|" + $env:USERNAME + "|crucible-validation-v1")).Substring(0, 16)
    $tz = ""
    try { $tz = [TimeZoneInfo]::Local.Id } catch { $tz = "unknown" }
    return [pscustomobject][ordered]@{
        os               = $os
        architecture     = $arch
        cpu_count        = [System.Environment]::ProcessorCount
        memory_gb        = $memory
        timezone         = $tz
        host_fingerprint = $fingerprint
    }
}

function Get-RepoVersion([string]$root) {
    $cargoPath = Join-Path $root "Cargo.toml"
    if (Test-Path -LiteralPath $cargoPath -PathType Leaf) {
        $text = Get-Content -LiteralPath $cargoPath -Raw -Encoding UTF8
        $m = [regex]::Match($text, '(?m)^\s*version\s*=\s*"([^"]+)"')
        if ($m.Success) { return $m.Groups[1].Value }
    }
    return "unknown"
}

function Get-GitInfo([string]$root) {
    $commit = "unknown"
    $dirty = $null
    $branch = "unknown"
    try {
        $out = & git -C $root rev-parse HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $out) { $commit = ([string]($out | Select-Object -First 1)).Trim() }
        $out2 = & git -C $root status --porcelain 2>$null
        if ($LASTEXITCODE -eq 0) { $dirty = (@($out2 | Where-Object { $_ -ne $null -and $_.Trim() -ne "" }).Count -gt 0) }
        $out3 = & git -C $root branch --show-current 2>$null
        if ($LASTEXITCODE -eq 0 -and $out3) { $branch = ([string]($out3 | Select-Object -First 1)).Trim() }
    }
    catch { }
    return [pscustomobject][ordered]@{ commit = $commit; branch = $branch; dirty = $dirty }
}

function Get-ToolchainInfo([string]$root, [bool]$probeCommands) {
    $channel = "unknown"
    $lock = $null
    $rustcVersion = "not probed (-ParseOnly)"
    $cargoVersion = "not probed (-ParseOnly)"
    $toolchainPath = Join-Path $root "rust-toolchain.toml"
    if (Test-Path -LiteralPath $toolchainPath -PathType Leaf) {
        $t = Get-Content -LiteralPath $toolchainPath -Raw -Encoding UTF8
        $m = [regex]::Match($t, '(?m)^\s*channel\s*=\s*"([^"]+)"')
        if ($m.Success) { $channel = $m.Groups[1].Value }
    }
    $lockPath = Join-Path $root "ci\toolchain.lock"
    if (Test-Path -LiteralPath $lockPath -PathType Leaf) { $lock = Redact-Text (Get-Content -LiteralPath $lockPath -Raw -Encoding UTF8).Trim() }
    if ($probeCommands) {
        try {
            $o = & rustc --version 2>$null
            if ($LASTEXITCODE -eq 0 -and $o) { $rustcVersion = ([string]($o | Select-Object -First 1)).Trim() }
        }
        catch { }
        try {
            $o = & cargo --version 2>$null
            if ($LASTEXITCODE -eq 0 -and $o) { $cargoVersion = ([string]($o | Select-Object -First 1)).Trim() }
        }
        catch { }
    }
    return [pscustomobject][ordered]@{
        channel = $channel
        ci_lock = $lock
        rustc   = $rustcVersion
        cargo   = $cargoVersion
    }
}

function Quote-ProcessArgument([string]$value) {
    if ($value -match '[\s"]') {
        return '"' + ($value -replace '"', '\"') + '"'
    }
    return $value
}

function Invoke-CapturedProcess {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$ArgumentList = @(),
        [string]$WorkingDirectory = ".",
        [hashtable]$EnvVars = @{},
        [Parameter(Mandatory = $true)][string]$StdoutPath,
        [Parameter(Mandatory = $true)][string]$StderrPath,
        [switch]$MergeStreams
    )
    $argString = (@($ArgumentList) | ForEach-Object { Quote-ProcessArgument ([string]$_) }) -join " "
    $saved = @{}
    foreach ($key in @($EnvVars.Keys)) {
        $saved[$key] = [System.Environment]::GetEnvironmentVariable($key, "Process")
        [System.Environment]::SetEnvironmentVariable($key, [string]$EnvVars[$key], "Process")
    }
    try {
        # Both paths wrap the command in cmd.exe and let it redirect into files, then wait with
        # System.Diagnostics.Process. Start-Process -Wait (and its stream redirection) has been
        # seen to block forever after the child had already exited (Windows PowerShell 5.1),
        # which left a qualification run idle; WaitForExit() on the process object returns as
        # soon as the wrapper is gone.
        $cmdExe = Join-Path $env:SystemRoot "System32\cmd.exe"
        $inner = '"' + $FilePath + '"'
        if ($argString -ne "") { $inner += ' ' + $argString }
        if ($MergeStreams) {
            # stderr merged into stdout in arrival order (2>&1), so the capture keeps cargo's
            # `Running <target>` lines next to the results of the binary they name.
            $inner += ' > "' + $StdoutPath + '" 2>&1'
        }
        else {
            $inner += ' > "' + $StdoutPath + '" 2> "' + $StderrPath + '"'
        }
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $cmdExe
        $psi.Arguments = '/d /s /c "' + $inner + '"'
        $psi.WorkingDirectory = $WorkingDirectory
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $p = [System.Diagnostics.Process]::Start($psi)
        try {
            $p.WaitForExit()
            return [int]$p.ExitCode
        }
        finally {
            $p.Dispose()
        }
    }
    finally {
        foreach ($key in @($EnvVars.Keys)) {
            [System.Environment]::SetEnvironmentVariable($key, $saved[$key], "Process")
        }
    }
}

function Read-TextFileUtf8([string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return "" }
    return [System.IO.File]::ReadAllText($path, [System.Text.Encoding]::UTF8)
}

function Write-CaptureFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)]$Sections
    )
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add("# CRUCIBLE validation capture; format: @@suite <json> ... @@end")
    foreach ($sec in @($Sections)) {
        $meta = [ordered]@{ kind = [string]$sec.kind; name = [string]$sec.name; exit = [int]$sec.exit; command = [string]$sec.command }
        $json = ($meta | ConvertTo-Json -Compress)
        $lines.Add("@@suite " + $json)
        $body = [string]$sec.output
        $body = $body -replace "`r`n", "`n" -replace "`r", "`n"
        $body = $body.TrimEnd("`n")
        if ($body.Length -gt 0) { $lines.Add($body) }
        $lines.Add("@@end")
    }
    $text = (($lines.ToArray()) -join "`n") + "`n"
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path -LiteralPath $parent -PathType Container)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    [System.IO.File]::WriteAllText($Path, $text, (New-Object System.Text.UTF8Encoding($false)))
}

function Read-CaptureFile([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw ("capture file not found: " + $Path)
    }
    $sections = @()
    $current = $null
    $buffer = New-Object System.Collections.Generic.List[string]
    $lineNo = 0
    foreach ($line in [System.IO.File]::ReadLines($Path, [System.Text.Encoding]::UTF8)) {
        $lineNo++
        if ($line.StartsWith("@@suite ")) {
            if ($null -ne $current) { throw ("capture line " + $lineNo + ": nested @@suite") }
            $metaText = $line.Substring(8)
            try { $meta = $metaText | ConvertFrom-Json }
            catch { throw ("capture line " + $lineNo + ": malformed @@suite JSON: " + $_.Exception.Message) }
            foreach ($prop in @("kind", "name", "exit", "command")) {
                if (-not ($meta.PSObject.Properties.Name -contains $prop)) {
                    throw ("capture line " + $lineNo + ": @@suite metadata lacks '" + $prop + "'")
                }
            }
            $current = [ordered]@{
                kind    = [string]$meta.kind
                name    = [string]$meta.name
                exit    = [int]$meta.exit
                command = [string]$meta.command
                output  = ""
            }
            $buffer.Clear()
        }
        elseif ($line -eq "@@end") {
            if ($null -eq $current) { throw ("capture line " + $lineNo + ": @@end without @@suite") }
            $current.output = ($buffer.ToArray() -join "`n")
            $sections += [pscustomobject]$current
            $current = $null
        }
        else {
            if ($null -eq $current) {
                if ($line.Trim() -ne "" -and -not $line.StartsWith("#")) {
                    throw ("capture line " + $lineNo + ": text outside a suite block")
                }
            }
            else {
                $buffer.Add($line)
            }
        }
    }
    if ($null -ne $current) { throw "capture ends inside a @@suite block (missing @@end)" }
    return $sections
}

function Parse-CargoOutput([string]$text) {
    $results = @()
    $target = ""
    $inDocTests = $false
    foreach ($raw in ($text -split "`n")) {
        $line = $raw -replace "`r$", ""
        $line = [regex]::Replace($line, '\x1b\[[0-9;]*[A-Za-z]', '')
        if ($line -match '^\s*Running\s+(.+?)\s+\(') {
            $target = ($matches[1] -replace '\\', '/')
            $inDocTests = $false
            continue
        }
        if ($line -match '^\s*Doc-tests\b') { $inDocTests = $true; continue }
        if ($inDocTests) { continue }
        if ($line -match '^test (.+?) \.\.\. (ok|FAILED|ignored(?:,.*)?)\s*$') {
            $full = $matches[1]
            $state = $matches[2]
            $short = $full
            $short = $short -replace ' - should panic$', ''
            $parts = $short -split '::'
            $name = $parts[$parts.Length - 1]
            $status = "passed"
            $reason = ""
            if ($state -eq "FAILED") { $status = "failed" }
            elseif ($state -like "ignored*") {
                $status = "ignored"
                if ($state -match '^ignored,\s*(.*)$') { $reason = $matches[1] }
            }
            $results += [pscustomobject]@{
                kind      = "cargo"
                target    = $target
                qualified = $full
                name      = $name
                status    = $status
                reason    = $reason
            }
        }
    }
    return $results
}

function Parse-PytestOutput([string]$text) {
    $results = @()
    foreach ($raw in ($text -split "`n")) {
        $line = $raw -replace "`r$", ""
        $line = [regex]::Replace($line, '\x1b\[[0-9;]*[A-Za-z]', '')
        if ($line -match '^(?<node>tests/[^\s]+?::[^\s]+)\s+(?<status>PASSED|FAILED|ERROR|SKIPPED|XFAIL|XPASS)\b') {
            $node = $matches["node"]
            $rawStatus = $matches["status"]
            $status = "passed"
            if ($rawStatus -eq "FAILED" -or $rawStatus -eq "ERROR" -or $rawStatus -eq "XPASS") { $status = "failed" }
            elseif ($rawStatus -eq "SKIPPED" -or $rawStatus -eq "XFAIL") { $status = "skipped" }
            $filePart = ($node -split '::')[0]
            $rest = $node.Substring($filePart.Length + 2)
            $fn = ($rest -split '::')[-1]
            # Parametrized cases share one inventory row: strip [params] and aggregate.
            $baseFn = $fn -replace '\[.*$', ''
            $invPath = "testdata/" + ($filePart -replace '\\', '/')
            $results += [pscustomobject]@{
                kind   = "pytest"
                path   = $invPath
                name   = $baseFn
                node   = $node
                status = $status
            }
        }
    }
    return $results
}

function Get-StatusRank([string]$status) {
    switch ($status) {
        "failed" { return 5 }
        "passed" { return 4 }
        "skipped" { return 3 }
        "ignored" { return 2 }
        "not_run" { return 1 }
        default { return 0 }
    }
}

function Add-InventoryResult {
    param(
        [hashtable]$StatusByKey,
        [hashtable]$ReasonByKey,
        [string]$Key,
        [string]$Status,
        [string]$Reason = ""
    )
    $existing = "not_run"
    if ($StatusByKey.ContainsKey($Key)) { $existing = [string]$StatusByKey[$Key] }
    if ((Get-StatusRank $Status) -gt (Get-StatusRank $existing)) {
        $StatusByKey[$Key] = $Status
    }
    if ($Reason -ne "") {
        if (-not $ReasonByKey.ContainsKey($Key)) { $ReasonByKey[$Key] = @() }
        $ReasonByKey[$Key] = @($ReasonByKey[$Key]) + $reason
    }
}

function Build-ValidationReport {
    param(
        [Parameter(Mandatory = $true)][string]$RepoRoot,
        [Parameter(Mandatory = $true)][string]$Kind,            # OQ or PQ
        [Parameter(Mandatory = $true)][string]$Date,
        [Parameter(Mandatory = $true)]$Sections,               # capture sections
        [bool]$IncludeLong = $false,
        [bool]$ParseOnly = $false,
        [string]$SourceCaptureName = ""
    )
    $invPath = Join-Path $RepoRoot "delivery\validation\TEST_INVENTORY.csv"
    $matrixPath = Join-Path $RepoRoot "delivery\validation\TRACEABILITY_MATRIX.csv"
    $summaryPath = Join-Path $RepoRoot "delivery\validation\INVENTORY_SUMMARY.json"
    $inventory = @(Import-Csv -LiteralPath $invPath -Encoding UTF8)
    $matrix = @(Import-Csv -LiteralPath $matrixPath -Encoding UTF8)
    $mappingVersion = $script:ValidationSkillVersion
    if (Test-Path -LiteralPath $summaryPath -PathType Leaf) {
        try {
            $sum = Get-Content -LiteralPath $summaryPath -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($sum.PSObject.Properties.Name -contains "mapping_version") { $mappingVersion = [string]$sum.mapping_version }
        }
        catch { }
    }

    # Normalise inventory paths and index rows.
    $invRows = @()
    $keyByRow = @{}
    $cargoIndex = @{}
    foreach ($row in $inventory) {
        $kindVal = [string]$row.kind
        $pathVal = ([string]$row.path -replace '\\', '/')
        $nameVal = [string]$row.name
        $key = $kindVal + "|" + $pathVal + "|" + $nameVal
        $copy = [pscustomobject][ordered]@{
            kind            = $kindVal
            path            = $pathVal
            name            = $nameVal
            requirement_ids = [string]$row.requirement_ids
            key             = $key
        }
        $invRows += $copy
        $keyByRow[$key] = $copy
        if ($kindVal -eq "cargo") {
            $prefix = ""
            if ($pathVal.StartsWith("crates/")) {
                $segs = $pathVal -split '/'
                if ($segs.Length -ge 2) { $prefix = "crates/" + $segs[1] + "/" }
            }
            elseif ($pathVal.StartsWith("ui/")) {
                $segs = $pathVal -split '/'
                if ($segs.Length -ge 2) { $prefix = "ui/" + $segs[1] + "/" }
            }
            $idxKey = $prefix + "|" + $nameVal
            if (-not $cargoIndex.ContainsKey($idxKey)) { $cargoIndex[$idxKey] = @() }
            $cargoIndex[$idxKey] = @($cargoIndex[$idxKey]) + $copy
        }
    }

    $statusByKey = @{}
    $reasonByKey = @{}
    foreach ($r in $invRows) { $statusByKey[$r.key] = "not_run" }

    $unmapped = @()
    $suiteSummaries = @()

    foreach ($sec in @($Sections)) {
        $suitePassed = 0
        $suiteFailed = 0
        $suiteIgnored = 0
        $suiteSkipped = 0
        $suiteUnmapped = 0
        if ($sec.kind -eq "cargo") {
            $parsed = @(Parse-CargoOutput ([string]$sec.output))
            foreach ($res in $parsed) {
                $normTarget = ([string]$res.target -replace '\\', '/')
                $cratePrefix = ""
                if ($sec.name -like "crucible-ui*") { $cratePrefix = "ui/" + $sec.name + "/" }
                else { $cratePrefix = "crates/" + $sec.name + "/" }
                $idxKey = $cratePrefix + "|" + $res.name
                $candidates = @()
                if ($cargoIndex.ContainsKey($idxKey)) { $candidates = @($cargoIndex[$idxKey]) }
                $chosen = $null
                if ($candidates.Count -eq 1) { $chosen = $candidates[0] }
                elseif ($candidates.Count -gt 1) {
                    $qual = [string]$res.qualified
                    $modParts = @()
                    if ($qual.Contains("::")) { $modParts = @(($qual -split '::') | Select-Object -First (($qual -split '::').Length - 1)) }
                    $byStem = @()
                    foreach ($cand in $candidates) {
                        $stem = [System.IO.Path]::GetFileNameWithoutExtension([string]$cand.path)
                        $stem = $stem -replace '^test_\d+_', '' -replace '^test_', ''
                        $fullStem = [System.IO.Path]::GetFileNameWithoutExtension([string]$cand.path)
                        $hit = $false
                        foreach ($mp in $modParts) { if ($mp -ieq $fullStem -or ($stem -ne "" -and $mp -ieq $stem)) { $hit = $true } }
                        if (-not $hit -and $normTarget -ne "") {
                            $tStem = [System.IO.Path]::GetFileNameWithoutExtension($normTarget)
                            if ($tStem -ieq $fullStem) { $hit = $true }
                        }
                        if ($hit) { $byStem += $cand }
                    }
                    if ($byStem.Count -ge 1) { $chosen = $byStem[0] }
                    else { $chosen = $candidates[0] }
                }
                if ($null -ne $chosen) {
                    Add-InventoryResult -StatusByKey $statusByKey -ReasonByKey $reasonByKey -Key $chosen.key -Status $res.status -Reason $res.reason
                    if ($res.status -eq "passed") { $suitePassed++ }
                    elseif ($res.status -eq "failed") { $suiteFailed++ }
                    elseif ($res.status -eq "ignored") { $suiteIgnored++ }
                }
                else {
                    $suiteUnmapped++
                    $unmapped += [pscustomobject][ordered]@{
                        kind   = "cargo"
                        suite  = [string]$sec.name
                        name   = [string]$res.qualified
                        status = [string]$res.status
                    }
                }
            }
        }
        elseif ($sec.kind -eq "pytest") {
            $parsed = @(Parse-PytestOutput ([string]$sec.output))
            foreach ($res in $parsed) {
                $key = "pytest|" + $res.path + "|" + $res.name
                if ($keyByRow.ContainsKey($key)) {
                    Add-InventoryResult -StatusByKey $statusByKey -ReasonByKey $reasonByKey -Key $key -Status $res.status
                    if ($res.status -eq "passed") { $suitePassed++ }
                    elseif ($res.status -eq "failed") { $suiteFailed++ }
                    elseif ($res.status -eq "skipped") { $suiteSkipped++ }
                }
                else {
                    $suiteUnmapped++
                    $unmapped += [pscustomobject][ordered]@{
                        kind   = "pytest"
                        suite  = [string]$sec.name
                        name   = [string]$res.node
                        status = [string]$res.status
                    }
                }
            }
        }
        $suiteStatus = "passed"
        if ([int]$sec.exit -ne 0) { $suiteStatus = "failed" }
        $suiteSummaries += [pscustomobject][ordered]@{
            kind           = [string]$sec.kind
            name           = [string]$sec.name
            exit_code      = [int]$sec.exit
            status         = $suiteStatus
            command        = Redact-Text ([string]$sec.command)
            passed         = $suitePassed
            failed         = $suiteFailed
            ignored        = $suiteIgnored
            skipped        = $suiteSkipped
            unmapped_tests = $suiteUnmapped
        }
    }

    # Per-test results (all inventory rows, in inventory order) and ignored tests list.
    $testsOut = @()
    $ignoredList = @()
    $deviations = @()
    $invPassed = 0; $invFailed = 0; $invIgnored = 0; $invSkipped = 0; $invNotRun = 0
    foreach ($r in $invRows) {
        $st = [string]$statusByKey[$r.key]
        $reason = ""
        if ($reasonByKey.ContainsKey($r.key)) { $reason = (@($reasonByKey[$r.key]) -join "; ") }
        switch ($st) {
            "passed" { $invPassed++ }
            "failed" { $invFailed++ }
            "ignored" { $invIgnored++ }
            "skipped" { $invSkipped++ }
            "not_run" { $invNotRun++ }
        }
        $reqs = @()
        if ($r.requirement_ids -ne "") { $reqs = @($r.requirement_ids -split ';' | Where-Object { $_ -ne "" }) }
        $outRow = [pscustomobject][ordered]@{
            kind            = $r.kind
            path            = $r.path
            name            = $r.name
            status          = $st
            requirement_ids = ($reqs -join ";")
        }
        if ($reason -ne "" -and $st -eq "ignored") {
            $outRow | Add-Member -NotePropertyName reason -NotePropertyValue $reason
            $ignoredList += [pscustomobject][ordered]@{ kind = $r.kind; path = $r.path; name = $r.name; reason = $reason }
        }
        $testsOut += $outRow
        if ($st -eq "failed") {
            $deviations += [pscustomobject][ordered]@{
                kind     = "test_failed"
                test     = ($r.kind + "|" + $r.path + "::" + $r.name)
                detail   = "the test failed in the executed suite"
                severity = "blocking"
            }
        }
        elseif ($st -eq "skipped") {
            $deviations += [pscustomobject][ordered]@{
                kind     = "test_skipped"
                test     = ($r.kind + "|" + $r.path + "::" + $r.name)
                detail   = "the test was skipped by the suite"
                severity = "open"
            }
        }
        elseif ($st -eq "not_run") {
            $deviations += [pscustomobject][ordered]@{
                kind     = "test_not_run"
                test     = ($r.kind + "|" + $r.path + "::" + $r.name)
                detail   = "the test is in TEST_INVENTORY.csv but was not present in the captured output"
                severity = "open"
            }
        }
    }

    foreach ($u in $unmapped) {
        $unmappedSeverity = "open"
        if ($u.status -eq "failed") { $unmappedSeverity = "blocking" }
        $deviations += [pscustomobject][ordered]@{
            kind     = "unmapped_test"
            test     = ($u.kind + "|" + $u.name)
            detail   = ($u.status + " in suite " + $u.suite + " but not mapped in TEST_INVENTORY.csv (update build_test_inventory.py)")
            severity = $unmappedSeverity
        }
    }
    foreach ($s in $suiteSummaries) {
        if ($s.status -eq "failed") {
            $deviations += [pscustomobject][ordered]@{
                kind     = "suite_failed"
                test     = ($s.kind + "|" + $s.name)
                detail   = ("suite exited with code " + $s.exit_code)
                severity = "blocking"
            }
        }
    }

    # Per-requirement results from the traceability matrix and the inventory mapping.
    $byReq = @{}
    foreach ($r in $invRows) {
        if ($r.requirement_ids -eq "") { continue }
        foreach ($req in @($r.requirement_ids -split ';' | Where-Object { $_ -ne "" })) {
            if (-not $byReq.ContainsKey($req)) { $byReq[$req] = @() }
            $byReq[$req] = @($byReq[$req]) + $r
        }
    }
    $reqOut = @()
    $reqPassed = 0; $reqFailed = 0; $reqNoTest = 0; $reqNoPass = 0
    foreach ($m in $matrix) {
        $reqId = [string]$m.req_id
        $mapped = @()
        if ($byReq.ContainsKey($reqId)) { $mapped = @($byReq[$reqId]) }
        $p = 0; $f = 0; $ig = 0; $sk = 0; $nr = 0
        $failedNames = @()
        foreach ($t in $mapped) {
            $st = [string]$statusByKey[$t.key]
            switch ($st) {
                "passed" { $p++ }
                "failed" { $f++; $failedNames += ($t.kind + "|" + $t.path + "::" + $t.name) }
                "ignored" { $ig++ }
                "skipped" { $sk++ }
                "not_run" { $nr++ }
            }
        }
        $status = "not_executed"
        $note = ""
        if ($mapped.Count -eq 0) {
            $status = "no_dedicated_test"
            $note = "no mapped cargo or pytest test in TEST_INVENTORY.csv; recorded as a documentation/CI review per OQ_PROTOCOL.md (for example REQ-ENG-3)"
            $reqNoTest++
        }
        elseif ($f -gt 0) {
            $status = "failed"
            $reqFailed++
        }
        elseif ($p -gt 0) {
            $status = "passed"
            $reqPassed++
        }
        else {
            $status = "not_executed"
            $reqNoPass++
        }
        $reqOut += [pscustomobject][ordered]@{
            req_id       = $reqId
            status       = $status
            tests_total  = $mapped.Count
            passed       = $p
            failed       = $f
            ignored      = $ig
            skipped      = $sk
            not_run      = $nr
            failed_tests = ($failedNames -join "; ")
            note         = $note
            requirement  = [string]$m.urs
            evidence     = ([string]$m.evidence -replace '; to be executed$', '')
        }
    }

    $git = Get-GitInfo $RepoRoot
    $envInfo = [pscustomobject][ordered]@{
        version          = Get-RepoVersion $RepoRoot
        commit           = $git.commit
        branch           = $git.branch
        commit_dirty     = $git.dirty
        date             = $Date
        generated_utc    = [DateTime]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ")
        parse_only       = $ParseOnly
        include_long     = $IncludeLong
        source_capture   = $SourceCaptureName
        machine          = Get-AnonymizedMachine
        toolchain        = Get-ToolchainInfo $RepoRoot (-not $ParseOnly)
        mapping_version  = $mappingVersion
        inventory_sha256 = (Get-FileSha256 $invPath)
        matrix_sha256    = (Get-FileSha256 $matrixPath)
    }

    $summaryObj = [pscustomobject][ordered]@{
        suites_total              = $suiteSummaries.Count
        suites_failed             = (@($suiteSummaries | Where-Object { $_.status -eq "failed" }).Count)
        tests_in_inventory        = $invRows.Count
        passed                    = $invPassed
        failed                    = $invFailed
        ignored                   = $invIgnored
        skipped                   = $invSkipped
        not_run                   = $invNotRun
        unmapped_tests            = $unmapped.Count
        requirements_total        = $reqOut.Count
        requirements_passed       = $reqPassed
        requirements_failed       = $reqFailed
        requirements_no_test      = $reqNoTest
        requirements_not_executed = $reqNoPass
        deviations                = $deviations.Count
        blocking_deviations       = (@($deviations | Where-Object { $_.severity -eq "blocking" }).Count)
    }

    $report = [pscustomobject][ordered]@{
        schema         = ("crucible.validation." + $Kind.ToLowerInvariant() + ".v1")
        kind           = $Kind
        date           = $Date
        environment    = $envInfo
        summary        = $summaryObj
        suites         = $suiteSummaries
        requirements   = $reqOut
        tests          = $testsOut
        unmapped_tests = $unmapped
        ignored_tests  = $ignoredList
        deviations     = $deviations
    }
    return $report
}

function Format-Cell([string]$value) {
    if ($null -eq $value) { return "" }
    return (([string]$value) -replace '\|', '\|' -replace "`r?`n", " ").Trim()
}

function ConvertTo-ValidationMarkdown {
    param(
        [Parameter(Mandatory = $true)]$Report,
        [Parameter(Mandatory = $true)][string]$Title
    )
    $sb = New-Object System.Text.StringBuilder
    $null = $sb.AppendLine("# " + $Title + " - " + $Report.date)
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("Executed record generated by the W11 validation script (schema ``" + $Report.schema + "``).")
    if ($Report.environment.parse_only) {
        $null = $sb.AppendLine("")
        $null = $sb.AppendLine("**Parsed with -ParseOnly from a capture file (" + (Format-Cell $Report.environment.source_capture) + ").** No suite was executed by this invocation; the results below are those found in the capture file.")
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Environment")
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("| Field | Value |")
    $null = $sb.AppendLine("| --- | --- |")
    $envInfo = $Report.environment
    $null = $sb.AppendLine("| Version | " + (Format-Cell $envInfo.version) + " |")
    $commitCell = (Format-Cell $envInfo.commit)
    $branchCell = (Format-Cell $envInfo.branch)
    $dirtyCell = (Format-Cell $envInfo.commit_dirty)
    $null = $sb.AppendLine("| Commit | ``" + $commitCell + "`` (branch " + $branchCell + ", dirty: " + $dirtyCell + ") |")
    $null = $sb.AppendLine("| Date | " + (Format-Cell $envInfo.date) + " (UTC generated " + (Format-Cell $envInfo.generated_utc) + ") |")
    $null = $sb.AppendLine("| Machine (anonymised) | OS " + (Format-Cell $envInfo.machine.os) + "; " + (Format-Cell $envInfo.machine.architecture) + "; " + (Format-Cell $envInfo.machine.cpu_count) + " CPUs; memory " + (Format-Cell $envInfo.machine.memory_gb) + " GB; timezone " + (Format-Cell $envInfo.machine.timezone) + "; host fingerprint " + (Format-Cell $envInfo.machine.host_fingerprint) + " |")
    $null = $sb.AppendLine("| Toolchain | channel " + (Format-Cell $envInfo.toolchain.channel) + "; rustc " + (Format-Cell $envInfo.toolchain.rustc) + "; cargo " + (Format-Cell $envInfo.toolchain.cargo) + " |")
    $null = $sb.AppendLine("| Mapping / inputs | mapping " + (Format-Cell $envInfo.mapping_version) + "; TEST_INVENTORY.csv SHA-256 " + (Format-Cell $envInfo.inventory_sha256) + "; TRACEABILITY_MATRIX.csv SHA-256 " + (Format-Cell $envInfo.matrix_sha256) + " |")
    $null = $sb.AppendLine("| Include long tests | " + (Format-Cell $envInfo.include_long) + " |")
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Summary")
    $null = $sb.AppendLine("")
    $s = $Report.summary
    $null = $sb.AppendLine("| Metric | Count |")
    $null = $sb.AppendLine("| --- | ---: |")
    foreach ($name in @("suites_total", "suites_failed", "tests_in_inventory", "passed", "failed", "ignored", "skipped", "not_run", "unmapped_tests", "requirements_total", "requirements_passed", "requirements_failed", "requirements_no_test", "requirements_not_executed", "deviations", "blocking_deviations")) {
        $null = $sb.AppendLine("| " + $name + " | " + (Format-Cell ([string]$s.$name)) + " |")
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Suites")
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("| Kind | Name | Exit | Status | Passed | Failed | Ignored | Skipped | Unmapped | Command |")
    $null = $sb.AppendLine("| --- | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |")
    foreach ($suite in @($Report.suites)) {
        $suiteCmd = (Format-Cell $suite.command)
        $null = $sb.AppendLine("| " + (Format-Cell $suite.kind) + " | " + (Format-Cell $suite.name) + " | " + (Format-Cell ([string]$suite.exit_code)) + " | " + (Format-Cell $suite.status) + " | " + (Format-Cell ([string]$suite.passed)) + " | " + (Format-Cell ([string]$suite.failed)) + " | " + (Format-Cell ([string]$suite.ignored)) + " | " + (Format-Cell ([string]$suite.skipped)) + " | " + (Format-Cell ([string]$suite.unmapped_tests)) + " | ``" + $suiteCmd + "`` |")
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Requirements (TRACEABILITY_MATRIX.csv)")
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("| Requirement | Status | Tests | Passed | Failed | Ignored | Skipped | Not run | Failed tests / note |")
    $null = $sb.AppendLine("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |")
    foreach ($req in @($Report.requirements)) {
        $extra = [string]$req.failed_tests
        if ([string]$req.note -ne "") { if ($extra -ne "") { $extra += "; " } $extra += [string]$req.note }
        $null = $sb.AppendLine("| " + (Format-Cell $req.req_id) + " | " + (Format-Cell $req.status) + " | " + (Format-Cell ([string]$req.tests_total)) + " | " + (Format-Cell ([string]$req.passed)) + " | " + (Format-Cell ([string]$req.failed)) + " | " + (Format-Cell ([string]$req.ignored)) + " | " + (Format-Cell ([string]$req.skipped)) + " | " + (Format-Cell ([string]$req.not_run)) + " | " + (Format-Cell $extra) + " |")
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Deviations")
    $null = $sb.AppendLine("")
    $devs = @($Report.deviations)
    if ($devs.Count -eq 0) {
        $null = $sb.AppendLine("None.")
    }
    else {
        $null = $sb.AppendLine("| Kind | Severity | Test / suite | Detail |")
        $null = $sb.AppendLine("| --- | --- | --- | --- |")
        foreach ($d in $devs) {
            $null = $sb.AppendLine("| " + (Format-Cell $d.kind) + " | " + (Format-Cell $d.severity) + " | " + (Format-Cell $d.test) + " | " + (Format-Cell $d.detail) + " |")
        }
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Ignored tests (recorded with reason)")
    $null = $sb.AppendLine("")
    $ign = @($Report.ignored_tests)
    if ($ign.Count -eq 0) {
        $null = $sb.AppendLine("None.")
    }
    else {
        $null = $sb.AppendLine("| Kind | Path | Test | Reason |")
        $null = $sb.AppendLine("| --- | --- | --- | --- |")
        foreach ($i in $ign) {
            $null = $sb.AppendLine("| " + (Format-Cell $i.kind) + " | " + (Format-Cell $i.path) + " | " + (Format-Cell $i.name) + " | " + (Format-Cell $i.reason) + " |")
        }
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Unmapped tests (present in a suite, absent from TEST_INVENTORY.csv)")
    $null = $sb.AppendLine("")
    $um = @($Report.unmapped_tests)
    if ($um.Count -eq 0) {
        $null = $sb.AppendLine("None.")
    }
    else {
        $null = $sb.AppendLine("| Kind | Suite | Test | Status |")
        $null = $sb.AppendLine("| --- | --- | --- | --- |")
        foreach ($u in $um) {
            $null = $sb.AppendLine("| " + (Format-Cell $u.kind) + " | " + (Format-Cell $u.suite) + " | " + (Format-Cell $u.name) + " | " + (Format-Cell $u.status) + " |")
        }
    }
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("## Result per test")
    $null = $sb.AppendLine("")
    $null = $sb.AppendLine("| Kind | Path | Test | Status | Requirement IDs |")
    $null = $sb.AppendLine("| --- | --- | --- | --- | --- |")
    foreach ($t in @($Report.tests)) {
        $reqCount = 0
        if ([string]$t.requirement_ids -ne "") { $reqCount = (@(([string]$t.requirement_ids) -split ';' | Where-Object { $_ -ne "" })).Count }
        $null = $sb.AppendLine("| " + (Format-Cell $t.kind) + " | " + (Format-Cell $t.path) + " | " + (Format-Cell $t.name) + " | " + (Format-Cell $t.status) + " | " + $reqCount + " |")
    }
    $null = $sb.AppendLine("")
    return $sb.ToString()
}

function Write-ValidationReports {
    param(
        [Parameter(Mandatory = $true)][string]$OutDir,
        [Parameter(Mandatory = $true)][string]$Kind,      # OQ or PQ
        [Parameter(Mandatory = $true)][string]$Date,
        [Parameter(Mandatory = $true)]$Report,
        [Parameter(Mandatory = $true)][string]$Title
    )
    if (-not (Test-Path -LiteralPath $OutDir -PathType Container)) {
        New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
    }
    $base = Join-Path $OutDir ($Kind + "_" + $Date)
    $jsonPath = $base + ".json"
    $mdPath = $base + ".md"
    $jsonText = ($Report | ConvertTo-Json -Depth 12)
    [System.IO.File]::WriteAllText($jsonPath, ($jsonText -replace "`r`n", "`n") + "`n", (New-Object System.Text.UTF8Encoding($false)))
    $mdText = ConvertTo-ValidationMarkdown -Report $Report -Title $Title
    [System.IO.File]::WriteAllText($mdPath, $mdText, (New-Object System.Text.UTF8Encoding($false)))
    return [pscustomobject][ordered]@{ json = $jsonPath; md = $mdPath }
}

function Parse-DateOption([string]$value) {
    if ($value -eq "") { return (Get-Date -Format "yyyy-MM-dd") }
    if ($value -notmatch '^\d{4}-\d{2}-\d{2}$') { throw ("-Date must be yyyy-MM-dd, got '" + $value + "'") }
    return $value
}
